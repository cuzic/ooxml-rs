# ADR-0032 — xlsx derived-state memos keyed by source and revision

- Status: **Accepted** (revision 2, 2026-12-19)
- Review: [round 1](0032-opus-review-round1.md) converged (Minor m1–m5, nits n1–n3), all taken up in
  revision 2.
- Date: 2026-12-18
- Repository baseline: `52faf7d7` (main after PR #629). Open ADR PRs: #196 (ADR-0025); ADR-0026 to
  ADR-0031 are on `main`, so this ADR takes 0032.
- Owner decision this ADR starts from (2026-12-17, **A1**): replace the per-PR memos of the xlsx save
  path (the style scan memo, the style delta, `output_memo`, `views_only`, `sst_scan`) and their
  separate invalidation rules by one memo keyed by part and generation, in `ooxml-core`. A3 (row and
  column shifts recorded and renumbered while serializing) is to build on it. The owner decided the
  open questions of revision 1 on 2026-12-19 (§0).
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (Layer 1–3, GetPut, `Err` ⇒
  byte-identical), [ADR-0024](0024-xlsx-edit-journal.md) (§3.2 shadow and replay, §7.2 Commit,
  §10.1 compaction, §10.3 truncation, and the post-acceptance notes C6b, C6c, C6e, C6f follow-ups
  1–7, "the save's style refresh reads only the parts the session re-renders", "the style refresh of
  an edited sheet", "the style delta also holds when `added` reaches the source's maximum", "the save
  serializes an edited sheet once", "the open reads each census sheet once for both registries", "the
  save after a delete takes the tab-only sheet as edited", "the save's `sst` activation takes the
  open's per-sheet counts", "a string write's `sst` activation takes the open's per-sheet counts too",
  "the reads of fixed sequences are pinned by count"), [ADR-0029](0029-xlsx-journal-drop-reopen.md)
  (Accepted; R1 and R2 on `main`: one save path, outcome 2 is `Workbook::from_package`),
  [ADR-0030](0030-deterministic-chunked-deflate.md) (Accepted; D1 and D2 on `main`, D3 in progress:
  the reuse table of §4) and [ADR-0031](0031-xlsx-journal-more-ops.md) (Accepted; unit N on `main`:
  the identity map of the narrowed rebuild).
- Spike: an uncommitted patch on the baseline (Appendix A). The figures are in "Spike results".

## Context

### The memos today

"Memo" here means state that is a function of other state and is kept so that it is not computed
again. The table lists every memo the xlsx save path and the Journal keep, read from the code at the
baseline. "Rule" is what decides today whether the memo still holds; "Dropped by" lists the places
that clear it by hand.

| # | Memo (where) | Holds | Derived from | Rule | Dropped by |
|---|---|---|---|---|---|
| M1 | `Journal::style_scan: ScanMemo` (`registry/styles.rs`, `journal/commit.rs`; #605, #614) | per part **name**: largest `numFmtId`, largest `dxfId`/`DxfId`; for a census sheet, largest `s`/`style` | the Base's text, read by the open's activation or the last save's refresh | `reads_original(part)`: state `Raw` or a clean tree, and not `original_lost` (detached, unless `views_only_original`) | `save` takes it at its start and puts the new one back only at the swap; a failed save leaves none; a save with no active registry stores none |
| M2 | style delta `edited_max_s` (#609, #610) | an edited census sheet's largest `s` | M1's entry for the part plus the tree's edits (the walk follows the serializer) | the part is an edited tree that is not `original_lost`, and M1 has its `max_s`; `None` when opaque | not stored |
| M3 | `output_memo` (#611) | M1 for the output: raw-copied parts' entries, and an edited sheet's `max_s` from M2 without ids | M1 and the trees, taken before the serialization | doc comment only: "valid only while nothing changes the package before it serializes" | built per save |
| M4 | `Workbook::sst_scan: SharedCounts` (#616, #617) | per census sheet **name**: its `t="s"` count (the cells at `sheetData/row/c` only, #721) | the Base's text (the open's style activation) | `shared_now`: detached and not `views_only_original` → none; `Raw` or clean → the count; dirty → `edited_shared` delta; `Replaced` → none | `save` takes it; `Workbook::rebase_after_save` sets `None` (added by #617 m1); kept by replay (moved into the fresh shadow) and by `fork` |
| M5 | `Workbook::views_only: HashSet<String>` (#603, #614) | worksheets that `select_tab` alone staged from a tree that was not detached | the op that staged them | membership, and state `Parsed` | `rebuild_narrow` (every structural rebuild), `apply_registry_edit`, `Workbook::rebase_after_save`; `commit_with_views` leaves the op's views-only sheets out of `touched` |
| M6 | narrowed rebuild's `touched` set (`Change::touched`, C6f follow-ups 5–7, #603, #615, ADR-0031 N) | the parts an op staged; census slices, contexts and row indexes of the other sheets are moved, not read | the op, which notes each part "when it is staged" | `touched` lists every staged part | built per op; `verify_narrow` compares with a whole rebuild in tests |
| M7 | `ooxml-core` `Part::name_targets` (`OnceLock`) | a part's internal relationship targets, for numbered-name allocation | the part's relationships | none (present ⇒ valid) | `take()` in `xml_part_mut`, `set_part`, `reset_part`, `RegistryPlan` apply (edited and staged parts) and `rebase_after_save` |
| M8 | `Workbook::shared_string_index` | positions of the `si` items | the `sst` part's tree and the workbook relationships | `Package::generation()` equal | any package change (the generation is package-wide); `forget_shared_string_index` in `Workbook::rebase_after_save` |
| M9 | `Workbook::scalar_guard_cache` | merge, array and table ranges per sheet for adapter batch validation | sheet trees and table parts | `Package::generation()` equal, plus `retain_after_cell_write` | any package change, except the in-place cell writes that `retain_after_cell_write` proves harmless; `edit.rs` notes that planning "borrows a mutable XML lens and increments the package generation even though planning does not edit the tree"; cleared in `Workbook::rebase_after_save` |
| M10 | `Workbook::parked_strings` | the string registry a skipped or refused write forgot | the document as it still is | membership | nine sites: `settle`, two paths of `append` (`journal/mod.rs`), `shadow_mut`, `recover`, `save`, `truncate` and its fast path, and `Workbook::rebase_after_save` |
| M11 | `Workbook::style_sensitive: Option<bool>` (PR #50 M5) | whether a style-only write can change a formula result | every formula text and defined name | present ⇒ valid | formula writes and removals (`edit.rs`), a restore (`snapshot.rs`), every rebuild, `rebase_after_save` |
| M12 | `Workbook::table_names` (paired with `table_high_water`) | table names by sheet | the table parts | present ⇒ valid; kept current in place by `add_table` (insert) and `forget_removed_tables` | `rename_table`, `copy_sheet`, `rebase_after_save` |
| M13 | `Journal::calc_cache` (J1f) | `calc_inputs()` | the log | `Journal::generation` equal | — (the generation is bumped by `append`, `recover`, `replay`, `save`, the fast truncate) |
| M14 | `Journal::style_comparison` (#319, #442) | resolved-XF equivalence classes | the style registry | `(growth mark, style_registry_revision)` equal | `save`, `replay` |
| M15 | registries kept across a rebuild (`Keep`, C6f follow-ups 1–4) and across a rebase (C6c) | the active string and style registries | every census sheet, `sst`, `styles` | a proof about the op (maxima strictly survive, the `t="s"` count lowered exactly) | the rebuild, unless the op's `keep` holds |
| M16 | census reuse at a rebase (`Census::disturbed`, `dynamic_cms`, `results_stripped`) and in the narrowed rebuild | census slices | sheet text plus edits the census tracks | not disturbed, block set a subset, … | per rule (C6c, C6e) |
| M17 | `Graph::everything_closure`, `Graph::reverse` (`OnceCell`) | dependency closures | the census | present ⇒ valid | `forget_everything_closure` and the graph's own edits |
| M18 | ADR-0030 D3's reuse table (in progress) | compressed chunks of a part's last output | the table's source text | `Arc::ptr_eq` narrows; a byte comparison decides | the rebase installs it; a decline drops it |
| M19 | `Workbook::shared_strings: Option<Vec<String>>` | the `sst` items' texts | the `sst` part | updated in place by the registry's appends (`registry/strings.rs`); kept by the narrowed rebuild when `shared_strings_part_untouched(touched)` (M6) | every rebuild that does not keep it |
| M20 | `SheetIndex::columns` (`index.rs`, `OnceLock`), and the per-sheet `contexts` and row `indexes` | column index, sheet contexts, row indexes | the sheet's tree | present ⇒ valid; the narrowed rebuild moves those of untouched sheets (M6) | the rebuild of a touched sheet |

Two more kinds of state look like memos but are not: the Journal's `base_counts` and `base_sst`
(constants of the Base, replaced only at the swap), and `comment_guids`, `vml_block_high` and
`objects` (accumulators the ops maintain, reset at a rebase).

### What went wrong, and where

The reviews of the PRs that introduced M1–M6 found these invalidation gaps (all fixed or pinned since):

| Finding | Memo | What was missing |
|---|---|---|
| PR #215 round 1 m1 | M13 | the key `(log length, commit mark)` did not change at a replay or a truncate; replaced by `Journal::generation` (mutant `OldCacheKey`, and `FastNoGenerationBump` since J3d) |
| PR #156 round 1 m1 | M17 | a restore removed a census entry and left `everything_closure` stale |
| PR #575 round 1 M1 | M16 | a strip lowered `has_cache` and left `spill_error`, so a copied census slice disagreed with a fresh scan |
| PR #603 round 1 m1 | M5, M6 | `Change::doc` removed a part from `views_only`, but three paths staged with `docs.insert` directly and bypassed it; the rule held only because no op took those paths after `select_tab`. Fixed by passing the set to `commit_with_views` |
| PR #605 round 1 m1 | M1 | the detached check of `reads_original` had no test |
| PR #605 (note, mutant `KeepScanMemoOnError`) | M1 | a failed save could leave the memo of an output that was never published |
| PR #611 round 1 M1 and m2 | M3 | the ids of an edited sheet and a detached sheet's delta were taken from the Base memo (`OutputMemoKeepsIds`, `OutputMemoIgnoresDetached`) |
| PR #614 round 1 m1 | M5 | the rebuild's `views_only.clear()` could be deleted without any of 197 tests failing |
| PR #617 round 1 m1 | M4 | `Workbook::rebase_after_save` did not drop the counts of the old archive; only the Journal's order of calls kept the invariant |
| PR #623 round 1 m1 | M1, M4 | nothing tested that the full-rebuild path keeps the open's memo and counts |
| PR #629 round 1 m3 | M7 | the `take()` in the core rebase became an equivalent mutant; kept "as a safe default" |

The gaps fall into two groups.

1. **Memos of a text, keyed by a part name** (M1–M5, M7). The memo describes the text of a part
   at some moment. Whether a later lookup still sees that text is decided by a rule about the part's
   state (`Raw`, clean, detached, `views_only`, replaced) and by the order in which the save takes and
   puts back the memo. Each new path that changes a part (a registry plan that restages it, a
   rebase, a failed save, a full rebuild) has to be checked against each rule. The findings above
   are the paths that were not.
2. **Memos of current state, keyed too coarsely or not at all** (M7, M8, M9, M10, M12, M13). They
   are either keyed by the package-wide generation, so a write to any part drops them (M8, M9 and
   the workaround in M9), or have no key and are cleared by hand at a list of sites that every new
   op must extend (M7, M10, M12).

The rest (M11, M14–M17, M19, M20) is state that the edits maintain or prove. Its correctness is a property of
the edits, not of a key. A1 does not change it (§6).

## Spike results

The spike (Appendix A) adds a per-part revision to `Package` (§2's `PartRev`, without the source
ids), keys M8 by the revisions of the `sst` part and the workbook relationships part instead of the
package generation, and measures. Release, `--all-features`, `tools/heavy.sh`, the shared 32-thread
host; every figure is the median of 3 within one process.

Before and after ran in one `tools/heavy.sh` invocation on one target directory (before:
baseline plus the measurement test; after: the same plus the patch). The 1-minute load average is
given before → after each row.

**S1. The revision's cost is within the noise.** The Journal's harness at 100,000 rows (the §7.3
fixture of ADR-0024):

| Measurement | Before | After | Load before | Load after |
|---|---|---|---|---|
| `save_fixed_cost`: save after a no-op write | 135.5 ms | 137.9 ms | 7.2 → 6.9 | 13.4 → 12.5 |
| `save_fixed_cost`: save after one number write | 334.6 ms | 330.1 ms | (same run) | (same run) |
| `save_fixed_cost`: save after `insert_rows(5, 1)` | 1,032.6 ms | 1,021.2 ms | (same run) | (same run) |
| `open_cost`: `Journal::open` | 1,928.3 ms | 1,966.7 ms | 6.9 → 6.9 | 12.5 → 13.7 |
| `open_cost`: first write | 59.0 ms | 55.3 ms | (same run) | (same run) |
| `open_cost`: first save | 361.8 ms | 366.9 ms | (same run) | (same run) |

Every difference is within 2% and in both directions, inside the noise of n=3 (the after runs had
the higher load, 12–14 against 7). A bump is
one relaxed `fetch_add` per `xml_part_mut`, `set_part`, `reset_part`, `release_part`, staged or new
part, and per part at a rebase.

**S2. Keying M8 per part removes its rebuild.** A plain `Workbook` with one sheet of 100,000 rows
(`A` a `t="s"` cell, `B` a number) and an `sst` of 100,000 items; 200 times: a number write to
`B{i}`, then `Workbook::shared_string_items_xml(&[i + 1])` (the adapters' read of an item's XML).
Median of 3 for the whole loop: **195.5 ms before, 0.6 ms after** (load 6.5 → 6.5 and 13.4 → 13.4).
Before, each number write bumps the package generation and the next read collects the positions of
all 100,000 items again (about 1 ms); after, the write changes only the sheet's revision and the
index of the `sst` part stays.

**S3. Nothing else changed.** With the patch, the `ooxml-core` lib tests (74) and the `ooxml-xlsx`
modules that test the memos and the reads (`read_counts`, `style_scan`, `sst_scan`, `views_only`,
`narrow`, `rebase`, and the shared-string tests: 167) pass in release with every `VERIFY_*` switch
on. `read_counts` pins the same counts: the patch moves no memo of M1–M6.

**What the spike does not show.** It has no `SourceId`: the text memo of §5 (G2) is not
prototyped, so its cost is argued (§8), not measured. The revision of a part that a borrow did not
edit (§2) was not counted.

## Decision

### 0. Owner decisions (2026-12-19)

The owner decided the five open questions of revision 1 on 2026-12-19, after review round 1
(`docs/adr/0032-opus-review-round1.md`, converged):

1. **Scope:** G1, G2 and G3 (§10). Q1 (A).
2. **Replays and recover open under the Base's `ArchiveId`**, so a replayed shadow keeps every memo
   (§3, with the invariant of review m5). Q2 (A).
3. **M5 (`views_only`) is keyed by the tree's identity** (`TreeId`, §5, with review m4's details). Dropping
   the record and vouching for any tree whose `source_id` is the part's is a separate follow-up, not part
   of this ADR. Q3 (A).
4. **Implementer:** a Claude (Opus) subagent per unit, as for ADR-0029 to ADR-0031. Q4 (A).
5. **A3's ADR is written after G1 merges** (§9). Q5 (A).

### 1. Two keys and one rule

`ooxml-core` gives every part two identities.

- **`SourceId`** names an immutable text. Every part read from an archive has the source id
  `(ArchiveId, part name)`, where `ArchiveId` names the archive bytes. A parsed tree records the
  source id of the text it was parsed from (`XmlDocument::source_id`); a clone keeps it (the clone
  shares the source `Arc`). A tree parsed from any other bytes (`XmlDocument::parse`, a staged new
  document) gets a fresh source id that no memo holds.
- **`PartRev`** names a part's current content. It is `Original(SourceId)` while the part reads
  through to its original entry (state `Raw`, or a clean, non-detached tree: exactly what
  `Package::write_to` raw-copies), and `Edited(n)` otherwise, where `n` is drawn from one
  process-wide counter at each change (§2). Because `n` is process-wide, two forks that change the
  same part draw different numbers.

A memo stores the key it was computed under. A lookup compares the stored key with the current one
and discards the entry when they differ. There is no other invalidation: no `take`, no `clear`, no
list of sites.

Which key a memo uses follows from what it is a function of:

- A memo of **a text** (a scan of `numFmtId`, `dxfId`, `s`, a `t="s"` count) is keyed by the
  `SourceId` of that text. A text never changes, so such an entry never becomes wrong; it only
  becomes unreachable, and is pruned (§3).
- A memo of **a part's current content** (an index into its tree, its relationship targets) is
  keyed by the part's `PartRev`.
- A memo of **the whole package** keeps `Package::generation()` (M9; M10 adopts it, §5).
- A memo of **the log** keeps `Journal::generation` (M13, unchanged).

`XmlDocument`'s existing identity (`DocToken`, "a clone gets a new one") serves one more memo,
M5 (§5): it names one tree object, which lens edits keep and any restage replaces.

### 2. Where the revision changes

A part's `PartRev` changes at exactly the places where the package generation changes today, but
per part. A read never changes it.

| `Package` API | `PartRev` of the part | `SourceId` |
|---|---|---|
| `xml_part`, `xml_part_with`, `parsed_part`, `parse_part`, `read_part`, `relationships`, `state` | unchanged | unchanged (a parse sets the tree's `source_id` to the part's) |
| `xml_part_mut` | `Edited(next)` (the borrow may edit; as the generation today) | unchanged |
| `set_part` | `Edited(next)` | unchanged (the replaced bytes have none) |
| `reset_part`, `release_part` (a clean tree back to `Raw`) | back to `Original(SourceId)` (computed, not stored) | unchanged |
| `RegistryPlan` apply: an edited part, a staged part | `Edited(next)`, except a staged tree that stays clean and not detached (below) | a staged tree keeps its own `source_id` |
| `RegistryPlan` apply: a new part | `Edited(next)` | a fresh one |
| `RegistryPlan` apply: a removed part | gone (a lookup by name finds no part) | — |
| `set_chunk_boundaries` | unchanged (ADR-0030 D1 note: no content change) | unchanged |
| `fork` | copied | copied |
| `rebase_after_save` | every part `Original` again | every part `(new ArchiveId, name)`; each tree's `source_id` likewise |

`Original` is computed from the state on each call, not stored, so a tree that a restore makes
clean again (`restore_cell`, the fast truncate of J3d) is `Original` again and the memos of its
original text apply again, as `reads_original` allows today.

**The definition decides, not the table.** `PartRev` is `Original(SourceId)` exactly when
`Package::write_to` would raw-copy the part's original entry (§1), and `Edited(n)` otherwise. The
table lists where an `Edited` part draws a new `n`; it does not override the definition. In
particular, `stage_part` (`add.rs`) does not detach a clean tree that is byte-identical to the
part's original entry, so after `apply` that part is `Original`, not `Edited(next)`. Both are
correct (the content is the same bytes); the definition picks `Original`. Any revision-keyed memo
keyed under the earlier `Edited(n)` is then discarded by the rule, which is safe. The walk test of
§7 therefore asserts, after each `&mut self` method, the definition: `Original(id)` ⇔ the part
would be raw-copied; otherwise `Edited(n)`, with an `n` it never held before after a method the
table marks `Edited(next)`, and the same value after one it marks unchanged (`set_chunk_boundaries`).
The test holds whichever way a method leaves a clean tree.

**The borrow rule.** `xml_part_mut` bumps the revision when the borrow starts, so a value computed
from the tree while the `&mut` borrow is still alive could be stored under a revision that later
edits through the same borrow no longer match. Memos are therefore filled only through `&Package`:
the memo API takes the package, reads the key, and passes the closure a shared reference to the
tree (`PartMemo::get_or_insert_with(&pkg, part, |tree| …)`). A live `&mut XmlDocument` borrow then
excludes the call at compile time.

**Why at the borrow and not at each edit.** A counter bumped by each node edit would need
`LensMut`, which holds only `&mut RawNode`, to reach the document. The borrow is the one place every
edit passes, and it is where the package generation is bumped now. The price is a spurious bump
when a borrow edits nothing (the planning borrow of M9). It costs current-state memo hits only,
never correctness, and the text memos (§1) do not use `PartRev` for an edited part at all.

### 3. The Journal shadow, fork, rebase, replay, recover and truncate

- **`ArchiveId`.** `Package::from_bytes` draws a fresh one. A crate-private entry point
  (`#[doc(hidden)]` in core, like `set_chunk_boundaries`) opens bytes **under a given** `ArchiveId`.
  The Journal keeps `(base, base_archive_id)` and opens every shadow of the same Base under that id:
  `Journal::open` draws it, `open_shadow` in `replay` and `recover` reuses it, so a replayed shadow's
  parts have the source ids of the shadow it replaces and every text memo still applies. This is
  what moving `sst_scan` into the fresh shadow does today (`journal/replay.rs`); the move becomes a
  move of the one memo. A plain `Workbook::from_bytes` draws a fresh id each time.
- **The invariant that makes reusing the id safe** (review m5). A `SourceId` is immutable only if an
  `ArchiveId` is never used to open bytes other than the ones it was drawn for. The Journal therefore
  keeps the Base's bytes and their `ArchiveId` as **one value** (one field, e.g.
  `base: (Arc<[u8]>, ArchiveId)`), never two fields assigned separately. `publish` replaces the whole
  value: the id is `Rebase::archive_id()` when the save rebased, and a freshly drawn id on every path
  that reaches `publish` without a rebase (for example the test mutant `DeclineKeepsShadow`). No other
  code assigns the Base.
- **Rebase.** `to_bytes_rebasable` draws the output's `ArchiveId` and puts it in the `Rebase`
  (`Rebase::archive_id()`); nothing changes the package until `rebase_after_save`'s infallible tail,
  which installs it (§2's last row) together with the rest. The Journal records it as the new
  `base_archive_id` at the swap. A declined or failed rebase drops the `Rebase`, and the id is never
  used.
- **The memo across a rebase.** Before the swap the save computes the entries of the output: for a
  part the save raw-copies (`PartPlan::Keep`), the old entry under the new key `(new ArchiveId,
  name)`, since the bytes are the same; for a re-rendered census sheet, the style delta (M2) and the
  count delta (M4's `edited_shared`) of its tree, under its new key. This is today's `output_memo`
  with the keys made explicit. After the swap, the ids of the re-rendered parts are read from their
  new source as the deferred refresh does now (#611). Between the two, a re-rendered sheet's entry has
  `max_s` and `shared` but no `ids`, so the entry's fields are `Option`s and a lookup that needs a
  missing field reads the part (review n2). Entries whose `ArchiveId` is not the current
  Base's are pruned at the swap; after the swap no tree has an older source id, because the core
  rebase repoints every tree (C6b).
- **Full rebuild (ADR-0029 outcome 2).** `Workbook::from_package` takes the rebased package; the
  Journal moves the memo to the new workbook (its keys are the new archive's). Today this path reads
  the memo again with `base_counts_and_memo`; it can take the moved memo instead (PR #623 m1's
  missing test becomes an assertion that it does).
- **A failed save.** Nothing to undo: the Base's entries are still keyed by the Base's
  `ArchiveId`, which is still the Base's, and the output's entries were never installed. The memo
  survives the failure (PR #605 n1's remark that dropping it is "more conservative than needed").
  The `take`-at-start, put-back-at-swap order and the mutant `KeepScanMemoOnError` disappear.
- **`fork`.** The memo is cloned with the workbook. Its text entries stay true for the fork; its
  revision-keyed entries stay true until either side changes the part, and then the numbers differ.
- **Truncate.** The fast path (J3d) restores trees; a part that becomes clean is `Original` again.
  The replay path is a replay. No memo is touched by either.

### 4. Wasm and parallel compression (ADR-0030 D2)

- **Wasm.** The counter is an `AtomicU64`, as `DocToken::new` already is; `wasm32-unknown-unknown`
  has 64-bit atomics and the crate builds today with that static. No `cfg` is needed.
- **D2.** The deflate workers get `&[u8]` chunks of text and nothing else. They read no memo and
  change no revision. Keys are read and memos filled on the calling thread, before or after
  `to_bytes_rebasable`. A memo that is filled through `&self` (M8) keeps its `Mutex` as today, so
  `Workbook` stays `Sync` where it is now.
- **Memory.** A `PartRev` is 16 bytes per part; a text memo entry is the source id and the values
  (about 48 bytes per part with the name). The 100,000-row fixture has a few dozen parts.

### 5. The memos under the two keys

| # | Today | After | What goes away |
|---|---|---|---|
| M1, M3, M4 | three memos keyed by part name, with `reads_original`, `original_lost`, `shared_now` and the save's take/put-back order | **one** `TextMemo` on `Workbook`: `SourceId` → `{ ids, max_s, shared }` (the three values `scan_parts` and `scan_sheet` already read together). Lookup for a part: `Raw` → its source id; a tree → its `source_id`, then the clean entry or the deltas M2 and M4 over that tree; `Replaced` → none | `reads_original`, `original_lost`, the detached and `views_only` branches of `shared_now`, `output_memo` as a separate function, `Journal::style_scan`, `Workbook::sst_scan`, the `take`s in `save` and `rebase_after_save` |
| M2 | delta over the part's tree when the part is not detached | the same delta, over any tree whose `source_id` has an entry: the walk compares the tree with its own source, which is exactly the text the entry describes | the "not detached" precondition |
| M5 | `HashSet<String>`, cleared at three sites | `HashMap<String, TreeId>`: the tree `select_tab` staged. Valid while the part's tree is that tree object (lens edits keep it; a restage or the core rebase replaces it). The census roles of M5 (left out of `touched`, taken as edited by the rebase) keep their meaning. See "M5's `TreeId`" below | the three `clear()`s, the `ViewsOnlyKeptOnRegistryEdit` class of gap (#603 m1, #614 m1) |
| M6 | `touched` noted by hand | `touched` stays the decision. Under test, the narrowed rebuild asserts that every census sheet whose `PartRev` changed during the op is in `touched` or among the op's views-only sheets (#603 m1's class; review m3), next to `verify_narrow` | — (a check is added) |
| M7 | `OnceLock` plus six `take()`s | `(PartRev, Vec<…>)`: recomputed when the revision differs | the six `take()`s, the "safe default" in the rebase |
| M8 | `Package::generation()` | `(PartRev of the workbook relationships part, PartRev of the sst part)` | the rebuild after every write to any other part |
| M10 | cleared at nine sites | stored with `Package::generation()`; taken only when it is still equal | the nine clears |
| M12 | cleared at three sites | stored with `Package::generation()`; the in-place updates (`add_table`, `forget_removed_tables`) may stay and are harmless | the three clears. Cost: after any cell write the generation differs, so the next `add_table` reads every table part again (a few small parts; accepted) |
| M13 | `Journal::generation` | unchanged | — |

**M5's `TreeId`** (review m4). `TreeId` is today's `DocToken` (`xml/mod.rs`), which is `pub(crate)`; G1
exposes it as `XmlDocument::tree_id()` (`#[doc(hidden)]`). Three details:

- **Read after `apply`.** `RegistryPlan` apply takes the staged tree out with `Arc::unwrap_or_clone`, so
  the token of a document before it is staged need not be the token of the tree in the package. G3 reads
  the `TreeId` from the package **after** `apply` returns, never from the document it handed to the plan.
- **`fork` loses it.** `XmlDocument::clone` draws a new token, so after `Package::fork` no tree has the
  token M5 recorded, and a forked workbook's views-only sheets are taken as edited. This is the safe
  direction (the save re-renders a sheet it could have copied) and is accepted; G3 does not re-point the
  record at a fork. The unit's note states the change in `Workbook::fork`'s behaviour.
- **What it vouches for** stays as today: only a tree `select_tab` staged from a non-detached tree.

**M6's check** (review m3). A census sheet whose `PartRev` changed during the op must be in `touched`
or among the op's views-only sheets (`commit_with_views` leaves those out of `touched`). A sheet that the
op borrowed with `xml_part_mut` without editing it also changes its revision (§2's spurious bump). If the
check fails on such a borrow, that is not a defect of the check: it is the point at which to decide
whether the op should note the sheet in `touched` or not borrow it, and the unit records which.

### 6. What does not move, and why

| # | Why it stays |
|---|---|
| M9 | It is already keyed by the generation. Its exception (`retain_after_cell_write`) says that a value write changes the sheet but not the guards: a per-sheet `PartRev` would change on that write as well, so the exception would stay and nothing would be gained. |
| M11 | It is a function of the formula texts and the defined names, which are a small part of each sheet. Keyed by `PartRev`, every value write would drop it and the next style write would scan every formula again. Its dropping sites are the places formulas change; a census revision could key it later. |
| M14 | Its source is the in-memory style registry (session `xf`s included), not a part's text. Its key `(growth mark, registry revision)` already is the generation rule. |
| M15, M16, M17 | State the edits maintain, or proofs about an op (maxima, exact counts). There is no "value of the text" to key: a census slice is the scan of the text plus edits the census tracks. #575 M1 was a field the tracking missed, not a key. A3 changes how the census follows a row shift; that is where this belongs. |
| M18 | ADR-0030 §4 makes the byte comparison decide and the `Arc::ptr_eq` only narrow. A `SourceId` comparison could replace the narrowing later; correctness does not depend on it, so D3 is not changed. |
| M19 | The `sst` item texts are updated in place by the registry's appends, so a `PartRev` key would change at every append that updates them; the narrowed rebuild keeps them by M6's `touched` (`shared_strings_part_untouched`), a proof about the op like M15. |
| M20 | The column index, contexts and row indexes are moved by the narrowed rebuild for the sheets outside `touched` (M6); they are part of M6's proof, not keyed. |

### 7. Correctness and how it is checked

**Why the text memo is exact.** An entry keyed by `(ArchiveId, name)` is the scan of that entry of
those archive bytes, and both are immutable. A part that is `Raw` or a clean non-detached tree is
written by raw copy, so the output holds those bytes (ADR-0001 Layer 1). A tree with a `source_id`
was parsed from that text or cloned from a tree that was; its serialization is the source's verbatim
spans plus the nodes it re-renders (C6b: output == `serialize()`), which is the premise of the two
deltas in their notes. A tree parsed from other bytes has a source id no entry holds and is read.
The old rules said the same thing in terms of the part's state; the key says it in terms of the
text, so a new path that restages, detaches, rebases or fails cannot reach a wrong entry without
producing a wrong source id, which only the core assigns.

**Why the revision memos are exact.** Every change of a part's content goes through a `Package`
method of §2 (the core owns `PartState`; `ooxml-xlsx` gets a tree only through `xml_part_mut` or
stages one through a plan), and every such method changes the revision before returning. A test
walks every `&mut self` method of `Package` (and `apply` with a plan of each kind: an edit, a staged
part, a new part, a removal) and asserts §2's definition of the revision (its last paragraph), so a new method without a
bump fails it.

**Checks that exist and stay on.** `VERIFY_SCAN_MEMO` (every activation that used a memo against a
whole scan), `VERIFY_SST_SCAN` (every count against a whole scan), `VERIFY_SERIALIZE_ONCE`,
`VERIFY_VIEWS_ONLY`, `VERIFY_NARROW`, `VERIFY_OPEN_COUNTS`: all run in every test of the crate and
the oracles. Oracles 12 and 13 (save equals replay; bisimulation with a fresh open), also with the
full rebuild forced, and `workbook::state_diff` after each save.

**Read counts (#619).** `journal/tests/read_counts.rs` pins the reads of fixed sequences. A1 must
not raise any pinned count. Where it lowers one (§5's M2 change lets the delta serve a sheet a
rename or a delete restaged from its own source; M8 removes rebuilds of the index), the unit lowers
`PINNED` and names the phase and the reason in its PR. The test gains the two phases PR #623 m1 asked
for: a full-rebuild save, then the next session's first string write and its save.

**Mutants (each unit keeps them as switches with a named killing test).**

- core: a method of §2 that does not bump (killed by the walk test); the counter per package instead of
  per process (two forks that edit the same part get the same `Edited(n)`; killed by a fork test that
  keys a memo on each side); `rebase_after_save` that keeps the old `ArchiveId` on a re-rendered part
  (its entry from before the save is taken for the new text; killed by `VERIFY_SCAN_MEMO` with a
  re-rendered sheet whose largest `s` changed); a clone that drops `source_id` (no delta: killed by
  read counts).
- xlsx: the text memo looked up by part name instead of source id (a sheet restaged from new text takes
  the Base's entry: killed as `ViewsOnlyKeptOnRegistryEdit` is today); a replay that opens under a fresh
  `ArchiveId` (read counts after a recover); the Keep entries not carried to the new key (read counts of
  the second save); M5 keyed by part name only (a restage keeps the views-only status: killed by the
  test of `ViewsOnlyKeptOnRegistryEdit`).

The mutants of M1–M5 that test a rule which no longer exists (`ScanMemoIgnoresDetached`,
`OutputMemoIgnoresDetached`, `SstScanReusesEdited`, `KeepScanMemoOnError`, `ViewsOnlyTakesDetached`) are
re-expressed against the key (a lookup that ignores the source id) or removed with a line in the unit's
note saying why.

### 8. Cost

The spike (Spike results, S1) shows the revision's cost within the noise (n=3, the after runs under
higher load) on the Journal's
open, first write and saves (after a no-op, a number write and `insert_rows`) at 100,000 rows, and that keying M8 per part removes the rebuild of the
`sst` index from every read that follows a write to another part. The text memo does the same reads as
M1+M3+M4 today, except where §5's M2 row serves more sheets by delta.

### 9. Relationship to A3

A3 records an insert or delete of rows as a shift and renumbers while serializing, instead of
rewriting every row and rebuilding. It needs from A1:

1. **A shift is a change of the part.** Recording a shift goes through a `Package` method that bumps
   the sheet's `PartRev`, so every revision-keyed memo of the sheet is dropped by the rule, without a
   new clear.
2. **The text memo keeps working.** The largest `s`, the ids and the `t="s"` count do not depend on
   `r`, so the deltas of a tree with a pending shift are the deltas of its edits; the walk that follows
   the serializer must follow the renumbering too, which is A3's part. Any later memo that depends on
   positions must key on `PartRev`, not on `SourceId`.
3. **After the save** the shifted sheet is re-rendered and rebased like any edited tree (§3).

A3's ADR is written after G1 (below) is on `main`, so that it can name the `Package` method of item 1.

### 10. Units of implementation

| Unit | Scope | Acceptance |
|---|---|---|
| **G1** core | `ooxml-core`: `ArchiveId`, `SourceId`, `PartRev`, `Package::part_rev`, `XmlDocument::source_id`, `XmlDocument::tree_id` (today's `DocToken`), the open under a given `ArchiveId`, `Rebase::archive_id`, `PartMemo` (§2's borrow rule); M7 keyed by `PartRev`. All `#[doc(hidden)]` or crate-private; no public API change | §2's table as one test over every `&mut self` method of `Package` and each kind of plan `apply`; fork divergence; rebase (every part `Original` under the new id, every tree's `source_id` repointed; a declined rebase changes nothing); `reset_part`/`release_part` back to `Original`; the core mutants of §7; docx and pptx output unchanged (the python-pptx oracle job, since core is touched); a `wasm32-unknown-unknown` build |
| **G2** text memo | `ooxml-xlsx`: one `TextMemo` replacing M1, M3, M4 and the rules of §5; the Journal's `base_archive_id`, replay and recover under it; the save's memo across the rebase and the full rebuild (§3) | the `VERIFY_*` switches on in the whole suite; oracles 12, 12s, 13, 13s at 2,000 cases in release, also with the full rebuild forced (load average recorded); `read_counts` with no raised count and the two new phases; the xlsx mutants of §7; `measure::save_fixed_cost`, `open_cost`, `string_write_cost` and `structural_ops_cost` (delete, rename) at 100,000 rows, before and after, median of 3, `uptime` before and after |
| **G3** revision memos | `ooxml-xlsx`: M5 by `TreeId`, M6's check, M8 by `PartRev`, M10 and M12 by `Package::generation()` | `VERIFY_VIEWS_ONLY` and `VERIFY_NARROW` on; `views_only.rs`, `narrow.rs`, `read_counts` unchanged or lower; M6's new check (excluding the op's views-only sheets) fails on a test-only op that stages a sheet with `docs.insert` and leaves it out of `touched` (#603 m1), and passes on `select_tab` alone; the `TreeId` read after `apply`; a forked workbook's views-only sheet taken as edited; the spike's read-after-write measurement repeated |

G1 starts after PR #632 (ADR-0030 D3) merges: both change the infallible tail of the core
`rebase_after_save`, and taking them in this order avoids the conflict (review n3). If #632 is still
open when G1 is ready to start, G1 starts from `main` and merges `main` once #632 lands.

G1 first; G2 and G3 after G1, in either order (they touch different memos; G3's M5 change and G2's
`shared_now` both read `views_only` today, so the second to land merges the first).

### Post-acceptance note (2026-12-19, G1)

G1 is implemented in `ooxml-core` as §1–§3 say. All new API is `#[doc(hidden)]`: `ArchiveId`
(`ArchiveId::fresh`), `SourceId` (`SourceId::archive`), `PartRev`, `PartMemo`, `TreeId` (today's
`DocToken`, re-exported), `Package::part_rev`, `Package::archive_id`, `Package::from_bytes_under`,
`Rebase::archive_id`, `XmlDocument::source_id`, `XmlDocument::tree_id`. What the implementation fixed
that the text left open:

- **`SourceId` is `(ArchiveId, zip entry index)`**, not `(ArchiveId, part name)`: in given archive
  bytes the index is a function of the name, so the two name the same text, and the id stays `Copy`
  and 16 bytes (`PartRev` is 24). A tree parsed from other bytes (`XmlDocument::parse`, the bytes of
  a dirty or detached part, replaced bytes) gets an id of a fresh `ArchiveId`.
- **One counter** (`memo::next_id`, an `AtomicU64`) draws archive ids and revision numbers. A part
  opened from an archive has revision number 0 until a method changes it; `Edited(0)` never
  occurs (the walk test asserts it).
- **Where the number is drawn:** one helper, `Package::changed`, which also bumps the generation;
  called by `xml_part_mut`, `set_part`, `reset_part`, `release_part` and, in `apply`, for each
  changed edit, each staged part and each new part. `reset_part` and `release_part` draw a number
  although the part is `Original` afterwards (computed), because M7 belongs to the number (below).
- **M7 (`name_targets`) belongs to the revision number:** it lives in the part's `Rev { n,
  name_targets }`, and a new number starts with an empty memo, so the six `take()`s are gone. Every
  change of a `PartRev` other than a rebase draws a number, so the memo is never older than the
  revision. `rebase_after_save` draws none and keeps the memo: it does not change any part's
  content, and the targets read back as the cached ones did (PR #629 m3; the "safe default" `take`
  is removed as §5 says).
- **The rebase:** `to_bytes_rebasable` draws the output's id into the `Rebase`; the infallible tail
  of `rebase_after_save` installs it as the package's `archive_id` and sets every parsed tree's
  `source_id` to `(new id, its entry)`. A stale or declined rebase changes no key.
- **`PartMemo::get_or_insert_with(&pkg, part, f)`**: `f` gets a `PartView` of `part` only
  (`read`, `parsed`, `name`), not the tree, so that a memo of a part that is still `Raw` can read its
  bytes; it cannot read another part, whose revision is not in the key (PR #635 m1; a doctest checks
  that a closure over `&Package` does not compile). The borrow rule (no live `&mut` borrow of the
  package while a value is computed) holds the same way. A value derived from two parts does not
  use `PartMemo`: G3 keys M8 by the pair `(PartRev of the workbook relationships part, PartRev of the
  sst part)` read with `Package::part_rev`, as §5's table says.
- **The fork** copies `archive_id` and every part's number; a clone of a tree keeps its
  `source_id` and gets a new `TreeId`.
- **Tests** (`package/memo/tests.rs`): `the_walk_covers_every_mut_method_of_package` reads every
  `impl Package` block of the crate's sources, collects the `&mut self` methods, and requires the
  walk to call each of them (private helpers `ensure_parsed`, `touch`, `changed` are listed by
  name). The extractor joins a signature up to its `{` and takes `&mut self` and `self: &mut Self`
  receivers in `impl … Package`, `impl … for Package` and indented blocks; per file it must match a
  naive count of those receivers, and `the_extraction_finds_every_shape_of_mut_method` tests it on
  the shapes a line-based reading misses (PR #635 m2, which found `add_related_part` unwalked). After each call every part
  satisfies §2's definition, the same revision means the same bytes, a new number was never held, and each target drew one; refusals (`reset_part` of a
  detached part, `set_part` of a missing name, a stale `apply`, a stale `rebase_after_save`) change
  no key and no byte. Also `forks_that_change_a_part_diverge`, `a_replay_under_the_base_id_keeps_the_keys`,
  `a_clone_keeps_the_source_id_and_other_text_gets_a_fresh_one`, `the_same_source_id_is_the_same_bytes`
  (xlsx, docx and pptx fixtures through edits, a stage, a rebase and a replay),
  `part_memo_follows_the_revision`, the declined-rebase check in
  `a_part_with_deferred_elements_is_declined_and_the_bytes_are_still_right`, and in `ooxml-xlsx`
  `from_package_keeps_the_keys_of_a_rebased_package` (`tests/package.rs`).
- **Mutants** (switches in `xml/mutant.rs`): `RevSkipped(method)` for each of the seven call sites
  (killed by the walk, `each_change_draws_a_revision_number`); `RevPerPackage` (killed by the fork
  test); `ArchiveIdKept` and `SourceIdKeptOnTree` (the old id on the output's text; killed by
  `the_same_source_id_is_the_same_bytes`); `CloneDropsSourceId` and `ArchiveIdIgnored` (killed by the
  clone and replay tests). The ADR's read-count kill of the clone mutant is G2's.
- **Performance:** the G1 measurements (PR #635) differ by up to 15% in both directions (`open_cost`:
  `Journal::open` −14%) under a load average of 10–12, n=3: the noise is about ±15%, and neither a
  regression nor a gain can be told apart. The added work is one relaxed `fetch_add` per change and one
  per parse from other bytes.
- **No xlsx memo moves** (G2, G3). `ooxml-xlsx` gains only the test above.

### Post-acceptance note (2026-12-19, G2)

G2 is implemented in `ooxml-xlsx` as §3 and §5 say for M1, M3 and M4. No public API change and no
output-byte change.

- **`TextMemo`** (`registry/text_memo.rs`) on `Workbook`: `SourceId` → `TextScan { ids, max_s,
  shared }`, every field an `Option` (review n2). A lookup of a part's current text takes a raw
  part's entry (`PartRev::Original`) or a clean tree's `source_id`, whatever the detached flag; the
  deltas (M2, M4's `edited_shared`) take the entry of any tree's `source_id`; `Replaced` has none.
  An activation records only what it read of a text with a source id of the package's current
  archive (a raw part or a clean tree; never the styles part, whose `dxfId` scan depends on its
  name), so the memo holds at most one entry per entry of the archive between two saves.
- **Who uses it.** The calls that took a memo before take the text memo: the Journal's open
  (`Workbook::base_counts`, which replaces `base_counts_and_memo`), the save's R4 activations, the
  deferred refresh, the full rebuild's counts and a string write's activation
  (`shared_strings_active`). `Styles::activate` from `styles()` still reads every part and
  records nothing, as before. A plain `Workbook` starts with an empty memo and only a Journal fills
  it.
- **The Journal's Base** is `base: (Arc<[u8]>, ArchiveId)`. `open` draws the id; `open_shadow(bytes,
  id)` opens with `Package::from_bytes_under`, for `open` and for every replay (so `recover` and
  the replay path of `truncate` too); `publish` is the only assignment and takes the id from
  `WorkbookRebase::archive_id()` (`Rebase::archive_id`), or a fresh one under the test mutant
  `DeclineKeepsShadow` (review m5). The replay moves the memo into the fresh shadow.
- **Across the rebase.** The save computes `output_scans` after C7 (always, not only when the refresh
  is deferred): by part name, the entry of every part whose current text has one, and for a dirty
  census sheet whose tree's source has one, `max_s` from the edits, and no ids and no `shared`
  (below). After the core rebase, `TextMemo::rekey` records the output entries under the parts' new
  source ids; the deferred refresh then reads only the ids of the re-rendered parts. `publish`
  drops every entry of another archive than the new Base's (`TextMemo::prune`), so a save that
  fails after the rebase (the full rebuild's counts, the deferred refresh) keeps the Base's entries
  too (PR #641 m1, `a_save_failed_after_the_rebase_keeps_the_text_memo`). `rebuild_from_package`
  moves the memo to the rebuilt workbook, so the full rebuild's activation and `sst` counts take it
  (PR #623 m1). A failed save drops no entry of the Base. A stale value needs two faults: the Base
  published under the old archive id, and the prune keeping the old archive's entries (it prunes by
  the shadow's archive, not by the id `publish` assigns). Either alone is safe; the first alone
  loses hits and is killed by `a_string_write_takes_the_open_counts` and
  `a_failed_save_keeps_the_text_memo` (review n1).
- **§3's count delta is not carried** (decision (B), PR #641, 2026-12-19). `output_scans` does not
  take `edited_shared` for a re-rendered sheet: the walk costs about as much as the `scan_sheet` it
  would save (it re-reads each re-rendered old tag), it is paid on every save that re-renders a
  large sheet, and it pays off only when the next session activates the string registry again
  (a structural op, a replay, the full rebuild) before that sheet is re-rendered again. With it
  the save after `insert_rows` at 100,000 rows took about 1,390 ms against `main`'s 1,071 ms
  (+24% to +27%, measured three times; a prefilter that skips old tags without `t` brought it to
  1,224 ms, still +14%). R4's use of `edited_shared` within a session is unchanged. Optional
  follow-up: that prefilter in `SharedDelta::walk` (it speeds R4 as well), or one walk for the
  style and the count delta, after which carrying the count can be measured again.
- **Read counts** (`journal/tests/read_counts.rs`): no pinned count changed, up or down (the
  sheets "rename" and "delete" restage were already served through `views_only` or by a clean
  tree). New phases (PR #623 m1): `full: save after num` reads 4 style parts (an open reads 9) and
  scans the 2 re-rendered sheets for their `sst` counts, as `full: string` does (an insert, then a
  string write); `full: save after string` reads no sheet. `main` read 9 style parts and 3 sheets
  in the full rebuild. In `sst_scan.rs`, the string writes after a structural op in the session
  after a save now take the count of the sheet the save did not re-render (1 and 1, was 0: the save
  kept none).
- **The non-deferred refresh** (`SERIALIZE_ONCE` off, tests only) runs with the memo before the
  serialization and records nothing of the edited texts. `the_deferred_refresh_equals_the_refresh_
  before_the_serialization` therefore compares the outputs and the kept registries, not the memos.
- **Mutants** (switches in `mutant_hooks.rs`; ADR §7):
  - `TextMemoByName` (the memo looked up by part name): killed by
    `the_scan_memo_is_not_taken_for_a_detached_part`,
    `the_output_memo_takes_no_style_delta_for_a_detached_sheet` (`style_scan.rs`) and
    `mutant_text_memo_by_name_is_killed` (`views_only.rs`). It replaces `ScanMemoIgnoresDetached`
    and `OutputMemoIgnoresDetached`, whose rule (a detached part is not its original) is now the key.
  - `ReplayUnderFreshArchiveId`: killed by `the_save_after_a_recover_takes_the_text_memo`
    (`read_counts.rs`, fault-injection): 8 style parts read after the recover, more under the mutant.
  - `TextMemoDropsKept` (the Keep entries not carried to the new key): killed by
    `a_save_without_the_kept_entries_exceeds_the_pinned_counts` (every save reads 9 parts).
  - `OutputTakesBaseEntry` (a re-rendered sheet's old entry carried to the output's text; was the
    save mutant `RefreshTakesBaseMemo`): killed by `mutant_refresh_taking_the_base_memo_is_killed`.
  - G1's `CloneDropsSourceId`, by hand in `ooxml-core` (its switch is core-test-only): killed by
    `the_reads_of_fixed_sequences_match_their_pinned_counts` (the views-only sheets of "delete",
    "state" and "tab" read again: `sheet_scan 0 -> 2`, `sst_sheet 0 -> 1`).
  - Kept: `StyleScanReusesEdited` (the source's entry taken for a dirty tree, in the activation and
    in `output_scans`), `SstScanReusesEdited`, `OutputMemoKeepsIds`, `OutputMemoBeforeC7`, the style
    and count delta mutants.
  - Removed: `KeepScanMemoOnError` (no take and put-back is left to get wrong: a failed save keeps
    the memo by design, `a_failed_save_keeps_the_text_memo`, `a_failed_save_keeps_the_counts`).
  - M5's mutants (`ViewsOnlyKeptOnRegistryEdit`, `ViewsOnlyTakesDetached`) were killed through the
    text memo, which no longer reads `views_only`. Their tests now run a Journal save of a sheet
    restaged from text with another formula and are killed by the rebase's census check
    (`VERIFY_VIEWS_ONLY`, `check_shadow`). M5 itself is G3's.
- **Performance** (release, `--all-features`, `tools/heavy.sh`, 100,000 rows, median of 3 per row,
  before = `main` c680fe60 and after in one invocation; 1-minute load 10.3 → 5.7 over the before
  runs and 5.7 → 5.8 over the after runs):

  | Measurement | Before | After |
  |---|---|---|
  | `save_fixed_cost`: save after a no-op write | 149.8 ms | 132.8 ms |
  | `save_fixed_cost`: save after one number write | 263.5 ms | 251.4 ms |
  | `save_fixed_cost`: save after `insert_rows(5, 1)` | 1,071.0 ms | **1,325.7 ms** |
  | `open_cost`: `Journal::open` / first write / first save | 1,996.4 / 58.9 / 392.4 ms | 1,949.5 / 60.4 / 368.8 ms |
  | `string_write_cost` "new text": first string write / save | 62.0 / 377.6 ms | 61.3 / 371.6 ms |
  | `string_write_cost` "x": first string write / save | 59.1 / 375.8 ms | 59.7 / 367.5 ms |
  | `structural_ops_cost` `rename_sheet`: op / Journal save+rebase | 155.2 / 470.0 ms | 151.7 / 458.0 ms |
  | `structural_ops_cost` `delete_sheet`: op / Journal save+rebase | 687.6 / 427.9 ms | 664.9 / 414.5 ms |

  The outputs' hashes are equal. Every row is within the noise except the save after
  `insert_rows`, measured again twice with the phase timers (`OOXML_PHASES`, load 9.4–13.5):
  1,096.3 → 1,408.2 ms and 1,125.8 → 1,433.4 ms. The phase that holds `output_scans` goes from
  about 150 ms (the style delta, as `output_memo` did) to about 460 ms: the count delta
  (`edited_shared`) that §3 asks the save to take as well walks every re-rendered row again. It
  saves the next session a `scan_sheet` of the sheet (about 400 ms at 100,000 rows) only when that
  session activates the string registry again. Decided (B): the count is not carried (above).
  After (B), `save_fixed_cost` at 100,000 rows, release, `tools/heavy.sh`, each value a median of 3,
  three invocations alternating with `main` 73f06964 (1-minute load 7.1 → 5.7):

  | `save_fixed_cost` | `main` | After (B) |
  |---|---|---|
  | save after a no-op write | 154.0 / 160.3 / 160.1 → 160.1 ms | 149.4 / 145.5 / 150.8 → 149.4 ms |
  | save after one number write | 264.7 / 281.7 / 278.3 → 278.3 ms | 261.4 / 258.5 / 270.5 → 261.4 ms |
  | save after `insert_rows(5, 1)` | 1,081.8 / 1,071.5 / 1,071.4 → 1,071.5 ms | 1,045.0 / 1,092.4 / 1,045.6 → 1,045.6 ms |

### Post-acceptance note (2026-12-19, G3)

G3 is implemented in `ooxml-xlsx` as §5 says for M5, M6, M8, M10 and M12. No public API change, no
`ooxml-core` change and no output-byte change.

- **M5** (`Workbook::views_only: HashMap<String, TreeId>`). `commit_with_views` records, after
  `finish` (the apply and the rebuild), the `tree_id()` of the tree `parsed_part` returns from the
  package for each sheet `select_tab` alone staged from a non-detached tree (review m4: never the
  document handed to the plan). `views_only_original(name)` is: the part is detached, and its tree
  is the recorded one. The three `clear()`s (`rebuild_narrow`, `apply_registry_edit`,
  `rebase_after_save`) are gone. What the implementation fixed that the text left open:
  - **The core rebase replaces the identity** (PR #644 m1): `XmlDocument::apply_rebase` gives a
    dirty tree a new `DocToken`, and a views-only tree is always dirty (`tabSelected`), so after a
    rebase the record no longer matches, as §5 says. `views_only_original` also requires
    `is_detached` (a rebased part is not detached, and only a staging detaches it again); that is a
    safety net, not needed today: both callers in `to_bytes_rebasable_against` pair it with
    `replaced`, and dropping it from `views_only_original` fails no test (an equivalent mutant).
  - **A rebuild no longer drops the status.** A later op that edits the views-only tree in place
    (an `insert_rows` on it) or leaves it alone (another sheet added, a rename, `rebuild`) keeps the
    record; the census then describes that tree (scanned again by a whole rebuild, moved by a
    narrowed one), and the save takes the sheet as edited. `VERIFY_VIEWS_ONLY` checks every such
    save (`a_structural_op_after_the_delete_keeps_the_record_while_the_tree_stays`, which replaces
    `a_structural_op_after_the_delete_clears_the_set`).
  - **`fork` loses it** (review m4, accepted): `a_forked_workbook_loses_its_views_only_sheets`
    saves the fork with the sheet scanned as replaced and the original with it taken as edited,
    with equal bytes. `Workbook::fork` still clones the map; no tree of the fork matches it.
- **M6's check** (review m3). Under test, `rebuild_narrow` asserts, when `VERIFY_NARROW` is on, that
  every census sheet whose `PartRev` changed since the op began is in `touched`, among the op's
  views-only sheets, or removed. "Since the op began" is the start of `finish` (sheet-list ops: they
  change the package only through the plan), the start of `apply_writes_with_insertion` (the
  cell-plan path; the planning before it borrows but does not edit, `Err` ⇒ byte-identical), and,
  for the two ops that rebuild past `finish` (PR #644 M1), the start of `commit_table_rename`
  (`rename_table`, `rename_table_column`) and of `add_sheet`'s chart-sheet branch. A narrowed
  rebuild without the revisions panics under `VERIFY_NARROW`, so a new narrowed path cannot skip
  the check silently. With the check running on all four paths (every sheet-list op through
  `finish`, the cell-plan path, the table renames, the chart sheet), no existing test failed it, so
  no op's `touched` changed and no spurious bump had to be decided.
  `the_touched_check_runs_on_a_table_rename` drives `rename_table` with the test switch
  `NarrowMutant::RenameDocsUntouched` (its staged trees left out of `touched`): the check itself
  panics, before `verify_narrow`.
  `the_touched_check_fails_on_a_sheet_staged_out_of_touched` drives a test-only op
  (`stage_out_of_touched`) that stages `Sheet1` straight into the plan, outside `touched` (PR #603
  m1): the check panics; the same op passing the sheet as views-only, and the delete that stages it
  through `select_tab` alone, pass.
- **M8** (`SharedStringIndex::key`): `(PartRev of the workbook relationships part, PartRev of the
  sst part)` read with `Package::part_rev` (G1 note); the relationships part is looked up under OPC
  name equivalence, as `Package::relationships` finds it. `forget_shared_string_index` and its call
  in `rebase_after_save` are gone (the rebase changes every key). The relationships half is pinned
  by `item_index_follows_the_workbook_relationships` (PR #644 m2: an index that ignores the
  relationships revision fails it).
- **M10** (`parked_strings: Option<(generation, SharedStrings)>`): parked with
  `Package::generation()` by `forget_activation`, taken by `shared_strings_active` only at that
  generation. The nine clears are gone. `state_diff` compares each side's current parked registry
  (one at its package's generation) with what an activation of the other side reads
  (`lookup_dump`); a stale one is never taken, so it is not compared.
- **M12** (`table_names: Option<(generation, …)>`): `load_table_names` reads the parts again when
  the generation differs; the clears in `rename_table` and `copy_sheet` are gone. The rebase keeps
  setting `table_high_water` to 0 (an accumulator a fresh open starts at, not a memo) and the
  rebase's generation bump reads the names again. `state_diff` loads both sides whenever either
  has a memo.
- **Mutants** (switches in `mutant_hooks.rs`):
  - `ViewsOnlyByName` (§7: M5 by part name only; replaces `ViewsOnlyKeptOnRegistryEdit`, whose
    clear is gone): killed by `mutant_views_only_by_name_is_killed` (the rebase's census check).
    `ViewsOnlyTakesDetached` is kept (the vouching rule stays).
  - `SstIndexIgnoresSstRev`: killed by `mutant_sst_index_ignoring_the_sst_revision_is_killed`.
  - `ParkedIgnoresGeneration`: killed by `mutant_parked_ignoring_the_generation_is_killed`
    (`an_applied_op_drops_the_parked_registry`, `truncate_drops_the_parked_registry`).
  - `TableNamesIgnoreGeneration`: killed by
    `mutant_table_names_ignoring_the_generation_is_killed` (`table_names_follow_a_rename`).
  - M6's check, deleted by hand: `the_touched_check_fails_on_a_sheet_staged_out_of_touched` fails.
- **Read counts**: no pinned count in `read_counts.rs`, `views_only.rs` or `narrow.rs` changed.
  `tab_color.rs`'s two saves after a tab colour and a move take the tab-only sheet as edited (1,
  was 0): the move's rebuild no longer drops the record.
- **Performance**: release, `--all-features`, `tools/heavy.sh`, 100,000 rows, each value a median of 3
  within one process, two invocations alternating `main` a04b4207 and G3 on separate targets
  (1-minute load 8.1 → 5.1 over the four runs; `structural_ops_cost` with `OOXML_J0_OPS=200` and
  the sheet-list ops and `rename_table` only):

  | Measurement | `main` (run 1 / run 2) | G3 (run 1 / run 2) |
  |---|---|---|
  | read after write ×200 (the spike's S2, `shared_string_read_after_write_cost`) | 231.4 / 182.1 ms | **0.6 / 0.6 ms** |
  | `save_fixed_cost` no-op / one write / `insert_rows` | 142.4, 262.7, 1,190.9 / 148.8, 256.5, 1,091.8 ms | 151.9, 271.7, 1,065.5 / 149.5, 258.9, 1,069.1 ms |
  | `open_cost` open / first write / first save | 1,947.2, 58.0, 379.9 / 1,966.4, 57.3, 390.0 ms | 1,941.2, 58.9, 393.3 / 1,950.1, 59.9, 388.4 ms |
  | `add_sheet` / `rename_sheet` / `delete_sheet` / `set_tab_color` / `rename_table` op | 26.5, 153.0, 624.6, 229.6, 1,510.7 / 28.4, 147.2, 645.4, 231.5, 1,504.4 ms | 31.4, 155.8, 641.4, 238.5, 1,519.3 / 29.2, 157.9, 626.6, 227.9, 1,456.5 ms |
  | Journal save+rebase after `add_sheet` / `rename_sheet` / `delete_sheet` / `set_tab_color` | 421.9, 414.9, 456.2, 396.0 / 432.2, 431.0, 383.6, 395.7 ms | 436.5, 447.1, 388.0, 396.9 / 425.3, 432.2, 390.1, 388.8 ms |

  Every row but the first is within the noise of n=3 (both directions, under 10%). M12's accepted
  cost (an `add_table` after a cell write reads every table part again) is not measured.

## Alternatives considered

- **One generation per part, no source id** (the owner's first wording). A part's generation is
  0 while it reads its original entry and a fresh number after any change. It serves the revision
  memos (§5), but not the text memos: after a save the output becomes the Base and every part is at
  generation 0 again, so an entry computed for the old Base and one for the new Base have the same key.
  Each would need the archive's identity added, which is the `SourceId`. And the deltas (M2, M4) are
  about the text a tree was parsed from, not the part's generation: a detached clone staged by
  `select_tab` has a new generation but the same source text, which is what M5 existed to say.
- **Hash the text** (a content hash as the key). It removes the `ArchiveId` plumbing, but hashing
  every part's bytes at open costs a pass over 37 MiB, and a collision would make a wrong memo silently
  right; an id cannot collide.
- **Key everything by `Package::generation()`.** Correct, and it is what M8 does today; but every
  write drops every memo, so the text memos would be lost at the first write of a session, which is the
  cost #605–#617 removed.
- **Keep the memos and add the missing tests.** That is what each PR did. It does not stop the next op
  from needing a new clear (ADR-0031's units each had to state their effect on `views_only` and the
  narrowed rebuild).
- **Bump per node edit** (a counter inside `XmlDocument`, bumped by `LensMut`). Exact, but `LensMut`
  holds only the root node; threading the document through it touches every lens method for a gain that
  only revision memos see (§2).

## Consequences

- One rule replaces six (`reads_original`, `original_lost`, `shared_now`'s state match, `views_only`'s
  clears, `name_targets`' takes, `parked_strings`' clears), and the take/put-back choreography of the save
  goes. A new op or a new save path needs no memo bookkeeping: it changes parts through `Package`, which
  changes the keys.
- `ooxml-core` gains hidden API (§10, G1) and a field per part and per tree; docx and pptx do not use it
  and their output does not change.
- A failed save keeps the Base's memo, so the save after it reads less than today. A rename or delete
  restaging a sheet from its own source takes the delta instead of a whole read.
- The census-tracked state (M15–M17) keeps its own proofs; A3 is where it changes.
- `read_counts` may only go down; each unit says which phase and why.

## Open questions for the owner

None. Revision 1's five questions were decided on 2026-12-19 (§0); each was decided as (A), the
recommended option. For the record, the options were:

1. **Scope.** (A) G1, G2 and G3; (B) G1 and G2 only (the text memos, which had most of the gaps), G3
   later or never. Recommended: (A). G3 is small, and M8 is the one memo with a measured cost (Spike
   results).
2. **The Journal opens its replays under the Base's `ArchiveId`** (§3). (A) yes: a replay keeps every
   memo, as `sst_scan` does today; (B) no: a replay draws a fresh id and reads every part on its next
   activation (simpler core API, slower recover). Recommended: (A).
3. **M5 (`views_only`)**: (A) keyed by the tree object (`TreeId`), as §5 says; (B) drop M5 and take any
   tree whose `source_id` is the part's as edited in the rebase too, which also vouches for sheets that
   `rename_sheet` and `delete_sheet` restaged (a new vouching, checked by a widened `VERIFY_VIEWS_ONLY`).
   Recommended: (A) in G3; (B) as its own follow-up if the save after a rename matters.
4. **Implementer.** (A) a Claude (Opus) subagent per unit, as for ADR-0029 to ADR-0031 (G2 changes
   ADR-0024's save path); (B) Codex. Recommended: (A).
5. **Order with A3.** (A) A3's ADR after G1 merges (§9); (B) A3's ADR now, naming the core method
   ahead. Recommended: (A).

## Appendix A. The spike patch

Applied to `52faf7d7` and not committed (about 30 lines). `ooxml-core`:

```rust
// package.rs
struct Part { /* … */ name_targets: OnceLock<Vec<(String, String)>>, rev: u64 }

pub(crate) fn next_rev() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[doc(hidden)]
pub fn part_rev(&self, name: &str) -> Option<u64> {
    self.find(name).map(|i| self.parts[i].rev)
}
```

`part.rev = next_rev()` next to each `name_targets.take()` (`xml_part_mut`, `set_part`,
`reset_part`, `release_part`, the edited and staged parts of `RegistryPlan` apply, every part in
`rebase_after_save`) and for a new part. `rev` starts at 0 for an opened part, so the spike has no
`Original` computation and no `SourceId`; neither matters to S1–S3.

`ooxml-xlsx` (`workbook.rs`): `SharedStringIndex::generation` becomes
`(part_rev(workbook rels part), part_rev(sst part))`, read in `shared_string_items` before the lookup
and again when the index is built.

The measurement of S2 was an ignored test in `journal/tests/` (deleted after the run):

```rust
let mut wb = Workbook::from_bytes(base(100_000)).unwrap();   // A: t="s", B: number; sst of 100,000 items
wb.shared_string_items_xml(&[0]).unwrap();                  // builds the index
let t0 = Instant::now();
for i in 0..200 {
    wb.worksheet_by_index(0).unwrap().cell_mut(i, 1).unwrap().set_number(f64::from(i) + 0.5).unwrap();
    let v = wb.shared_string_items_xml(&[i + 1]).unwrap();
    assert!(format!("{v:?}").contains(&format!("s{}", i + 1)));
}
// median of 3 of t0.elapsed()
```

S1 used the existing `measure::save_fixed_cost` and `measure::open_cost` (`OOXML_C6_RUNS=3`) and S3
`cargo test -p ooxml-core --release --lib` and `cargo test -p ooxml-xlsx --release --all-features --lib`
filtered to the modules named there, all inside one `tools/heavy.sh` call.
