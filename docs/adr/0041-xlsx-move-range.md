# ADR-0041 — Move a block of cells (`move_range`, ADR-0024 P6)

- Status: **Accepted** (2026-12-30; owner answers of 2026-12-30, Q1 = (B) and Q2 = (A); Excel spike § 2.6; Opus review converged in `0041-opus-review-round8.md`)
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
write. Cell styles, inline strings, rich text, unknown attributes and children, and constant
values travel with the element. `sst/@count` falls by the `t="s"` cells of `D` that are overwritten;
`uniqueCount` and the table are unchanged. What travels is Q2 (A)'s (§ 6).

**1.2 What travels with a cell.** Hyperlinks whose `ref` is one cell in `S` move to the new cell; legacy
notes (comments part `ref` and the VML anchor's row and column) on a cell in `S` move likewise. A hyperlink
or note on a cell of `D` whose source cell has none is removed (as upstream, where the cell object is
replaced). Moving the hyperlink differs from upstream's saved file (Context 3): a known difference (§ 4).
Everything else stays where it is (5 above): merges, validations, conditional formats (also x14), tables,
pivot table areas (accepted as a cell write over them is today), drawings and images, sparklines,
`singleXmlCell`s, `cellWatch`, `ignoredErrors`, `protectedRanges`, the sheet view selection, row/column
dimensions, breaks, the autofilter. References to the moved cells, wherever they are, are § 2's.

**1.3 Formulas inside the block.** A moved formula is rewritten by § 2.3: with `translate == false`
as Excel's cut does (references follow the cells they name); with `translate == true` references into
`S` follow and the others are translated as openpyxl's `Translator` does.

**1.4 Refusals** (all in the validate step, `Err ⇒ byte-identical`):

| Case | Why |
|---|---|
| `D` not inside the sheet (`A1:XFD1048576`) | no position to move to |
| `S ∪ D` intersects a merged range | upstream moves the `MergedCell` placeholders but not the range, which leaves a merge whose anchor value is elsewhere; no lossless reading of that |
| `S ∪ D` intersects an array formula's or data table's `ref`, or a spill range | the group would be split |
| `S ∪ D` intersects a table (`ref` of any table part) | table header cells must equal the column names |
| `S ∪ D` intersects a pivot table's `location/@ref` | as ADR-0018 G1 refuses an edit that crosses a pivot table (L52) |
| a cell of `S ∪ D` has `vm` (a rich value) | as a write to it (ADR-0003 `RichValueCell`) |
| a cell of `S ∪ D` has a threaded comment | the threaded comment's person and reply parts are not moved by this op |
| a hyperlink `ref` of more than one cell intersects `S ∪ D` | it would have to be split |
| a shared-formula group intersects `S ∪ D` and the hand-off (ADR-0003 §4.2, `edit.rs` L138) cannot expand it | as a write to a member would refuse |
| a reference in a rewritten place is **partial with an edge inside** (§ 2.1 rule E) or under **implicit intersection** (rule I) | Excel rewrites such a reference by rules we do not reproduce (§ 2.6) |
| a range or cell attribute (rule R-attr of § 2.2) would become `#REF!` | the attribute cannot hold `#REF!` |
| a place of § 2.2 marked XX holds content on the moved sheet, or a place marked X would change | as ADR-0018 G1 |
| a rewritten formula (any `translate`) that the lexer cannot read (`Lex`); `translate == true` and a translated reference leaves the sheet (`OffSheet`), or the translator meets `NameCollision` (`formula/translate.rs` L12–17) | upstream raises `TranslatorError` above and left, and writes `A1048577` below and right: a known difference |

The refusals every cell write and every ADR-0018 plan already make (ADR-0003 §3.3 iterative
calculation, a cell index missing `r`, a notes drawing that is not XML, `mc:AlternateContent` in
`sheetData`, the completeness scan and the unknown `ext` URIs of ADR-0018 §2.2, ADR-0018 §2.4) are
returned unchanged.

A shared-formula group that intersects `S ∪ D` is first handed off as a write to its members would be
(ADR-0003 §4.2): its members in `S ∪ D` and the master, if in `S ∪ D`, get their own formulas.

**1.5 Calc state.** Every position of `S ∪ D` that has a cell before or after counts as written for
ADR-0003 (moved formulas are formula writes, emptied positions are clears). Formulas outside the block
follow ADR-0018 §3.7's one rule with "the moved sheet" for "the edited sheet": every formula whose
references touch the moved sheet (directly, through a name, through a table, or position-dependent) and
its dependents lose their cached values, and `fullCalcOnLoad` is set; `calcChain.xml` is removed. A
move that rewrites nothing outside `S ∪ D` and whose sheet no formula reads strips only the block.
The report lists the moved cells and the rewritten places.

### 2. References (Q1 = (B): references follow the move)

Owner decision 2026-12-30: references to the moved cells follow them, as Excel's cut and paste does.
openpyxl rewrites nothing (Context 5); the difference is a row of § 4. The rules below were taken from
Excel (M365, `Range.Cut Destination`) by the spike of § 2.6, and every rule this op accepts matches
Excel on every spike case it covers. Where Excel's behaviour is irregular, the op refuses rather than
write a text Excel would not.

#### 2.1 One reference

A reference `R` (a cell or a rectangle, on the moved sheet) in a rewritten place, with
`off = (rows, cols)`:

| Rule | When | Result | Excel (§ 2.6) |
|---|---|---|---|
| **F** follow | `R ⊆ S` (and rule I does not apply) | `R + off`, `$` marks kept | 217 / 217 random; c1 (E1–E3, E5), c2, c7, c11, c12, c18 `INDEX`, c22 |
| **X** overwritten | `R ⊆ D` and `R ∩ S = ∅` (and rule I does not apply) | `#REF!`; a sheet-prefixed reference keeps its prefix (`S!#REF!`, in names and in formulas on other sheets) | 133 / 133; c4, c5, c6, c8, c23 |
| **U** unchanged | `R ∩ (S ∪ D) = ∅`, or none of `R`'s four edge lines lies wholly in `S ∪ D` | `R` | 5949 / 5949 disjoint; 7791 / 7791 partial without an edge inside |
| **E** refuse | otherwise: `R` meets `S ∪ D`, is neither F nor X, and its top row, bottom row, left column or right column (each across all of `R`) lies wholly in `S ∪ D` | `MoveRefused { reason: PartialReference }` | Excel changed 1016 of these 2710 and kept 1694, by rules that also depend on the direction of the move (c3, c4 `H7`) |

An edge line is the set of cells of `R` in its first row, last row, first column or last column. A
single cell is F, X or U. A **whole-row or whole-column reference** (`A:A`, `2:4`, and `A1:A1048576`,
which Excel writes as `A:A`) takes the same rules, except that its **short edges at the sheet's border**
(row 1 and row 1048576 of a column reference, column A and XFD of a row reference) are not edge lines
for E. So `SUM(A:A)` with `A1:A3 → C1` is U (c24; Excel kept all 181 references of the whole-row/column
spike that the plain rule would class E, `fit3.py`), while a move of whole columns or rows meets their
long edges: `A:A → C:C` gives `SUM(C:C)` → `#REF!` (X), `SUM(A:A)` → `SUM(C:C)` (F), and `SUM(A:C)`,
`SUM(C:D)`, `SUM(B:C)`, `SUM(A:B)` refuse (E; Excel trims some, c25–c27).

**I — implicit intersection (refuse).** In a cell formula that is not an array formula (no
`t="array"`, no `cm`), and in a CF or DV formula other than a list validation's source, a multi-cell
reference that meets `S ∪ D` and is not a whole argument at one of these **verified range
parameters** refuses (`ImplicitIntersection`): `SUM` (any argument), `SUMPRODUCT` (any), `INDEX` (1st),
`MATCH` (2nd), `VLOOKUP` (2nd), `ROWS` (1st). Excel evaluates such a reference by implicit
intersection (its `Formula2` shows `@A1:B1`) and rewrites it only in some cases: `=A1:B1` in E4 stays
while `=A1:A2` in E2 becomes `=C5:C6` (c1, c18), and `=ABS(A1:A2)` in E8 stays (c22). A function or
parameter is added to the list only after a spike; adding one changes only refused moves. Defined
names, chart and other R-f places outside cells are reference contexts and do not take rule I
(c8 `nmA`, c12). Rule E covers the cases where Excel extends or shrinks a range whose end moved
(`SUM(A1:A10)`, `A10 → A12` gives `SUM(A1:A12)` in Excel) and where it trims an edge it overwrote
(`SUM(F6:G6)` gives `SUM(G6:G6)`): a later ADR can accept them with Excel's rule, which changes only
refused moves.

Out of the rule: a **3-D** reference (`S:U!A1`) is left unchanged, as Excel does (c7); a reference into
another workbook (L60) is K; text inside `INDIRECT`/`OFFSET` arguments is not a reference token
(Excel does not follow it either).

#### 2.2 Places: the "move" column of ADR-0018 §2.2

ADR-0018 §2.2 requires one rule per registry row and operation. The move column (`LOCATIONS` and
`EXTENSIONS` in `locations.rs`, and the ADR ↔ data test) holds one of:

- **R-f**: a formula place. Every reference token that names the moved sheet (sheet-prefixed in any
  part, or unprefixed in a place the moved sheet owns) takes § 2.1. Scope `any`.
- **R-a**: the same, anchored: a formula stored relative to a range's first cell (CF, DV, table
  column formulas) is rewritten **as text, once**, relative to that anchor, as Excel does: `=A1>0` on
  `H1:H10` becomes `=C1>0` when only `A1` moves to `C1` (c9b, c9c, c9d, c10). There is no per-cell rule:
  the cells of the range after the first read the shifted positions, as in Excel (c9b, c9c: `A1:A5`
  or only `A1` moved, and the rule on `H1:H10` reads column C everywhere).
- **R-n**: a defined name: as R-f, but a reference that is relative on either axis of either endpoint
  (`=S!B2`, `=S!$A1`, `=S!A$1:B$2`, `=S!$A$1:B2`) is left unchanged, as Excel does (c8, c14, c16). A cell
  that reads a moved cell through such a name keeps reading the old position, as in Excel (the name's
  text is Excel's, c28; the cell's reading is the name's). The built-in names follow R-n
  (Excel moves `Print_Area` with the block, c16, c17) except `_xlnm._FilterDatabase`, which stays with
  the autofilter (P).
- **R-attr**: a range or cell attribute: F gives `R + off`; X refuses (the attribute cannot hold
  `#REF!`); E refuses; U keeps it.
- **C**: moves with the cell (§ 1.1, § 1.2, § 6).
- **P**: belongs to the position and stays.
- **X** / **XX** / **K** / **–**: as ADR-0018 §2.2 (refuse when the place would change; refuse when
  present on the moved sheet; kept, a known non-reference; no position on the sheet).

| # | Move | Note |
|---|---|---|
| L1 | C | rows created or removed as the cells require (§ 1.1) |
| L2 | C | `spans` as a cell write sets it |
| L3 | C | |
| L4 | R-f | in `S`: § 2.3; in `D \ S`: overwritten; shared groups: § 2.4 |
| L5 | P (shared `ref` by § 2.4) | array and data-table `ref` meeting `S ∪ D` refuse (§ 1.4) |
| L6 | R-attr | a data table's input cell that moves follows it; one overwritten refuses |
| L7 | C | as a cell write |
| L8–L11 | P | |
| L12 | P | meeting `S ∪ D` refuses (§ 1.4) |
| L13 | C | single-cell `ref` in `S` moves (§ 1.2); multi-cell meeting `S ∪ D` refuses |
| L14 | P | Excel keeps a hyperlink's `SubAddress` (c16) |
| L15, L16 | P | |
| L17 | R-a | |
| L18 | P | |
| L19 | R-a | |
| L20 | `xm:sqref` P; `xm:f` R-a | |
| L21 | `xm:f` (data, date axis) R-f; host `xm:sqref` P | |
| L22–L26 | P | |
| L27–L29 | XX | as G1 (0–1 in the corpus) |
| L30 | anchors P; `@linkedCell`, `@listFillRange` X | a control or OLE object elsewhere does not block a move; one whose linked cell or list would change refuses |
| L31 | XX | as ADR-0018 §2.4 |
| L32 | R-n | |
| L33 | – | |
| L34 | – | part removed (§ 1.5) |
| L35, L36 | P | tables meeting `S ∪ D` refuse (§ 1.4) |
| L37 | R-a | anchored at the first data row |
| L38 | – | |
| L39–L41 | C | notes move with the cell (§ 1.2) |
| L42 | R-f | |
| L43 | P | threaded comments meeting `S ∪ D` refuse (§ 1.4) |
| L44 | P | |
| L45 | P | |
| L46, L47 | R-f | chart series follow (c12) |
| L48 | X | as every other operation: no `cx:f` rewriter |
| L49 | K | |
| L50 | R-attr | |
| L51 | – | |
| L52 | P | meeting `S ∪ D` refuses (§ 1.4) |
| L53 | R-attr | |
| L54 | P | |
| L55, L56 | R-f | |
| L57 | P | bound to a table, which cannot meet `S ∪ D` |
| L58, L59 | XX | as G1 |
| L60 | K | |
| L61 | – | a `vm` cell or `cm` formula in `S ∪ D` refuses (§ 1.4) |
| L62 | P | |
| L63 | X | as G1 |
| L64 | – | |
| L65 | XX | as G1 |
| L66–L69 | P | |
| L70 | R-f | |
| L71 | P | as L14 |
| L72 | – | positions are L50, L53, L28 |
| L73 | K | |
| L74 | P | |

The completeness scan and the extension table of ADR-0018 §2.2 run for this operation as for G1; a
sheet-prefix hit outside a dispatched place refuses (`UnrewritableReference`).

#### 2.3 Moved formulas and `translate`

For each reference `R0` of a formula moved from `S` to `D`:

- `translate == false` (Excel's cut): `R0` takes § 2.1 like any other reference. `B1: =A1` moved
  with `A1` gives `=A5` at its new place; a reference outside `S ∪ D` is unchanged; one into `D \ S`
  becomes `#REF!` (c6: `A1: =F5+E5+$B$1+B1+A2`, `A1:C1 → D5`, gives `=#REF!+#REF!+$E$5+E5+A2`).
- `translate == true` (openpyxl's copy-like shift): first, if `R0 ⊆ S` it follows (`R0 + off`,
  absolute or not), as under `false`; otherwise it is translated as `Translator` does (relative parts
  shift, `$` parts stay). If translation leaves `R0`'s text unchanged (all its moving axes are
  absolute), `R0` then takes § 2.1 (so an absolute reference into `D \ S` becomes `#REF!`, and a partial
  one with an edge inside refuses). A changed text is taken as written.

So **the rewrite of `S` comes before `translate`**: a reference to a moved cell always ends at that
cell. Upstream's `translate=True` leaves an absolute reference into `S` at the emptied position: a
known difference (§ 4).

#### 2.4 Shared formulas outside the block

A member's own formula is the master's text translated to it (ADR-0003 §4.2), so a move can change one
member and not its neighbour (c13: `=A1` filled down `C1:C5`, `A1:A3 → F1` gives `=F1`, `=F2`, `=F3`,
`=A4`, `=A5`). ADR-0018 §3.3.2 applies unchanged with § 2.1 as the rewrite: each member's own formula is
rewritten, the master's text is rewritten, a member stays in the group iff the new master text
translated to it equals its rewritten formula, else it gets its own `f`; the master's `ref` becomes
the bounding rectangle of the remaining members.

#### 2.5 Calc and the Journal under (B)

The op rewrites places anywhere in the workbook, so in the Journal it is epoch-closing (§ 3), and its
calc invalidation is ADR-0018 §3.7's (§ 1.5).

#### 2.6 The Excel spike

`spikes/adr-0041/` (Excel M365 on the project's Windows VM, COM `Range.Cut(Destination)`):

- `mvspike.ps1`, `mvspike3.ps1` to `mvspike7.ps1`: named cases c1–c24 (cell formulas, other sheets,
  3-D, names, CF, DV, chart series, whole columns and rows, mixed `$`, `Print_Area`, hyperlinks,
  implicit intersection, `#REF!` across sheets); results in `*.out`.
- `gen3.py`, `mvspike3r.ps1`, `fit3.py`: 120 random moves × 28 whole-row and whole-column references
  (`cases3.txt`, `out3.txt`): U (1490) and the short-edge exception (181) match Excel; the blocks are
  small, so this spike has no F or X; whole-column and whole-row moves are c11, c25–c27.
- `mvspike8.ps1`: c25–c27 (whole-column and whole-row moves), c28 (a relative name `RC[-5]` whose
  using cell reads a moved cell: Excel keeps the name's text).
- `gen.py`, `mvspike2.ps1`, `fit.py`, `fit2.py`: 240 random moves on a 12 × 12 grid (blocks up to 3 × 3,
  offsets up to 4 rows and 3 columns, a third of them diagonal), 70 random range references each
  (16,800 references; `cases.txt`, `out2.txt`). `fit2.py` checks rules F, X and U against every
  reference: no mismatch. The references classed E are 2710; Excel changed 1016 of them.

The spike's references are the test vectors of Delivery 2 (Test oracle 1).

### 3. The Journal op (P6)

`OpKind::MoveRange { range: CellRange, rows: i32, cols: i32, translate: bool }` on `OpInput::sheet`,
public as `Journal::move_range(sheet, range, rows, cols, translate)` in `journal/public.rs`.

- **Class:** an **epoch-closing** op (ADR-0031 §2.2, as `Structural`, `Names` and `Table`), because it
  rewrites formulas, names, charts and other places anywhere in the workbook (§ 2).
- **Replay** calls the sequential op of § 1 on the shadow; a refusal of the sequential op is the Journal's
  refusal (`Err ⇒ byte-identical`, the session stays usable).
- **Ids** (the new ADR-0024 §5.6 row of § 6): row and column ids do not change; the
  moved content is logged as new entries with the move's origin at `D`, the source positions as
  cleared. Echoes (§6.1) of cells of `S ∪ D` end at the move; moved content carries none.
- **Hints:** the cells of `D` follow the new "move within a sheet" row of ADR-0024 Q3 (§ 6); positions
  of `S \ D` have no cell and no hints.
- **Commit:** the positions of `S ∪ D` that have a cell before or after (not every position: a
  full-column move must not take a million snapshots), and every cell whose formula § 2 rewrote, are in
  the changed set with content and style marks, so the Commit's calc inputs see them as writes (§ 1.5).
- **Scope of P6:** only the within-sheet move leaves Part B; copying cells or rows and cut/paste across
  sheets stay in Part B (the ADR-0024 note says so).
- **Oracles:** Test oracle 1's generator draws `move_range` with blocks and offsets that
  hit each refusal of 1.4 and the overlap cases (`D` overlapping `S` in each direction), and with formulas
  elsewhere that reference the block (F, X, U and E references, shared groups, names, CF/DV formulas);
  bisimulation (save, reopen, continue) and reach/coverage include it. These tests live in
  `crates/ooxml-xlsx-oracles` (ADR-0040 PR B, #900), filtered by name with `OOXML_FULL_ORACLES=1` as
  AGENTS.md says (`-p ooxml-xlsx-oracles journal::…`).

### 4. The openpyxl layer (ADR-0039 unit 8)

`Worksheet.move_range(cell_range, rows=0, cols=0, translate=False)`: `cell_range` is a range string or a
`CellRange`; anything else raises `ValueError` as upstream (L782). `rows == cols == 0` returns without a
native call. Otherwise one native call. On success the sheet's structure generation advances (ADR-0039
§ 2: Cell proxies made before become `StaleCell`; the prefetch, the rich-text record of row 4 and the
live DVs of row 5 are cleared/detached as those rows already say). Because § 2 may rewrite formulas on
other sheets and names, every sheet's prefetch is cleared, not only this sheet's. A refusal for
`OffSheet` above or left raises the layer's `ooxml_rs.openpyxl.formula.translate.TranslatorError` (as
upstream); the other refusals raise `RefusedError`. Rows of ADR-0039 § 10 / `known-differences.toml`
with upstream's `file:line`: references to the moved cells follow them (upstream rewrites nothing,
`worksheet/worksheet.py` L771–816); `translate=True` with an absolute reference into `S` follows the
cell (upstream keeps it, `formula/translate.py`); the moved hyperlink (Context 3, `cell/cell.py` L243);
the bottom/right `OffSheet` refusal; atomicity (upstream keeps a partial move); each refusal of 1.4 that
upstream accepts. The same PR updates ADR-0039's `move_range` row (§ 7 L459), the compat doc's u20 row
and u20's `KNOWN_UNSUPPORTED`.

### 5. Errors

`Error::MoveRefused { reason }` with `reason` one of `OutOfSheet`, `Merge`, `Array`, `Table`, `Pivot`,
`RichValue`, `ThreadedComment`, `MultiCellHyperlink`, `SharedFormula`, `PartialReference`,
`ImplicitIntersection`, `AttributeRef`,
`OffSheet`, `Lex`, `NameCollision`, each carrying the first offending range or place (for
`PartialReference`, `ImplicitIntersection` and `AttributeRef`: the registry row, the part and the reference). The errors of
1.4's last paragraphs (including ADR-0018's `UnrewritableReference` and X/XX refusals) pass through
unchanged. The Python binding maps it to `RefusedError` kind `("move", reason)`.

### 6. What a moved cell keeps (Q2 = (A), ADR-0024 Q3)

Owner decision 2026-12-30: (A). ADR-0024 decided Q3 (A) (L3273–3301): its row "copy cells/rows inside
the session (P6)" **drops** h1 (unknown attributes and extension children), h5 (notes, hyperlinks, DV/CF
membership) and h6, and drops h3 for formulas, because "a copy creates a new identity". A move does not
duplicate the hidden data (`S \ D` is emptied), so nothing leaks into a second identity, and § 1.1/1.2
keep everything with the cell. ADR-0024 gets a post-acceptance note (in this PR):

- a Q3 row "move within a sheet (ADR-0041)": h1, h2, h4 keep; h3 drop for formulas (what ADR-0003
  strips for a formula write: the cached `<v>` and `t`), keep for constants; h5: notes and hyperlinks
  move with the cell, DV/CF membership stays with the position; h6 drop (written as own formulas).
  `cm`/`vm` (h3 in Q3) do not arise: a `vm` cell and a `cm` (array) formula in `S ∪ D` refuse (1.4);
- a §5.6 row "move within a sheet: as copy + clear at `S \ D`, ids of rows and columns unchanged";
- on the P6 row: only the within-sheet move leaves Part B.

Copies keep the current Q3 row.

## Test oracles

1. Sequential, against an independent model: random `S`, offsets and contents (disjoint, overlapping
   in each direction, diagonal), compared with a plain grid model (position → value, formula, `s`, note,
   hyperlink) built in the test, with references elsewhere rewritten by § 2.1 written independently in
   the test; **the spike's 16,800 references** (`spikes/adr-0041/cases.txt`, `out2.txt`) as a table:
   every F, X and U reference gives Excel's text, every E reference refuses `PartialReference`
   byte-identical; the spike's 3,360 whole-row/column references likewise; the named cases c1–c28 as
   unit tests (c1 E4, c18 and c22's `@` cases refuse `ImplicitIntersection`; c11b E2 and the ten E
   references of c25–c27 refuse `PartialReference`). `translate=True` formulas are also compared
   with openpyxl's `Translator` in the Python tests where § 2.3 agrees with it. Plus a table of cases
   over `S`/`D` shapes, each feature of 1.2 on a source cell, on a destination cell, and on both; each
   registry row of § 2.2 with R-f, R-a, R-n or R-attr has a case; every refusal of 1.4 byte-identical;
   locality (ADR-0001 T1/T1b): bytes outside the moved `<c>` elements, their `<row>` containers, the 1.2
   items and the rewritten places are unchanged.
2. Python layer: u20 passes; own cases (next free ids, c114 on) for each refusal that upstream accepts,
   an overlap move, a moved hyperlink and note, `translate=True` with an absolute reference into `S`, a
   formula and a name on another sheet that follow the block, a `#REF!` from an overwritten cell.
3. Journal: § 3's generator, bisimulation and reach/coverage, with `OOXML_FULL_ORACLES=1` filtered by
   name as AGENTS.md says.
4. A hand mutation per new branch (the overlap walk order, the hyperlink move, rules F, X, E and I, the
   whole-row/column exception, the
   rewrite-before-translate order, the relative-name exception, each refusal).

## Delivery

1. This ADR (owner's Q1 and Q2, the Excel spike), the ADR-0024 note (§ 6).
2. Sequential op (§ 1, § 2, § 5) with the move column in `locations.rs` and tests 1 and 4.
3. Journal op (§ 3) with tests 3.
4. Layer (§ 4) with tests 2; scoreboard regenerated; M3's done-when (#876).

2–3 may be one PR; 4 follows 3.

## Alternatives considered

- **Compose the move in the layer from reads and writes.** Rejected: ADR-0023 §10 keeps logic out of the
  binding, a read-then-write loses what the public reads do not carry (`cm`, `vm`, phonetic runs, cached
  values), and it would be many native calls rather than one.
- **Move CF/DV ranges and merges with the cells (Excel moves cell formatting).** Not chosen: upstream
  keeps them, and ADR-0039 decision 4 is about references and data, not formatting ranges.
- **Q1 (A) references stay, (C) refuse when referenced** (drafts 1–5). The owner chose (B) on
  2026-12-30. Under (A) or (C) the Journal op could have been a barrier op with targets; under (B) it is
  epoch-closing (§ 3).
- **Reproduce Excel's partial-overlap rewrites (rule E).** Not now: the spike shows them to depend on
  the direction of the move and on which edge is overwritten (diagonal moves give shapes such as
  `C4:C9 → D8:D10`), and 16,800 references are not enough to pin them down. Refusing them is
  fail-closed and leaves them open: accepting them later changes only refused moves.
- **Rewrite CF/DV formulas per cell.** Not chosen: Excel rewrites the stored text once at its anchor
  (c9), and a per-cell rewrite would need the range to be split.

## Owner decisions

- **Q1** (2026-12-30): **(B)** references follow the move as in Excel's cut and paste (the draft
  recommended (C), refuse when referenced). The partial-overlap and `#REF!` rules were then settled by
  the Excel spike (§ 2.6).
- **Q2** (2026-12-30): **(A)** a move keeps what travels with the cell; ADR-0024 Q3 gets a note (§ 6).

## Post-acceptance note: Delivery 2 (sequential `move_range`)

- New public API: `Worksheet::move_range(range, rows, cols, translate) -> Result<MoveReport>`, `MoveReport`,
  `Error::MoveRefused { reason: MoveReason }` (the § 5 reasons, each with the first offending range or place).
- `OPERATION_RULES` (`locations.rs`) has the "move" column; `the_move_column_matches_adr_0041` checks it against the table above.
- Choices where this ADR is silent: rule I also applies to table column formulas (L37); a sheet with a query table is refused as `Table`;
  an unprefixed reference in a defined name is refused as `UnrewritableReference` (as ADR-0018); `_xlnm._FilterDatabase` is skipped;
  note anchors shift by the move offset; ActiveX parts refuse as `BinaryReferencesPossible`.
- A note whose VML anchor would go below zero when the offset is added (Excel's default anchor of a note on A2 has TopRow 0, so moving it to A1) is refused as `StructureBlocked` (`note anchor`); it is not clamped.
- § 1.1's "`row/@spans` as ADR-0018 §3 renumbering does" is read as the registry row L2's rule, "as a cell write sets it": a move does not touch `spans`.
- L63 (`webPublishObjects`, X) is not evaluated, as in the G1 row and column edits; only `copy_sheet` checks it.
- Review round 1: cells arriving in a row with non-`c` children are written before the first of them (CT_Row is `c*, extLst?`).

## Post-acceptance note: Delivery 3 (the Journal op)

- New public API: `Journal::move_range(sheet, range, rows, cols, translate) -> Result<()>` (0-based `range`; the sequential report is not returned), `OpKind::MoveRange`, `Op::MoveRange` (the block's corners by row and column id).
- A zero offset is validated and leaves no trace (not logged), as the other no-op calls (ADR-0031 §2.5).
- The changed set marks every position of `S ∪ D` that has a cell before or after, and every cell whose formula the call rewrote (the cell locations of `MoveReport::rewritten`), with a content mark, and a style mark when the workbook is style-sensitive (R3 (c)). A rewritten cell the session never touched gets a carried mark at once (it was a formula at the Base, its `s` is unchanged).
- The call's record keeps `removes_calc_chain` under every policy (it was `false` under `Deferred`, the Journal's shadow); the removal itself still needs a non-`Deferred` policy.
- Sequential op, two changes the Journal oracle found: `dimension` also covers the positions of `S ∪ D` that had a cell (§ 1.5 counts them as written; the Journal's `dimension` is grown by the changed set), and rows out of order are refused (`OutOfOrder`) as a cell write refuses them.
- Review nits of PR #904: n1 (a comment on the `MoveRule::Refuse` branch) and n2 (the chart-ex test).

## Post-acceptance note: Delivery 4 (the openpyxl layer)

- New public API: `ooxml_rs.openpyxl` `Worksheet.move_range(cell_range, rows=0, cols=0, translate=False)` (a range string or a `CellRange`, else `ValueError`; a zero offset returns before any native call), over the native `Workbook.move_range(sheet, range, rows, cols, translate)` (A1 range string; `_native.pyi`).
- Behaviour on a call that reaches the native: the sheet's structure generation advances first, as `insert_rows` does, so a refused call also makes earlier `Cell` proxies `StaleCell` and detaches the registered `DataValidation`s (ADR-0039 § 10); every sheet's prefetch is cleared; the sheet's rich-text record is cleared on success.
- Errors: `Error::MoveRefused` reaches Python as `RefusedError` with `crate == "move"` and `kind` the reason name (`Merge`, `OffSheet`, ...); the category is that of `("xlsx", "MoveRefused")`. `OffSheet` raises `ooxml_rs.openpyxl.formula.translate.TranslatorError("Formula out of range")` when `rows <= 0 and cols <= 0` (a translated reference can then only leave above or left, as upstream's translator raises) and `RefusedError` otherwise. A mixed-sign offset whose reference leaves above or left therefore raises `RefusedError` (the reason carries no direction).
- Limit found: a note added since the last save makes every `move_range` on that sheet refuse (`PartNotEditable`, byte-identical), also a move that does not touch the note; a save lifts it. Case c121 (known difference); c115 reloads first. **Lifted by #958** (see the #939 note below).
- The layer's touched rectangles, extent and `append` row follow upstream (it creates every cell of `S`: `_current_row` rises to `S`'s last row; touched := touched minus `S` plus `D`); cases c120.
- Mixed-sign offsets: a reference that leaves above or left raises `RefusedError` (case c122, known difference); a Rust-side direction is a possible follow-up.
- Own cases c114 to c122 and `tests/test_openpyxl_compat_mr.py`; `u20_editing_move_range` passes (its `KNOWN_UNSUPPORTED` is gone). Known differences: references and names that follow the block (c117, c118), the absolute reference into the source with `translate=True` (c116), the moved hyperlink (c115), and the refusals upstream accepts (c119).

## Post-acceptance note: #939 item 2 (PR #958)

- The limit found in Delivery 4 (c121) is lifted. A note added in the session leaves its comments part (and a new VML) as replaced bytes; `features::objects` parsed related parts in place and failed with `PartNotEditable`, so `move_range` was accepted or refused by where an earlier save fell. That broke the Journal's replay (oracle 8's `truncate` rebuild saves at another point, then refused a later `delete_cols`: "accepted => replays"). `objects` and `Change::doc` now read a replaced part's current bytes. A move over a session note is accepted and gives the same bytes as after a save.
- Public behaviour change: row and column inserts and deletes on a sheet with an unsaved session note no longer refuse with `PartNotEditable` when the note is outside the band. A note inside the band refuses as before (`StructureBlocked`), at every save point.
