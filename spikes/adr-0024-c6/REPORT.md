# ADR-0024 C6 span walk: spike report (throwaway; not for merge as code)

Branch `spike/adr-0024-c6-span-walk`. Code: `spikes/adr-0024-c6/` (`xml_rebase.rs`, `package_rebase.rs`,
`xlsx_spike.rs`, tests `xml_rebase_tests.rs`, `xlsx_tests.rs`). It is mounted into the product crates by
`#[path]` behind the cargo feature **`spike-c6`** (off by default; `ooxml-xlsx/spike-c6` enables
`ooxml-core/spike-c6`). Product hooks outside `spikes/`: `Cargo.toml` feature lines (core, xlsx), three `#[path]` mod
lines (core `xml/node.rs`, `package.rs`; xlsx `lib.rs`, `journal/tests/mod.rs`), one `pub use` in core `xml/mod.rs`,
and about 20 lines in `journal/commit.rs` (step 6/7 hook). Nothing else in a product crate changed.

Machine and settings: AMD EPYC 7313P, rustc 1.99, release, single thread, the §7.3 fixture
(`large_workbook`: A-J numbers, K `=A*2` with cache; 2,000 random ops: half numbers, a quarter strings, a quarter
fonts/fills; second session = the same ops reversed). Every figure is the **median of 3 runs**. The measurement ran
three times (two on main before #530, one on main plus #530, which is now merged); the figures below are the last
run, and the other two agree within 2% (the only difference is the second-session cost of the reopen, given below).
Reproduce: `OOXML_C6_RUNS=3 cargo test -p ooxml-xlsx --release --features spike-c6 --lib journal::tests::spike_c6::spike_rebase_cost -- --ignored --nocapture`.

## What the spike does

`XmlDocument::rebase_serialize(&mut self)` is `write::serialize` plus a mutation of the tree in the same walk:

* a node with a dirty flag is re-rendered exactly as `write_node` does (open tag, children, close tag), and gets the
  span it has in the output; every re-rendered text and CDATA gets its output range;
* a clean subtree is copied from `src[span]` (one memcpy), then every span inside it is shifted by the offset delta
  (`new_start - old_start`); a delta of 0 skips the subtree entirely;
* `own_dirty`, `subtree_dirty`, `dirty_children`, `elem_delta` and the attribute-spelling flag are cleared; the output
  becomes `XmlDocument::source`.

`Package::to_bytes_rebase(&mut self)` serializes every dirty/detached/replaced part that way, writes the zip, makes the
zip the package's `archive`, re-indexes every part (`index`, `compression`), turns `detached`/`Replaced` parts into
ordinary parts of the new original, clears the removal history (`removed_names`, `removed_rel_ids`) and bumps the
generation. `Workbook::to_bytes_rebase` adds the resets a fresh open would have (`removed_sheet_ids`, registries).
In the Journal's save the hook replaces `shadow.to_bytes()` and the reopen with it. Deferred (lazy) nodes are not
supported (no product format uses `ParseOptions::defer`; only core tests and a bench do).

## The five questions

**1. Can Layer 2 record, for every node and text of a re-rendered part, its output span, including clean nodes
copied from `src[span]`? Cost?** Yes. The writer already knows the output offset of every tag it emits; a clean subtree
needs one extra visit per node to add its offset delta (nodes inside a raw-copied subtree get old span plus delta).
No side table is needed if the tree is mutated in the same walk. Counters (100k rows): 5,712 nodes re-rendered,
118,346 clean subtree roots copied (38.7 MB), **2,385,815 nodes shifted**, 1,532 texts re-spanned; at 10k: 5,522 /
26,702 roots / 233,892 shifted. Time, the same tree serialized plainly vs rebased (fork of the shadow after the 2,000
ops): **10k: 70.3 ms vs 73.0 ms (+2.7 ms, +4%); 100k: 681.9 ms vs 752.0 ms (+70 ms, +10%)**. Peak heap during the
call: 10k +7.9 vs +10.4 MiB; 100k +78.6 vs +111.0 MiB (+32 MiB, the output as `String` plus its `Arc<str>` copy).
Live after the call (output dropped): +4.4 / +45.2 MiB (the new source and the new zip original; the old source also
stays alive, see Risks). A recording side table instead of in-place mutation would add about 16 bytes per node
(about 38 MiB at 100k) and was not built.

**2. Can the output become each XmlDocument's parse source and the Package's original with no reparse, all dirty
flags cleared, so a later edit and save equals a reopen's?** Yes at the byte level, with five caveats found by tests
(below). Checks that pass: (a) `rebase_serialize` output equals `serialize()` (6,000 random documents, up to 4 edit
rounds each); (b) after the rebase the tree equals a fresh parse of the output: names, attributes, **the span of every
element and text**, dirty flags and counts, normalized for empty and adjacent text items; (c) the same random edits on
the rebased tree and on the reparsed tree save identical bytes (4,000 documents x 4 rounds); (d) at workbook level, 40
seeds x 3 sessions of cell writes, and 15 seeds x 5 sessions with `add_sheet`, `insert_rows`, `delete_rows`,
`delete_sheet`, `add_sheet`: a workbook rebased on its own output and edited saves the same bytes as one reopened from
that output and given the same edits. Mutants killed by these tests: text spans not shifted, close tag not shifted,
dirty count kept, spelling flag kept, source not swapped, shift skipped (core, 6 of 6); old archive kept, indexes not
updated, removal history kept (xlsx, 3). Survivors, both equivalent in bytes: `detached` kept true and `Replaced`
kept as `Replaced` (no fixture op stages a part; a test with `stage_part` is needed before a real implementation).
Caveats: (i) **History-dependent flags must be cleared**: the attribute-spelling flag (`preserve_attribute_spelling`)
made a later re-render differ from a reopen's until the walk cleared it; a flag set on a clean node that the walk skips
at delta 0 would survive (every format-crate caller sets it together with an edit, but R2 restores could break that;
needs a rule or a visit). (ii) **Tree shape**: an empty text item or two adjacent text items (made by lens edits) render
as one run and a reopen parses them as one item or none, so the rebased tree has extra items; bytes agree, but any
path/index derived from the tree differs from a reopen's. (iii) A CDATA value containing `\r` keeps `\r` in the rebased
tree and reads back as `\n` after a reopen (pre-existing writer behaviour). (iv) Package history (`removed_names`) must
be cleared: the test with `add_sheet` after `delete_sheet` fails otherwise. (v) **Workbook-level derived state is not
equal to a fresh open's**: with the spike forced on (`OOXML_SPIKE_C6=1`), 14 of 584 journal tests fail, 11 of them the
white-box oracle-12/13 comparisons (`bisim`), first for the shared-string reverse lookup being active (fixed in the
spike by resetting `registries`), then for census `results_stripped: true` on an array anchor after the save's strip
where a reopen reads `false`; `mutant_no_reopen_is_killed` fails by construction, and 2 `fast` tests fail on the same
census flag. The census, graph and index audit is the real C6 cost and is not done here.

**3. Save + rebase vs save + reopen (release, median of 3).**

| | 10,000 rows | 100,000 rows |
|---|---|---|
| sequential `to_bytes` | 67.5 ms | 658.9 ms |
| save, shadow kept (no rebase, no reopen) | 147.6 ms (2.19x) | 1,256 ms (1.91x) |
| save + reopen (A') | 421.0 ms (6.23x) | 4,050 ms (6.15x) |
| **save + span-walk rebase** | **203.6 ms (3.02x)** | **1,828 ms (2.77x)** |
| of which re-reading the Base counts (`base_sst_counts`, `base_style_counts`) | 48.2 ms | 510 ms |
| **save + rebase without that re-read** | **155 ms (2.30x)** | **1,318 ms (2.00x)** |
| PR #516 fallback (for comparison, from its report) | 5.46x | 5.49x |

The rebase itself costs +2.7 ms and +70 ms (table 1 above). The jump from "kept" to 3.02x/2.77x is the Journal
re-reading the new Base's counts, which today scans every sheet part of the output (`registry/strings.rs`
`base_sst_counts`); the rebase does not need it (R4 knows the counts it just wrote), so a real C6 removes it. What
remains above 2x at 10k is the save's own steps 2-5 (2.19x with no rebase at all), not C6. Second save after a rebase:
2.64x / 2.69x (same re-read). Rebase cost grows with the node count of the re-rendered parts, as §7.3 says.

**4. Second-session append after the rebase (with #530).** Rebase: **32.2 us/op (10k), 168.2 us/op (100k)**, the same
as the kept shadow (32.6 / 166.7). Reopen: 84.2 / 463.1 us/op with #530 (4,642 / 48,879 us/op before it, measured on
main before #530 merged). The rebase keeps the shadow's census, graph and parsed trees, so nothing is rebuilt;
registries are reset to inactive as at open and re-activate on the first string/style write (cheap after #530).

**5. Intrusiveness.**

ooxml-core types and functions a real implementation changes or adds:
* `xml/write.rs`: a rebasing walker beside `serialize` (the spike copies `render_open_tag`, `render_preserved_tag`,
  `escape_text`, 60 lines; a real one shares them, or makes `write_node` generic over a recorder). Keeping
  `serialize` untouched makes docx/pptx output byte-identical by construction.
* `xml/node.rs`: `RawNode` span fields (`CompactSpan`): a `shift` over a subtree; reset of `dirty_children`, `elem_delta`,
  own/subtree flags, spelling flag; `Deferred` (its `source` and `Bindings` ranges point into the old source) needs a
  rework or a refusal.
* `xml/mod.rs`: `XmlDocument::source` swap (`rebase_serialize` / `rebase_after_save`), `RawText.span` (a written text gets a span).
* `package.rs`: `Package::{archive, parts[].index, .compression, .detached, state (Replaced -> Raw), removed_names,
  removed_rel_ids, generation}`; `Package::to_bytes_rebase` / `rebase_after_save(output)`; `RegistryPlan` staleness via `generation`.
* ooxml-xlsx (outside Layer 2, the bigger part): `Journal::save` step 6/7, base counts from R4 instead of a re-read, and
  every piece of Workbook state that differs from a fresh open (registries, census flags such as `results_stripped`,
  `removed_sheet_ids`, graph, shared-string index, comment guids, table high water; the oracle 13 list).

API sketch (C6 row):
```rust
impl XmlDocument { pub(crate) fn rebase_serialize(&mut self) -> Option<Arc<str>>; }       // None: deferred node / span overflow
impl Package {
    /// Serialize like `to_bytes` and make the result the package's original; every part clean.
    pub fn to_bytes_rebase(&mut self) -> Result<Arc<[u8]>>;                              // spike: Vec<u8>
}
impl Workbook { pub(crate) fn rebase_after_save(&mut self) -> Result<Arc<[u8]>>; }    // = to_bytes_rebase + derived-state resets
```
Failure atomicity: the spike mutates trees while serializing, so an `Err` after that leaves the package unusable for
another save. ADR §7.2 already allows it (the stale mark stays and the shadow is rebuilt by replay); a side table would
avoid it at about 38 MiB.

docx/pptx byte-identity risk: none for the spike (no existing function changes; everything is behind `spike-c6`). Verified:
`cargo test -p ooxml-core -p ooxml-docx -p ooxml-pptx` passes 1,034 tests without the feature and 1,036 with
`--features ooxml-core/spike-c6` (the two extra are the spike's); `cargo test -p ooxml-xlsx --lib journal` passes 582 without the feature.
A real change that edits `write_node` in place would need the same ADR-0001 tests plus the python-pptx oracle.

## Risks and open items

* Old source retention: clean nodes keep `SStr` values pointing at the old source (an `Arc<str>`), so a rebased sheet
  holds both sources (about +37 MiB at 100k) until those nodes are rewritten. Repointing them costs one more write per attribute.
* A spelling flag on a clean node is not cleared (delta-0 skip); deferred nodes unsupported; detached/replaced-part path untested.
* The rebase leaves the shadow's tree with possibly extra empty/adjacent text items (bytes unaffected).
* Oracles 12/13 were not run in the spike's mode except as the forced-mode run above (14 failures, causes given in 2(v)).
* `Arc::from(&[u8])` copies the output twice (Journal base, package original); a real implementation shares one `Arc`.

## Recommendation

**The span walk is worth doing, in preference to the fallback.** The walk itself is cheap (+2.7 ms at 10k, +70 ms /
+10% at 100k, 2.39M shifted nodes) and additive in ooxml-core (a new walker beside `serialize`, no change to
docx/pptx output). It turns save + reopen from 6.2x into 2.0-2.3x of a sequential `to_bytes` once the Base-counts
re-read is dropped (2.8-3.0x with it), and it leaves the second session at 32 / 168 us/op instead of 84 / 463 (with
#530) or 4.6 / 48.9 ms (before). It does not by itself reach 2x at 10k (the save alone is 2.19x). The risk is not
Layer 2 but the xlsx derived state: the forced-mode run shows at least two classes of state that differ from a fresh
open (registries, census flags), so C6 must come with the oracle 12/13 audit and a `stage_part` test.
