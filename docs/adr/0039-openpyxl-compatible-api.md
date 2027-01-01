# ADR-0039 — An openpyxl-compatible Python API over the xlsx Journal (`ooxml_rs.openpyxl`)

- Status: **Accepted** (2026-12-27, draft 3 with the owner's answers to Q1–Q4)
- Date: 2026-12-27
- Repository baseline: `d81f09d5`
- Owner decisions of 2026-12-27 are recorded in § "Owner decisions".
- Tracks [#730](https://github.com/cuzic/ooxml-rs/issues/730) (openpyxl compat M1); M2: see § "M2 scope"
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (locality),
  [ADR-0023](0023-xlsx-range-io-and-python-binding.md) (Python binding policy; **§11.1 is amended
  here**, § 2), [ADR-0024](0024-xlsx-edit-journal.md) (the Journal; Part B P2 is already on
  `main`, `journal/mod.rs` L555–586, commit `805fa448`),
  [ADR-0037](0037-pptxgenjs-compatible-api.md) (the compatibility-API precedent whose structure this
  ADR follows)
- Spike: `spikes/0039-openpyxl/` (S1, run in #744; results in § "Post-acceptance notes")

## Revision history

- Draft 1 (2026-12-27): first draft.
- Draft 2 (2026-12-27), answering review round 1 (`0039-opus-review-round1.md`):
  - M1: style values carry absent fields. Reads go per group and per cell (G-R1 rewritten, G-R5
    new); `Font` writes without `name`/`size` need a Rust gap (G-W5) or a fallback: Q3 (was the
    review's Q-A).
  - M2: date writes no longer rely on `EnsureDate`; the layer chooses the format with upstream's
    rules and writes value and format in one op (G-W6). § 3, acceptance criterion 7.
  - M3: `append`, `max_row`, `max_column` follow upstream's "cells it holds" (stored cells plus
    cells the script touched through a proxy). § 3, § 5.
  - M4: Cell proxies carry the sheet's structure generation; a proxy older than a structural edit
    is refused (`StaleCell`). Q4 (was Q-B) keeps the shift-to-follow alternative open.
  - M5: § 2.1 thread rules for the Python-side state (one lock per Workbook proxy, generation
    order, compound operations, free-threaded builds); a two-thread test in the acceptance criteria.
  - M6: the harness also compares what the script **read** (`record()` log), and treats dropped
    cached values on upstream's side by rule. § 9.
  - M7: P2 is on `main`; decision 6 and criterion 2 restated; the cell `xf` index read is G-R5
    (withdrawn in draft 3).
    The review's Q-C is settled here (§ "Owner decisions", note under 6), not asked.
  - m1: alignment and protection need new Part A ops (G-W1b). m2: G-R3 returns column ranges with
    `hidden`. m3: `FormulaUnavailable` raises; `ArrayFormula` unsupported. m4: `read_only` `save`
    raises `TypeError`. m5: known differences listed in § 10. m6: unsupported submodules import
    and raise at attribute access. m7: "refuses mixing" restated; file-like objects mapped.
    m8: S1 measures the read-modify-write loop.
- Draft 3 (2026-12-27), answering review round 2 (`0039-opus-review-round2.md`):
  - M1: style reads are per cell and resolved (G-R1 over `View::resolved_style` with a
    `DeclaredFont`), never by `xf` index, so session styles stay unnumbered (ADR-0024 F12).
    G-R5 and the P2 index shortcut of § 4 are removed.
  - M2: § 2.1 — every proxy call holds `_state_lock` from the state check until the native call
    returns; criterion 8 adds the stale-write and rename-then-recreate races.
  - m1: G-W6 is a new Part A op with oracle 1 coverage (criterion 2). m2: the touched record is a
    set of rows and a set of columns; merges count for `max_row`, not for `append`;
    `values_only` iteration records too. m3: the `data_only=True` rule is not used for cases with
    structural edits. n1: paragraph moved out of the list.
  - Review round 3 converged (Minor only); its m1/m2/n1 are answered in place: `append` uses a
    `_current_row` high-water mark kept by upstream's rules; touched cells are recorded as
    coordinates; criterion 2's G-R1 check is a before/after-save equality.
- Accepted (2026-12-27): owner answered Q1–Q4 with the recommended options (§ "Owner decisions",
  9–12); no section changed.
- **M2 scope** (2026-12-29): owner asked for M2 = the M1 corpus's fail-closed features ranked by known differences removed, plus the style-read gap; § "M2 scope" under Milestones. The former M2/M3 rows become M3/M4.
- **M3 scope** (2026-12-30): owner asked for the M3 revision; § "M3 scope" under Milestones (hyperlinks, comments, defined names, rich text, data validation, conditional formatting, images, then `move_range` after its own ADR).

## Post-acceptance notes

### S1 results applied (2026-12-28)

Spike S1 (`spikes/0039-openpyxl/README.md`, PR #744) measured the thresholds § 8 set. What this
changes, by section:

- **§ 2, read invalidation — per written cell.** Read-modify-write over 10,000 rows took 32.2 s
  with the per-workbook value generation, 34.0 s per sheet and 0.21 s when a write invalidates only
  the prefetched values of the cells it wrote (openpyxl: 0.019 s). That is far past § 8's 3×
  threshold, so the layer drops a prefetched value only for the cells a cell write touched;
  structural edits, renames, sheet operations, merges and any call the layer cannot map to a cell
  set still clear every prefetch (the per-workbook rule). A style write (`number_format` included)
  is a write to its cells: it drops their prefetched values and formats too, since a date read
  depends on the number format. This is safe because native writes do not
  recalculate cached values of other cells. The § 2.1 generation-order rule applies per cell.
- **§ 2.1, lock kind — `threading.RLock`.** Compound calls re-enter the lock (`move_sheet`
  resolving a name, `ws.cell(r, c, value=)`), so `_state_lock` is an `RLock`. The rules of § 2.1 are
  unchanged: the lock is still held from the state check to the native return.
- **§ 8, cell-write batching — not in M1.** Per-cell writes were ~15× openpyxl (0.208 s vs 0.014 s
  for 10,000 cells), past the 10× line; § 8 leaves batching to a later revision, and S1 shows the
  cost is the Python lock and binding call, not Rust. M1 keeps one native call per write; batching
  consecutive writes into one `write_cells` flushed before any other call is a follow-up after the
  M1 corpus passes. The read-after-write cost that grows with the session (#745) is a Rust issue,
  tracked there.
- **§ 3, empty cached `<v>`.** openpyxl writes every formula cell with `<v></v>`. Native reads
  return no value for it since #749 (the gap S1 found as its c13 failure); the JS stream reader is
  #750.
- **§ 4, `Font` without `name`/`size` (Q3 (A)).** G-W5 is the Rust path; the layer refuses such a
  font with `UnsupportedFeatureError` until it is on `main`.
- **§ 5, active sheet — gaps G-R6/G-W7.** Keeping `wb.active` only in the proxy would break
  § 6: the setter would be accepted and never saved, and the getter on a loaded file whose
  `activeTab` is not the first sheet would hand the script the wrong sheet without error. The Rust
  `Workbook::workbook_views`/`set_workbook_views` (`layout.rs`) already read and write `activeTab`;
  the Journal and the binding do not expose them. § 7 gets two rows: G-R6 `active_sheet()` (the
  first `workbookView`'s `activeTab`, 0 when absent) and G-W7 `set_active_sheet(sheet)`. Until they
  land the layer refuses with `UnsupportedFeatureError`: the setter always; the getter on a loaded
  workbook (on `Workbook()` the first sheet is right). With them, the `Workbook` proxy keeps
  upstream's `_active_sheet_index`: read once from G-R6 at load, changed only by `wb.active = …`
  (upstream's `move_sheet`, `remove` and `create_sheet` never change it), and written back with
  G-W7 under `_state_lock` after every sheet operation, because the native sheet operations move
  `activeTab` to follow the active sheet (and off hidden sheets). The getter follows upstream:
  the sheet at the index, hidden or not, and `None` when the index is out of range after `remove`
  (upstream catches the `IndexError`). What is saved differs in two edge cases, listed in § 10: an
  out-of-range index (upstream writes no `activeTab`; the native value, clamped to the last sheet,
  stays) and an index on a hidden sheet (upstream saves the index-th *visible* sheet; G-W7 refuses
  a hidden sheet, so the layer skips the write-back and the native value, which the native sheet
  operations keep on a visible sheet, stays; no sheet operation raises because of it, C1b).
- **§ 5, `freeze_panes`.** The native setter writes the `sheetView` with `workbookViewId="0"`,
  inserting one after the existing views when there is none; the read (G-R4) and upstream use the
  first `sheetView`. They differ whenever the first `sheetView` is not view 0 (with or without a
  view 0 elsewhere). Decided in C3 (owner-delegated, minimal): the compat setter reads the
  `workbookViewId` of every `sheetView` (thin read `sheet_view_ids`, added in C3) and, when the first one is not
  0 (or has no valid id), refuses with `UnsupportedFeatureError` before any write, for `"B2"`, `None` and `"A1"`
  alike (`Err ⇒ byte-identical`). Writing the first view as upstream is a later decision. A first view with id 0
  is the view the native writes, so the harness corpus needs no such file.
- **§ 3, `"==x"` (corrected after C1, PR #766).** The layer passes `Formula(text)` with the
  leading `=`; the native strips one `=` and then refuses the remaining `=x` as an invalid formula
  (`InvalidInputError`, nothing changed). Upstream writes `<f>=x</f>`, which the native formula
  check does not accept, so the refusal is kept and listed in § 10. `"=x"` matches upstream.
- **C1 findings (PR #766), listed in § 10:** a date read back is typed by the cell's number format,
  not by the Python type written (a `time` under `dd/mm/yyyy` reads as `datetime`); an integral
  `float` reads back as `int` (the file keeps no type); the date refusals raise `InvalidInputError`
  (before serial 0) and `ValueError` (negative `timedelta`), not `RefusedError`; `wb.save` on a
  workbook loaded with `data_only=True` raises `UnsupportedFeatureError` in M1 (upstream saves the
  cached values in place of the formulas; doing that is a later decision), and so does writing a
  formula to a cell of such a workbook (upstream would read it back as `"=text"`, the native read
  gives no value: a silent wrong read, § 6), with nothing changed.
- **C1b (follow-ups to #766/#781):** the `data_only` formula write is implemented as stated above
  (`UnsupportedFeatureError`, also for `append`; nothing changed). `cell.font = Font(...)` is wired
  to `set_declared_font`; `Font` fields the native write cannot express (`charset`, `family`,
  `scheme`, `vertAlign`, `outline`, `shadow`, `condense`, `extend`, a `Color` object, and an explicit
  `b`/`i`/`strike` of `False`, which upstream writes as `val="0"`) raise `UnsupportedFeatureError`.
- **C2 (styles):** `cell.fill`, `cell.border` and `cell.alignment` are wired to `set_fill`, `set_border` and
  `set_alignment`; `styles.PatternFill`, `Border`, `Side`, `Alignment` are immutable values with upstream's keywords and
  aliases (colours are `RRGGBB`/`AARRGGBB` strings, 6 digits get alpha `00` as upstream; a `Color` object is refused as for
  `Font`). Refused with `UnsupportedFeatureError` before any write: `GradientFill`, a fill colour without a `patternType`,
  a `Side` colour without a style, `Border.vertical/horizontal/start/end/outline=False`, `Alignment.relativeIndent`,
  `justifyLastLine`, `readingOrder`. `Font(sz="11")` converts to float as upstream. `cell.number_format` was already wired
  (corpus c27, c44). The harness dump now covers font, fill, border and alignment of every styled valued cell.
- **C3 (sheet features):** `ws.merge_cells`/`unmerge_cells` (upstream's signatures; `unmerge_cells` of a range that is
  not merged raises `ValueError` as upstream, before any write), `ws.merged_cells` (a snapshot `MultiCellRange` with
  `.ranges`, a set of `worksheet.cell_range.CellRange` with `.coord/.bounds/.min_row…/str()`; `add`/`remove` and
  changing a range are refused; `in` works as upstream), `ws.column_dimensions[letter].width/.hidden`, `ws.row_dimensions[n].height/.hidden`
  (read and write; the `<col min max>` keying rule of § 5; `width`/`height` convert with `float()` as upstream's
  descriptors and a value the native bounds refuse raises its error; `height = None` on a row with no stored height is a
  no-op, on a stored one `UnsupportedFeatureError`) and `ws.freeze_panes` (getter = G-R4's `topLeftCell`; setter as
  decided above). The top-left cell of a merge is recorded as touched for `max_row`. Every other dimension field
  (`outline_level`, `outlineLevel`, `collapsed`, `bestFit`, `style`, `min`/`max` assignment, `group()`, item
  assignment) fails at the access with `UnsupportedFeatureError`, reads included; `.min`/`.max` are readable. Thin read added:
  `sheet_view_ids(sheet)` (Rust `Journal::sheet_view_ids`, binding, stub). C2 n1: `Alignment(indent=1.5)`,
  `relativeIndent` and `readingOrder` accept a float as upstream's `MinMax`/`Min` descriptors do but the assignment
  refuses a non-integral one with `UnsupportedFeatureError` (the native writes integers); `textRotation` is `int()`
  as upstream's constructor, so `45.9` is `45` in both.
- **Who decided:** the line lead (Claude) classified the refusals above (`"==x"`, the date limits,
  the `data_only` save and formula write) as known differences under § 6: each fails loudly and
  changes nothing, which § 10's last row ("fail until decided") exists to ensure. The owner may
  revisit any of them.
- **§ 10, new known differences** (added to the table): the empty string, row heights after
  structural edits, sub-millisecond time, dates before serial 0, and two saved-active-sheet
  edge cases.

## Context

### Demand

openpyxl is the default xlsx library of the Python ecosystem: RPA scripts, report generators and
data pipelines are written against its object model (`load_workbook`, `wb["Sheet"]["A1"].value`,
`cell.font = Font(bold=True)`, `ws.merge_cells("A1:C1")`, `ws.column_dimensions["A"].width`). Two
of its properties hurt those users:

- **It is lossy.** openpyxl rebuilds the package from its own object model on save
  (`openpyxl/writer/excel.py` L53 `write_data`, L279 `save_workbook`); parts and elements it does
  not model (charts on load, pivot caches, slicers, VBA unless `keep_vba`, extension lists, many
  drawing features) are dropped or rewritten. ooxml-rs keeps them (ADR-0001).
- **Structural edits do not rewrite references.** `insert_rows`/`delete_rows`/`insert_cols`/
  `delete_cols` move cells only (`openpyxl/worksheet/worksheet.py` L717–760, all via `_move_cells`
  L689); formulas, defined names, merges, tables and validations keep pointing at the old
  coordinates. ooxml-rs rewrites them (ADR-0018).

An import-swap layer lets those scripts keep their code and get a lossless file.

### What exists

- `bindings/python` (ADR-0023 §10–§12, U7–U9): a functional API on `ooxml_rs.Workbook` (a handle
  over `ooxml_xlsx::Journal`): `open/save`, sheet operations, `read_range/read_cell/
  write_cells/write_range/append_rows/clear`, row/column insert and delete, defined names, print
  references, tab colour, table rename, `transaction()`. Rows and columns are 1-based, sheets `str`
  or 0-based `int`. A `str` starting with `=` is text (ADR-0023 Q8); formula reads default to the
  cached value.
- `ooxml_xlsx::Journal` (`crates/ooxml-xlsx/src/journal/public.rs`, ADR-0023 U8a) exposes only
  those calls. The Journal's internal ops already cover the M1 surface (cell style patches
  `set_font/fill/border/num_format/style_index`, row heights, column widths, `Merge`/`Unmerge`,
  `FreezePanes`/`Unfreeze` barriers: `journal/op.rs`), but they are `pub(crate)`.
- The sequential `Workbook` has some of the reads M1 needs (`format_of_style` → `FormatRead`,
  `merged_ranges`), not exposed through the Journal; column width, row height and pane reads have
  no public API yet (G-R3, G-R4 add them over the View).
- openpyxl 3.1.5 is already the read-back oracle in CI (`xlsx-readback`, `xlsx-chunked-readers`
  jobs in `.github/workflows/ci.yml`; `crates/ooxml-xlsx/tests/oracle/*.py`).

### Owner decisions (2026-12-27)

1. **Shape: import swap.** `from ooxml_rs.openpyxl import load_workbook, Workbook` and
   `wb["S"]["A1"].value` work. Implemented as pure-Python light proxies that hold the native
   handle, a sheet identity and a coordinate. This amends ADR-0023 §11.1 (§ 2 here).
2. **M1 scope:** values, formulas, dates, number formats, font/fill/border/alignment, merges,
   column widths and row heights, freeze panes. Charts, images and pivots come later.
3. **Reference: openpyxl 3.1.5, pinned** (the CI read-back version). Pass = the same script run
   with real openpyxl and with the compat layer, both outputs read back with openpyxl 3.1.5, are
   semantically equal. Losslessness is checked separately with ADR-0001's tests.
4. **Conflicts:** ooxml-rs semantics win where openpyxl would lose data or leave references stale
   (no data dropped; references rewritten on insert/delete). Each such difference is recorded in
   a known-differences file with the upstream `file:line`. Defaults such as `data_only=False`
   follow openpyxl.
5. **Corpus:** code examples from the openpyxl documentation (MIT, with attribution) plus our own
   boundary cases. Vendoring the upstream examples is **owner work** (a task in the tracking
   issue).
6. **Gap work first:** ADR-0024 Part B P2 and the `journal/public.rs` exposures (§ 7) come before
   the style part of the layer; the value/formula part runs in parallel. *Draft 2 note:* P2 was
   already on `main` when this was decided (`805fa448`), so the order reduces to "the § 7 style
   gaps before the style part"; this keeps the decision's intent and needs no new owner answer. P6 (moving cells) is not
   in M1, so `move_range` is refused.
7. **Implementation:** `.loop/queue.json` + herdr-cocla. Exception: ADR-0024 work (P2,
   `journal/public.rs`) is implemented by a Claude Sonnet subagent (CLAUDE.md).
8. **Packaging:** a submodule `ooxml_rs.openpyxl` of the existing package; PyPI name and
   publishing stay with ADR-0023 Q2.

Answers to this ADR's open questions (owner, 2026-12-27, all the recommended options):

9. **Q1 — `merge_cells` over values:** clear the covered cells as upstream (`MergeClearing`).
10. **Q2 — `Workbook(write_only=True)`:** `UnsupportedFeatureError` in M1.
11. **Q3 — `Font` without `name`/`size`:** add the Rust write path G-W5; until it lands the layer
    refuses such a font.
12. **Q4 — Cell proxy after a structural edit:** refuse as stale (`StaleCell`, § 2).

## Upstream comparison (openpyxl 3.1.5)

Paths are relative to the installed `openpyxl/` package.

### Object model

| openpyxl | Behaviour that matters here |
| --- | --- |
| `load_workbook(filename, read_only=False, keep_vba=False, data_only=False, keep_links=True, rich_text=False)` (`reader/excel.py` L316) | Reads the whole package into objects. `data_only=False` (default) makes a formula cell's `.value` the formula text with `=`. |
| `Workbook()` | New workbook with one sheet `"Sheet"`. `wb.active`, `wb.sheetnames`, `wb["S"]` (`workbook/workbook.py` L277), `create_sheet(title, index)` (L184), `remove`, `copy_worksheet`, `move_sheet`, `save(filename)` (L373). |
| `Worksheet` | `ws["A1"]`, `ws["A1:C3"]`, `ws["A"]`, `ws[1]` (L275); `cell(row, column, value=None)` (L220); `append(iterable)` (L641); `iter_rows(..., values_only=False)` (L405); `iter_cols`; `max_row`/`max_column`/`dimensions`; `merge_cells`/`unmerge_cells` (L594/L625); `freeze_panes` property (L179/L185); `row_dimensions`/`column_dimensions` (L110/L112); `insert_rows`… (L717–760); `move_range` (L771); `title` setter. |
| `Cell` | `.value`, `.data_type`, `.number_format`, `.font/.fill/.border/.alignment/.protection`, `.coordinate`, `.row`, `.column`, `.column_letter`, `.is_date` (`cell/cell.py` L250), `.offset` (L260), `.hyperlink`, `.comment`. |
| `MergedCell` | Covered cells of a merge; `.value` is `None` and read-only. |

### Value binding (`cell/cell.py` `_bind_value`, L176–203)

- `bool`, `int`, `float`, `Decimal`, `str`, `datetime`/`date`/`time`/`timedelta`, `None` and
  `CellRichText` are accepted; anything else raises `ValueError("Cannot convert … to Excel")`.
- A `str` of length > 1 starting with `=` becomes a **formula** (`data_type = "f"`, L197–199); a
  `str` equal to an error code (`#N/A`, `#DIV/0!`, …) becomes an **error** (L200–201). This differs
  from the native binding (ADR-0023 Q8: always text).
- A date/time value sets the cell's `number_format` to a default date/time format unless the
  current format is already a date format (L189–191).

### Styles

- `cell.font` etc. return a `StyleProxy` (`styles/proxy.py`); assigning to its attributes raises
  `AttributeError("Style objects are immutable…")` (L27–30). Change = assign a new object, often
  `cell.font = cell.font.copy(bold=True)` (L49) or `copy(cell.font)`.
- Assigning a style object replaces that whole group (font, fill, …) of the cell's `xf`
  (`styles/styleable.py` L20–40, `StyleDescriptor.__set__`).
- `Font(name=None, sz=None, b=None, i=None, …, color=None, …, size=None, bold=None, …)`
  (`styles/fonts.py` L69): every field defaults to `None` (absent in XML).

### Sheet features

- `merge_cells` keeps the top-left cell and **replaces the other cells by `MergedCell`, dropping
  their values** (`_clean_merge_range`, `worksheet/worksheet.py` L605–615); borders are then
  re-applied around the range (`mcr.format()`).
- `freeze_panes = "B2"` writes a frozen pane with `xSplit`/`ySplit` and selection panes; `"A1"` or
  `None` removes the pane (L185–215).
- `column_dimensions["A"].width = 20`, `row_dimensions[3].height = 30`.

## Decision

### 1. Module layout and import swap

`bindings/python/python/ooxml_rs/openpyxl/` (pure Python):

| Module | Contents (M1) |
| --- | --- |
| `ooxml_rs.openpyxl` | `load_workbook`, `Workbook` |
| `ooxml_rs.openpyxl.workbook` / `.worksheet` / `.cell` | the proxy classes (`Workbook`, `Worksheet`, `Cell`, `MergedCell`) |
| `ooxml_rs.openpyxl.styles` | `Font`, `PatternFill`, `Border`, `Side`, `Alignment`, `Color`, `numbers` (built-in format constants) |
| `ooxml_rs.openpyxl.utils` | `get_column_letter`, `column_index_from_string`, `coordinate_to_tuple`, `range_boundaries` (pure functions, same results as upstream) |
| `ooxml_rs.openpyxl.exceptions` | `UnsupportedFeatureError(ooxml_rs.OoxmlError, NotImplementedError)` (§ 6) |
| `ooxml_rs.openpyxl.utils.exceptions` | `IllegalCharacterError` (same name and base as upstream, § 3) |

The swap is `import ooxml_rs.openpyxl as openpyxl` or `from ooxml_rs.openpyxl import …`. The layer
does not install a module named `openpyxl` and does not import the real one.

Class names match upstream so `isinstance` checks inside the user's own code work against our
classes; `isinstance(x, openpyxl.cell.Cell)` against the real package does not (documented).

### 2. Proxies (amends ADR-0023 §11.1)

> Post-acceptance note (2026-12-28): reads are invalidated per written cell, not per workbook;
> see § "Post-acceptance notes".

ADR-0023 §11.1 says "No Python object borrows into a handle: there is no `Worksheet`, `Cell` or
docx `Match` object." Its reason is that a Python object must never hold a Rust borrow or an id a
later edit can invalidate silently. That reason stays; the rule becomes:

> Python objects that name a part of a handle (a sheet, a cell, a range) may exist **in pure
> Python** if they hold only the handle and owned identifiers, and every access is one ordinary
> binding call (lock, owned result, unlock; §11.1). They hold no Rust object and no Rust index.

The ADR-0023 text gets a post-acceptance note pointing here when this ADR is accepted.

Identity:

- **Worksheet** proxies are cached per `Workbook` proxy, keyed by the sheet, so
  `wb["S"] is wb["S"]` as upstream. The proxy holds the sheet's **current name**; `ws.title = new`
  renames through the binding and updates the proxy; deleting the sheet marks its proxy dead
  (every access raises `RefusedError` kind `("binding", "SheetGone")`). The compat layer offers no
  path from a native `ooxml_rs.Workbook` into a compat proxy or back; using `wb._native` from
  outside is undefined (renames or deletes made that way are not seen by the proxies).
- **Cell** proxies hold `(worksheet, row, column, structure_generation)`; they are not cached, so
  `ws["A1"] is ws["A1"]` is `False` (upstream: `True`; § 10). Each Worksheet proxy keeps a
  **structure generation**, advanced by every `insert_*`/`delete_*` on that sheet. An access
  through a Cell proxy whose generation is older raises `RefusedError` kind
  `("binding", "StaleCell")` and changes nothing: upstream's `Cell` moves with its content, and
  writing to whatever now sits at the old coordinate would be a silent wrong write (fail closed,
  § 6). Shifting live proxies instead is Q4. Proxies made after the edit (`ws["A6"]`) are fine;
  `iter_rows` builds fresh proxies per row, so loops are unaffected unless they edit the structure
  mid-loop.

Reads are not cached across writes: the `Workbook` proxy keeps a **value generation** advanced
after every mutating call; values prefetched by `iter_rows`/`ws["A1:C3"]` are used while the
generation is unchanged and re-read otherwise. This keeps `for row in ws.iter_rows(): …` at one
range read without serving stale values. (S1 measures the read-modify-write loop, where each write
invalidates the prefetch, against per-sheet invalidation; § 8.)

#### 2.1 Threads (amends ADR-0023 §11.1 with rules for Python-side state)

> Post-acceptance note (2026-12-28): `_state_lock` is a `threading.RLock`; the rules below are
> unchanged.

ADR-0023 §11.1's guarantee rests on the native handle's lock. The compat proxies add Python-side
mutable state (sheet-proxy cache, current names, dead flags, the two generations, prefetched
values), so:

- Each `Workbook` proxy owns one `threading.Lock` (`_state_lock`). Every read or update of that
  state happens under it. No code relies on the GIL for atomicity (`+= 1`, dict updates), so the
  rules hold on free-threaded builds (ADR-0023 L827).
- **Every proxy call holds `_state_lock` from the state check to the native return.** A cell read
  or write checks the Cell proxy's structure generation and resolves the sheet's current name,
  calls native, and updates the value generation, all under the lock; so does a date write
  (read the current format, then write value and format). Otherwise an `insert_rows` or a
  rename-then-`create_sheet` from another thread between the check and the native call would make
  the call land on a shifted cell or a different sheet without error. The native lock already
  serialises calls on the handle, so this costs little parallelism.
- **Generation order** (kept for prefetched values reused across calls): a prefetch records the
  value generation it was read under; a mutating call advances the generation before releasing
  the lock (also when it raises: a refusal changes nothing, so this only costs a re-read). A
  prefetch is used only while its generation is current.
- **Compound operations** whose Python state must match the native result — `ws.title = new`,
  `remove`, `create_sheet`, `copy_worksheet`, `move_sheet`, structural edits (structure generation,
  touched coordinates, `_current_row`) — follow the same rule: state check, native call and state update under
  one hold of the lock.
- Lock order: `_state_lock` may be held while calling native (which takes the handle lock); native
  never calls back into Python, so there is no inversion.

### 3. Values

- **Read:** one `read_range` per access (or per prefetched range). `data_only=False` (default):
  a formula cell returns `"=" + text` (`str`), as upstream; `data_only=True`: the cached value. A
  formula cell whose text is unavailable (ADR-0023 `FormulaUnavailable`) raises
  `UnsupportedFeatureError` naming the cell under `data_only=False`; returning the cached value
  would let a script copy it elsewhere and turn a formula into a constant without notice. Array
  formulas: upstream returns an `ArrayFormula` object; M1 raised `UnsupportedFeatureError` on
  reading such a cell's `.value` under `data_only=False` (writing `ArrayFormula` likewise).
  Post-acceptance (M2 A-read): the read returns `worksheet.formula.ArrayFormula(ref, "=text")`
  (the other cells of the ref read as stored, as upstream); a data-table anchor still raises;
  `ws["E2"] = ArrayFormula(ref, "=text")` writes a static array (M2 A-write; ADR-0024, "Three ops for
  ADR-0039 M2" (c)). Dates:
  `datetime`/`time`/`timedelta` per ADR-0023 §11.4; upstream's classification (`is_date_format`)
  is compared by the harness (§ 9) and differences are listed (§ 10).
- **Write** follows upstream's `_bind_value` (not ADR-0023 Q8, which stays for the native API):
  `str` of length > 1 starting with `=` → `ooxml_rs.Formula(text)` (the native `Formula` strips exactly one leading `=`; `"==x"` is then refused, § 10); a `str` equal to an
  upstream error code (`cell.py` L46 `ERROR_CODES`) → `ooxml_rs.CellError`; `None` →
  `ooxml_rs.CLEAR` (upstream `cell.value = None` empties the cell, keeping its style); `Decimal` →
  `float`; a `str` with characters matching upstream's `ILLEGAL_CHARACTERS_RE` (`cell.py` L45) →
  `IllegalCharacterError` as upstream (the Rust writer would encode them as `_xHHHH_`; the layer
  refuses first so the script behaves the same); anything upstream refuses → `ValueError` with
  upstream's message.
- **Dates** (`cell.py` L35–39, L189–191): the layer decides the format with upstream's rules, not
  with the Rust write's `EnsureDate` (whose defaults differ: built-in 22/14/21/46, and it keeps
  only a format of the *same* date kind). If the cell's current number format code satisfies
  upstream's `is_date_format` (`styles/numbers.py` L104, reimplemented in the layer and checked
  against upstream in a unit test), that code is kept; otherwise the default is
  `yyyy-mm-dd h:mm:ss` (`datetime`), `yyyy-mm-dd` (`date`), `h:mm:ss` (`time`), `[hh]:mm:ss`
  (`timedelta`). Value and chosen code are written in **one** op (G-W6), so no intermediate `xf`
  is created. The current code comes from G-R1 (one read per write, or from the prefetch), so a
  format set earlier in the session is seen.
- `ws.cell(r, c, value)`: one write when `value` is not `None` (upstream ignores `None` there too).
- `ws.append(row)`: writes at upstream's `_current_row + 1` (§ 5) with one `write_cells`
  call, from column 1; not `append_rows`, whose `UsedRange::Values` row differs from upstream's
  `_current_row` (styled empty rows, cells touched by reads).

### 4. Styles

- `ooxml_rs.openpyxl.styles` defines style value classes (**mutable** while not attached to a cell, frozen
  when a cell read returns them; M2 V, below) with upstream's constructor keywords
  and aliases (`b`/`bold`, `sz`/`size`, `u`/`underline`, …) and `.copy(**kw)`. Every field
  defaults to `None` = **absent**, as upstream. Reading `cell.font` returns such a value built
  from the cell's resolved style (G-R1: per cell, per group, absent fields stay `None`; an `xf` with
  `xfId ≠ 0`, i.e. under a named cell style, is read too — its own groups as written, the same as
  upstream, which reads `cellXfs` and does not merge the named style); assigning to an attribute of a
  value a cell read returned raises `AttributeError` with upstream's message. A value a script built (or
  `copy()`ed) is mutable, as upstream's plain style objects are; assigning it to a cell writes it at
  once, so it is a snapshot and a later change to the value does not reach the cell.
- Colours are **given** as `RRGGBB`/`AARRGGBB` strings and **read** as a read-only `Color` value
  (`Font.color`, `PatternFill.fgColor`/`bgColor` and `start_color`/`end_color`, `Side.color`) with
  `.rgb` (the ARGB string as upstream gives it, `'0000FF00'` for `"00FF00"`), `.type == "rgb"` and
  `.tint == 0.0`; `.theme`, `.indexed`, `.auto` and any other attribute raise
  `UnsupportedFeatureError`. Two such values are equal when their `rgb` is equal (not to a `str`).
  A `Color` may be constructed with theme, indexed or auto too (M2 C).
- Assigning `cell.font = Font(...)` replaces the cell's whole font group, as upstream (fields left
  `None` are absent, not inherited). This is one Journal style patch op per group (G-W1, G-W1b).
  A `Font` without `name` or `size` (`Font(bold=True)`, upstream's most common call, writing
  `<font><b val="1"/></font>`) cannot be expressed by the Rust `Font` today (`name: String`,
  `size: FontSize` required, `registry/format.rs` L178–206). The recommended answer (Q3 (A)) is a
  Rust write path for declared fields (G-W5, the write-side counterpart of `DeclaredFont`); until
  it lands such an assignment raises `UnsupportedFeatureError("Font without name/size")` rather
  than filling defaults.
- `cell.number_format = "0.00"`: one `set_num_format` op.
- `cell.alignment = Alignment(...)`: one op (G-W1b, a new Part A op: the Journal has no
  alignment-only op, `CellCall` in `journal/op.rs` L466–471, and `Format` resets the other groups,
  so it is not used). `cell.protection = Protection(locked, hidden)` is one `CellCall::Protection`
  op over `StyleRequest::ProtectionOnly` (M2 P); a read is `Protection` with upstream's defaults
  (locked, not hidden) when the `xf` has no `protection` child, and raises `UnsupportedFeatureError`
  for a `protection` element with other attributes or children. `u11` now stops at
  `Font(bold=False, …)` (native writes no `val="0"`), still known.
- A field the Rust types cannot represent raises `UnsupportedFeatureError` naming the field
  (§ 6), never drops it. The supported field list is a table generated into the compat docs (§ 9).
- **Range assignment:** `for c in ws["A1:Z1000"]: c.font = f` is one style patch op per cell,
  resolved by content. Draft 2's shortcut (read the first cell's `xf` index, apply it with P2's
  `set_style_index`) is withdrawn: ADR-0024 F12 keeps session `xf` indices out of the View until
  save, so the index cannot be read. S1 measures the per-cell cost (§ 8); if it is too slow, a
  later revision batches consecutive same-value assignments into one G-W1 call over the cells.

### 5. Sheet features and structure

| Feature | Maps to | Notes |
| --- | --- | --- |
| `merge_cells(r)` | Journal `MergeClearing` barrier (G-W2) | Upstream drops covered values too (L605–615); this is an explicit request, not silent loss. Q1. Upstream's border re-application around the range is **not** reproduced: a known difference. |
| `unmerge_cells(r)` | `Unmerge` | |
| `unmerge_cells(r)` follow-up | — | upstream deletes the covered `MergedCell`s, their styles included (`worksheet.py` L636–638); Rust `Unmerge` keeps them: § 10. |
| `ws.merged_cells.ranges` | Journal read G-R2 | returns `CellRange`-like objects with `.coord`, `.bounds` |
| `column_dimensions[c].width` / `.hidden` | `Cols` set width / hidden (G-W3); read G-R3 | G-R3 returns `<col>` ranges. As upstream, a range `<col min="3" max="5">` is one entry keyed by its first letter (`C`, with `.min`/`.max`); `column_dimensions["D"]` inside it returns a fresh default entry, as upstream does (own boundary case). Setting width on `C` sets the whole stored range, as upstream's writer does. `outline_level`, `group()` and other `ColumnDimension` fields: `UnsupportedFeatureError`. |
| `row_dimensions[r].height` / `.hidden` | `Row` set height / hidden (G-W3); read G-R3 | `outline_level`, `group()`: `UnsupportedFeatureError`. |
| `freeze_panes = "B2"` / `None` / `"A1"` | `FreezePanes(rows, cols)` / `Unfreeze` (G-W4); read G-R4 | The pane XML follows ooxml-rs's own writer, compared semantically (top-left cell, frozen state), not attribute by attribute. |
| `create_sheet`, `remove`, `title =`, `move_sheet`, `copy_worksheet` | existing binding calls (`add_sheet`, `delete_sheet`, `rename_sheet`, `move_sheet`, `copy_sheet`) | |
| `insert_rows/cols`, `delete_rows/cols` | existing binding calls | **References are rewritten** (owner decision 4; upstream does not, L689–760). |
| `move_range` | `Journal::move_range` through the native `move_range` (ADR-0041 § 4, Delivery 4) | Supported since M3. References to the moved cells follow them and refusals are `RefusedError` (kind `("move", reason)`); `OffSheet` above or left is `TranslatorError`. Known differences in `known-differences.toml`. |
| `max_row`, `max_column`, `dimensions`, `min_row`, `min_column` | `used_range(sheet, "stored")` joined with the sheet proxy's **touched coordinates** and merged ranges | Upstream counts every cell it holds: stored cells (styled empty ones included) and cells created by `ws["C10"]`/`ws.cell()` even when only read. The sheet proxy records the **coordinates** it handed out (Cell proxies, `iter_rows`/`iter_cols` including `values_only=True`, which also creates cells upstream, and the top-left cell of `merge_cells`), under `_state_lock`; structural edits shift and drop them like cells. `max_row`/`max_column` = max(stored, touched, merged ranges — upstream counts `MergedCell`s). `append` uses a separate `_current_row` high-water mark with upstream's rules: raised by every touched coordinate, reset to `max_row` by `insert_rows`/`delete_rows`, unchanged by `insert_cols`/`delete_cols`. The record is not persisted: upstream does not write empty unstyled cells either. Own boundary cases: read-then-append, `delete_rows` after a far read, `delete_cols` after a far read (`max_row` and `append`), `append` after `merge_cells("A1:D10")`, `insert_rows` with a merge below the data. |

### 6. Fail closed

- Anything the layer does not implement raises `UnsupportedFeatureError` (an
  `ooxml_rs.OoxmlError` and a `NotImplementedError`) **at the access**, naming the upstream
  attribute (`"Worksheet.add_chart is not supported by ooxml_rs.openpyxl (M1)"`). It is never
  ignored, never approximated. Proxies use `__slots__` and `__getattr__` raising that error, so a
  misspelt or unsupported attribute fails instead of creating a Python attribute that is silently
  never saved.
- `load_workbook(read_only=True)`: accepted; same proxies (a superset of upstream's
  `ReadOnlyWorksheet`, which lacks `merged_cells` and `column_dimensions`; the extra attributes are
  allowed); every cell write raises `AttributeError` as upstream's read-only cells do, and
  `wb.save` raises `TypeError("Workbook is read-only")` as upstream. `write_only=True` on
  `Workbook`: `UnsupportedFeatureError` (Q2). `keep_vba`, `keep_links`: accepted and ignored
  (ooxml-rs keeps everything). `rich_text=True`: `UnsupportedFeatureError` in M1 (implemented in M3 RT, see its note).
- **File-like objects:** `load_workbook(f)` and `wb.save(f)` accept a path or a binary file-like
  object as upstream; file-like objects go through the native `from_bytes`/`to_bytes`.
- **Unsupported submodules:** the layer ships a module object for every public upstream
  submodule (the list is generated from openpyxl 3.1.5's package and checked in a test); importing
  one not in M1 (`from openpyxl.chart import BarChart`) succeeds, and the attribute access raises
  `UnsupportedFeatureError`, so the harness classifies the case as unsupported, not failed.
- Errors from Rust keep ADR-0023 §11.3's classes; a refusal leaves the handle unchanged.

### 7. Rust gap list (prerequisites)

All are thin `journal/public.rs` methods over existing `pub(crate)` ops or sequential reads,
then one native binding method each (ADR-0023 §10: no logic in the binding). The compat layer
calls only those native methods.

| Id | `Journal` method (indicative) | Over |
| --- | --- | --- |
| G-W1 | `set_font/set_fill/set_border/set_num_format(sheet, cells, …)` | existing cell style patch ops (Part A, oracle 1) |
| G-W1b | `set_alignment(sheet, cells, …)` | **new** Part A op `AlignmentOnly` over `setters.rs` L568, with oracle 1 coverage |
| G-W2 | `merge(sheet, range, clearing: bool)`, `unmerge(sheet, range)` | `Merge`/`MergeClearing`/`Unmerge` barriers |
| G-W3 | `set_column_width/hidden(sheet, first, last, …)`, `set_row_height/hidden(sheet, row, …)` | `Cols`/`Row` ops |
| G-W4 | `freeze_panes(sheet, rows, cols)`, `unfreeze(sheet)` | `FreezePanes`/`Unfreeze` barriers |
| G-W5 | a font write with declared fields only (no `name`/`size` required) | **new**: Rust has `DeclaredFont` for reads only; needs a registry change (ADR-0006 font table) — Q3 |
| G-W6 | `write_date(sheet, cell, value, format_code)` (value and number format in one op, no `EnsureDate`) | **new** Part A op: a date value with `StyleRequest::NumFormatOnly` (the existing `DateTimeWithFormat` uses the full `Format` request, which resets other groups), with oracle 1 coverage |
| G-R1 | `cell_styles(sheet, range) -> Vec<CellStyleRead>` (per cell: number format code always; font as `DeclaredFont`; fill, border, alignment per group, each either a value or "not expressible"; `xfId` ignored) | extends `View::resolved_style` (`journal/view.rs` L391–414), which already resolves Base and session styles per cell without exposing session indices (ADR-0024 F12); its font becomes `DeclaredFont`. Replaces draft 1's `cell_formats → FormatRead` (all-or-nothing, `NotExpressible` for `xfId ≠ 0`) and draft 2's index-keyed `xf_groups` |
| G-R2 | `merged_ranges(sheet)` | View |
| G-R3 | `column_ranges(sheet) -> Vec<(first, last, width, hidden, custom_width)>`, `row_heights(sheet) -> Vec<(row, height, hidden)>` | View (new read) |
| G-R4 | `pane(sheet)` | View (new read) |
| G-R6 | `active_sheet()` | `Workbook::workbook_views` (first view's `activeTab`); post-acceptance note |
| G-W7 | `set_active_sheet(sheet)` | `Workbook::set_workbook_views`; post-acceptance note |

P2 is on `main` (`journal/mod.rs` L555–586) but M1 does not use it (§ 4).

Each new method follows the done-definition: a refusal test with `Err ⇒ byte-identical`, and
oracle coverage where ADR-0024's oracles apply (Part A ops are already in oracle 1).

### 8. Spike S1 (`spikes/0039-openpyxl/`)

- The harness of § 9 on a first corpus of ~20 own boundary cases, with the layer prototyped as far
  as the native API allows (values, formulas, dates, sheets, structure); first scoreboard.
- Per-cell cost: `ws.cell(r, c).value = v` over 10,000 cells and the `iter_rows` read of 100,000
  cells, compat layer vs openpyxl, with `uptime` load average. If per-cell writes are more than
  10× slower than openpyxl, the layer batches consecutive cell writes into one `write_cells` call
  flushed before any read or other call (a later revision, not M1's default).
- The read-modify-write loop `for row in ws.iter_rows(): row[2].value = row[0].value * 2` over
  10,000 rows: with the value generation of § 2 every write invalidates the prefetch, so each later
  read is one call. Compared against invalidating per sheet and per written cell; if the
  per-workbook generation is more than 3× slower than the best variant, § 2 adopts it in draft 3.
- Style application by content on 10,000 cells (`c.font = f` per cell) vs one G-W1 call over the
  range, to decide whether § 4's batching is needed.

### 9. Conformance harness

- **Corpus:** `bindings/python/tests/openpyxl_compat/corpus/`:
  - `upstream/` — documentation examples (MIT, `NOTICE` with source URLs and the openpyxl
    licence); vendored (24 cases from the M1 pages, see the post-acceptance note).
  - `own/` — boundary cases written here (value binding, date formats, style replacement, merges
    over values, structure with references, sheet renames).
  Each case is a Python script that imports `openpyxl` and writes `OUT` (a path from the
  environment); a case may read inputs from `reference/fixtures/xlsx/` (or a `BytesIO` of one).
  Whatever a case reads is passed to `record(label, value)` (a harness helper the case imports
  from `compat_harness`; it appends JSON-normalised values — style objects as field dicts,
  `datetime` as ISO strings — to a log under `RECORD`). Upstream examples that `print` are
  adapted by the harness, which wraps `print` into `record`.
- **Run:** each case twice in isolated interpreters (`python -I`): once with real openpyxl 3.1.5,
  once with a `sys.modules` shim mapping `openpyxl` (and submodules) to `ooxml_rs.openpyxl`. A
  case that raises `UnsupportedFeatureError` is **unsupported**, not failed.
- **Compare** (both must be equal for pass):
  1. **What the script read:** the two `record` logs, entry by entry.
  2. **What the script wrote:** both outputs loaded with openpyxl 3.1.5 (`data_only=False` and
     `True`) and dumped to JSON: sheet names and order; per cell value, `data_type`,
     `number_format`, font/fill/border/alignment fields; merges; column widths and row heights;
     freeze pane; defined names. Under `data_only=True`, a formula cell whose upstream value is
     `None` and whose compat value equals the input's cached value is equal by rule (upstream drops
     every cached value on save; ooxml-rs keeps them, ADR-0001), so this needs no per-case entry.
     A formula cell the script changed, one in a new workbook, and every cell of a case that makes
     a structural edit (where addresses no longer match the input) are compared without that rule;
     such cases compare `data_only=False` only, or list their cells in `known-differences.toml`.

  A difference listed in `known-differences.toml` (case, path, upstream `file:line`, reason) is
  "pass (known difference)".
- **Losslessness:** for cases that load a fixture, the compat output must satisfy ADR-0001's
  locality check against the input (parts the script did not touch byte-identical); upstream's
  output is not checked.
- **Scoreboard:** `docs/compat/openpyxl.md` generated by the harness (`--check` in CI, like
  `packages/xlsx/generate-compat-table.mjs --check`): per case pass / known difference /
  unsupported / fail, and the supported-attribute table.
- **CI:** the `python` job installs `openpyxl==3.1.5` (added to `requirements-ci.txt`) and runs
  the harness on the release wheel; any `fail` fails the job.

### 10. Known differences (initial list)

`bindings/python/tests/openpyxl_compat/known-differences.toml` starts with these; each entry
carries the upstream `file:line` and the reason. A difference found later is added with the same
fields; a difference without an entry is a harness `fail`.

| Difference | Upstream | ooxml-rs | Why |
| --- | --- | --- | --- |
| References after `insert_*`/`delete_*` | not rewritten (`worksheet.py` L689–760) | rewritten | decision 4 (stale references) |
| `ws.title = new` | other sheets' formulas keep the old name | rewritten | decision 4 |
| Cached formula values on save | dropped | kept | ADR-0001; compared by rule (§ 9) |
| Covered cells after `unmerge_cells` | deleted with their styles (`worksheet.py` L636–638) | kept | decision 4 (no data dropped) |
| Borders around a merged range | re-applied (`mcr.format()`) | not | `merge_cells` keeps the cells' own borders |
| Cell proxy identity | `ws["A1"] is ws["A1"]` | `False` | proxies are not cached (§ 2) |
| Cell proxy after a structural edit | moves with its content | `StaleCell` refusal | § 2; Q4 |
| Read-only access creating cells | persists in memory, counted by `max_row` | counted by the touched coordinates, same `max_row` | equal within a run; § 5 |
| `int` beyond ±2^53 | written as given | stored as `f64` | the binding's number type |
| Negative `timedelta` | written | refused (`ValueError`) | the binding's date conversion |
| `cell.value = ""` | not written; reads back as `None` | an empty shared string; reads back as `""` | ooxml-rs writes what the script set (S1 c01) |
| Row heights after `insert_rows`/`delete_rows` | `row_dimensions` stay at their row numbers | move with their rows | ooxml-rs moves the whole row, as Excel does (S1 c23) |
| `datetime`/`time`/`timedelta` with microseconds | written to full precision | rounded to milliseconds | the Rust date type (#752) |
| Dates before 1899-12-31 (before 1904-01-01 in a 1904 workbook), e.g. `1899-12-30` | written | refused (`InvalidInputError`, Rust `DateOutOfRange`) | the Rust date type (#752) |
| Active sheet saved after `remove` leaves the index out of range | no `activeTab` (Excel opens the first sheet) | the native `activeTab`, clamped to the last sheet | G-W7 cannot write "none"; the getter still returns `None` as upstream |
| Active sheet saved when the index is on a hidden sheet | `activeTab` = the index-th visible sheet (none when there are too few visible sheets), and `wb.active` becomes that sheet after the save | the native `activeTab` (the write-back is skipped: G-W7 refuses a hidden sheet); `wb.active` unchanged by the save | upstream's writer rule (`visible_sheets[idx]`); the getter matches only before a save |
| `cell.value = "==x"` | formula text `=x` | refused (`InvalidInputError`) | the native formula check; nothing written |
| Date read back after a write | the Python type written (`time`, `date`, …) in the session | typed by the cell's number format | the file keeps only the serial and the format |
| Integral `float` read back (`2.0`) | `2.0` in the session | `2` | the file keeps no number type |
| A new cell in a column that has a style (`<col style>`) | style 0 | the column's style, as Excel gives it | the native cell write (c40) |
| Solid `PatternFill` without `bgColor`; a `Side` without a colour | no `bgColor`; no `color` | `bgColor indexed="64"`; `color auto="1"` (Excel's own forms, same look) | the native fill and border writers (c41, c42, c44) |
| `cell.border = Border()` (no sides) | a new `xf` with an empty border | the cell keeps style 0 (same look) | the native border write finds the default border (c42) |
| `wb.save` after `load_workbook(data_only=True)` | formulas replaced by cached values | `UnsupportedFeatureError` | M1 does not turn formulas into values |
| Formula written after `load_workbook(data_only=True)` | written; reads back as `"=text"` | `UnsupportedFeatureError`, nothing changed | the native read would return no value (§ 6) |
| Saved `activeTab` after `move_sheet`/`create_sheet` before G-W7 lands | the index unchanged | follows the moved sheet (native sheet operations) | goes away with G-W7 (S1 c16) |
| `copy_worksheet` of a sheet from another workbook | leaves an empty `"<title> Copy"` sheet, then fails | `ValueError`, nothing changed | fail closed (C1 c38) |
| `column_dimensions["D"]` inside a stored `C:E` range, then set | writes an overlapping `<col>` | splits the range | the file stays valid |
| Reading `column_dimensions["A"]`/`row_dimensions[3]` (even without setting anything) | creates the entry; the save writes `<col width="13" customWidth="1">` / an empty `<row>` | a fresh default entry that is not stored | a read must not change the file (§ 6) |
| `append` into a covered cell after `merge_cells` (c46) | replaces the `MergedCell` with a plain cell | `RefusedError`, nothing changed | the native refuses a write into a covered cell; fail closed |
| `ws.merged_cells` | the live `MultiCellRange` (`add`, `remove`) | a snapshot (`in` works as upstream); those operations raise `UnsupportedFeatureError` | use `merge_cells`/`unmerge_cells` |
| `freeze_panes = …` on a sheet whose first `sheetView` has `workbookViewId` ≠ 0 | writes the first view | `UnsupportedFeatureError` before any write | the native writes view 0 (note on `freeze_panes`) |
| `ColumnDimension`/`RowDimension` fields other than width, height, hidden (`outline_level`, `collapsed`, `bestFit`, `style`, `group()`) | read and written | `UnsupportedFeatureError` at the access | § 5 |
| `Alignment(indent=1.5)` (also `relativeIndent`, `readingOrder`) assigned to a cell | written as given | `UnsupportedFeatureError`, nothing changed | the native writes integers |
| A style value changed after it was assigned to a cell (`cell.font = ft; ft.name = "x"`) | the cell reads and saves the changed value (the style array holds the same object) | the cell keeps the value as assigned (a snapshot) | the rule of § "M2 scope" row 3b; c59 |
| `GradientFill` with fewer than two stops, a first stop not at 0 or a last stop not at 1, stops out of order, a fractional or ≥ 360 `degree`, path offsets on a linear fill, or a `degree` on a path fill (G) | written as given | `RefusedError` (stops) or `UnsupportedFeatureError` (the rest), nothing changed | the native gradient model has integral degrees and the Excel stop rules; c63, `test_openpyxl_compat_g.py` |
| A colour typed in lowercase hex (`Side(color="ff0000")`) (u15) | stored as typed | stored uppercase | the native writer; the harness compares the stored string |
| `wb.save(path)` while a handle is open on the target file (the tutorial's `NamedTemporaryFile` example, u05) | the file is truncated and rewritten in place; the handle reads the new bytes | the file is replaced (temporary file and rename); the handle reads nothing | the native atomic save (ADR-0023); no partial file is ever visible |
| `ws["E3"] = ArrayFormula("E2:E11", …)` (the anchor is not the ref's first cell) (A-write, c78) | written as given | `RefusedError`, nothing changed | the native array write needs the anchor at the range's first cell |
| Constants already in the result cells of an `ArrayFormula` (A-write, c77) | read back as constants | kept and read as cached results while the array's inputs are not written in the session; if an input was written first (c77), the save strips them and they are gone from the file | R3 strips the result range of a new array whose input changed in the session (the sequential call, which wrote the input before the anchor existed, would keep them; history independence) |
| Upstream documentation examples using features outside M1: `Workbook.template`, `Workbook.iso_dates` (u04, u10) | work | `UnsupportedFeatureError`, nothing changed | § 6 fail closed; candidates for M2 |
| `NamedStyle(name="X")` added when a style `"x"` exists (N) | accepted (names compared exactly) | `ValueError` ("exists already"), nothing changed | the registry folds case, as Excel does (ADR-0024 note "Three ops", (b)) |
| A `NamedStyle` changed after `add_named_style` (`ns.font = …`) (N) | the change reaches the saved style | `UnsupportedFeatureError` | a named style is written when added (a snapshot, as row 3b) |
| `insert_rows`/`delete_rows`/… on a sheet with a hyperlink (H, c82) | the link stays at the `ref` fixed when it was assigned (`worksheet/_writer.py`) | the link moves with its cell | owner decision 4 of 2026-12-27: the native keeps links with their cells (ADR-0018) |
| `cell.hyperlink = x` on a merged range's non-anchor cell, or inside a multi-cell link `ref` (H, `test_openpyxl_compat_h.py`) | `AttributeError` (`MergedCell`) / the link is added over the range | `RefusedError` / `UnsupportedFeatureError`, nothing changed | upstream's `MergedCell` is not a supported write target; the native refuses overlapping links |
| A `Hyperlink` read back (H, c95) | `id` is the relationship id; a target with `#fragment` stays one `target` | `id` is `None`; a `#fragment` of a URL is `location` (Excel's form); assigning a read link with a URL target and a location writes both | the native model resolves relationships and splits the fragment (ADR-0014 §4); a file target with a location raises `UnsupportedFeatureError` |
| `cell.hyperlink = "#Sheet2!A1"` (H, c95) | the relationship target is `#Sheet2!A1` | an internal link with `location="Sheet2!A1"`; the empty cell's value is still `"#Sheet2!A1"`; the sheet must exist (`UnknownSheet` otherwise) | the native escapes `#` in a file target, which Excel cannot open; the location is what Excel opens |
| `cell.hyperlink = "#"` or `"#…"` that is not a formula reference (`"#Sheet 2!A1"`) (H) | written as the relationship target | `InvalidInputError` (`InvalidFormula`), nothing changed | the location is parsed as a reference (`check_location`); Excel cannot open such a link either |
| A replaced or removed external link (H) | the saved file has no relationship for it | the relationship stays in the sheet's `.rels` (several links may share it) | ADR-0014 §4: relationships are not deleted; Excel drops the unused one at its next save |
| `cell.style` on a cell whose `xfId` names no `cellStyle` (N) | `"Normal"` or the index's fallback | `UnsupportedFeatureError` | the layer does not guess a name (§ 6) |
| `CellRichText` with an empty string, or no element (RT, c91) | written (`<t/>`, `<is/>`) | `RefusedError` (`InvalidInputError`), nothing changed | the native refuses an empty run and an empty rich string, as Excel does |
| A control character inside a `CellRichText` string (RT) | written raw (an invalid file) | escaped as `_x0001_` | the native string writer; upstream's `cell.value` check (`IllegalCharacterError`) does not apply to rich text either |
| `InlineFont(outline=…)`, `shadow=…`, or `strike`/`condense`/`extend` = `False` (written as `val="0"`); a number inside a `CellRichText` (RT) | written (the number is not: `to_tree` fails) | `UnsupportedFeatureError`, nothing changed | the native run font has no `outline`/`shadow` and writes no `val="0"` (as `Font(bold=False)`, #873) |
| `b=False` or `i=False` of an `InlineFont` (RT) | not written (upstream's `b`, `i` default to `False`) | not written | the same file; an explicit `False` reads back as an unset field, both read `False` |
| A `CellRichText`, `TextBlock` or `InlineFont` changed after the cell was assigned (RT; the documentation's `rich_string1[3].text = "fun"` is before the assignment) | the change reaches the saved file | the file keeps the value as assigned; the session still reads the same object, so it then disagrees with the file | the rule of § "M2 scope" row 3b: the write is one native call at the assignment |
| A structural edit (`insert_rows` …) after a `CellRichText` assignment (RT, c93) | the moved cell reads the same `CellRichText` | the sheet's record is dropped, so the moved cell reads its plain text until a reload with `rich_text=True` | the layer's record is by coordinate and is not moved (§ "M3 scope" row 4) |
| Rich runs of a file the loader reads with `rich_text=True` (RT) | `b="0"`, `i="0"` read as `False`, an absent flag as `False` | the same; `outline`/`shadow` read `True` when present, `strike`, `condense`, `extend` `True` or `None` (`val="0"` reads as absent) | `declared_rich_text` reads presence, not `val` |
| A `Comment` changed after `cell.comment = c` (`c.text = …`, `c.width = …`) (CM, c86) | the cell holds the same object: the save writes the change | the note is written at the assignment; the change does not reach the file | a snapshot, the rule of § "M2 scope" row 3b; assign again to change it |
| `ws["A1"].comment is c` after `ws["A1"].comment = c` (CM, u26) | `True` (the cell holds `c`) | `False`: every read of `cell.comment` builds a new `Comment` from the file | no object is kept for a note; `==` (text and author) holds |
| `.width`/`.height` of a comment read from a file (CM) | `144` / `79` (the dimensions are lost upon reading, the page says so) | the size its VML shape declares in px (the default only when it declares none) | the native reads the shape; a script that wrote a size reads it back |
| `cell.comment = c` on a non-anchor cell of a merged range (CM, c85) | `AttributeError` (`MergedCell.comment` is a class attribute) | `RefusedError`, nothing changed; `= None` on such a cell is refused the same way when a note from a file is there (a no-op when none is), and reading it returns that note (upstream: `None`) | the layer's merged-cell rule (§ "M3 scope" common rules) |
| `cell.comment = c` or `= None` on a cell with a threaded comment (CM, c84) | the legacy note is overwritten or dropped, and the thread is lost at save | `RefusedError`, nothing changed | the thread is not lost silently (§ 6); reading gives the fallback note, as upstream |
| The note box of a comment written (CM) | no `x:Anchor`; Excel places the box itself | the shape also carries an `x:Anchor` whose end is computed from the same size | the native shape writer always writes one; Excel draws the box from it |
| `cell.comment = c` with a `width`/`height` that is not a non-negative `int` (a `float`, a negative), or is `0` or over 100000 (CM) | written as typed | `UnsupportedFeatureError` (not a non-negative `int`) or `InvalidInputError` (0 or over 100000 px), nothing changed | the native size is whole pixels in 1..=100000 |
| Inputs upstream accepts that Rust refuses (`SharedFormulaMaster`, `ArrayResultCell`, overlapping merges, …) | written | `RefusedError` | ADR-0023 §11.3; counted as **fail** by the harness, not as a known difference, until each is decided |
| `wb.defined_names["x"] = DefinedName("_xlnm.Print_Area", …)` (DN, c90) | written as given | `UnsupportedFeatureError`, nothing changed | built-in names keep their own APIs; `defined_names` lists no `_xlnm.*` name (upstream lists the global ones other than three) |
| A `DefinedName` with an invalid name (`"1bad"`), one that differs from an existing name of the scope only in case, or an empty or missing `attr_text` (DN, c90) | written | refused (`RefusedError`/`InvalidInputError`, or `UnsupportedFeatureError` for the text), nothing changed | the native validates new names and finds names case-insensitively, as Excel does |
| A `DefinedName` with `description`, `help`, `customMenu`, `statusBar`, `function`, `vbProcedure`, `xlm`, `functionGroupId`, `shortcutKey`, `publishToServer`, `workbookParameter`, or a `localSheetId` on a workbook-level name (DN, c90) | written | `UnsupportedFeatureError` at the assignment | the native writes name, formula, comment and hidden only; a name read from a file has these as `None` |
| A `DefinedName` (or `wb.defined_names` itself) changed after assignment or read (DN) | the change reaches the saved file; `wb.defined_names["x"] is defn` | a snapshot: the change does not reach the file; a new object each read | the rule of § "M2 scope" row 3b; assign again to change a name |
| `hidden=False`; a file's `hidden="0"`; `del` of a name that formulas use (DN) | `hidden="0"` written; a file's `hidden="0"` reads as `False` | no attribute for `hidden=False`; a file's `hidden="0"` reads as `None`; the formulas that need a deleted name are stripped | the native holds `hidden` as a flag; the native strips what a removed name leaves undefined (ADR-0031 §3). A replace is in place, so the name keeps its position and its other attributes; names are written in the order the file has, not globals first |
| `Image(...)` of a BMP, EMF, WMF or any format other than PNG, JPEG, GIF (IM, c112) | converted to PNG through Pillow and written | `UnsupportedFeatureError` at `Image(...)`, nothing changed | no Pillow (M3 decision 2); `drawing/image.py` L47–52 |
| `Image(pil_image)` for an in-memory `PIL.Image` (no source file), or one whose file is closed (IM) | saved by re-encoding or re-reading the file at save | `UnsupportedFeatureError` | the bytes are read when `Image(...)` is built; a PIL image is detected by its `fp`, Pillow is never imported |
| `img.width`/`img.height`/`img.anchor` changed after `ws.add_image(img, …)` (IM) | the change reaches the saved file (the sheet holds the same object) | the picture is written at `add_image` with the size and cell as they were; the change does not reach the file | a snapshot, the rule of § "M2 scope" row 3b |
| `ws.add_image` with an `img.width`/`img.height` that is `0`, negative, not a number, or past the EMU limit (IM) | written as typed (negative sizes too) | `UnsupportedFeatureError` (negative, not a number) or `InvalidInputError` (0, past the limit), nothing changed | the native refuses an empty or invalid extent |
| Rows or columns inserted or deleted at or above (left of) a picture's cell (IM, c113) | the anchor stays at its cell | the native moves the one-cell anchor with its cell (ADR-0018 §3.6.3; #896) | owner decision 4 of 2026-12-27 (no silent inconsistency); the same rule as for validations and conditional formats |
| `ws._images` and the pictures of a loaded file (IM) | a loaded file's pictures are listed and saved again | not provided (`UnsupportedFeatureError`); the native keeps a loaded file's pictures untouched | § "M3 scope" row 7 |
| A `DataValidation` that overlaps another one of the sheet (at registration, `dv.add` or an assignment) (DV, c98) | both are written | `RefusedError` (`ValidationOverlap`), nothing changed, the Python object keeps its `sqref` | Excel repairs overlapping validations; the native refuses them (ADR-0014 §5) |
| A `DataValidation` of a kind the native does not write: a `whole`/`decimal`/`date`/`time`/`textLength` type with no `formula1` (u42), a `list` or `custom` with an `operator` or `formula2`, a type-less one with a formula, an `imeMode` (writing only; a file's `imeMode` reads) (DV, c98) | written as given | `UnsupportedFeatureError`, nothing changed | the native writes only the forms ADR-0014 §5 defines; `between`/`notBetween` without `formula2` (and the reverse) is `InvalidInputError` |
| `formula1="=X"` (a custom rule, u44); `operator="between"`; `errorStyle="stop"` (DV) | the text, the attributes as typed | the leading `=` is dropped (the file holds `X`); the attributes of the default value are not written | the native writes formulas without `=` and no attribute for a default; the harness reads `operator` and `errorStyle` with their defaults |
| A list longer than 255 characters, an item with a comma, a message over 255 characters, a formula on another sheet (DV) | written | refused, nothing changed | Excel's limits; the native checks them (ADR-0014 §5) |
| `insert_rows`/`delete_rows`/`insert_cols`/`delete_cols` on a sheet with validations (DV, c99) | the validations stay where they were | the native moves them (ADR-0018); a `DataValidation` registered before the edit is detached, even when the edit is refused (the generation is advanced first, as for `StaleCell`): a later `add` or assignment raises `UnsupportedFeatureError` (register a new one) | owner decision 4 of 2026-12-27 (no silent inconsistency); `move_range` detaches the same way (ADR-0041 § 4) |
| `move_range(..., translate=True)` with offsets of mixed sign and a reference that leaves the sheet above or left (c122) | `TranslatorError` | `RefusedError` `("move", "OffSheet")` (`TranslatorError` when both offsets are <= 0) | `OffSheet` carries no direction (ADR-0041 § 4) |
| Order of validations in the file; `ws.data_validations` of a loaded sheet (DV) | registration order; a live list | a validation that is rewritten moves to the end; the read is a snapshot list of new objects (changing one does not reach the file); a rule with an x14 rule or a value outside ECMA-376 (an `imeMode` of the 11 values reads) raises `UnsupportedFeatureError` at the read | the harness does not compare the order; § "M3 scope" decision 3 |
| Registering the same `DataValidation` twice or on another sheet (DV); a rule of a file with an invalid `sqref` (DV) | the list gets it again (both sheets get it); (the read keeps the rule) | `UnsupportedFeatureError` for the second registration, nothing changed; reading a rule with an invalid `sqref` raises `ValueError` (`CellRange`) | a `DataValidation` is bound to one sheet at a time (it is live); the read builds each rule's `sqref` as upstream's `MultiCellRange` does |
| A `DataValidation` changed after `ws.add_data_validation` (DV, c97) | the change reaches the saved file | the same: the object is live (written at each change); a refused change leaves the object as it was | § "M3 scope" row 5 |
| A rule whose priority is taken: `Rule(priority=n)` with `n` used on the sheet, or the number upstream computes (`max_priority`: the count of the sheet's rules, loaded ones included, plus 1) when an explicit one holds it (CF, c103) | the duplicate is written | the next free number is used and set on the rule (`rule.priority` reads it) | the native refuses duplicate priorities (its rules and x14 rules share one number space) |
| A rule changed after `conditional_formatting.add` (`rule.formula = …`, `rule.dxf.fill = …`), and any object read from `ws.conditional_formatting` (CF) | the change reaches the saved file (the list holds the objects) | the rule is written at the call; reads are snapshots | as row 3b; `ws.conditional_formatting[rng][0] is rule` is `False` |
| A rule with a formula on another sheet, a `DifferentialStyle` with `alignment`, `protection` or `extLst`, `Rule.dxfId`, `extLst`, an attribute the rule's type does not write (`rank` on a `cellIs`), a `cellIs` without `operator`, a `containsText`/`beginsWith`/… or blank/error rule without exactly one formula, an `iconSet` with `percent`, `reverse=False` or `showValue=True`, a `dataBar` without a colour, a `colorScale` without one colour per threshold, `stopIfTrue=False`, a threshold whose `val` is a cell reference or that has `gte` (CF, c104) | written | `InvalidInputError` (other sheet) or `UnsupportedFeatureError`, nothing changed | the native writes the 2007 forms from its own model (it writes the text rules' formula itself, writes no `percent`, `reverse="0"` or explicit booleans) and refuses a formula on another sheet |
| `PatternFill(fill_type='solid', …)` in a `DifferentialStyle` (CF, c100, c102, u52) | written as `patternType="solid"`; reads back `fill_type='solid'` | written without `patternType` (Excel's own form for a `dxf`: the native has no explicit-solid dxf fill); reads back `fill_type=None`, colours equal. A solid fill whose `fgColor` is not its `bgColor` raises `UnsupportedFeatureError` | Excel paints a patternless `dxf` fill from `bgColor`, so a different `fgColor` would show another colour than upstream's explicit `solid` |
| `numFmt=NumberFormat(numFmtId=n, formatCode=…)` in a `DifferentialStyle` (CF) | written with that id | the code is written; the registry allocates the id (`numFmtId` is not kept) | an id is a registry detail; `formatCode` is what the cell shows |
| A conditional format after `insert_rows`/`delete_rows`/`insert_cols`/`delete_cols` (CF, c105) | stays at its cells' old addresses | moves with its cells (the native, ADR-0018; owner decision 4 of 2026-12-27) | the "Structural edits and these features" rule |
| `del ws.conditional_formatting[rng]`; a sheet with an x14 conditional format (an icon set with custom icons, a standalone data bar) read through `ws.conditional_formatting` (CF) | `del` removes the range; upstream drops the x14 rules on load | `UnsupportedFeatureError` at the access (the read, not the add, and not load) | no Journal op removes a rule yet; an x14 rule has no `Rule` form. A 2007 `dataBar` with an x14 extension reads as its base rule |
| A conditional format whose `dxfId` names no differential style, from a file (CF) | `IndexError` at load | `UnsupportedFeatureError` at the first read of the sheet's conditional formatting (`add` still works) | the native reads such a rule as one with no format; the layer refuses to return it silently as unformatted |

Not differences (the layer reproduces upstream): `Workbook()`'s first sheet is named `"Sheet"`
(the layer renames the Journal's default sheet at creation); `create_sheet()` names `Sheet1`,
`Sheet2`, … (upstream's `_add_sheet` rule); `copy_worksheet` names `"<title> Copy"`; control
characters raise `IllegalCharacterError` (§ 3).

## Milestones

| Milestone | Scope | Done when |
| --- | --- | --- |
| **M1** | § 1–§ 10: values, formulas, dates, number formats, font/fill/border/alignment, merges, widths/heights, freeze panes, sheet operations, structural edits | every M1 corpus case is pass or pass (known difference) on the scoreboard, and the tracking issue is closed |
| **M2** (§ "M2 scope", owner 2026-12-29) | style reads (the M1 gap), the M1 corpus's fail-closed features (most need Journal and binding exposure of existing Rust readers/writers): `FORMULAE`/`Tokenizer`/`Translator`, `Color` objects, cell `Protection`, `GradientFill`, row/column styles, `NamedStyle`, page setup, `ArrayFormula`; #824 | every M2 unit merged with its corpus cases; the scoreboard's known count reduced as listed; tracking issue closed |
| **M3** (§ "M3 scope", owner 2026-12-30) | hyperlinks, comments, defined names, `rich_text`, data validation and conditional formatting (written and read), images (no Pillow); `move_range` last, after its own ADR (ADR-0024 P6) | every M3 unit merged with its vendored upstream examples and own cases; no fail on the scoreboard; tracking issue closed |
| M4 (later) | charts, pivots, `write_only` streaming | — |

### M2 scope (owner 2026-12-29)

The owner asked for M2 to be ranked by how many of the 37 known differences on the M1 scoreboard
(`docs/compat/openpyxl.md`, after #829) each unit removes. 21 of the 37 are differences by design or native limits
(owner decision 4, the native date range and types and formula parser, Excel's own forms,
all-or-nothing writes, atomic save) and stay. The other 16 are fail-closed refusals; each case stops at its **first**
unsupported access, so a unit removes a case only if the case passes after it (a later line may hit
another gap, noted per case).

| Order | Unit | Cases it targets | Rust needed | Notes |
| --- | --- | --- | --- | --- |
| 1 | **S-R style reads**: `cell.font`, `.fill`, `.border`, `.alignment` read through G-R1 `cell_styles` (already exposed); colours read as `Color` with `.theme`/`.tint`/`.indexed`/`.auto` too; a `"not_expressible"` group raises `UnsupportedFeatureError` | none (no M1 corpus case reads a style) | none | **An M1 gap**: § 4 specified the reads (G-R1) but C2 wired only the writes, and the corpus did not read a style, so the M1 bar did not catch it. First because real scripts read styles (`copy(cell.font)`). Own corpus cases for each group, a theme colour and a named-style cell (`xfId ≠ 0`). |
| 2 | **F formula utilities**: `openpyxl.utils.FORMULAE`, `openpyxl.formula.Tokenizer`, `openpyxl.formula.translate.Translator` | u08, u22, u23 (3) | none | Pure functions over strings in upstream (`utils/formulas.py`, `formula/tokenizer.py`, `formula/translate.py`), vendored from 3.1.5 with the MIT notice (as the corpus, § 9). No workbook state, so no ooxml-rs semantics to decide. |
| 3 | **C `Color` objects**: `Color(rgb=…)` given anywhere a colour is accepted; `Color(theme=…, tint=…)`, `Color(indexed=…)` | u24 (1) | theme/indexed **writes**: the binding's `color_arg` takes rgb strings only, so the binding (and the Journal setters, if they lack the forms G-R1 reads) need the theme/indexed/auto forms | constructing the values (all u24 needs) is python-only. |
| 3b | **V style values as upstream objects**: `copy(Font(...))`, `font.copy(...)` and attribute assignment on a style value that is not attached to a cell (upstream's plain style objects are mutable; only the cell's proxy is immutable) | u12 (1, with 3) | none | changes § 4's "immutable value classes": a value becomes a snapshot when assigned to a cell, so a later change to it does not reach the cell (upstream does not copy, see the M2 C/V note). |
| 4 | **P cell `Protection`** (`locked`, `hidden`) read and write | u11 (0: stays known) | a G-W setter for the `xf` protection group (read exists: `registry/read.rs` `protection_from_node`) | u11 then stops at further refusals: `Font(bold=False, …)` (native writes no `val="0"`), `Border(diagonal_direction=…, vertical=…, horizontal=…)`, a colour-only `Side` and `PatternFill`. Each needs its own native form; listed here, not scheduled. |
| 5 | **G `GradientFill`** | u15 (1) | gradient write in `set_fill` (read exists: `gradient_from_node`) | |
| 6 | **D row/column styles**: `column_dimensions[c].font`/`.fill`…, `row_dimensions[r].font`… | u14 (1) | `<col style>`/`<row s customFormat>` setters (`layout.rs` has style-index setters; Journal and binding exposure needed) | uses the style writers. |
| 7 | **N `NamedStyle`**: `wb.add_named_style`, `cell.style = "name"`, built-in names | u18 (1) | `cellStyleXfs`/`cellStyles` writes | the largest unit; split into its own ADR note before implementation if the Journal needs a new op. |
| 8 | **L page setup**: `ws.page_setup.orientation`, `ws.ORIENTATION_*`, `paperSize`, `fitTo*` | u17 (1) | Journal and binding exposure of `layout.rs` `page_setup`/`set_page_setup` | |
| 9 | **A `ArrayFormula`** read and write | u09 (1) | an array-formula write in the Journal and binding (none today) | § 3 refuses array formulas today. |
| 10 | **#824** (unfreeze without a pane; n1) | none | none | small; any time. |

Not in M2: `move_range` (u20; ADR-0024 P6, M3), the `data_only` save and formula write (c34, c35;
§ 10), `Workbook.template` (u04) and `iso_dates` (u10) (content type and ISO date cells; no demand
seen), and #818 (deferred by the owner). If every unit lands and each targeted case then passes,
the known count falls from 37 to 27 (10 cases; u11 stays, see unit 4); a case that hits a further gap after its target
is reported in the unit's PR and stays known until that gap is closed.

Units 6 (D), 7 (N) and 9 (A-write) need new Journal ops; their design is ADR-0024's post-acceptance note "Three ops for ADR-0039 M2" (2026-12-29), and each lands its Part A method, Journal op and oracle 1 entry with the unit.

Each unit follows the M1 pattern: Rust exposure (if any) in `journal/public.rs` + `workbook.rs` +
`_native.pyi`, the python layer, a `test_openpyxl_compat_<unit>.py`, corpus cases, known-differences
and scoreboard regenerated; `Err ⇒ byte-identical` for every refusal.

### M3 scope (owner 2026-12-30)

M2 closed with every targeted case but u15 passing (#835). M3 covers the sheet features scripts
add around their data. The M1/M2 corpus exercises none of them except `move_range` (u20), so each
unit **vendors the upstream documentation examples for its feature** (openpyxl 3.1.5 docs, MIT,
same rules as § 9: fetched as untrusted input, rewritten to save to `OUT`, attributed in `NOTICE`)
from the page named in its row, and adds own cases; where no page has an example, own cases only.
The scoreboard's total grows and its fail count stays 0. (Revised after
`0039-opus-review-m3-round1.md`.)

Owner decisions (2026-12-30, all as recommended):

1. `move_range` is the **last** M3 unit and needs its **own ADR** first (ADR-0024 P6, the reference
   semantics of a move: formulas inside and outside the moved block, merges, and the per-cell
   features below). It is still in M3's done-when.
2. Images do **not** need Pillow: the native reads the pixel size from the image header; a
   `PIL.Image.Image` opened from a file or bytes is also accepted (its source bytes are used).
3. Data validation and conditional formatting are **written and read**. Reads return snapshot
   objects (changing a read object does not change the file, as § 4's style reads); a rule the
   value classes cannot express raises `UnsupportedFeatureError` at the access, not at load.

Common rules. Every write is one native call that is all-or-nothing (`Err` ⇒ byte-identical; a
refusal leaves the session usable); a call that needs several Journal ops logs them as one call
(`begin_call`/`end_call`, exposed only through the unit's own public method). Assignment
**replaces** as upstream does (an existing link, note or rule set on the same target is removed
in the same call); assigning `None` where there is nothing is a no-op. A hyperlink or comment on a
merged range's non-anchor cell raises `RefusedError` (upstream's `MergedCell` has the attributes
as class-level `None`, `cell/cell.py` L313–314; writing to it is not a supported upstream use).

| Order | Unit | Upstream API (doc page) | Rust needed | Notes |
| --- | --- | --- | --- | --- |
| 1 | **H hyperlinks** | `cell.hyperlink = "https://…"` or `Hyperlink(…)` (external `target`, internal `location`, `tooltip`, `display`); `= None`; read `cell.hyperlink` (no doc page: own cases) | a Journal public `set_hyperlink(sheet, cell, link)` that removes a link whose `ref` is exactly that cell and sets the new one in one call, `remove_hyperlink` that is a no-op without a link; a Journal read over `Worksheet::hyperlinks` | a cell inside a multi-cell link `ref` (from a file) raises `UnsupportedFeatureError` on write and reads the range's link. Upstream sets an empty cell's value to the target or location (`cell/cell.py` L245–246); the layer does the same in the same call. No automatic `"Hyperlink"` style (upstream sets none). |
| 2 | **CM comments** | `cell.comment = Comment(text, author, height=79, width=144)`; `= None`; read `.text`, `.author`, `.width`, `.height` (`comments.rst`) | **a note size in the native note model** (today `NoteBox` has none and the shape is fixed): width and height in px written into the VML shape style as upstream (`comments/shape_writer.py` L79–84), and the shape's `x:Anchor` end computed from the same size (Excel draws the box from the anchor; upstream writes none); a Journal public `set_comment` (remove the cell's note, then add) and `remove_comment`; reads over `note_text`/`cell_notes` and the new size | a `Comment` already bound is copied (`cell/cell.py` L291–294). A cell with a threaded comment reads its legacy note when the file has one, else raises. A later change to a bound `Comment` does not reach the file (§ 10, as row 3b). |
| 3 | **DN defined names** | `wb.defined_names[name] = DefinedName(name, attr_text=…, comment=…, hidden=…)`, `.add`, `del`; `ws.defined_names` (sheet scope); `DefinedName.destinations`; reads (`defined_names.rst`) | **removal of a name and its `hidden` flag** (neither exists: `set_defined_names` only sets name, formula, scope and comment); then Journal public methods | `_xlnm.*` names stay with their own APIs (print titles are § 5's); writing one through `defined_names` raises. Sheet scope follows the sheet across `move_sheet` (the Journal logs sheet ids). |
| 4 | **RT rich text** | `cell.value = CellRichText([TextBlock(InlineFont(b=True), "a"), "b"])`; `load_workbook(rich_text=True)` (`rich_text.rst`) | **a rich-string write with declared run fonts** (today `CellCall::RichString` needs a full `Font` with name and size per run, so a plain run or `InlineFont(b=True)` cannot be written): a Part A `set_rich_string_declared` over `DeclaredFont` runs (as G-W5 did for cells) and its `CellCall` variant, a content op with the rules of `RichString`; reads through `declared_rich_text` | without `rich_text=True` a rich cell reads as its plain text (as upstream). A cell the script wrote with a `CellRichText` reads back as that `CellRichText` in the session whatever the flag (upstream keeps the assigned object); after a reload the flag decides. The layer's record of such cells is cleared for the cell by any later write to it and for the sheet by a structural edit or `move_range` (as § 2's prefetch rule). An `InlineFont` field the native cannot write raises (as `Font(bold=False)`, #873). |
| 5 | **DV data validation** | `DataValidation(type, operator, formula1, formula2, allow_blank, showDropDown, prompt/error fields, sqref)`, `ws.add_data_validation(dv)`, `dv.add(cell_or_range)`; read `ws.data_validations.dataValidation` (`validation.rst`) | a Journal public `replace_validation(sheet, old_sqref, new_sqref, validation)` (remove the exact old `sqref` if any, add the new one, one call); a typed read over `validation_rules` | A DV registered with `add_data_validation` is **live**: the layer writes it at registration (if its `sqref` is not empty) and rewrites it with `replace_validation` at each `dv.add` and each attribute assignment, so the file always holds what upstream would write at save (`worksheet/datavalidation.py` L143–147 reads `sqref` at save) and nothing is deferred to `save`. A structural edit or `move_range` on the sheet **detaches** its live DVs (the native has moved their ranges; a later change to a detached DV raises `UnsupportedFeatureError`). When the native refuses a change, the Python object is left as it was before the change, so its recorded `sqref` stays the file's. Overlapping validations are refused (upstream writes them; § 10). `replace_validation` moves the validation to the end of the sheet's list; the harness does not compare validation order. Read DVs are snapshots, not live. An empty-`sqref` DV writes nothing (upstream drops it, L199). |
| 6 | **CF conditional formatting** | `ws.conditional_formatting.add(range, rule)` with `CellIsRule`, `FormulaRule`, `ColorScaleRule`, `IconSetRule`, `DataBarRule`, `Rule(type=…, dxf=DifferentialStyle(font, fill, border, numFmt))`; read `ws.conditional_formatting` (`formatting.rst`) | a Journal public `add_conditional_format(sheet, range, rule, dxf: Option<DxfFormat>)` that, in one call, applies `AddDxf` on the shadow and takes **the index the shadow returns** (an equal `dxf` is reused; `dxfs` are append-only and never compacted, ADR-0024 §7.1 R4, so the index is the saved one and replay reproduces it) and logs `AddConditionalFormat` with `CfMode::Add` and that index; **a typed CF reader** (new: today only `conditional_format_blocks` returns raw nodes) | written at the call (rules are not changed after `add` in the documented examples; a later change does not reach the file, § 10, as row 3b). **Priority:** the layer computes upstream's number (`max_priority` counts the rules added to the sheet's list, loaded ones included, `formatting/formatting.py` L61, L75–77), passes it explicitly, and sets it on the rule object. When that number (or a user's explicit `Rule(priority=n)`) is already taken on the sheet, upstream writes the duplicate and the native refuses it, so the layer takes the next free number instead and sets that on the rule; both cases are listed in § 10. No index reaches Python. An `x14` rule reads as `UnsupportedFeatureError`; a `dataBar` with an `x14` extension reads as its base rule. |
| 7 | **IM images** | `Image(path_or_filelike_or_PIL)`, `img.width`/`img.height`, `ws.add_image(img, "B2")` (no doc page with a runnable example: own cases) | **a pixel-size read** (today `natural_size` returns EMU at the image's own DPI, so a 72-dpi PNG would come out 4/3 too large); a Journal public method over `InsertImage` with a one-cell anchor and size `width × 9525` by `height × 9525` EMU from `img.width`/`img.height` as they are at `add_image` (upstream's pixel conversion) | no Pillow (decision 2). PNG, JPEG and GIF are stored as given; BMP, EMF and WMF (which upstream converts to PNG through Pillow) and other formats raise `UnsupportedFeatureError`; an in-memory `PIL.Image` with no source bytes raises. Reading a file's images (upstream's private `ws._images`) is not provided. A later change to `img` does not reach the file (§ 10). |
| 8 | **MR `move_range`** | `ws.move_range(cell_range, rows=0, cols=0, translate=False)` | per its ADR (ADR-0024 P6) | u20. The P6 ADR can be written while units 1–7 are implemented. |

**Structural edits and these features.** The native moves hyperlinks, notes, validations
and conditional formats with `insert_rows`/`delete_rows`/… (ADR-0018). It also moves image
anchors, one-cell ones included (ADR-0018 §3.6.3; #896; § 10, c113). Upstream
moves comments with their cells but writes a hyperlink at the `ref` fixed when it was assigned,
and leaves data validations, conditional formats and image anchors where they were. The layer
keeps the native behaviour (owner decision 4 of 2026-12-27: no silent inconsistency); each unit
lists its difference in § 10 with a case.

**Done when:** units 1–8 are merged, each with the vendored examples of its named page (or its own
cases where the row says so) passing or listed as known differences, the scoreboard has no fail,
and the M3 tracking issue is closed. Units 1–4 touch different features and can run in parallel
(they share `journal/public.rs`, `workbook.rs`, `_native.pyi` and `_core.py`, so each keeps one
marked block); 5 and 6 follow; 7 is independent.

## Alternatives and consequences

- **Wrap real openpyxl** (let openpyxl build the model, then patch our file from it): keeps every
  upstream behaviour but inherits its loss on load; rejected (owner decision 1).
- **Rust-side `Worksheet`/`Cell` pyclasses:** would hold indices into the Journal that structural
  edits invalidate, which ADR-0023 §11.1 rejects; the pure-Python proxy keeps all state owned.
- **Consequences:** per-access calls cost a lock and an FFI crossing each (measured in S1); the
  layer is a second Python API to maintain, kept honest by the scoreboard; upstream changes after
  3.1.5 are not followed until the pin is moved.

## Acceptance criteria for implementation

1. `from ooxml_rs.openpyxl import load_workbook, Workbook` works in the release wheel; no import of
   the real `openpyxl`.
2. Every § 7 method exists in `journal/public.rs` with a refusal test (`Err ⇒ byte-identical`) and
   a hand-written mutation that a test catches; the new Part A ops (G-W1b, G-W6) are in ADR-0024
   oracle 1, and a test checks that G-R1 returns the same result for a session-styled cell before
   and after save (session `xf` indices stay unexposed, ADR-0024 F12).
   (P2 is already on `main`.)
3. Unsupported attributes raise `UnsupportedFeatureError` at the access (test enumerates a list of
   upstream attributes from the § "Object model" table that are not in M1).
4. Harness, `known-differences.toml` and the scoreboard exist and run in the `python` CI job.
5. Every M1 corpus case passes (or passes with a listed difference); fixture-based cases satisfy
   the locality check.
6. ADR-0023 gets the § 2 note.
7. Date writes: for each of `datetime`, `date`, `time`, `timedelta`, a write to an unformatted cell
   and to a cell with a date format of another kind gives upstream's `number_format` (own corpus).
8. Threads: a test runs two threads on one `Workbook` proxy (one writing cells and renaming a
   sheet, one iterating `iter_rows` and reading titles) and checks that no read returns a value
   older than a write it observed to complete, and no call reaches the wrong sheet; plus two
   targeted races: a write through a Cell proxy against `insert_rows` (the write lands on the
   original cell or raises `StaleCell`, never on the shifted one), and a write against
   rename-then-`create_sheet` with the old name (it never reaches the new sheet). It runs on the
   free-threaded build when CI has one.
9. Stale proxies: `c = ws["A5"]; ws.insert_rows(1); c.value = 1` raises `StaleCell` and the saved
   file is byte-identical to saving without that line.

## Open questions

None. Q1–Q4 were answered by the owner on 2026-12-27 (§ "Owner decisions", 9–12); the option
texts are kept below for the record.

- **Q1 — `merge_cells` over values.** (A, recommended; **chosen**) clear covered cells like upstream and Excel
  (`MergeClearing`); (B) keep them (`merge_preserving_covered_values`), a known difference; (C)
  refuse when a covered cell has a value. (A) matches the script's intent; the loss is requested,
  not silent.
- **Q2 — `Workbook(write_only=True)`.** (A, recommended; **chosen**) `UnsupportedFeatureError` in M1;
  (B) accept and behave as a normal workbook (memory profile differs, API is a superset).

- **Q3 — `Font` without `name`/`size`** (review Q-A). (A, recommended; **chosen**) add G-W5 so the Rust side
  writes only the declared fields, as upstream; no data is invented, and the harness compares
  equal. (B) fill the workbook's default font's name and size and list it in § 10: quick, but
  every `Font(bold=True)` case becomes a known difference and the file differs from what the
  script said. (C) refuse: the style part of M1 becomes unusable for the commonest call. Until
  answered, the layer refuses (C) — the fail-closed default.
- **Q4 — Cell proxy after a structural edit** (review Q-B). (A, recommended; **chosen** for M1) refuse as stale
  (§ 2): small, never writes to the wrong cell. (B) shift live proxies like upstream: needs a
  per-sheet weak registry of proxies and a shift rule matching ADR-0018 (including deleted cells);
  can follow later without breaking (A)'s users, since it only turns errors into successes.
  (C) leave it as a silent known difference: rejected by § 6.

## Post-acceptance notes

- **Upstream corpus vendored:** `corpus/upstream/` holds 24 cases adapted from the openpyxl 3.1.5
  documentation pages in M1 scope (tutorial, usage, simple_formulae, datetime, styles,
  editing_worksheets, formula), with `NOTICE` (sources, MIT licence, adaptations, snippets and
  pages not vendored). `runner.py` wraps `print` into `record` for these cases only. Found by the
  corpus: `create_sheet` accepts a negative `index` as upstream's `list.insert` (u01); colour reads
  now give a read-only `Color` with `.rgb` instead of a `str` (u13, see § 4); `styles.Fill` is
  importable (base class of `PatternFill`, u14).
- **M2 S-R (style reads):** `cell.font`, `.fill`, `.border` and `.alignment` read the immutable
  values from G-R1 `cell_styles` (`styles/_read.py`); `Color` now carries `.type`, `.rgb`, `.theme`
  (+ `.tint`), `.indexed` and `.auto`, and compares by type, value and tint. A `"not_expressible"`
  group and a gradient fill raise `UnsupportedFeatureError` at the read. `.rgb` of a non-rgb colour
  (and the like) is refused, not returned: upstream gives its descriptor object there, which is not a
  plain value, and `isinstance(c.rgb, str)` is how scripts tell the types apart. A cell with no
  stored element reads as `cellXfs[0]` (new `default_cell_style(sheet)`, same dict shape as
  `cell_styles`); upstream's cells of a merged range other than its anchor read as defaults, ours as
  stored. Writing a read value back (`cell.font = cell.font`, `copy(...)`, `.copy(**kw)` with
  upstream's `DeprecationWarning`) works for rgb colours; a theme, indexed or auto colour is refused
  before any change (a later unit), except that a side colour `auto` and a solid fill's background
  `indexed 64` (what the native writes itself) are taken as "none". Differences kept, none in the
  corpus: an absent border side reads as `Side()` where upstream may give `None`; a side written
  without a colour reads colour `auto`; a solid fill without a background reads `bgColor` indexed 64;
  `Font.b`/`i` read `False` as upstream while the value remembers whether it was given, so only an
  explicit `False` is refused on write; upstream cannot assign `cell.font = other.font` (an
  unhashable proxy), here it works. The harness compares style values by fields (`compat_harness.norm`).

- **M2 F (formula utilities).** `utils.FORMULAE`, `utils.formulas.validate`, `formula.Tokenizer`/`Token`
  (`formula.tokenizer`) and `formula.translate.Translator`/`TranslatorError` are vendored from openpyxl 3.1.5
  (`openpyxl/utils/formulas.py`, `formula/tokenizer.py`, `formula/translate.py`; pure Python, MIT, `NOTICE`
  beside them), unchanged but for imports. `Translator` uses this layer's `utils.cell` functions. u08, u22 and u23 now
  pass; their `KNOWN_UNSUPPORTED` lines are removed.

- **M2 C/V (colour writes, Excel-made fonts, mutable values; #824).** *C:* `Color(theme=, tint=)`,
  `Color(indexed=)` and `Color(auto=True)` are written in `Font.color`, `PatternFill.fgColor`/`bgColor` and
  `Side.color`: the binding's `color_arg` also takes `{"theme": n, "tint": t}`, `{"indexed": n}` and
  `{"auto": True}` (the shape `cell_styles` reads); the Rust `Color` and the Journal setters already had the forms,
  so no Rust op changed. `set_declared_font` also takes `family`, `scheme`, `charset`, `vert_align`, `condense` and
  `extend` (the Rust `Font` has them; the last two need their `DECLARED_FONT_*` bit, which the binding sets), so
  `ws["B1"].font = ws["A1"].font` works for fonts of Excel-made files (pr837 m1). Still refused, before any change:
  `Font.outline`/`shadow` (no Rust `Font` field; the bits are read, never written), an explicit `False` for
  `b`/`i`/`strike`/`condense`/`extend` (`val="0"`; the Rust `Font` holds `bool`s, so it needs a tri-state type: a later
  decision), a non-integral `family` and a `charset` outside 0 to 255. A solid fill's background `indexed 64` and a
  side colour `auto` are still written as "none" (the native writes them itself, same bytes). *V (§ 4 changed):*
  style values are no longer immutable classes. Those built by a script, or copied with `copy()` or `.copy(**kw)`, take
  attribute assignment (rebuilt through the constructor, so aliases and validation are upstream's); those a cell read
  returns, with the values they hold, are frozen and raise upstream's message. Assigning a value to a cell writes
  it at once (a snapshot). **Correction:** upstream does not copy on assignment: `cell.font = ft; ft.name = "x"` changes what
  the cell reads and writes (the style array holds the same object; observed with 3.1.5 in c57 while it still mutated), a quirk that
  only reaches a cell by luck of hashing. Here the later change does not reach the cell, the rule of § "M2 scope" row 3b (line lead); no script that is
  right on upstream depends on the other behaviour. `Color` stays immutable (upstream's is mutable: a gap, no corpus case). u12 and u24 pass.

- **M2 L (page setup).** `ws.page_setup` returns a live `worksheet.page.PrintPageSetup` over the sheet's
  `pageSetup`; `orientation`, `paperSize`, `scale`, `fitToWidth`, `fitToHeight` and `fitToPage` (the
  `sheetPr/pageSetUpPr` flag, as upstream proxies it) read and write; `ws.ORIENTATION_*` and `ws.PAPERSIZE_*` are
  upstream's constants (strings; the descriptor converts `paperSize` to int). Rust: `Journal::page_setup` and
  `set_page_setup` over a new `BarrierCall::PageSetup` that carries `layout.rs`'s `PageSetup`; the
  oracle's allowed-diff set uses the existing `adr14_rows::PAGE_SETUP`. Fails closed at the access: setting
  any field to `None` or `orientation = "default"` (the native cannot remove an attribute), every other
  `PrintPageSetup` field (`copies`, DPI, `pageOrder`, ...), `ws.page_setup = ...` and a detached
  `PrintPageSetup()`. A stored `orientation="default"` reads as `None`. Upstream's `fitToPage` raises `AttributeError` on a loaded sheet (its `page_setup` has no parent worksheet); here it works. u17 passes; its `KNOWN_UNSUPPORTED` is removed.
- **M3 CM (comments):** `Note::size(width, height)` (px) is a field of the existing `AddNote` op's
  payload, not a new op kind: it is written into the VML shape's `style` (`width:Npx;height:Npx`,
  as upstream) and into the end of `x:Anchor`; a note without a size keeps the old fixed shape byte
  for byte. `Worksheet::stored_note` and `note_size` are the reads (the fallback note of a threaded
  comment included; a thread with no note raises `ThreadedComment`). `Journal::set_comment`
  (remove the cell's note if any, then add, one call), `remove_comment` (no-op without a note) and
  `comment` are the public methods. `ooxml_rs.openpyxl.comments.Comment` and
  `utils.units` (upstream's module, MIT) are the Python side; `cell.comment` reads build a new
  snapshot `Comment` bound to the cell proxy. The harness `dump.py` now also reads `comments`
  (text, author) and `boxes` (px size from the legacy drawing) per sheet.

- **M3 DN (defined names).** `wb.defined_names` and `ws.defined_names` are live mappings (`workbook/defined_name.py`,
  a `MutableMapping` over the native names; `DefinedName`, `.destinations`, `.type`, `.is_reserved`, `.is_external`
  as upstream). Rust: `Journal::replace_defined_name(name, formula, scope, comment, hidden)` (one op; the name becomes
  exactly what was given, in place (a comment or `hidden` it had is removed when not given; attributes the native cannot read, and the position, stay); an
  equal name logs nothing; an empty formula and a name differing only in case are refused) and
  `Journal::remove_defined_name(name, scope)` (removal already existed as `set_defined_names` with an empty
  formula; a missing name is a no-op). `NameEdit` gained `hidden: Option<bool>` (no new op kind; the `Names` op
  records it). Deleting a name that is not there raises `KeyError`, as the upstream dict does. Differences are
  in § 10 (c87-c90, u30-u34).

- **M3 DV (data validation).** `ws.add_data_validation(dv)`, `dv.add(...)`, `ws.data_validations.dataValidation` and the
  `DataValidation` attributes (`worksheet/datavalidation.py`). Rust: `Journal::replace_validation(sheet, old_sqref,
  new_sqref, validation)` (removes the validation whose `sqref` is exactly `old_sqref` if there is one, adds the new one
  at the end of the list, one call; an empty `new_sqref` only removes; overlap and the other refusals of
  `add_validation` undo the removal, `Err` is byte-identical) and `Journal::validations(sheet)`
  (`ValidationRead`: typed fields; `unsupported` names why a rule cannot be a `DataValidation`). No new op kind
  (`RemoveValidation` plus `AddValidation` in one call). The binding takes a dict of fields; an inline list
  `'"a,b"'` is split to items and written as the native writes lists. A registered `DataValidation` is detached
  when its sheet's `_sgen` moved (a structural edit): the layer compares the generation at each change. Differences
  are in § 10 (c96-c99, u40-u44).

- **M3 RT (rich text).** `from openpyxl.cell.rich_text import CellRichText, TextBlock` and
  `from openpyxl.cell.text import InlineFont` (defined in `_rich.py`; `cell/` imports `_core`, so the
  submodules re-export). `CellRichText` is upstream's list subclass; `TextBlock` and `InlineFont` check their
  fields as upstream. `cell.value = CellRichText(...)` and `ws.append([... CellRichText ...])` make one native
  call `set_rich_text(sheet, cell, runs)`; `load_workbook(rich_text=True)` reads the cells that have runs
  through `rich_text(sheet, ref)` (one call per range read, so `iter_rows` stays chunked) and returns a
  `CellRichText`, or the string when there is a single run with no font (the loader's rule,
  `reader/strings.py`). Rust: `CellMut::set_rich_string_declared`, `CellCall::RichStringDeclared`
  (a content op: the rules of `RichString`, so `CellCall` gets one more variant and
  `Lit::RichDecl` in oracle 1 and the POI generator), `Journal::set_rich_string_declared` and
  `Journal::declared_rich_text(sheet, range)`; a run's `RichRun` carries the `DeclaredFont::fields` bits, so a
  run writes `sz`, `rFont`, `condense`, `extend` only when declared (a run with no font has no `rPr`, an empty
  `InlineFont()` has an empty one, as upstream). The session's record is `Worksheet._rich`
  (coordinate to the assigned object): dropped by a later value write to the cell (assignment, `append`), an
  array-formula write and a structural edit (the sheet); `merge_cells` drops the covered cells' records and keeps
  the anchor's; a style write and a rename keep it. The record is dropped only after the native call succeeds (a refused
  edit keeps it, review m3); `copy_worksheet` deep-copies it to the new sheet (m4). With `rich_text=True`, a cell whose
  run font the native cannot read (an `rPr` child it has no field for) reads as its plain text, and the other cells of
  the range still read as rich (m2; upstream reads any `rPr`; the retry is one call per cell, only on that error).
  `move_range` (unit 8) must clear it as a structural edit.
  Known differences are in § 10.

- **M3 CF (conditional formatting).** `ws.conditional_formatting` is a live view (`formatting/formatting.py`: `add`,
  iteration, `[range]`, `len`, `bool`; `del` is unsupported); `ooxml_rs.openpyxl.formatting.rule` has upstream's `Rule`,
  `FormatObject`, `ColorScale`, `DataBar`, `IconSet`, `ColorScaleRule`, `CellIsRule`, `FormulaRule`, `IconSetRule`,
  `DataBarRule`, and `styles.differential.DifferentialStyle` (with `styles.numbers.NumberFormat`). Rust:
  `Journal::add_conditional_format(sheet, range, &Rule, Option<DxfFormat>)` (the format's index is planned on the shadow before the
  call; `AddDxf` and `AddConditionalFormat` are then logged as one call with that index, so an equal format is reused and a
  refusal removes both) and `Journal::conditional_formats(sheet)` (typed: `CfRead`/`CfBlockRead`/`CfRuleRead`/`DxfRead`, each
  rule's `dxfId` already resolved; no index leaves the crate's Python surface). No new Journal op kind. The priority is
  upstream's number (`count of the sheet's standard rules + 1`, or the rule's own) moved to the next number no rule (x14
  included) uses, and set on the rule. Differences are in § 10 (c100-c105, u45-u54).

- **Inverted `CellRange` (#926, 2026-12-31; owner: "match openpyxl").** `CellRange::parse` orders its corners, so only a
  range built by hand (`first` after `last`) is inverted. openpyxl's `CellRange(...)`, `merge_cells`, `unmerge_cells` and
  `move_range` raise `ValueError` for one; `ws["C3:A1"]` is `()` and `iter_rows(min_row > max_row)` is `[]`. So: edit APIs
  (`unmerge_intersecting`, `reset_merge_follower_styles`, `remove_cell_hyperlinks`, `clear_static_array_row`,
  `set_shared_formula`, `set_shared_formula_master`, Journal `merge`/`unmerge`) refuse with `InvalidArgument` before any
  mutation or log entry (`Err` is byte-identical; `move_range` refused since #907, `set_array_formula` refuses as before);
  reads (`Workbook`/`Worksheet::read_range`, `filled_cells`, Journal `declared_rich_text`, `cell_styles`, `read_range`)
  return empty, `clear_range` (both) clears nothing and changes no bytes. Behaviour change: `read_range`, `clear_range`
  and `cell_styles` used to normalise an inverted range to the same rectangle. `cells_in_range` no longer panics.

## Sources

- openpyxl 3.1.5, installed from PyPI (`pip install openpyxl==3.1.5`); line numbers above refer to
  that release.
- [ADR-0023](0023-xlsx-range-io-and-python-binding.md) §10–§12, U8a, U8b-1;
  [ADR-0024](0024-xlsx-edit-journal.md) §4.1 Part B; [ADR-0037](0037-pptxgenjs-compatible-api.md).

## Post-acceptance note: c121 lifted (#958, #939 item 2)

- The § 10 row "`move_range` on a sheet with a note added since the last save (c121)" is gone: the move is now accepted (the native reads a part the session replaced from its current bytes, ADR-0041 post-acceptance note on #939). Case c121 matches upstream and is no longer a known difference.
- Public behaviour change: `insert_rows`/`delete_rows`/`insert_cols`/`delete_cols` on a sheet with a note added since the last save no longer refuse with `PartNotEditable` when the note is outside the band; the result no longer depends on whether a save came first.

## Post-acceptance note: explicit false font flags (#873, u11)

- `Font(strike=False)`, `condense=False` and `extend=False` are written as `val="0"`, as upstream does; `Font(bold=False)` and `italic=False` write nothing (upstream writes no `b`/`i` for a false value, checked against 3.1.5), so they no longer raise. `u11_styles_defaults` now stops at its next gap, a `PatternFill` with colours and no `patternType` (listed under unit 4 above), so it stays known with that reason.
- Rust (additive): `DECLARED_FONT_STRIKE` (64) joins the `DeclaredFont::fields` bits and is set when a read font contains `strike`. `set_declared_font` writes a `strike`, `condense` or `extend` whose bit is set and whose value is false as `val="0"`; before, a set `condense`/`extend` bit with a false value wrote nothing. A true value and a clear bit behave as before. The binding takes `off=("strike", ...)` for it.
- Still refused: `Font.outline`/`shadow` (any non-None value), and an explicit false flag in a differential font (conditional format). `DeclaredFont::fields` is a `u8` with no bit left for the value of `outline`/`shadow`; carrying them needs a wider `fields` or a new field (an API change, see the #873 PR's open questions).
- Public behaviour changes (m3): a font read with `strike` now carries bit 64 in `DeclaredFont::fields` (`cell_styles`/`CellStyleRead`, `declared_rich_text`, the streaming reader's per-run flag bytes); and a `condense`/`extend` bit set with a false value now writes `val="0"` (it wrote nothing).
- Rich text (m1): `build_rpr` still writes no `val="0"` and ignores the strike bit, so the native `set_rich_text` refuses a run that carries `off` (`ValueError`, nothing changed; the Python `InlineFont` already refuses a false flag). Differential fonts do not take `off` either (m2).
- u15 (decision on #873): kept as a known difference. openpyxl saves the colour string as written; the native keeps colours as `Color::Rgb(u32)`, which has no case.

## Post-acceptance note: colour-only PatternFill (#992, u11)

- openpyxl 3.1.5 writes `PatternFill(fgColor=..., bgColor=...)` without a `patternType` as `<patternFill><fgColor/><bgColor/></patternFill>` (only the colours given; no attribute, no default `bgColor`), also for `fill_type=None` with `start_color`/`end_color`, and reads it back as `patternType None` with those colours.
- **Public behaviour change (native Rust, not additive):** `Fill::Pattern { pattern: "none", fg, bg }` with at least one colour is now written without the `patternType` attribute and without the default `bgColor indexed="64"` (before: `patternType="none"` plus that default). `Fill::NoFill` and a colourless `"none"` are unchanged. Excel reads a missing `patternType` as none, and the reader already maps a missing attribute to `"none"`, so an existing file's fill round-trips to the same value.
- `u11_styles_defaults` still stops, now at `Border.vertical` (with `horizontal`, `diagonal_direction` and a colour-only `Side` behind it); it stays known with that reason. The PatternFill gap named under unit 4 is closed.
- **Further public behaviour changes (#992 m1):** the Python native `fill_arg` used to turn pattern "none" with colours into `NoFill`, dropping the colours; it now keeps them as the new colour-only `Fill::Pattern`. The ExcelJS/wasm `decode_fill` with pattern `'none'` plus colours also gets the new form.
- **Known limitation (#992 m2):** fills are deduplicated by exact bytes, so an existing `patternType="none"` + colours entry (from Excel or an older version) is not reused; the same colours set again add a second entry with the same meaning. No semantic dedupe.

## Post-acceptance note: Border vertical/horizontal, diagonal_direction, colour-only Side (#1001, u11)

- openpyxl 3.1.5 (run, not read): `Border(vertical=Side("thin"))` writes `<border><vertical style="thin"/></border>` (an unset side is omitted; element order is `left right top bottom diagonal vertical horizontal`, `start`/`end` first) and reads back as `vertical` with that style and colour, other sides `None`. `Side(color=...)` without a style writes `<left><color rgb="00FF0000"/></left>` (no `style` attribute, no `auto` colour) and reads back as `style None` with the colour. `diagonal_direction` is accepted and **ignored**: no `diagonalUp`/`diagonalDown`, and a loaded border has `diagonal_direction None`.
- **Public behaviour changes (additive types, new output):** `Border` has two new pub fields, `vertical` and `horizontal` (`Option<Side>`; `..Border::default()` callers are unaffected, a struct literal without it no longer compiles). A `Side` whose `style` is the empty string is a colour-only side: written as the colour alone, no `style` attribute and no default `auto` colour (an empty side with no colour writes `<left/>`). `vertical`/`horizontal` are written after `diagonal`, and only when set, in cell borders and in `dxf` borders. The reader returns both (and a colour-only side, which used to make the border "not expressible") instead of refusing them; `start`/`end` with content are still refused.
- Entry points: Rust (`Border`, `Side`, `set_border`), Python native (`set_border(vertical=, horizontal=)`, a `(style, colour)` pair with style `""`; `cell_styles` border dict gains `vertical`/`horizontal`), wasm/ExcelJS (`decode_border` keeps a colour-only side; ExcelJS has no vertical/horizontal, so they are neither read nor written there, and `encode_border` sends a colour-only side with an empty style).
- Compat layer: `Border(vertical=, horizontal=)`, `diagonal_direction=` and `Side(color=)` are no longer refused. An absent `vertical`/`horizontal` reads as `None` (other sides read `Side()`). Known differences: a colour-only side with an `auto` colour writes `<left/>` (upstream writes `<color auto="1"/>`); unset sides are written as empty elements, as before.
- u11 (`styles_defaults`) now passes; `KNOWN_UNSUPPORTED` is removed and the scoreboard regenerated.
- **Known limitation (#1001 m1):** a side stored as `style="none"` with a colour reads back as colour-only but is written without `style="none"`. Borders are deduplicated by exact bytes, so setting an equal border adds a second entry with the same meaning (same as #992 m2). No semantic dedupe.
