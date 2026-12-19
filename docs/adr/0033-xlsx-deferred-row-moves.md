# ADR-0033 — xlsx row moves recorded as a shift and renumbered while serializing

- Status: **Proposed** (revision 1, 2026-12-19)
- Review: none yet.
- Date: 2026-12-19
- Repository baseline: `6c35b6ae` (main after PRs #634 and #635; ADR-0032 G1 is on `main`). Open ADR
  PRs: #196 (ADR-0025); ADR-0026 to ADR-0032 are on `main`, so this ADR takes 0033.
- Owner decision this ADR starts from (2026-12-17, **A3**): a row or column insert or delete is
  recorded as a shift and the rows are renumbered while serializing, instead of rewriting every row
  of the tree and rebuilding the derived state. Owner decision 2026-12-19 (ADR-0032 Q5): this ADR is
  written after ADR-0032 G1 merged, so that it can name the `ooxml-core` method that records a shift.
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (Layer 2 spans, `Err` ⇒
  byte-identical, T1/T1b/T2), [ADR-0018](0018-xlsx-phase7-structural-edits.md) (the row and column
  operations), [ADR-0024](0024-xlsx-edit-journal.md) (§3.2 shadow and replay, §4.2 `StructuralCalc`,
  §4.4 epochs, §5.1–§5.3 ids and step maps, §10.3 truncation, and the post-acceptance notes J2a,
  C6b, C6f follow-ups 1–7, "a row or column op adds its seed formulas by mark", "a row or column op
  walks the edited sheet once for its plan and renumbers by path", "the reads of fixed sequences are
  pinned by count", ADR-0029 R1 and R2), [ADR-0030](0030-deterministic-chunked-deflate.md) (§4, the
  reuse table) and [ADR-0032](0032-xlsx-memos-by-source-and-revision.md) (§1–§3 `SourceId`,
  `PartRev`, `PartMemo`; §9, what A3 needs from A1; the G1 note).
- Spike: `spikes/xlsx-deferred-row-moves/` (public API only, its own workspace) and the existing
  `journal::tests::measure::structural_ops_cost` with `OOXML_PHASES=1`. Figures in "Spike results".

## Context

### What a row op does today

`Worksheet::insert_rows` and `delete_rows` both run `Workbook::edit_grid`
(`sheet_ops/grid.rs`); the Journal's `accept_structural` (`journal/structural.rs`) runs the same
call on its shadow (`op::apply_seq`) and then moves its id vectors. The steps, with what each one
reads. "Whole" means work in the size of the sheet or of the workbook's formulas, whatever the
band is.

| # | Step (code) | Reads / writes | Whole? |
|---|---|---|---|
| 1 | `GridPlan::validate` | walks every `row` and `c` of the edited sheet, parses every `r`, collects the moved rows and cells (with their new numbers), the deleted ones, the formula cells, the deleted `t="s"` cells and style uses | yes: every cell |
| 2 | `ensure_index` of every worksheet; `load_context(sheet)` | the row index of each sheet (built once, kept) | once per sheet |
| 3 | defined names | every name's text through `FormulaContext::rewrite` | names only |
| 4 | `plan_formulas` | every live census formula of the workbook: its new position, its precedents, a rewrite of its text when it reads at or after the band; each shared group re-translated | yes: every formula |
| 5 | per worksheet: `formula_paths`, `features::plan` | merges, conditional formats, validations, hyperlinks, `dimension`, `cols`, selections, tables, drawings, … | features of every sheet |
| 6 | `dependents_of_seeds`, retain, `check_write_dependents`, `plan_strip` | the seeds are every rewritten or moved position-dependent formula | yes: every formula (since #612 by mark) |
| 7 | apply (`apply_registry_edit`): strip, `apply_formulas`, `renumber`, `remove`, `features.finish`, `SharedStrings::apply` | `renumber` sets `r` on every moved `row` and `c` (dirty) | yes: every moved cell |
| 8 | `rebuild_keeping` | `Loaded::load`: `formula_census` of every census sheet from its text, then `load_context(first_visible)` (context and `SheetIndex` built again from the tree) | yes: every sheet's text, the first visible sheet's tree |
| 9 | Journal: `dying_formula_changed`, `formula_echo_texts`, `id_calc`, `insert_run`/`delete_run`, `close_epoch` | the id vectors are run lists (`AxisVec`), so moving them is O(runs) | no (session-sized) |
| 10 | Save | the edited sheet has every moved row and cell dirty: it is re-rendered, rebased (C6b) and deflated; ADR-0030 reuses no chunk after the band | yes: the moved rows |
| 11 | `truncate` across a structural op, `recover` | structural ops are not eligible for the fast path (`truncate.rs` `is_id_op`); the log is replayed from the commit mark, every structural op again | per logged structural op |

Steps 1, 7 and 8 are *positional bookkeeping*: they move numbers (`row/@r`, `c/@r`, census `at`,
index rows) by the same shift, and re-read what the op itself just wrote. Steps 3–6 decide *what
the file says*: a formula `K10 = A10*2` becomes `K11 = A11*2` after `insert_rows(5, 1)`; that text
is in the file and has to change, and its refusals (`ShiftOffSheet`, `UnrewritableReference`,
`ArrayFormulaSplit`, `StructureBlocked`, …) are the op's. They stay eager (§1).

### Where the time goes

See "Spike results" S1: at 100,000 rows the op is about 1.33 s, of which the rebuild (step 8) is
0.46–0.47 s, the apply (step 7, mostly `renumber`) 0.34–0.38 s and `validate` 0.09–0.10 s, so
**about two thirds of the op is positional bookkeeping**; `plan_formulas` (0.19–0.22 s), the
features (0.08–0.11 s) and the strip plan (0.08–0.10 s) are the rest. A session that makes `k` row
ops pays all of it `k` times, and a truncate or recover across them pays it again per op.


The same rows are also renumbered and re-read by the save (step 10): the Journal's save after one
logged row op takes about 1.11 s, of which `serialize` is 0.43–0.46 s (the moved rows are dirty).

### What already is a shift

The Journal's id vectors (`AxisVec`, `journal/ids.rs`) hold row and column ids as runs, and a
structural op moves them with `insert_run`/`delete_run` in the number of runs, not of rows (§5.1,
J2a). The Journal therefore already records a row op as a step map; it is the shadow `Workbook`
that applies it to every row. A3 is about the shadow.

## Spike results

The spike (`spikes/xlsx-deferred-row-moves/`, public API only) and the existing measurement
`structural_ops_cost`, release, the shared 32-thread host, each figure the median of 3 within one
process, each run inside one `tools/heavy.sh` call with `uptime` before and after.

**S1. Where the op's time goes** (`structural_ops_cost`, `OOXML_KR_ONLY=insert_rows,delete_rows
OOXML_PHASES=1 OOXML_J1G_ROWS=100000`, §7.3 fixture plus 2,000 session writes; main `6c35b6ae`;
load average 12.4 before, 11.0 after):

| Phase (ms) | `Workbook` `insert_rows(5, 1)` | `delete_rows(5, 1)` | Journal `append` insert | Journal `append` delete |
|---|---|---|---|---|
| whole op | **1,332.7** | **1,376.4** | **1,203.5** | **1,269.4** |
| `validate` + indexes (step 1–2) | 92–103 | 86–99 | 77–115 | 93–104 |
| `plan_formulas` (4) | 187–198 | 193–217 | 194–231 | 191–216 |
| features (5) | 82–87 | 84–107 | 81–92 | 88–91 |
| `dependents_of_seeds` (6) | 22–27 | 23–32 | 21–24 | 22–23 |
| retain, check, `plan_strip` (6) | 80–90 | 79–99 | 77–110 | 76–84 |
| apply (7; `renumber` is most of it) | 338–355 | 339–379 | 296–304 | 299–315 |
| rebuild (8) | 457–472 | 466–474 | 434–444 | 437–473 |
| of which `formula_census` | 239–252 | 236–247 | 217–231 | 227–246 |
| of which `load_context(first_visible)` | 213–222 | 219–225 | 208–211 | 205–223 |

After the op, the sequential `to_bytes` is 398 ms (143 ms before the op: the moved rows are
re-rendered). The Journal's `Rebase` save after one logged op is 1,114.9 ms (insert) and
1,112.3 ms (delete), of which `serialize` 433–459 ms and `rebase_after_save` 92–102 ms.

So steps 1, 7 and 8 together are **0.85–0.95 s of the 1.20–1.38 s op**; `plan_formulas`, the
features, the dependents and the strip plan, which this ADR keeps eager, are 0.37–0.45 s.

**S2. Renumbering in the tree against renumbering while serializing** (the spike, section B; the
edited sheet alone, 100,000 rows, 11 cells each, `K{r} = A{r}*2`, 37.0 MiB of XML; load average
11.7 before, 13.8 after):

| Path | Renumber | Serialize | Sum |
|---|---|---|---|
| B1 eager (today): `set_attr` on every moved `row` and `c` through `lens_mut_at` with preserved spelling, then `serialize` of the dirty tree | 304.1 ms | 243.5 ms | **547.6 ms** |
| B2 stand-in for renumbering while serializing: `serialize` of the clean tree (verbatim), then one pass over the text that rewrites the moved `r` values | 108.2 ms | 23.6 ms | **131.9 ms** |

The two texts are **byte-equal** (the preserved-spelling re-render of a start tag whose `r`
changed writes what a splice of the value writes, on this fixture). B2's pass allocates a `String`
per value and searches the whole text, so it is an upper bound for a writer branch that knows where
the rows are.

**S3. Moving the derived state in place** (the spike, section C): 1,100,000 cell positions and
100,000 row entries, each `+1` at or after the band, **0.5 ms** (against the rebuild's 0.44–0.47 s
in S1). It moves integers only; see below.

**S4. Ops in a row** (the spike, section A; the plain fixture, no session writes): one
`insert_rows(5, 1)` 1,395.4 ms, one `delete_rows(5, 1)` 1,372.1 ms (`to_bytes` after: 377.5 and
375.9 ms); **ten `insert_rows(5, 1)` in a row 15,133 ms**, ten times one op: nothing is shared
between consecutive ops today.

**What the spike does not show.** It has no deferred serializer: S2's stand-in is a pass over the
serialized text, not the core writer, so it bounds the work of finding and rewriting the moved `r`
values but not the cost of the writer's start-tag rendering (§3.1 renders each moved start tag with
the function the eager path uses). It does not move a census slice (S3 moves integers only); the
census entries of rewritten formulas are re-derived from their text, whose cost is in
`plan_formulas`' order. Columns are not measured.

## Decision

### 1. What is deferred, and what is not

Deferred: the **row numbers** of the edited sheet's `sheetData`, that is `row/@r` and the row part
of `c/@r`, of the nodes that were there before the op, and the positional derived state that
follows them (census positions, the row index, the sheet context). Nothing else.

Eager, as today (the op decides and applies it at `append`):

- the formula texts and `f/@ref` of every sheet, the defined names, the features (merges,
  conditional formats, validations, hyperlinks, `dimension`, `cols`, selections, panes, tables,
  drawings, comments, charts, pivots, `calcChain`), the strip plan and its record
  (`StructuralCalc`), the shared-string count delta, the registries' `Keep`;
- the removal of the deleted rows and cells (a deleted node leaves the tree at the op);
- every refusal: `edit_grid`'s validation stays where it is. The deferred part adds none and
  removes none (§6).

These are what the file says, and the refusals depend on them. Deferring them would mean deferring
the decision whether the op is allowed, which ADR-0024 §4.5 (validate, then apply) excludes. Their
cost is in the number of formulas and features, which a row op must read anyway.

Columns (`insert_cols`, `delete_cols`) are left for later (owner Q1): they shift the column part
of `c/@r`, `row/@spans` and `cols`, and a column shift changes cell positions inside a row (the
index's per-row cell lists), which the row case does not.

### 2. Three units

| Unit | What changes | Gain at 100,000 rows (S1–S3) |
|---|---|---|
| **M1** positions moved, not re-read (`ooxml-xlsx`) | the rebuild after a row op keeps the edited sheet's census slice, row index and context **moved** by the band instead of scanned and built again (a new mode of the narrowed rebuild, ADR-0024 C6f follow-up 5); the tree is still renumbered at the op | the rebuild, about 0.44 s of the op |
| **M2** a pending renumber in the tree (`ooxml-core`) | `XmlDocument` can hold a pending attribute renumber for a subtree; `serialize`, `serialize_for_rebase` and `apply_rebase` apply it; `settle` writes it into the tree | none by itself (no caller) |
| **M3** row ops record the renumber (`ooxml-xlsx`) | `edit_grid` records the shift with M2 instead of calling `GridPlan::renumber`; `validate` reads the band from the index instead of walking every cell; every reader of a row number in the tree reads the current one | `renumber` and the walk, about 0.30 + 0.08 s of the op |

M1 is needed by M3 (a rebuild that scans the sheet would read the old row numbers) and stands on
its own. M2 has no xlsx caller until M3.

### 3. The representation

#### 3.1 The rule in `ooxml-core` (M2)

`ooxml-core` knows nothing of rows. M2 gives `XmlDocument` one generic thing:

```rust
/// A pending rewrite of one attribute of the elements under one element (ADR-0033 §3.1).
pub trait AttrRenumber: Send + Sync + std::fmt::Debug {
    /// Which attribute of an element at `depth` below the scope (1 = child) is rewritten.
    fn applies(&self, depth: usize, element: &XName) -> Option<QName>;
    /// The new value, or `None` to keep `value`.
    fn rewrite(&self, depth: usize, element: &XName, value: &str, out: &mut String) -> bool;
}

impl XmlDocument {
    #[doc(hidden)] pub fn defer_renumber(&mut self, scope: &[usize], rule: Arc<dyn AttrRenumber>) -> Result<()>;
    #[doc(hidden)] pub fn pending_renumber(&self) -> Option<(&[usize], &Arc<dyn AttrRenumber>)>;
    #[doc(hidden)] pub fn settle_renumber(&mut self);
}
```

- **Which nodes.** The rule applies to the elements under `scope` that were **parsed** (they have
  a span in the source). An element created by a lens has no span and is written with the values
  it holds. Invariant (**R**): *the `r` of a parsed node is in the coordinates of the parse source,
  the `r` of a created node is current, and the pending rule takes source coordinates to current
  ones.* `defer_renumber` on a document that already has a rule for the same scope replaces it (the
  caller composes, §3.2); a different scope is refused (`Err`, before anything changes).
- **`is_dirty()`** is true while a rule is pending, so `Package::write_to` never raw-copies such a
  tree, and ADR-0032's definition makes its `PartRev` `Edited` (§5).
- **`serialize`** writes a parsed element under the scope whose attribute the rule rewrites as a
  re-rendered start tag with the attribute spelling preserved (`render_preserved_tag`, the function
  the eager path reaches through `preserve_attribute_spelling` and `set_attr`) and the new value;
  everything else as today. A clean subtree under the scope is no longer one verbatim copy: the
  writer descends to the depths the rule names (rows and cells; the cell's children stay verbatim).
- **`serialize_for_rebase` / `apply_rebase`** do the same. The walk records the output range of
  each rewritten value next to the node's spans, and `apply_rebase` points the attribute's value at
  that range of the output, as it already repoints every source-backed value from the old source to
  the output; then it drops the rule (its infallible tail). After a save the tree is in the output's
  coordinates with no rule pending.
- **`settle_renumber`** writes the rule into the tree as `set_attr` with preserved spelling would
  (the nodes become dirty) and drops it. It cannot fail.
- **`clone`** (and `Package::fork`) keeps the rule (an `Arc`); a detach or same-part copy of a node
  under the scope settles first.
- **`has_deferred`** (lazily expanded children): a rule over a deferred subtree expands it first
  (the rows of `sheetData` are not deferred today; this is a guard).

#### 3.2 The row shift (M3)

`ooxml-xlsx` implements `AttrRenumber` as `RowShift`: a sorted list of breakpoints
`(source_row, delta)` meaning "a source row at or after `source_row` moves by `delta`, up to the
next breakpoint", depth 1 `row` → `r`, depth 2 `c` → `r` (the column letters kept). It is defined
only on source rows that still exist: the deleted rows' nodes are removed at the op, so the rule is
never asked for one (a lookup of a deleted row is a debug assertion and returns the value
unchanged in release). Composition: a new op's band is in current coordinates; the op maps it back
through the inverse of the current `RowShift` (monotone on the surviving rows, so the inverse of a
current row is the first surviving source row at or after it) and inserts at most two breakpoints.
A lookup is a binary search: O(log k) for `k` row ops on that sheet since its last save or settle.

At each op, the nodes **created** under `sheetData` since the rule was installed (written cells and
rows: invariant R says they are current) are renumbered eagerly by the old path, `set_attr`. They
are found by walking only the dirty subtrees of `sheetData` (the dirty-child counts of ADR-0024 C2
skip clean rows), so the cost is in the session's written rows, not the sheet's.

A sheet whose census marks it with implicit references (`Census::implicit_references`: a `row` or
`c` without `r`) takes the eager path, as does any sheet the rule cannot cover (a scope other than
the first `sheetData`).

#### 3.3 What the readers see

The derived state is current (M1): the census holds current positions, the row index current row
numbers (with the item positions of the tree), and the contexts are moved. Every read of the
Workbook and of the Journal that locates a cell goes through the index (`worksheet::locate`) and
sees the current row. What is left are the code paths that read `r` from a tree or a source text.
At the baseline they are:

| Reader | Reads | Under a pending shift |
|---|---|---|
| `index.rs` `SheetIndex::build` | every `row/@r`, `c/@r` of a tree | built only when no shift is pending (M1 moves the index; a build on a sheet with a shift settles first) |
| `census.rs` `scan_sheet` (3 sites) | `r` from the sheet's text | the text is the source; a rescan of a sheet with a shift settles first (only the full rebuild and the rebase's census reuse rescan) |
| `tables.rs` (metadata check), `tables/references.rs` | `c/@r` of cells with `vm`/`cm` or under a table | settle first (cold paths) |
| `sheet_ops/grid/features.rs` (`singleXmlCell` and the feature attributes) | `r` outside `sheetData` | not under the scope: unchanged |
| `journal/project.rs` | `r` of the serialized output (tests' projection P) | sees the output: current |
| `streaming_rows.rs` | a caller's reader | not a tree: unchanged |
| `layout.rs` (row insert writes `r`) | writes a created node | current by invariant R |
| `grid.rs` itself (`validate`, `xml_row`, `xml_cell`) | the walk M3 removes | the band read from the index |

"Settle first" is `Workbook::settle_rows(sheet)`: `xml_part_mut(part)?.settle_renumber()`, then the
derived state is still right (it was current already). A gate test (§7) lists every read of an `r`
attribute in the crate's sources and requires it to be classified in this table; a new reader fails
the test until it is.

### 4. The Journal

Nothing in ADR-0024's model of a structural op changes; only its cost does.

- **Epoch.** Every structural op still closes every open snapshot (§4.4). A snapshot is therefore
  never restored across a shift, so a restored node is in the coordinates it had when the snapshot
  was taken, which are those of the rule then pending (a restored Base node is parsed, R holds).
- **Ids and step maps.** Unchanged: the id vectors already are runs (§ Context).
- **Replay and `recover`.** They open a shadow from the Base and apply the log again; each row op
  records its shift again. The replayed shadow's output is the same bytes (§6), so oracles 12 and 13
  hold unchanged. A replay is cheaper by M1 and M3 per logged row op.
- **`truncate`.** Its replay path is a replay. Its fast path does not take structural ops
  (`is_id_op`), and this ADR does not change that: undoing a row op would mean undoing its eager
  formula and feature edits, which the fast path's snapshots do not hold.
- **Save.** The shadow's `to_bytes_rebasable` renumbers while serializing (§3.1) and the rebase
  leaves no rule pending; the Journal's commit is unchanged. A save that the rebase declines or a
  failed save returns `Err` and replays from the old Base (ADR-0029 R2), which drops the pending
  rule with the shadow.
- **Reads** (`echo`, `read_normalized`, `read_range`, `dimension`, `style_index`): through the
  shadow's index and census, current (§3.3).

**The narrowed rebuild (M1).** A row op today does a whole rebuild. M1 adds a mode `Narrow::Rows
{ sheet, band }`: the census slices of the sheets the op did not stage are moved as in C6f follow-up
5; the edited sheet's slice is **moved by the band** (each entry's `at`, `range`, its `by_pos` and
`vm_cells` keys), its entries whose text the op rewrote are re-derived from the new text by the
scan's own per-formula reader, and the deleted entries are removed; another sheet the op staged
(its formulas or features rewritten) is scanned again as today. The edited sheet's `SheetIndex` is
moved (row numbers by the band; for a delete, the item positions after each removed row lowered by
the rows removed before them); its context is read again without its index. `VERIFY_ROW_SHIFT`
(tests, on by default; `measuring()` turns it off) compares the result with a whole rebuild
(`Debug` of the census, the indexes and the contexts), as `VERIFY_NARROW` does. The ADR-0032 G3
check of `touched` (a census sheet whose `PartRev` changed is in `touched`) holds: the edited sheet
is staged; M1 separates "staged" from "read again" for that one sheet.

### 5. ADR-0032's keys

- **`PartRev`.** Recording a shift is a change of the part: M3 records it through
  `Package::xml_part_mut(part)?.defer_renumber(…)`, and `xml_part_mut` draws `Edited(next)` (G1's
  `Package::changed`). That is the core method ADR-0032 §9 item 1 asked this ADR to name; no new
  `Package` method is needed, and G1's walk test, which enumerates `Package`'s `&mut self` methods,
  covers it. A tree with a pending rule is dirty, so ADR-0032's definition (`Original` ⇔
  `write_to` raw-copies) gives `Edited` for as long as the rule is pending, also for a sheet whose
  tree has no other edit. `settle_renumber` is reached through `xml_part_mut` too and draws another
  number (the content does not change; a spurious bump, ADR-0032 §2). The rebase makes the part
  `Original` under the new `ArchiveId`, as for any re-rendered tree.
- **`SourceId`** and the text memo (G2). The memo's values (the largest `s`, `numFmtId` and
  `dxfId`, the `t="s"` count) do not depend on `r` (ADR-0032 §9 item 2). A tree with a pending rule
  keeps its `source_id`; the deltas over its edits (M2 and M4 of ADR-0032) are the same, because the
  rule rewrites only `r`. The delta walk that follows the serializer ignores the rule. A memo that
  depends on positions must key on `PartRev` (ADR-0032 §9 item 2); none exists today.
- **`PartMemo`.** A memo filled through `PartMemo::get_or_insert_with` sees a `PartView` of the tree;
  under a pending rule `parsed()` gives the tree with source-coordinate `r` values. No memo today
  reads `r`; the gate test of §7 covers `PartMemo` closures as readers.

### 6. Correctness of the renumbering at the save

The renumbered output must be the bytes the eager path writes today: the same op on the same
workbook, saved, gives the same file. This is what keeps oracles 12 and 13, the sequential
comparison and the 16 output pairs of the 2026-12-17 note unchanged. It holds when:

1. **Same values.** For every parsed `row` and `c` under the first `sheetData`, the rule gives the
   number the eager `renumber` would have set after the same ops, and for every created node the
   value it holds is that number (invariant R and the eager renumber of created nodes at each op).
   Checked by `VERIFY_DEFERRED_ROWS` (tests, on by default): every op also runs the eager renumber
   on a clone of the tree and asserts `serialize(clone) == serialize(tree)`.
2. **Same rendering.** A start tag the rule rewrites is rendered by `render_preserved_tag` with the
   new value, which is what `set_attr` on a node with `preserve_attribute_spelling` leads to today;
   a start tag the rule does not rewrite (an unmoved row) is copied from the source as today. M2's
   oracle: random trees with random rules, `serialize` against `settle_renumber` then `serialize`
   on a clone (byte-equal), and the same through `serialize_for_rebase` and `apply_rebase`.
3. **Order.** The rule is strictly increasing on the surviving source rows, so `sheetData` stays in
   ascending row order, which the index and Excel require. Checked by the proptest of §7.
4. **No stale reader.** Every reader of `r` in a tree is current or settles (§3.3, gate test).
5. **One rule per save.** `apply_rebase` drops the rule; a second save does not shift again
   (mutant `RuleKeptAfterRebase`).

**Errors and locality (ADR-0001).**

- **`Err` ⇒ byte-identical.** All of the op's refusals stay before `apply_registry_edit`, as today.
  The rule is recorded inside the apply closure, after the last refusal; a fault there poisons the
  workbook and the Journal recovers by replay (ADR-0024 §4.5, unchanged). `defer_renumber`'s own
  refusal (a different scope) is a programming error the closure never reaches (one scope per
  sheet). `settle_renumber` cannot fail. No new refusal; the existing "refusal ⇒ unchanged bytes"
  tests of the row ops (and the Journal's `Op` refusal tests) run in M3 with the deferred path.
- **T1.** A tree with no rule is written as today (verbatim spans). M2 adds a T1 case: a rule
  installed and settled to the identity (a shift of zero rows is never installed; `defer_renumber`
  with a rule that rewrites nothing is the identity) writes the input bytes.
- **T1b.** M2's oracle above is T1b for the new writer branch: the re-parse of a renumbered output
  equals the settled tree.
- **T2.** The diff of a save after a row op is confined to what the eager path changes: the moved
  rows' and cells' `r` values, the rewritten formula texts and features, `dimension`. Since the
  bytes are equal (1–2), T2 holds as it does today; M3 adds a T2 sweep for a write after a pending
  shift (a written cell's diff is its own span, its `r` current).

### 7. Tests and hand mutants

| Unit | Tests | Hand mutants (each a switch with a named killing test) |
|---|---|---|
| M1 | `VERIFY_ROW_SHIFT` on in the whole suite; `journal/tests/read_counts.rs` gains a row-op phase whose census scans and row-index builds of the edited sheet drop to 0 (pinned lower); the structural oracles (12s, 13s) at 2,000 cases in release | the moved census keeps one entry's old `at` (`ShiftSkipsOne`); a deleted row's item positions not lowered (`IndexItemsKept`); a rewritten formula's entry not re-derived (`CensusTextKept`) |
| M2 | the random-tree oracle of §6 (2); T1 and T1b cases; G1's walk test with a rule installed (a clean tree with a rule is `Edited`, not raw-copied); `fork` keeps the rule; a second save after a rebase writes the same bytes | `is_dirty` ignores the rule (the stale text is raw-copied); `apply_rebase` keeps the rule (`RuleKeptAfterRebase`: the second save shifts again); the writer rewrites created nodes too (`RuleOnCreated`); `clone` drops the rule |
| M3 | `VERIFY_DEFERRED_ROWS` on in the whole suite; a proptest of row-op sequences (inserts and deletes at random places, writes in between, on a sheet with formulas, merges and a table) against the eager path, byte-equal after each save; the gate test of §3.3 (every `attr("r")`-shaped read in `src/` classified); `read_counts` unchanged or lower; the "refusal ⇒ unchanged" tests through the deferred path; oracles 12, 12s, 13, 13s at 2,000 cases in release | a created cell not renumbered at a later op (write `A10`, then `insert_rows(5, 1)`: `A10` written as `A10`); the composition taking the band in source coordinates (`BandNotMapped`: two inserts at different places); one reader of §3.3 not settling (the table metadata check reads a stale `r`); a sheet with implicit references taking the deferred path |

### 8. Cost

From S1–S3 (100,000 rows): M1 removes the rebuild's census scan and context load of the edited
sheet, about 0.44 s of the op; M3 removes `renumber` and the validation walk, about 0.30 + 0.08 s.
The op would go from about 1.2–1.35 s to about 0.4–0.5 s, the part left being `plan_formulas`, the
features, the dependents and the strip plan. The save: the edited sheet's renumber and serialization
go from about 0.55 s (S2 B1: today's `renumber` at the op plus the dirty `serialize` at the save) to
about 0.13 s (S2 B2) plus the rebase's repointing of the rewritten values, which `apply_rebase`
already does for every source-backed value (§3.1); under Q3 (B) the save pays B1's 0.55 s once per
sheet instead. `k` row ops cost `k` times the
part left instead of `k` times the whole; a replay or `recover` across them likewise.

### 9. Units, order and acceptance

| Unit | Scope | Acceptance |
|---|---|---|
| **M1** | `ooxml-xlsx`: `Narrow::Rows`, the census and index moves, `VERIFY_ROW_SHIFT`; the tree still renumbered at the op | §7's M1 row; `measure::structural_ops_cost` (`insert_rows`, `delete_rows`, 100,000 rows, `OOXML_PHASES=1`, median of 3, `uptime` before and after) before and after; output hashes of the 16 pairs equal main's; no public API change |
| **M2** | `ooxml-core`: `AttrRenumber`, `defer_renumber`, `pending_renumber`, `settle_renumber` (all `#[doc(hidden)]`), the writer, `serialize_for_rebase`, `apply_rebase`, `clone` | §7's M2 row; docx and pptx output unchanged (the python-pptx oracle job, since core is touched); a `wasm32-unknown-unknown` build; core `serialize` and `save_fixed_cost` with no rule within noise |
| **M3** | `ooxml-xlsx`: `RowShift`, `edit_grid` records it, `validate` from the index, the created-node renumber, `settle_rows` and the readers of §3.3, the gate test | §7's M3 row; the same measurements as M1 plus the Journal's save after one and after ten row ops; output hashes equal main's |

Order: M1 after ADR-0032 G3 (both change the narrowed rebuild and its `touched` check); M2 any time
(core only, after G1); M3 after M1, M2 and G2 (G2 changes the save's memo walk, which M3's rule
must pass through). Each unit records in ADR-0024's notes (M1, M3) or this ADR's notes (M2) what it
changed, with the measurements.

## Alternatives considered

- **Keep the eager path and tune it further** (status quo). The 2026-12-16 and 2026-12-17 notes
  already removed the linear searches; what is left is proportional to the sheet by construction.
- **M1 only.** Moves the derived state and keeps the tree renumbered at the op: about a third of the
  op, no core change, and the save unchanged. A reasonable stopping point (owner Q1 (B)).
- **Defer in `ooxml-xlsx` only, settle at the save** (no core change). The tree would hold old row
  numbers with no mark in the core, so `Package::write_to` would raw-copy a clean tree whose rows
  have moved, and `Workbook::package()` (public, `&Package`) would hand out a package whose
  `to_bytes` is wrong. Making that safe means settling in every `&self` path to the package, which
  `package()` cannot do, or a public API change. The rule in the core makes the tree dirty and the
  writer right by construction (owner Q2).
- **Settle before serializing instead of renumbering while serializing.** Simpler M2 (no writer
  branch, no rebase branch): the save pays today's `renumber` once per sheet per save instead of
  once per op. Its cost against the writer branch is S2 (owner Q3).
- **Defer the formula texts too** (store them relative, R1C1-like, and render at the save). It would
  remove `plan_formulas`, but the text is what the file says and what the refusals and the dependents
  are computed from; every reader of formula text (census, graph, the Journal's echoes, the adapters)
  would have to render it. Rejected.
- **A per-node "renumbered" flag instead of invariant R.** It would let a created node be written
  before or after a shift without the eager renumber of §3.2, but adds a bit to every `RawNode`
  (72 bytes today, asserted) for the session's few written rows. Rejected.
- **Columns in the same units.** Possible with the same rule (depth 2 `c/@r`'s column part, depth 1
  `row/@spans`), but the index's per-row cell lists move too and `cols` is a feature. Kept apart so
  that the row units can land first (owner Q1 (C)).

## Consequences

- A row op's cost is in the formulas and features it rewrites, not in the rows it moves; a session
  of `k` row ops, and its replay, no longer pays `k` whole-sheet passes.
- `ooxml-core` gains a hidden, format-agnostic attribute rule on `XmlDocument`; docx and pptx do not
  use it and their output does not change. The writer gets one more branch (a rule-rewritten start
  tag), the rebase one more record kind.
- Readers of `r` in `ooxml-xlsx` must be current or settle; the gate test keeps the list closed.
- Output bytes do not change.
- `truncate` across a row op still replays (cheaper per op); a fast path for it is not part of this
  ADR.

## Open questions for the owner

1. **Scope.** (A) ★ M1, M2 and M3 (rows); columns later in their own note. (B) M1 only (derived
   state moved, the tree still renumbered at the op; no core change). (C) M1–M3 and columns now.
   Recommended: (A).
2. **Where the pending shift lives.** (A) ★ In `ooxml-core`, as a generic attribute rule on
   `XmlDocument` (§3.1): the core writer and `Package::write_to` see it, so `Workbook::package()`
   never hands out a stale tree. (B) In `ooxml-xlsx` only, settled before every save and every
   `package()` call (needs `package()` to take `&mut self` or to be removed: a public API change).
   Recommended: (A).
3. **The save of a sheet with a pending shift.** (A) ★ Renumbered while serializing: the core writer
   and the rebase apply the rule (§3.1); S2: about 0.13 s for the 100,000-row sheet instead of
   0.55 s, output byte-equal. (B) Settled before serializing (`settle_renumber`, then today's
   writer and rebase): a smaller M2 (no writer or rebase branch), and the save pays today's renumber
   and dirty serialization (0.55 s) once per sheet per save instead of once per op. Recommended: (A);
   (B) is the fallback if M2's writer branch does not pass its oracle.
4. **Order with ADR-0032 G2 and G3.** (A) ★ M1 after G3, M2 any time, M3 after M1, M2 and G2 (§9).
   (B) M1 now, in parallel with G2 and G3 (M1 and G3 both change the narrowed rebuild; the second
   to land merges the first). Recommended: (A).
5. **Implementer.** (A) ★ a Claude (Opus) subagent per unit, as for ADR-0029 to ADR-0032 (M2
   changes the core writer and rebase; M3 the Journal's shadow). (B) Codex. Recommended: (A).

## Appendix A. Running the spike

```sh
cd spikes/xlsx-deferred-row-moves
tools/heavy.sh cargo run --release -- 100000 3   # rows, runs; from the repository root use ../../tools/heavy.sh
```

Section A uses `Workbook::from_bytes`, `Worksheet::insert_rows` / `delete_rows` and `to_bytes`;
section B parses the sheet with `XmlDocument::parse` and renumbers with `lens_mut_at::<sml::Row>`
/ `<sml::Cell>`, `preserve_attribute_spelling` and `set_attr`, as `GridPlan::renumber` does; section
C is plain vectors. S1 is `cargo test -p ooxml-xlsx --release --all-features --lib
journal::tests::measure::structural_ops_cost -- --ignored --nocapture` with the variables named
there.
