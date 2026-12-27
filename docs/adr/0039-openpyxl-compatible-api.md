# ADR-0039 — An openpyxl-compatible Python API over the xlsx Journal (`ooxml_rs.openpyxl`)

- Status: **Proposed** (draft 1)
- Date: 2026-12-27
- Repository baseline: `d81f09d5`
- Owner decisions of 2026-12-27 are recorded in § "Owner decisions".
- Tracks [#730](https://github.com/cuzic/ooxml-rs/issues/730) (openpyxl compat M1)
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (locality),
  [ADR-0023](0023-xlsx-range-io-and-python-binding.md) (Python binding policy; **§11.1 is amended
  here**, § 2), [ADR-0024](0024-xlsx-edit-journal.md) (the Journal; Part B P2 is a prerequisite),
  [ADR-0037](0037-pptxgenjs-compatible-api.md) (the compatibility-API precedent whose structure this
  ADR follows)
- Spike: `spikes/0039-openpyxl/` (S1, not yet run; every number this ADR leaves open is measured there)

## Revision history

- Draft 1 (2026-12-27): first draft.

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
   the style part of the layer; the value/formula part runs in parallel. P6 (moving cells) is not
   in M1, so `move_range` is refused.
7. **Implementation:** `.loop/queue.json` + herdr-cocla. Exception: ADR-0024 work (P2,
   `journal/public.rs`) is implemented by a Claude Sonnet subagent (CLAUDE.md).
8. **Packaging:** a submodule `ooxml_rs.openpyxl` of the existing package; PyPI name and
   publishing stay with ADR-0023 Q2.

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

The swap is `import ooxml_rs.openpyxl as openpyxl` or `from ooxml_rs.openpyxl import …`. The layer
does not install a module named `openpyxl` and does not import the real one.

Class names match upstream so `isinstance` checks inside the user's own code work against our
classes; `isinstance(x, openpyxl.cell.Cell)` against the real package does not (documented).

### 2. Proxies (amends ADR-0023 §11.1)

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
  (every access raises `RefusedError` kind `("binding", "SheetGone")`). Renames and deletes made
  through the functional API of the same handle are seen because the compat `Workbook` proxy is
  the only writer it knows about: the compat layer refuses mixing (`wb._native` is private).
- **Cell** proxies hold `(worksheet, row, column)`; they are not cached, so `ws["A1"] is ws["A1"]`
  is `False` (upstream: `True`). After `insert_rows`, a proxy keeps its coordinate and so names
  the content now at that coordinate (upstream: the `Cell` object moves with its content). Both
  are known differences.

Reads are not cached across writes: a `Workbook` proxy keeps a generation counter incremented by
every mutating call; values prefetched by `iter_rows`/`ws["A1:C3"]` are used while the generation
is unchanged and re-read otherwise. This keeps `for row in ws.iter_rows(): …` at one range read
without serving stale values.

### 3. Values

- **Read:** one `read_range` per access (or per prefetched range). `data_only=False` (default):
  a formula cell returns `"=" + text` (`str`), as upstream; `data_only=True`: the cached value. A
  formula cell whose text is unavailable (ADR-0023 `FormulaUnavailable`) returns the cached value
  under `data_only=False` too, and the case is listed in the known differences (upstream always has
  the text because it parses the formula itself). Dates: `datetime`/`time`/`timedelta` per
  ADR-0023 §11.4; upstream's classification (`is_date_format`) is compared by the harness (§ 9)
  and differences are listed.
- **Write** follows upstream's `_bind_value` (not ADR-0023 Q8, which stays for the native API):
  `str` of length > 1 starting with `=` → `ooxml_rs.Formula(text[1:])`; a `str` equal to an
  upstream error code → `ooxml_rs.CellError`; `None` → `ooxml_rs.CLEAR` (upstream `cell.value =
  None` empties the cell, keeping its style); `Decimal` → `float`; anything upstream refuses →
  `ValueError` with upstream's message. Date writes set a default date format unless the cell
  already has a date format; the Rust write already does this (`EnsureDate`, ADR-0024 §4.1), and
  the harness checks the chosen codes against upstream's `get_time_format`.
- `ws.append(row)`: one `append_rows` call; `ws.cell(r, c, value)`: one write when `value` is not
  `None` (upstream ignores `None` there too).

### 4. Styles

- `ooxml_rs.openpyxl.styles` defines immutable value classes with upstream's constructor keywords
  and aliases (`b`/`bold`, `sz`/`size`, `u`/`underline`, …) and `.copy(**kw)`. Reading
  `cell.font` returns such a value built from the cell's effective format (Journal read G-R1,
  § 7); assigning to its attributes raises `AttributeError` with upstream's message.
- Assigning `cell.font = Font(...)` replaces the cell's whole font group, as upstream (fields left
  `None` are absent, not inherited). This is one Journal style patch op (G-W1).
- `cell.number_format = "0.00"`: one `set_num_format` op.
- A field the Rust `Font`/`Fill`/`Border`/`Alignment` cannot represent raises
  `UnsupportedFeatureError` naming the field (§ 6), never drops it. The supported field list is a
  table generated into the compat docs (§ 9, scoreboard).
- **P2 (ADR-0024 Part B):** a range-wide style assignment (`for c in ws["A1:Z1000"]: c.font = f`)
  resolves the `xf` once for the first cell and applies the resulting session `xf` index to the
  rest with `set_style_index`. That index is at or above the Base's `cellXfs` count, which the
  Journal refuses today (`Unsupported { op }`), so P2 lands first. Without P2 every cell resolves
  by content; the spike measures both (§ 8).

### 5. Sheet features and structure

| Feature | Maps to | Notes |
| --- | --- | --- |
| `merge_cells(r)` | Journal `MergeClearing` barrier (G-W2) | Upstream drops covered values too (L605–615); this is an explicit request, not silent loss. Q1. Upstream's border re-application around the range is **not** reproduced: a known difference. |
| `unmerge_cells(r)` | `Unmerge` | |
| `ws.merged_cells.ranges` | Journal read G-R2 | returns `CellRange`-like objects with `.coord`, `.bounds` |
| `column_dimensions[c].width` / `.hidden` | `Cols` set width / hidden (G-W3); read G-R3 | Other `ColumnDimension` fields: `UnsupportedFeatureError` on write. |
| `row_dimensions[r].height` / `.hidden` | `Row` set height / hidden (G-W3); read G-R3 | |
| `freeze_panes = "B2"` / `None` / `"A1"` | `FreezePanes(rows, cols)` / `Unfreeze` (G-W4); read G-R4 | The pane XML follows ooxml-rs's own writer, compared semantically (top-left cell, frozen state), not attribute by attribute. |
| `create_sheet`, `remove`, `title =`, `move_sheet`, `copy_worksheet` | existing binding calls (`add_sheet`, `delete_sheet`, `rename_sheet`, `move_sheet`, `copy_sheet`) | |
| `insert_rows/cols`, `delete_rows/cols` | existing binding calls | **References are rewritten** (owner decision 4; upstream does not, L689–760). |
| `move_range` | refused: `UnsupportedFeatureError` | P6 is outside M1. |
| `max_row`, `max_column`, `dimensions`, `min_row`, `min_column` | `used_range(sheet, "stored")` | upstream counts cells it holds, including styled empty ones; compared by the harness. |

### 6. Fail closed

- Anything the layer does not implement raises `UnsupportedFeatureError` (an
  `ooxml_rs.OoxmlError` and a `NotImplementedError`) **at the access**, naming the upstream
  attribute (`"Worksheet.add_chart is not supported by ooxml_rs.openpyxl (M1)"`). It is never
  ignored, never approximated. Proxies use `__slots__` and `__getattr__` raising that error, so a
  misspelt or unsupported attribute fails instead of creating a Python attribute that is silently
  never saved.
- `load_workbook(read_only=True)`: accepted; same proxies; every write raises `AttributeError` as
  upstream's read-only cells do. `write_only=True` on `Workbook`: `UnsupportedFeatureError` (Q2).
  `keep_vba`, `keep_links`: accepted and ignored (ooxml-rs keeps everything). `rich_text=True`:
  `UnsupportedFeatureError` in M1.
- Errors from Rust keep ADR-0023 §11.3's classes; a refusal leaves the handle unchanged.

### 7. Rust gap list (prerequisites)

All are thin `journal/public.rs` methods over existing `pub(crate)` ops or sequential reads,
then one native binding method each (ADR-0023 §10: no logic in the binding). The compat layer
calls only those native methods.

| Id | `Journal` method (indicative) | Over |
| --- | --- | --- |
| G-W1 | `set_font/set_fill/set_border/set_alignment/set_num_format(sheet, cells, …)` | cell style patch ops (Part A) |
| P2 | `set_style_index(sheet, cells, i)` accepting session `xf` | ADR-0024 Part B P2 |
| G-W2 | `merge(sheet, range, clearing: bool)`, `unmerge(sheet, range)` | `Merge`/`MergeClearing`/`Unmerge` barriers |
| G-W3 | `set_column_width/hidden(sheet, first, last, …)`, `set_row_height/hidden(sheet, row, …)` | `Cols`/`Row` ops |
| G-W4 | `freeze_panes(sheet, rows, cols)`, `unfreeze(sheet)` | `FreezePanes`/`Unfreeze` barriers |
| G-R1 | `cell_formats(sheet, range) -> Vec<FormatRead>` (deduplicated by `xf`) | `format_of_style` over the View |
| G-R2 | `merged_ranges(sheet)` | View |
| G-R3 | `column_widths(sheet)`, `row_heights(sheet)` | View (new read: no public sequential API) |
| G-R4 | `pane(sheet)` | View (new read) |

Each new method follows the done-definition: a refusal test with `Err ⇒ byte-identical`, and
oracle coverage where ADR-0024's oracles apply (Part A ops are already in oracle 1).

### 8. Spike S1 (`spikes/0039-openpyxl/`)

- The harness of § 9 on a first corpus of ~20 own boundary cases, with the layer prototyped as far
  as the native API allows (values, formulas, dates, sheets, structure); first scoreboard.
- Per-cell cost: `ws.cell(r, c).value = v` over 10,000 cells and the `iter_rows` read of 100,000
  cells, compat layer vs openpyxl, with `uptime` load average. If per-cell writes are more than
  10× slower than openpyxl, the layer batches consecutive cell writes into one `write_cells` call
  flushed before any read or other call (a later revision, not M1's default).
- Style application by content vs P2 index on 10,000 cells (after P2 lands).

### 9. Conformance harness

- **Corpus:** `bindings/python/tests/openpyxl_compat/corpus/`:
  - `upstream/` — documentation examples (MIT, `NOTICE` with source URLs and the openpyxl
    licence); vendored by the owner (tracking issue).
  - `own/` — boundary cases written here (value binding, date formats, style replacement, merges
    over values, structure with references, sheet renames).
  Each case is a Python script that imports `openpyxl` and writes `OUT` (a path from the
  environment); a case may read inputs from `reference/fixtures/xlsx/`.
- **Run:** each case twice in isolated interpreters (`python -I`): once with real openpyxl 3.1.5,
  once with a `sys.modules` shim mapping `openpyxl` (and submodules) to `ooxml_rs.openpyxl`. A
  case that raises `UnsupportedFeatureError` is **unsupported**, not failed.
- **Compare:** both outputs loaded with openpyxl 3.1.5 (`data_only=False` and `True`) and dumped
  to JSON: sheet names and order; per cell value, `data_type`, `number_format`, font/fill/border/
  alignment fields; merges; column widths and row heights; freeze pane; defined names. Equal ⇒
  pass. A difference listed in `known-differences.toml` (case, path, upstream `file:line`, reason)
  is "pass (known difference)".
- **Losslessness:** for cases that load a fixture, the compat output must satisfy ADR-0001's
  locality check against the input (parts the script did not touch byte-identical); upstream's
  output is not checked.
- **Scoreboard:** `docs/compat/openpyxl.md` generated by the harness (`--check` in CI, like
  `packages/xlsx/generate-compat-table.mjs --check`): per case pass / known difference /
  unsupported / fail, and the supported-attribute table.
- **CI:** the `python` job installs `openpyxl==3.1.5` (added to `requirements-ci.txt`) and runs
  the harness on the release wheel; any `fail` fails the job.

## Milestones

| Milestone | Scope | Done when |
| --- | --- | --- |
| **M1** | § 1–§ 9: values, formulas, dates, number formats, font/fill/border/alignment, merges, widths/heights, freeze panes, sheet operations, structural edits | every M1 corpus case is pass or pass (known difference) on the scoreboard, and the tracking issue is closed |
| M2 (later ADR revision) | defined names, hyperlinks, comments, data validation, conditional formatting, images, `rich_text` | — |
| M3 (later) | charts, pivots, `write_only` streaming | — |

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
   a hand-written mutation that a test catches; P2 lands per ADR-0024 Part B.
3. Unsupported attributes raise `UnsupportedFeatureError` at the access (test enumerates a list of
   upstream attributes from the § "Object model" table that are not in M1).
4. Harness, `known-differences.toml` and the scoreboard exist and run in the `python` CI job.
5. Every M1 corpus case passes (or passes with a listed difference); fixture-based cases satisfy
   the locality check.
6. ADR-0023 gets the § 2 note.

## Open questions

- **Q1 — `merge_cells` over values.** (A, recommended) clear covered cells like upstream and Excel
  (`MergeClearing`); (B) keep them (`merge_preserving_covered_values`), a known difference; (C)
  refuse when a covered cell has a value. (A) matches the script's intent; the loss is requested,
  not silent.
- **Q2 — `Workbook(write_only=True)`.** (A, recommended) `UnsupportedFeatureError` in M1;
  (B) accept and behave as a normal workbook (memory profile differs, API is a superset).

## Sources

- openpyxl 3.1.5, installed from PyPI (`pip install openpyxl==3.1.5`); line numbers above refer to
  that release.
- [ADR-0023](0023-xlsx-range-io-and-python-binding.md) §10–§12, U8a, U8b-1;
  [ADR-0024](0024-xlsx-edit-journal.md) §4.1 Part B; [ADR-0037](0037-pptxgenjs-compatible-api.md).
