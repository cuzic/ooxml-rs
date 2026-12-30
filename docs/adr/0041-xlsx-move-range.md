# ADR-0041 — Move a block of cells (`move_range`, ADR-0024 P6)

- Status: **Proposed** (2026-12-30, draft 5 after `0041-opus-review-round4.md`; Q1 and Q2 are the owner's)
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
3. Everything the `Cell` object carries moves with it in memory: value, formula text, style, comment,
   hyperlink. In the saved file the comment is at the new cell, but the hyperlink is **not**:
   `Hyperlink.ref` is fixed when the link is assigned (`cell/cell.py` L243), so the link stays at the
   old position (the same effect as `insert_rows`, ADR-0039 § 10 case c82).
4. With `translate=True`, a moved formula (`data_type == "f"`) is rewritten by `Translator` with the
   offset: relative references shift, absolute ones stay (`formula/translate.py`); a reference pushed above
   row 1 or left of column A raises `TranslatorError` (one past the bottom or right edge is written as is,
   e.g. `A1048577`). With `translate=False` the text is kept. Cells moved before a failure stay moved
   (upstream is not atomic).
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
except `@r`, the formula text (1.3) and, on a formula cell, what ADR-0003 strips for a formula write (the cached `<v>` and `t`, 1.5); a destination cell whose
source position has no `<c>` is removed. Source positions outside `D` are left with no `<c>`. Rows are
created as the cells require, with the rules a cell write uses (`row/@spans` as ADR-0018 §3 renumbering
does); a `<row>` left with no cells is removed unless it carries attributes of its own (`ht`, `s`,
`customFormat`, `hidden`, `outlineLevel`, unknown ones), which stay. `dimension` follows the rule of a cell
write. Cell styles, inline strings, rich text, `cm`/`vm`, unknown attributes and children, and constant
values travel with the element. `sst/@count` falls by the `t="s"` cells of `D` that are overwritten;
`uniqueCount` and the table are unchanged. What travels is Q2's to confirm (§ 2.2).

**1.2 What travels with a cell.** Hyperlinks whose `ref` is one cell in `S` move to the new cell; legacy
notes (comments part `ref` and the VML anchor's row and column) on a cell in `S` move likewise. A hyperlink
or note on a cell of `D` whose source cell has none is removed (as upstream, where the cell object is
replaced). Moving the hyperlink differs from upstream's saved file (Context 3): a known difference (§ 4).
Everything else stays where it is (5 above): merges, validations, conditional formats (also x14), tables,
pivot table areas (accepted as a cell write over them is today), drawings and images, sparklines,
`singleXmlCell`s, RTD `tp/tr/@r`, `cellWatch`, `ignoredErrors`, `protectedRanges`, the sheet view
selection, row/column dimensions, breaks, the autofilter, defined names.

**1.3 Formulas inside the block.** With `translate == false` a moved formula keeps its text. With
`translate == true` it is rewritten with the offset by the existing translator
(`formula::translate::translate`, used by `translate_shared_formula`): relative references move, absolute
ones stay. A translation that fails refuses: a reference pushed off any edge of the sheet (`OffSheet`;
upstream accepts the bottom and right edges, a known difference), a formula the translator cannot lex
(`Lex`), a name that collides with a moved reference (`NameCollision`) (`formula/translate.rs` L12–17).
Q1 decides what happens to references **to** the moved cells.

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

The refusals every cell write and every ADR-0018 plan already make (ADR-0003 §3.3 iterative
calculation, a cell index missing `r`, a notes drawing that is not XML, `mc:AlternateContent` in
`sheetData`, ADR-0018 §2.4) are returned unchanged. Under Q1 (C), add: a reference outside the block that
meets `S ∪ D` (`Referenced`).

A shared-formula group that intersects `S ∪ D` is first handed off as a write to its members would be
(ADR-0003 §4.2): its members in `S ∪ D` and the master, if in `S ∪ D`, get their own formulas.

**1.5 Calc state.** Every position of `S ∪ D` that has a cell before or after counts as written for
ADR-0003 (moved formulas are formula writes, emptied positions are clears): the cached values that
ADR-0003 strips for a write are stripped (so dependents recalculate), and `calcChain.xml` is handled as
for a write. The report lists the moved cells and, under Q1 (B), the rewritten places.

### 2. Owner questions

#### 2.1 Q1 — references to the moved cells

openpyxl leaves every reference to a moved cell pointing at the old position (Context 5). ADR-0039
decision 4 says ooxml-rs semantics win where openpyxl "would leave references stale", and the layer
already rewrites references on `insert_*`/`delete_*` against upstream. "Reference" below means any
reference in a formula place of ADR-0018 §2.2's registry outside `S` (cell formulas on every sheet,
defined names, CF/DV and x14 formulas, chart and sparkline ranges, pivot cache sources, table column
formulas). § 2.1.1 defines, for (C), which places are scanned.

| | (A) as upstream | (B) references follow (Excel cut/paste) | (C) refuse if referenced |
|---|---|---|---|
| What happens | nothing outside the moved cells and 1.2 changes | references wholly inside `S` move by the offset; wholly inside `D \ S` become `#REF!`; partial overlaps unchanged | the move refuses (`Referenced`, `Err ⇒ byte-identical`) if a scanned reference (§ 2.1.1) meets `S ∪ D`, or a moved formula's reference would not follow its cell |
| References left stale | yes (dependents recalculate, 1.5, but read the old positions) | partial overlaps only | none among the Scan places; CF/DV references without `$` stay with their positions by design; `INDIRECT`/`OFFSET` text is not seen (Excel's cut does not follow it either) |
| u20 | passes | passes | passes: in the first move the formulas G4:H9 lie in `D \ S` (overwritten, not scanned) and G10:H10 (scanned) read A10:C10, outside `S ∪ D`; in the second move every formula is in `S`, and the moved-formula rule accepts `=B11+C11`, `=D11*2` |
| Work beyond (A) | — | a rewrite rule in a new "move" column for every registry row (`locations.rs` `LOCATIONS` and `EXTENSIONS`, ADR-0018 §2.2 requires one per operation); the order of `translate` and the rewrite inside `S`; the per-cell rule for range-applied relative references; an Excel spike for the partial-overlap and `#REF!` rules | the same "move" column with the classes of § 2.1.1; an intersection test over the lexer's reference tokens for formula places and over parsed ranges for range places; the moved-formula rule |
| Later change | (B) or (C) change accepted results | — | (B) can be added later and changes only moves (C) refuses, provided (B) keeps (C)'s moved-formula rule as its rule inside `S` and leaves CF/DV references without `$` with their positions |

##### 2.1.1 What (C) scans

Each row of ADR-0018 §2.2's registry (`locations.rs` `LOCATIONS`, `EXTENSIONS`) gets one class in a new
"move" column; the rows are named here so the ADR ↔ data test decides from this text. **Default: a row not
listed under Position or Refuse is Scan.**

- **Position** (belongs to the position, stays as § 1.2 says, not scanned): L1–L3 and L5 (moved or
  refused by § 1), L7–L13, L14 and L71 (hyperlink `location`: a navigation target, as ADR-0018 keeps it on
  copy), L15, L16, L18, L22–L26, L33, L34 (§ 1.5), L35, L36, L38 (tables are refused by 1.4), L39–L41
  (notes move by 1.2), L43 (refused by 1.4), L44, L45, L49, L51, L54, L57 (bound to a table), L60 (another
  workbook), L61, L62, L64 (names a table), L66–L69, L72–L74; and in L32 the built-in names
  `_xlnm.Print_Area`, `_xlnm.Print_Titles`, `_xlnm._FilterDatabase` (layout, not values).
- **Position, but `$` references scanned:** L17, L19, L20 (CF and DV formulas, also x14). A reference
  with a `$` on either axis (a dropdown source `$A$1:$A$10`, `$A1`) is scanned as below, taken at every
  cell of the `sqref` (its union). A reference with no `$` is **not** scanned: scanning it would refuse
  every move under a rule that reads its own cells (`A1>0` on `A1:J100`). This is a known limit of (C): a
  rule such as `=B1>0` on `A1:A10` reads `B` by position and, after `B1:B10` is moved, reads the emptied
  cells, as under (A).
- **Per attribute** in mixed rows (this takes precedence over the lists above and below): L21 data and date-axis `xm:f` are Scan, the host `xm:sqref` is
  Position; L27 `inputCells/@r` is Scan, `scenarios/@sqref` is Position; L30 `@linkedCell` and
  `@listFillRange` are Scan, the anchors (`Marker`) are Position; L6 `@r1`/`@r2` (a data table's input
  cells) are Scan, so moving an input cell or overwriting it refuses.
- **Refuse** when the part concerns the moved sheet (its content cannot be read as references): L31
  (already refused by ADR-0018 §2.4), L58 (revisions), L59 (ActiveX binaries), L65 (RTD topics).
- **Scan** (the default; named for clarity): L4 (cell formulas, except those in `S`, ruled below, and
  in `D \ S`, overwritten; a shared group's member is scanned with its own text, the master's translated
  to the member as `translate_shared_formula` does, or equivalently each master token swept over the
  group's `@ref`), L6 `@r1`/`@r2`, L21, L27–L30, L32 (user names and the other `_xlnm.*`: `Criteria`, `Extract`,
  `Consolidate_Area`), L37, L42, L46–L48, L50, L52 (a pivot table area meeting the block also refuses, as
  ADR-0018 G1 does when an edit crosses it), L53, L55, L56, L63, L70.

A Scan place is read with the formula lexer (the reference tokens it finds, not ADR-0003's precedents,
so `SUBTOTAL`, `XLOOKUP`, UDFs and `ca="1"` formulas are scanned like any other). A reference that meets
`S ∪ D` on the moved sheet refuses (`Referenced`, the place named). A whole-row or whole-column
reference meets the block if it covers any cell of it; a 3-D reference meets it if its sheet span
includes the moved sheet; a reference through a defined name is covered by scanning the name itself. A user name whose text holds
a **relative** reference to the moved sheet is read differently at each cell that uses it, so a move on
that sheet refuses if any Scan place (a cell formula, another name, a chart or CF/DV formula) names it
(`Referenced`, the name).
A Scan place the lexer cannot read, or an `ext` URI the registry does not know, refuses (fail-closed, as
ADR-0018's completeness scan). Text inside `INDIRECT`/`OFFSET` arguments is not a reference token and is
not seen (Excel's cut does not follow it either).

**Moved formulas.** For each reference of a moved formula, let `R0` be it in the original text and `R1`
in the text written at `D` (after `translate`, if asked). It is accepted if `R1` does not meet `S ∪ D`,
or if `R0` lies wholly inside `S` and `R1 = R0 + (rows, cols)` (it followed its cell). Otherwise the move
refuses (`Referenced`): `translate=False` with a reference to another moved cell (`B1: =A1`, move
`A1:B1` right: `D1: =A1` would read an emptied cell), or `translate=True` with an absolute reference into
`S`.

Expected refusals: a move of data that a formula, name or chart elsewhere reads is refused; that is
(C)'s point. No corpus count has been taken (the openpyxl corpus has one move, u20, which passes).

**Recommendation: (C).** It keeps decision 4's promise (no scanned reference is silently left pointing
at a moved or overwritten cell), matches upstream wherever it accepts, needs no Excel spike, and leaves
(B) open as a later change that only affects moves (C) refuses. (B) is the most useful but cannot be costed until its per-registry-row
rules are written; (A) is the smallest and accepts stale references.

#### 2.2 Q2 — what a moved cell keeps (ADR-0024 Q3)

ADR-0024 decided Q3 (A) (L3273–3301): its row "copy cells/rows inside the session (P6)" **drops** h1
(unknown attributes and extension children), h5 (notes, hyperlinks, DV/CF membership) and h6, and drops
h3 for formulas, because "a copy creates a new identity". §5.6 defines copies within or across sheets and
a cut **across** sheets as copy + clear; a move within a sheet has no row yet. § 1.1/1.2 keep everything
with the cell (upstream moves the comment too).

- **(A) Split the row** with an ADR-0024 post-acceptance note: "move within a sheet (ADR-0041): h1, h2,
  h4 keep; h3 drop for formulas, keep for constants; h5: notes and hyperlinks move with the cell (§ 1.2),
  DV/CF membership stays with the position; h6 drop (written as own formulas)", plus a §5.6 row "move
  within a sheet: as copy + clear at `S \ D`". For a formula cell "h3 drop" means what ADR-0003 strips
  for a formula write (the cached `<v>` and `t`); `cm`/`vm` stay (h1); a `cm` formula is an array and is
  refused anyway (1.4). Copies keep the current row.
- **(B) Apply the current row**: a move drops unknown attributes, notes and hyperlinks of the moved cells
  (data loss against upstream, which keeps the comment).

**Recommendation: (A)**: a move loses nothing the user did not overwrite, which is what a user of
`move_range` expects and what ADR-0001 asks. It does not contradict Q3's reason: a move does not
duplicate the hidden data (`S \ D` is emptied), so nothing leaks into a second identity.

### 3. The Journal op (P6)

`OpKind::MoveRange { range: CellRange, rows: i32, cols: i32, translate: bool }` on `OpInput::sheet`,
public as `Journal::move_range(sheet, range, rows, cols, translate)` in `journal/public.rs`.

- **Class.** Under Q1 (A) or (C): a **barrier op with targets** (ADR-0024 §4.1, as `merge_clearing`),
  the targets being the cells of `S ∪ D` that exist before or after, computed before the apply as
  `barrier_targets`' `MergeClearing` branch does (`journal/mod.rs` L1334); keyed entries never move past it
  (N7). R2's byte-identical restore covers the target cells only; the hyperlinks, comments and VML
  changes of 1.2 are not restored by R2. Under Q1 (B): an
  **epoch-closing** op (ADR-0031 §2.2, as `Structural`, `Names` and `Table`), because it rewrites formulas
  anywhere in the workbook.
- **Replay** calls the sequential op of § 1 on the shadow; a refusal of the sequential op is the Journal's
  refusal (`Err ⇒ byte-identical`, the session stays usable).
- **Ids** (the new §5.6 row of Q2 (A)): row and column ids do not change; the
  moved content is logged as new entries with the move's origin at `D`, the source positions as
  cleared. Echoes (§6.1) of cells of `S ∪ D` end at the move; moved content carries none.
- **Hints:** the cells of `D` follow Q2's answer (under (A), the new "move within a sheet" row of
  ADR-0024 Q3); positions of `S \ D` have no cell and no hints.
- **Commit:** the positions of `S ∪ D` that have a cell before or after (not every position: a
  full-column move must not take a million snapshots) are in the changed set with content and style
  marks, so the Commit's calc inputs see the move as writes (1.5).
- **Scope of P6:** only the within-sheet move leaves Part B; copying cells or rows and cut/paste across
  sheets stay in Part B (an ADR-0024 note on the P6 row says so).
- **Oracles:** Test oracle 1's generator draws `move_range` with blocks and offsets that
  hit each refusal of 1.4 and the overlap cases (`D` overlapping `S` in each direction); bisimulation
  (save, reopen, continue) and reach/coverage include it. These tests live in `crates/ooxml-xlsx-oracles`
  once ADR-0040 PR B has landed, else beside the other generated tests.

### 4. The openpyxl layer (ADR-0039 unit 8)

`Worksheet.move_range(cell_range, rows=0, cols=0, translate=False)`: `cell_range` is a range string or a
`CellRange`; anything else raises `ValueError` as upstream (L782). `rows == cols == 0` returns without a
native call. Otherwise one native call. On success the sheet's structure generation advances (§ 2: Cell
proxies made before become `StaleCell`; the prefetch, the rich-text record of row 4 and the live DVs of
row 5 are cleared/detached as those rows already say). A refusal for `OffSheet` above or left
raises the layer's `ooxml_rs.openpyxl.formula.translate.TranslatorError` (as upstream); the other
refusals raise `RefusedError`. Rows of § 10 / `known-differences.toml` with upstream's `file:line`: the
moved hyperlink (Context 3, `cell/cell.py` L243), the bottom/right `OffSheet` refusal, atomicity (upstream
keeps a partial move), each refusal of 1.4 that upstream accepts, and under Q1 (B) the rewritten
references. The same PR updates ADR-0039's `move_range` row (§ 7 L459), the compat doc's u20 row and
u20's `KNOWN_UNSUPPORTED`.

### 5. Errors

`Error::MoveRefused { reason }` with `reason` one of `OutOfSheet`, `Merge`, `Array`, `Table`,
`ThreadedComment`, `MultiCellHyperlink`, `SharedFormula`, `OffSheet`, `Lex`, `NameCollision` and, under
Q1 (C), `Referenced`, each carrying the first offending range or formula place. The errors of
1.4's last paragraph pass through unchanged. The Python binding maps it to `RefusedError` kind `("move", reason)`.

## Test oracles

1. Sequential, against an independent model: random `S`, offsets and contents (disjoint, overlapping
   in each direction, diagonal), compared with a plain grid model (position → value, formula, `s`, note,
   hyperlink) built in the test; `translate=True` formulas are also compared with openpyxl's
   `Translator` in the Python tests. Plus a table of cases over `S`/`D` shapes (disjoint, overlapping up/down/left/right, `D ⊂ S`
   impossible since the offset is non-zero), each feature of 1.2 on a source cell, on a destination cell,
   and on both; every refusal of 1.4 byte-identical; locality (ADR-0001 T1/T1b): bytes outside the moved
   `<c>` elements, their `<row>` containers and the 1.2 items are unchanged (under (B), also outside the
   rewritten places).
2. Python layer: u20 passes; own cases (next free ids) for each refusal that upstream accepts, an
   overlap move, a moved hyperlink and note, `translate=True` with an absolute reference, a formula outside the
   block (refused under (C), rewritten under (B)); under (C) also a shared-formula member that alone reads
   the source block, and a relative defined name in use, each refused byte-identical.
3. Journal: § 3's generator, bisimulation and reach/coverage, with `OOXML_FULL_ORACLES=1` filtered by
   name as AGENTS.md says.
4. A hand mutation per new branch (the overlap walk order, the hyperlink move, each refusal).

## Delivery

1. This ADR with the owner's Q1 and Q2 (under Q1 (B), the Excel spike before acceptance), and the
   ADR-0024 notes (Q3 row, P6 scope).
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
- **Always epoch-closing.** Not chosen for Q1 (A)/(C): nothing outside `S ∪ D` changes, so a barrier op
  with targets keeps R2's byte-identical restore, as `merge_clearing` does.

## Open questions for the project owner

- **Q1** (§ 2.1): (A) as upstream, (B) references follow, or (C) refuse when referenced. Recommended: (C).
- **Q2** (§ 2.2): (A) a move keeps what travels with the cell (an ADR-0024 Q3 note), or (B) apply the
  current copy row. Recommended: (A).
