# ADR-0041 — Move a block of cells (`move_range`, ADR-0024 P6)

- Status: **Proposed** (2026-12-30, draft 1; Q1 is the owner's)
- Date: 2026-12-30
- Repository baseline: `3f7df7fd`
- Tracks [#876](https://github.com/cuzic/ooxml-rs/issues/876) (openpyxl compat M3, unit 8 "MR").
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (locality),
  [ADR-0003](0003-xlsx-phase1-formula-and-calc-state.md) (calc state, shared-formula hand-off),
  [ADR-0018](0018-xlsx-phase7-structural-edits.md) (the reference registry and the one-plan edit),
  [ADR-0024](0024-xlsx-edit-journal.md) (Part B **P6**, §5.6 ids of copies and cuts, §6 hints),
  [ADR-0039](0039-openpyxl-compatible-api.md) (§ "M3 scope" owner decision 1, decision 4 on conflicts,
  § 2 Cell proxies, M3 rows 4 and 5 that already name `move_range`).

## Context

ADR-0039 M3 ends with `ws.move_range(cell_range, rows=0, cols=0, translate=False)` (u20) and its owner
decision 1 asks for this ADR first: ADR-0024 lists "move or copy cells" as Part B P6, refused until "a new
ADR (reference semantics of a move)". Nothing on `main` moves cells: the sequential API has
`insert_rows`/`delete_rows` (ADR-0018 §3), `clear_range`, and per-feature set/remove calls, but no move.

What openpyxl 3.1.5 does (`worksheet/worksheet.py` L771–816):

1. `rows == cols == 0` returns at once.
2. It walks the source block in an order that never overwrites a cell it has not moved yet, and for each
   position calls `_get_cell` (which **creates** a missing cell) and re-keys the `Cell` object at
   `(row + rows, column + cols)`, replacing whatever was there. So the destination block becomes exactly
   the source block, cell by cell (an empty source cell empties its destination cell, style included), and
   every source position outside the destination is left with no cell.
3. Everything the `Cell` object carries moves with it: value, formula text, style, hyperlink, comment.
4. With `translate=True`, a moved formula (`data_type == "f"`) is rewritten by `Translator` with the
   offset: relative references shift, absolute ones stay (`formula/translate.py`); a reference pushed off
   the sheet raises `TranslatorError`. With `translate=False` the text is kept.
5. Nothing else changes: formulas outside the block, defined names, merged ranges, data validations,
   conditional formats, tables, images and row/column dimensions keep their text and ranges. A formula
   elsewhere that referred to a moved cell now refers to whatever is at the old position.

## Decision

### 1. The sequential op (Part A)

`Worksheet::move_range(&mut self, range: CellRange, rows: i32, cols: i32, translate: bool) -> Result<MoveReport>`,
one plan as ADR-0018 §2.1 (validate read-only; every refusal before any change; `Err ⇒ byte-identical`).
`rows == cols == 0` is a no-op that returns an empty report and changes nothing.

Let `S` be the source block and `D = S + (rows, cols)`.

**1.1 Cells.** The destination block becomes the source block: for each position `p` in `S`, the `<c>`
element at `p` (if any) is moved to `p + (rows, cols)` with its attributes and children kept byte for byte
except `@r` (and the formula text, 1.3); a destination cell whose source position has no `<c>` is removed.
Source positions outside `D` are left with no `<c>`. Rows are created or dropped as the cells require,
with the rules a cell write uses (`row/@spans` as ADR-0018 §3 renumbering does). Cell styles, inline and
shared strings (`sst` reference counts move, nothing is added), rich text, `cm`/`vm` attributes and cached
values travel with the element.

**1.2 What travels with a cell.** Hyperlinks whose `ref` is one cell in `S` move to the new cell; legacy
notes (comments part `ref` and the VML anchor's row and column) on a cell in `S` move likewise. A hyperlink
or note on a cell of `D` whose source cell has none is removed (as upstream, where the cell object is
replaced). Everything else stays where it is (5 above): merges, validations, conditional formats, tables,
drawings and images, sparklines, row/column dimensions, breaks, the autofilter, defined names.

**1.3 Formulas inside the block.** With `translate == false` a moved formula keeps its text. With
`translate == true` it is rewritten with the offset by the existing translator
(`formula::translate::translate`, used by `translate_shared_formula`): relative references move, absolute
ones stay. A translation that pushes a reference off the sheet refuses (`Error::MoveRefused`, reason
`OffSheet`). Q1 adds what happens to references **to** the moved cells.

**1.4 Refusals** (all in the validate step, `Err ⇒ byte-identical`):

| Case | Why |
|---|---|
| `D` not inside the sheet (`A1:XFD1048576`) | no position to move to |
| `S ∪ D` intersects a merged range | upstream moves the `MergedCell` placeholders but not the range, which leaves a merge whose anchor value is elsewhere; no lossless reading of that |
| `S ∪ D` intersects an array formula's or data table's `ref`, or a spill range | the group would be split |
| `S ∪ D` intersects a table (`ref` of any table part) | table header cells must equal the column names |
| a cell of `S ∪ D` has a threaded comment | the threaded comment's person and reply parts are not moved by this op |
| a hyperlink `ref` of more than one cell intersects `S ∪ D` | it would have to be split |
| a shared-formula group intersects `S ∪ D` and the hand-off (ADR-0003 §4.2, `edit.rs` L138) cannot expand it | as a write to a member would refuse |

A shared-formula group that intersects `S ∪ D` is first handed off as a write to its members would be
(ADR-0003 §4.2): its members in `S ∪ D` and the master, if in `S ∪ D`, get their own formulas.

**1.5 Calc state.** Every position of `S ∪ D` counts as written for ADR-0003 (moved formulas are formula
writes, emptied positions are clears): the cached values that ADR-0003 strips for a write are stripped,
and `calcChain.xml` is handled as for a write. The report lists the moved cells and, under Q1 (B), the
rewritten places.

### 2. Q1 — references to the moved cells (owner)

openpyxl leaves every reference to a moved cell pointing at the old position (5 above). ADR-0039
decision 4 says ooxml-rs semantics win where openpyxl "would leave references stale", and the layer
already rewrites references on `insert_*`/`delete_*` against upstream.

- **(A) As upstream.** Nothing outside the moved `<c>` elements and the items of 1.2 changes. Small:
  one worksheet part, plus the comments/VML parts and `sst` counts. u20 passes unchanged. A formula
  elsewhere that summed the moved block now sums empty cells.
- **(B) References follow the cells (Excel's cut and paste).** In addition to (A), every reference in a
  formula place of ADR-0018 §2.2's registry (cell formulas on every sheet, defined names, CF and DV
  formulas, chart and sparkline ranges, pivot cache sources) that lies **wholly inside `S`** is moved by
  the offset; a reference that lies wholly inside `D \ S` becomes `#REF!` (its cells were overwritten).
  A reference that only partly overlaps `S` or `D` is unchanged. CF/DV `sqref`, merges and tables stay
  as in (A). This reuses ADR-0018's one-plan rewrite with a block mapping in place of the row/column
  shift. Before acceptance a spike checks the partial-overlap and `#REF!` rules against Excel on the VM
  (the rules above are Excel's as we understand them, not yet measured). Every difference from upstream
  is a known difference of the openpyxl layer (the moved values match; formulas elsewhere differ).

**Recommendation: (B)**, because decision 4 already chose it for insert and delete, and because a
moved total that silently sums empty cells is the data-integrity failure ADR-0039 exists to avoid.
(A) is the choice if M3 should close sooner: (B) roughly doubles the unit (the block mapping in every
registry place and the Excel spike).

### 3. The Journal op (P6)

`OpKind::MoveRange { range: CellRange, rows: i32, cols: i32, translate: bool }` on `OpInput::sheet`,
public as `Journal::move_range(sheet, range, rows, cols, translate)` in `journal/public.rs`.

- **Class: epoch-closing** (ADR-0024 §4.1), as `Structural`, `Names` and `Table` are: a move rewrites
  cell content, hyperlinks and notes (barrier items) and, under (B), formulas anywhere, so no keyed or
  barrier op is reordered across it and R2 never restores a cell across it.
- **Replay** calls the sequential op of § 1 on the shadow; a refusal of the sequential op is the Journal's
  refusal (`Err ⇒ byte-identical`, the session stays usable).
- **Ids** (§5.6, "cut/paste = copy + clear at the source"): row and column ids do not change; the
  moved content is logged as new entries with the move's origin at `D`, the source positions as
  cleared.
- **Hints** (§6, the "copy cells/rows inside the session (P6)" row) apply to the cells of `D`; positions
  of `S \ D` have no cell and no hints.
- **Commit:** every position of `S ∪ D` is in the changed set (content and style marks), so the Commit's
  calc inputs see the move as writes (1.5).
- **Oracles:** P6 leaves Part B. Test oracle 1's generator draws `move_range` with blocks and offsets that
  hit each refusal of 1.4 and the overlap cases (`D` overlapping `S` in each direction); bisimulation
  (save, reopen, continue) and reach/coverage include it. These tests live in `crates/ooxml-xlsx-oracles`
  once ADR-0040 PR B has landed, else beside the other generated tests.

### 4. The openpyxl layer (ADR-0039 unit 8)

`Worksheet.move_range(cell_range, rows=0, cols=0, translate=False)`: `cell_range` is a range string or a
`CellRange`; anything else raises `ValueError` as upstream (L782). `rows == cols == 0` returns without a
native call. Otherwise one native call. On success the sheet's structure generation advances (§ 2: Cell
proxies made before become `StaleCell`; the prefetch, the rich-text record of row 4 and the live DVs of
row 5 are cleared/detached as those rows already say). A `TranslatorError`-shaped refusal (`OffSheet`)
raises `openpyxl.formula.translate.TranslatorError` if the layer exports it, else `ValueError`; the other
refusals raise `RefusedError`. Each refusal of 1.4 that upstream accepts, and under (B) the rewritten
references, are rows of § 10 / `known-differences.toml` with upstream's `file:line`.

### 5. Errors

`Error::MoveRefused { reason }` with `reason` one of `OutOfSheet`, `Merge`, `Array`, `Table`,
`ThreadedComment`, `MultiCellHyperlink`, `SharedFormula`, `OffSheet`, each carrying the first offending
range. The Python binding maps it to `RefusedError` kind `("move", reason)`.

## Test oracles

1. Sequential: a table of cases over `S`/`D` shapes (disjoint, overlapping up/down/left/right, `D ⊂ S`
   impossible since the offset is non-zero), each feature of 1.2 on a source cell, on a destination cell,
   and on both; every refusal of 1.4 byte-identical; locality (ADR-0001 T1/T1b): bytes outside the moved
   `<c>` elements, their `<row>` containers and the 1.2 items are unchanged (under (B), also outside the
   rewritten places).
2. Python layer: u20 passes; own cases (next free ids) for each refusal that upstream accepts, an
   overlap move, a moved hyperlink and note, `translate=True` with an absolute reference, and under (B) a
   formula outside the block.
3. Journal: § 3's generator, bisimulation and reach/coverage, with `OOXML_FULL_ORACLES=1` filtered by
   name as AGENTS.md says.
4. A hand mutation per new branch (the overlap walk order, the hyperlink move, each refusal).

## Delivery

1. This ADR (and, under (B), the Excel spike before acceptance).
2. Sequential op (§ 1, § 5) with tests 1 and 4.
3. Journal op (§ 3) with tests 3.
4. Layer (§ 4) with tests 2; scoreboard regenerated; M3's done-when (#876).

2–3 may be one PR; 4 follows 3.

## Alternatives considered

- **Compose the move in the layer from reads and writes.** Rejected: ADR-0023 §10 keeps logic out of the
  binding, a read-then-write loses what the public reads do not carry (`cm`, `vm`, phonetic runs, cached
  values), and it would be many native calls rather than one.
- **Move CF/DV ranges and merges with the cells (Excel moves cell formatting).** Not chosen: upstream
  keeps them, and ADR-0039 decision 4 is about references and data, not formatting ranges.
- **Make the move a barrier op.** Rejected: under (B) it rewrites formulas outside the block, and even
  under (A) it changes keyed cell content in bulk; epoch-closing is the class whose rules already cover
  that (§ 3).

## Open questions for the project owner

- **Q1** (§ 2): (A) as upstream, or (B) references to the moved cells follow. Recommended: (B).
