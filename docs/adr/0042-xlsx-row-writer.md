# ADR-0042 — An append-only row writer for new workbooks (`RowWriter`)

- Status: **Proposed**
- Date: 2027-01-01
- Repository baseline: `bbe92e78`
- Tracks [#1000](https://github.com/cuzic/ooxml-rs/issues/1000) candidate 5. Owner decision (2027-01-01,
  relayed by the planner session): build it, behind an ADR.
- Depends on [ADR-0010](0010-core-performance.md) (the Phase6 goal: within 2× of rust_xlsxwriter
  `constant_memory` on a 1M-cell sheet),
  [ADR-0030](0030-deterministic-chunked-deflate.md) (D1 chunked DEFLATE, 1,024-row groups, D4 level),
  [ADR-0021](0021-xlsx-browser-js-compatibility.md) (the row encoder in `streaming.rs` that its
  ExcelJS-style streaming writer already uses),
  [ADR-0039](0039-openpyxl-compatible-api.md) (Q2: `Workbook(write_only=True)` is
  `UnsupportedFeatureError` until M4).
- Spike: not committed. Appendix A has the raw numbers; the bench source is summarised there.

## Context

Writing a new 1M-cell sheet (100k rows × 10 columns: column A `write_string`, nine columns
`write_number`) through `Workbook` takes 6.6–7.7 s after #987; rust_xlsxwriter with
`constant_memory` takes about 0.9–1.1 s (#1000). #1000 splits the 7 s: planning 2.1 s, applying
4.05 s (a numeric write costs about 5.3 µs), everything else around them 1.6 s, and `to_bytes`
0.6–0.8 s. Peak RSS is 1.66 GB (about 1.6 KB per cell). No single hotspot dominates: the cost is
the model itself. Every cell becomes nodes of a lossless tree (ADR-0001), goes through the
Journal's plan/apply and guards (ADR-0024), and is indexed for later edits. Candidates 1–4 of #1000
(cheaper planning, a cheaper insert, fewer `XName` allocations, a cheaper sst path) together reach
about 4–5 s. That is still 4–5× rust_xlsxwriter, and the memory stays linear in cells.

Writing a new workbook from top to bottom needs none of that machinery. There is no input to keep
lossless, no earlier cell to find, and no later edit to prepare for. rust_xlsxwriter
`constant_memory`, openpyxl `write_only` and ExcelJS's `WorkbookWriter` all offer this mode:
rows are written in order and cannot be read back or changed.

The pieces already exist on `main`:

- `streaming.rs` encodes a row of cells into `<row>` XML (`encode_cells_with_layout`) and interns
  strings workbook-wide (`SharedTextWriter`, with rollback of a rejected row). The wasm streaming
  writer of ADR-0021 uses it; the archive is assembled in JavaScript there.
- ADR-0030 D1 writes a worksheet entry as a deterministic chain of independently deflated chunks
  (a header chunk, then one chunk per 1,024-row group), combines their CRC-32s, and adds the entry
  through a one-entry zip and `raw_copy_file`.
- `registry/styles.rs` turns a `Format` into an `xf` index in a styles part (`Cell::set_format`).

## Decision

### 1. A separate type, not a mode of `Workbook`

Add `ooxml_xlsx::RowWriter`, a builder for a **new** workbook:

```rust
let mut w = RowWriter::new();                      // RowWriterOptions for strings and level
let data = w.add_sheet("Data")?;                   // SheetId, in workbook order
let bold = w.add_format(&Format { font: Some(Font { bold: Some(true), ..Default::default() }), ..Default::default() })?;
w.set_column_width(data, 0..=0, 24.0)?;            // any time before finish
w.append_row(data, [RowValue::from("name"), RowValue::from(1.5).with_style(bold)])?;
w.write_row(data, 10, &cells, RowLayout::default())?; // explicit 0-based row, above the last one
let bytes: Vec<u8> = w.finish()?;                  // or finish_to(impl Write + Seek)
```

- `RowWriter` has no reader, no `Cell` handle, no Journal and no tree of the sheet. A row, once
  accepted, is encoded and deflated; it cannot be read or changed.
- **Mixing with `Workbook`/Journal is impossible by construction**, not refused at run time: the
  two types share no state and neither can be made from the other. To edit the result, finish it
  and open the bytes with `Workbook::from_bytes` (the normal lossless path, with its normal cost).
- Rejected alternative: a `Workbook` method that streams one sheet of an otherwise normal workbook
  (templates, charts, everything else through the existing API). It needs a new core part kind
  that holds precompressed chunks without their text (ADR-0030's reuse table keeps the text), and
  rules for every existing op that reads or rewrites a worksheet. It can be a later ADR on top of
  §7's output; nothing here blocks it.
- Several sheets may be open at once and rows may be appended to them in any interleaving (as
  openpyxl `write_only` allows). Each sheet keeps its own compressed spool (§7).

### 2. What can be written (M1)

| Group | Written | API |
|---|---|---|
| Values | number, string, bool, error (`#N/A` …), empty styled cell | `RowValue` |
| Dates | a number plus a date number format, as `Cell::set_date` does | `RowValue::date(...)` with a style |
| Formulas | formula text (validated as `validate_formula_text` does), optional cached value | `RowValue::formula(...)` |
| Rich text | runs (`RichTextRun`) | `RowValue::rich(...)` |
| Styles | any `Format` the sequential API accepts, interned to a `StyleId` | `add_format` |
| Row layout | height, hidden, outline level, collapsed, row style | `RowLayout` (existing) |
| Columns | width, hidden, outline level, style, for a column range | `set_column_*` |
| Sheet | freeze panes, tab colour, hidden/very hidden state | `set_freeze_panes`, … |
| Cells across rows | merged ranges, hyperlinks to URLs, an autofilter range | collected, written at finish |
| Workbook | defined names, document properties (core) | `define_name`, `set_properties` |

Everything else (tables, conditional formats, data validations, comments, images, charts, pivot
parts, VBA, themes other than the default, external links) is not offered in M1; a later unit may
add a group without changing §1–§6. A formula is written with no cached value unless one is given,
and the workbook sets `fullCalcOnLoad="1"` when any formula is written, so Excel computes it on open.

### 3. Order rules

- Within a sheet, rows are strictly ascending. `append_row` writes the row after the last one
  written to that sheet (row 0 first). `write_row(row, …)` accepts any row above the last one,
  leaving the gap empty. A row at or below the last one is `Err(InvalidArgument)`.
- Within a row, columns are strictly ascending and below 16,384; a cell list out of order or with
  a duplicate column is `Err(InvalidArgument)`. `append_row` numbers the cells from column 0.
- Column settings, sheet settings, merged ranges, hyperlinks, defined names and properties may be
  set at any time before `finish`; they do not depend on which rows exist. A merged range that
  overlaps an earlier one is refused, as `merge_cells` does.
- Row 1,048,576 is the last row; a row past it is refused.

### 4. Strings

`RowWriterOptions::strings` is `Shared` (default) or `Inline`.

- `Shared` interns through `SharedTextWriter` and writes `xl/sharedStrings.xml` at finish. Memory
  grows with the **distinct** strings (their text plus a hash entry). This is what Excel writes and
  gives the smallest file.
- `Inline` writes `t="inlineStr"` and keeps no table: memory does not grow with strings at all.
  rust_xlsxwriter `constant_memory` always writes inline strings.

### 5. Refusal leaves the writer unchanged

There is no input file, so ADR-0001's `Err ⇒ byte-identical` becomes: **a call that returns `Err`
leaves the writer in the state it had before the call.** Concretely, for any sequence of calls S
and a call c that returns `Err`, `finish` after S, c, T returns the same bytes as `finish` after
S, T. A rejected row adds no string to the table (`SharedTextWriter` already rolls back), no format,
no bytes to the spool, and does not advance the row cursor.

- This needs the output to be **deterministic**: the same calls give the same bytes. The zip
  entries have a fixed timestamp and order (§7), deflate is ADR-0030's deterministic chunking, and
  nothing reads the environment or thread timing. The only clock read is the creation time of
  `docProps/core.xml`, taken once by `RowWriter::new` (`RowWriter::new_at(time)` fixes it, as
  `Workbook::new_at` does); it is the same for S, c, T and for S, T of one writer.
- `finish` consumes the writer. If it fails (an I/O error from `finish_to`'s writer), the output is
  unspecified and the writer is gone; `finish` into a `Vec` can only fail on a limit (§8).
- A panic inside the writer (a bug) that the caller catches leaves the writer unusable, not
  half-written: every later call returns the existing `Err(Poisoned)`.

### 6. What it checks

The writer refuses what the sequential API refuses for the same input: an invalid sheet name or a
duplicate, a formula that `validate_formula_text` rejects, a string longer than 32,767 characters,
a non-finite number, an invalid style value (the `Format` checks), a row height outside 0–409, an
outline level above 7. Each refusal is `Err(InvalidArgument)` or the existing variant the sequential
API returns for it, and each has a test of §5.

### 7. Output

- Parts: those of `Workbook::new`'s embedded template except its `Sheet1` (the theme and the
  default styles as the template has them, with the formats of `add_format` appended), with
  `xl/workbook.xml`, its rels, `[Content_Types].xml` and `docProps/app.xml` listing the writer's
  sheets, `xl/sharedStrings.xml` (Shared only), and `xl/worksheets/sheetN.xml` last, each with the
  fixed 1980-01-01 timestamp ooxml-core already uses for fresh entries.
- A worksheet entry is an ADR-0030 D1 chunk chain built as rows arrive: rows of one 1,024-row group
  are encoded into a buffer; when a row of a later group arrives, the buffer is deflated with a full
  flush and appended to the sheet's spool, and its CRC-32 is combined. At finish, the header chunk
  (`<worksheet>` start, `<dimension>`, `<sheetViews>`, `<sheetFormatPr>`, `<cols>`, `<sheetData>`
  start) and the footer chunk (`</sheetData>`, `<mergeCells>`, `<hyperlinks>`, `<autoFilter>`, page
  defaults, `</worksheet>` with the final empty block) are deflated and the chain is raw-copied into
  the archive. So the `<dimension>` is exact and column settings can come after the rows.
- The bytes of a worksheet entry equal what ADR-0030 D1 writes for the same XML text at the same
  level. The level is `RowWriterOptions::deflate_level`, default 6, as `Package::set_deflate_level`.
- `parallel-deflate` (ADR-0030 owner decision 3) may deflate groups on worker threads. The output
  does not change with it (D1's bytes do not depend on who deflates a chunk).
- ZIP64 is used when an entry or the archive needs it.

### 8. Memory

Peak memory is bounded by:

- the compressed spools of all sheets (about 3.8 MB per million cells of the #1000 workload, see
  Appendix A) plus, for `finish`, the output `Vec` (the spools are moved, not copied, into it where
  the archive allows);
- one 1,024-row group of XML text per sheet with rows pending (about 100 KB for 10 numeric
  columns);
- the shared-string table (Shared only): the distinct strings, about 160 bytes each for short strings
  in the spike (text, `Arc`, two hash entries);
- formats, merged ranges, hyperlinks, defined names and column settings: what the caller added.

It does **not** grow with cells otherwise. `finish_to` into a file still holds the spools until the
end, because zip needs the sheet entries after the header parts; a caller with many large sheets
should write fewer sheets at once. (Spilling spools to temporary files, as rust_xlsxwriter does, is
a later option, not M1.)

### 9. Targets

Measured with `-p ooxml-bench` only, through `tools/heavy.sh`, alternating the writer and
rust_xlsxwriter `constant_memory` three times each, with the load average at the start and end of
each run (owner rule 2026-12-27), on the #1000 workload:

- **Time:** the writer's 1M-cell write, `finish` included, is at most **2×** rust_xlsxwriter
  `constant_memory` on the same run, with Shared strings and with Inline strings. The spike
  measured 1.11× (Shared) and 0.95× (Inline) as medians, 0.88–1.35× per round (Appendix A), so the
  target has room for the checks of §6, the format interning and ADR-0030's chunking (about 0.8%
  more size and a full flush per 1,024 rows; with `parallel-deflate` the groups may also deflate on
  workers, which only helps).
- **Memory:** the writer's peak allocation at 1M cells with Inline strings is at most 16 MiB (spike:
  10.1 MiB, of which about 3.8 MiB is the output), and from 100k to 1M cells it grows by no more
  than the spool size. With Shared strings it may grow further by the table of the last bullet of §8.
- A new baseline entry `xlsx/write-new/row-writer` in `benches/baseline.rs` records both, and
  `docs/testing/performance-*.md` reports it the next time it is regenerated.

### 10. Bindings

- Python: a native `RowWriter` class mirroring §1, and in `ooxml_rs.openpyxl`,
  `Workbook(write_only=True)` returns a write-only workbook over it: `create_sheet`, `ws.append`,
  `WriteOnlyCell` with a style, `column_dimensions[...].width`, `freeze_panes`, `save`. Other
  write-only features raise `UnsupportedFeatureError`. This reverses ADR-0039 Q2's M1 answer as M4
  planned; ADR-0039 gets a post-acceptance note in that unit.
- wasm/JS: none. ADR-0021's ExcelJS `WorkbookWriter` keeps its own assembly in JavaScript.

### 11. Tests

- Round trip: for generated call sequences (proptest), the finished bytes open with
  `Workbook::from_bytes` and read back every written value, formula, style (as `Format`), row layout,
  column setting and merged range; calamine reads the same values.
- §5: for every refusal of §3 and §6, `finish` after S, c, T equals `finish` after S, T byte for byte;
  and the same sequence twice gives the same bytes.
- §7: a sheet entry's compressed bytes equal ADR-0030 D1's output for the inflated text.
- Excel opens a written file without repair (owner's manual check, as for other new-part ADRs,
  through `cargo xtask manual-check`).
- Each new code path has a hand-written mutation that a test catches.

### 12. Units

| Unit | Scope | Depends on |
|---|---|---|
| W1 | `RowWriter` core: sheets, values (no formulas or rich text), Shared/Inline strings, row layout, the chunked spool, `finish`/`finish_to`, §5 and §7 tests, the baseline entry | — |
| W2 | `add_format` over the styles registry, dates, column settings, sheet settings | W1 |
| W3 | formulas, rich text, merged ranges, hyperlinks, autofilter, defined names, properties | W1 |
| W4 | Python native `RowWriter` | W2, W3 |
| W5 | `ooxml_rs.openpyxl` `Workbook(write_only=True)`, the ADR-0039 note, harness cases | W4 |

W2 and W3 can run in parallel. Each unit is one PR with its own review.

## Consequences

- The Phase6 write goal gets a path that does not depend on making the lossless tree cheaper.
  Candidates 1–4 of #1000 stay useful for edits, but the 2× goal no longer rests on them.
- A second way to write xlsx means two encoders of the same features. The writer reuses the row
  encoder and the styles registry, and its round-trip test reads through `Workbook`, so a feature
  both support is checked against the same reader.
- The writer's output is a normal package; every later edit through `Workbook` is lossless on it.

## Appendix A. Spike numbers

Spike on `bbe92e78`, release, `-p ooxml-bench` only, one run at a time through `tools/heavy.sh`, load
average (1 min) at start → end in parentheses. The workload is #1000's: 100,000 rows × 10 columns,
column A distinct strings `name{row}`, nine numeric columns. The prototype encodes rows with the
existing `SharedTextWriter::encode_row` (P-sst) or `encode_row` with inline strings (P-inline) and
streams them into one `zip::ZipWriter` entry at zip's default level (6); it did not yet use
ADR-0030's chunking. Every output opened with calamine (dimensions, last column-A cell, a numeric
cell) and `Workbook::from_bytes` (last column-A cell). Wall time in seconds, 1M cells:

| variant | r1 | r2 | r3 | median | peak alloc | size |
|---|---|---|---|---|---|---|
| P-sst | 1.138 (19.8→19.8) | 1.498 (19.8→23.9) | 1.289 (23.9→23.9) | 1.29 | 26.1 MiB | 3,927,447 B |
| P-inline | 1.100 (19.8→19.8) | 1.332 (23.9→23.9) | 0.980 (23.9→24.5) | 1.10 | 10.1 MiB | 3,814,464 B |
| rust_xlsxwriter constant_memory | 1.249 (19.8→19.8) | 1.160 (23.9→23.9) | 0.955 (24.5→24.5) | 1.16 | 5.6 MiB | 3,517,940 B |

Split (three runs), seconds:

| variant | encode | deflate+zip |
|---|---|---|
| P-sst | 0.37 / 0.53 / 0.45 s | 0.75 / 0.94 / 0.82 s |
| P-inline | 0.39 / 0.49 / 0.33 s | 0.70 / 0.83 / 0.64 s |

Deflate is about 65–70% of the time and is the floor; rust_xlsxwriter pays the same. Zip framing
is a few milliseconds.

Encoding alone (three runs), seconds. The stock encoder allocates a `String` per row and per value;
writing into one reused buffer is about 3× faster, so W1 encodes into a reused buffer (a private
variant of `encode_row_inner`; the public functions keep their signatures):

| | run1 | run2 | run3 |
|---|---|---|---|
| enc-sst | 0.361 | 0.302 | 0.290 |
| enc-inline | 0.308 | 0.268 | 0.336 |
| enc-hand (reused String) | 0.092 | 0.105 | 0.089 |

Load average 23–24 throughout. A whole pipeline with the hand-written encoder took
0.856 / 0.863 / 0.870 s (load about 24), about 25% below the P-inline median; output 3,586,563 bytes.

Peak allocation (`ooxml-bench` `PeakAlloc`):

| | 100k cells (10k rows) | 1M cells (100k rows) |
|---|---|---|
| P-sst | 2.4 MiB | 26.1 MiB |
| P-inline | 1.0 MiB | 10.1 MiB |
| xlsxwriter cm | 1.1 MiB | 5.6 MiB |
| normal Workbook path | 134.7 MiB | 1324 MiB |

Peak memory is not constant. With Inline strings it grows with the output `Vec` (3.8 MB compressed,
plus the overlap of its doubling reallocations). With Shared strings it also grows with the distinct
strings, about 160 bytes each ((26.1 − 10.1) MiB / 100k). rust_xlsxwriter's 5.6 MiB is likewise
mostly its output buffer.

The normal `Workbook` path took 9.0–9.4 s for the same 1M cells in this session (heavier load than
#1000's 6.6–7.7 s). An empty `Workbook::new()` plus `to_bytes` takes 1 ms, so a template's fixed
parts cost nothing measurable. Output is 7–10% larger than rust_xlsxwriter's (`t="n"` and
`xml:space` on every cell); trimming that is not a goal of this ADR.

