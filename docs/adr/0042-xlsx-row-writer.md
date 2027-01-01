# ADR-0042 — An append-only row writer for new workbooks (`RowWriter`)

- Status: **Accepted** (2027-01-01; revision 4; owner decisions of 2027-01-01 in §13; Opus review converged in [round 3](0042-opus-review-round3.md))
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

Revision 2 addresses the [round 1 review](0042-opus-review-round1.md): M1 and M4 (§7 now goes
through one new core entry and is equal to D1 by construction), M2 (the sheet's own XML comes from
the existing `Workbook` code, so the element order is the schema's), M3 (§8 refuses a sheet past
4 GiB), M5 (§8 is recomputed for the assembly that §7 actually uses), M6 (ids are bound to their
writer), and m1–m9, n1, n2. Revision 3 addresses the [round 2 review](0042-opus-review-round2.md):
M1 (§4 and §8 count the shared-string text built at finish), M2 (OQ1 rested on a wrong fact about
openpyxl; the owner answered again, §13), m1–m5 and the nit. §13 records the owner's answers of
2027-01-01. Revision 4 takes up the Minors and nits of the converged [round 3](0042-opus-review-round3.md)
(cited as "round 3 m1" and so on).

### 1. A separate type, not a mode of `Workbook`

Add `ooxml_xlsx::RowWriter`, a builder for a **new** workbook:

```rust
let mut w = RowWriter::new()?;                     // RowWriter::with_options(RowWriterOptions { .. })
let data = w.add_sheet("Data")?;                   // SheetId, in workbook order
let bold = w.add_format(&Format { font: Some(Font { bold: Some(true), ..Default::default() }), ..Default::default() })?;
w.set_column_width(data, 0, 0, 24.0)?;             // any time before finish
w.append_row(data, [RowValue::from("name"), RowValue::from(1.5).with_style(bold)])?;
w.write_row(data, 10, [RowValue::from(true)], RowOptions::default())?; // explicit 0-based row
let bytes: Vec<u8> = w.finish()?;                  // or finish_to(impl Write + Seek)
```

- `RowWriter` has no reader, no `Cell` handle and no tree of its rows. A row, once accepted, is
  encoded and (per §7) deflated; it cannot be read or changed.
- **Mixing with the caller's `Workbook`/Journal is impossible by construction**, not refused at run
  time: no public function turns one into the other. To edit the result, finish it and open the bytes
  with `Workbook::from_bytes` (the normal lossless path, with its normal cost).
- Internally the writer owns a **private** `Workbook` made by `Workbook::new_empty_at` (the embedded
  template without `Sheet1`). Everything except the rows goes through that workbook's existing
  public API: `add_format` through the styles registry (as `Cell::set_format` does), sheets through
  `add_sheet`, column and sheet settings, merged ranges, hyperlinks, autofilter, defined names
  (`set_defined_name`) and core properties (`set_core_text_property`) through their existing calls. Each such sheet's `sheetData` stays empty. So the
  writer reuses the existing validation, the existing `Err ⇒ byte-identical` guarantee of those
  calls, and the existing serializer, which writes the elements in schema order (round 1 M2) and the
  sheet rels that hyperlinks need. Nothing of that workbook is reachable from outside.
- The private workbook never holds a cell (round 2 m3). So the writer calls `set_hyperlink` without
  link text (the cell shows what the caller wrote to it), and a merge does not check or clear the
  covered cells: the caller's rows are written as given, as rust_xlsxwriter and openpyxl `write_only`
  do. This is the one refusal of the existing `merge` that the writer does not have.
- Whenever the private workbook poisons itself (a panic, or any failure while it applies a call: the
  existing calls poison on a failure after planning), the writer is poisoned too and returns
  `Err(Poisoned)` for every later call (§5, round 2 m4, round 3 m2).
- Merged ranges and hyperlinks are kept by the writer and validated when the call is made (a range
  inside the sheet, no overlap with an earlier merge, a valid URL), and handed to the private workbook
  in one batch at finish. The existing `merge` and `set_hyperlink` re-read every earlier range on each
  call, which would make one call per row quadratic (round 3 m4). The batch uses the same existing
  calls, so the serialized XML is theirs; a refusal the writer's own check missed at call time would
  surface at finish as a bug (`Err(Poisoned)`), and the §11 round-trip test covers both checks.
- Rejected alternative: a `Workbook` method that streams one sheet of a caller's workbook
  (templates, charts, everything else through the existing API). It needs every existing op that reads
  or rewrites a worksheet to handle a sheet whose rows are only compressed bytes. It can be a later
  ADR on top of §7's save entry; nothing here blocks it.
- Several sheets may take rows in any interleaving (as openpyxl `write_only` allows). Each sheet keeps
  its own pending text and spool (§7).

### 2. What can be written (M1)

| Group | Written | API |
|---|---|---|
| Values | number, string, bool, error (`#N/A` …), empty styled cell | `RowValue` |
| Dates | a serial number. Without a style it gets the style with built-in number format 14, as `Cell::set_datetime` gives an unformatted cell; with a style it is written with that style, as `set_datetime_with_format` does (round 1 m3) | `RowValue::date(ExcelDateTime)` |
| Formulas | formula text (validated as `validate_formula_text` does), optional cached value | `RowValue::formula(...)` |
| Rich text | runs (`RichTextRun`) | `RowValue::rich(...)` |
| Styles | any `Format` the sequential API accepts, interned to a `StyleId` | `add_format` |
| Row options | height, hidden, outline level, collapsed, row style (`StyleId`) | `RowOptions` (new; round 1 M6) |
| Columns | width, hidden, outline level, style, for a column range | `set_column_*` |
| Sheet | freeze panes, tab colour, hidden/very hidden state | `set_freeze_panes`, … |
| Cells across rows | merged ranges, hyperlinks to URLs, an autofilter range | through the private workbook |
| Workbook | defined names, core document properties | `set_defined_name`, `set_core_text_property` |

Everything else (tables, conditional formats, data validations, comments, images, charts, pivot
parts, VBA, themes other than the default, external links) is not offered in M1; a later unit may
add a group without changing §1–§8. A formula is written with no cached value unless one is given,
and the workbook sets `fullCalcOnLoad="1"` when any formula is written, so Excel computes it on open.

### 3. Order rules

Rows and columns are 0-based in the API, as in the rest of the Rust API (round 1 m5).

- Within a sheet, row numbers strictly increase. `append_row` writes the row whose number is one
  more than the last row written to that sheet (row 0 first). `write_row(row, …)` accepts any row
  number greater than the last one, leaving the rows between empty. A row number equal to or less
  than the last one is `Err(InvalidArgument)`.
- Within a row, column numbers strictly increase and are at most 16,383; an out-of-order or
  duplicate column is `Err(InvalidArgument)`. `append_row` numbers the cells from column 0.
- The last row is 1,048,575; a larger row number is refused.
- Column settings, sheet settings, merged ranges, hyperlinks, defined names and properties may be set
  at any time before `finish`; they do not depend on which rows exist. Their refusals are those of the
  existing calls (a merged range that overlaps an earlier one is refused as `merge` does; unlike `merge`, covered cells are not checked,
  §1).
- Hiding a sheet is refused when it would leave no visible sheet (round 1 m4), as the existing
  `set_sheet_state` does.

### 4. Strings

`RowWriterOptions::strings` is `Shared` (default) or `Inline`.

- `Shared` interns through `SharedTextWriter` and writes `xl/sharedStrings.xml` at finish as an
  ordinary part of the private workbook, so its bytes are what `Package` writes for that text (one
  stream, or D1 chunks if a chunk rule is ever registered for it). The whole table's XML is built
  once at finish and counted in §8 (round 2 M1; about 4.5 MB for the 100k distinct strings of the #1000
  workload). Memory grows with the **distinct** strings. This is what Excel writes and the
  file Excel itself writes. It is not always smaller: with the #1000 workload's all-distinct strings it
  was about 3% larger than Inline (Appendix A, round 3 m3).
- With `Inline`, the template's empty shared-string part is removed
  (`prune_empty_template_shared_strings`), so no empty table is written (round 3 n2).
- `Inline` writes `t="inlineStr"` and keeps no table. rust_xlsxwriter `constant_memory` always writes
  inline strings.

### 5. Refusal leaves the writer unchanged

There is no input file, so ADR-0001's `Err ⇒ byte-identical` becomes: **a call that returns `Err`
leaves the writer in the state it had before the call.** Concretely, for any sequence of calls S
and a call c that returns `Err`, `finish` after S, c, T returns the same bytes as `finish` after
S, T. A rejected row adds no string to the table (`SharedTextWriter` already rolls back), nothing to
the pending text or the spool, and does not move the row cursor. A rejected call on the private
workbook leaves it byte-identical by that call's own guarantee.

- `SheetId` and `StyleId` carry the identity of the writer that made them (a process-wide counter
  taken by `RowWriter::new`). An id from another writer is `Err(InvalidArgument)` (round 1 M6). The
  low-level `streaming.rs` functions keep their raw `u32` styles; `RowWriter` does not expose them.
- The output is **deterministic**: the same calls give the same bytes. Nothing reads the
  environment or thread timing, and §7's deflate is ADR-0030's deterministic chunking. The only clock
  read is the creation time in `docProps/core.xml`, taken once by `RowWriter::new`
  (`RowWriterOptions::created` fixes it, as `Workbook::new_at` does); it is the same for S, c, T and for
  S, T of one writer.
- `finish` first checks what it would refuse (no sheet: `Err(InvalidArgument)`, round 1 m4) and
  returns `Err(FinishError::Refused { error, writer })` with the writer unchanged. After that, only
  I/O errors of `finish_to`'s writer can occur; the writer is then consumed and the output is
  unspecified (`FinishError::Io`).
- A panic inside the writer (a bug) that the caller catches leaves the writer unusable, not
  half-written: every later call returns the existing `Err(Poisoned)`.

### 6. What it checks

The writer refuses what the sequential API refuses for the same input, with the same error variant:
an invalid or duplicate sheet name, a formula that `validate_formula_text` rejects, a string longer
than 32,767 UTF-16 units (`Err(StringTooLong)`, round 1 n1), a non-finite number, an invalid style
value (the `Format` checks), a date out of range (`DateOutOfRange`), a row height outside 0–409, an
outline level above 7. Each refusal has a test of §5.

### 7. Output

**One new core entry.** `ooxml-core` gets a `#[doc(hidden)] pub` save entry, used only by
`RowWriter` (round 1 M4):

- `ChunkedEntry`: fed the text of a part piece by piece with `push_group(key, text)`, where `key` is
  an ADR-0030 `ChunkKey`. It holds the text until the part reaches `MIN_CHUNKED_LEN` (1 MiB); from
  then on it deflates each completed group with D1's rule (a fresh raw compressor, full flush, the
  level of §7's last bullet), appends the bytes to its spool and combines the CRC-32. The header
  chunk is given last, at finish (`set_header(text)`), and is deflated then; the footer text
  (`</sheetData>` to `</worksheet>`) is appended to the last group's text before that group is
  deflated, exactly where D1's cuts put it (round 1 M1). A part that never reaches 1 MiB is written at
  finish as D1 writes a short part (one stream through `start_file` at level 6, one chunk otherwise).
  So **the entry's bytes equal what D1 writes for the same text at the same level**, and §11 tests it
  against `Package` at 1 MiB − 1 and 1 MiB, at level 6 and another level.
- `Package::write_to_with_entries(writer, entries)`: writes the package as `write_to` does, except that
  each part named in `entries` is taken from its `ChunkedEntry`. The chunked entry's spool is laid out
  as `one_entry_zip`'s input: at finish, the local header and the header chunk (known only then) are
  written into a new buffer, the spool is appended to it and freed, and the central directory follows;
  the result reaches the output through one `raw_copy_file` (round 2 m1). So each sheet's compressed
  bytes are copied once inside the writer and once into the output, one sheet at a time; §8 counts it.
  ZIP64 follows §8's limit.
- `ooxml-xlsx` gets no direct `flate2`, `crc32fast` or `zip` dependency for this; `ooxml-core` owns the
  `ZipWriter`.

**What the writer does.**

- Rows of one 1,024-row group (ADR-0030's `(row - 1) div 1024`, 1-based) are encoded into a reused
  buffer (Appendix A: about 3× faster than a `String` per row) and handed to the sheet's `ChunkedEntry`
  when a row of a later group arrives or at finish.
- At finish, each sheet's header is taken from the private workbook's serialized sheet part: the text
  up to its empty `sheetData` element (self-closing or not) with `<sheetData>` opened, and the footer is
  `</sheetData>` plus the text after that element. The header's `<dimension>` is written with §7's ref
  (added if the serialized part has none). The serializer writes `sheetPr`, `dimension`, `sheetViews`, `sheetFormatPr`,
  `cols` before and `autoFilter`, `mergeCells`, `hyperlinks`, `pageMargins` after, in schema order.
  Finish checks that the element is empty; anything else is a bug and returns `Err(Poisoned)`
  (round 3 n1).
- `<dimension ref>` is the smallest range holding every cell written to the sheet, including empty
  styled cells; rows with options and no cell, merged ranges and hyperlinks do not widen it. A sheet
  with no cell keeps `A1`, as Excel writes it (round 1 m6).
- Zip order: the private workbook's parts in `write_to`'s order, the worksheet entries in their place
  in that order, and `xl/sharedStrings.xml` as the private workbook's registry would place it.
  Template parts that are raw-copied keep the template's timestamps; parts written fresh get the fixed
  1980-01-01 time (round 1 m9). Both are fixed, so determinism holds.
- The level is `RowWriterOptions::deflate_level`, default 6, as `Package::set_deflate_level`.
- M1 deflates on the calling thread (§13 OQ2).

### 8. Limits and memory

**Limit (round 1 M3, round 2 m2).** A row whose text would bring its sheet's row text to
`u32::MAX − 256 MiB` bytes or more is refused with `Err(InvalidArgument)` and the writer unchanged; a
row that `SharedTextWriter` already interned is rolled back the same way (round 2 m5: the limit is
checked before the row is committed, and a refusal drains the strings it added). The reserve covers
the header and footer written at finish and the compression overhead (round 3 m1). The writer keeps,
per sheet, an upper bound of the header and footer text: each column, merge, hyperlink, pane or
autofilter call adds a fixed maximum for its element (for example 256 bytes for a `<col>`, 64 for a
`<mergeCell>`, 128 plus the reference for a `<hyperlink>`), checked **before** the call is applied, so
nothing is re-serialized; a call that would bring the bound past 128 MiB is refused with the writer
unchanged. The other 128 MiB is far more than DEFLATE's worst-case overhead (5 bytes per stored 64 KiB
block, about 330 KB at 4 GiB, plus 5 bytes per chunk). So the entry's text and compressed size stay
below `u32::MAX`, and `one_entry_zip`'s 32-bit sizes hold. So no worksheet entry needs
ZIP64; the archive's offsets still may, and `zip` writes ZIP64 for those as it does for any package.
The limit is a crate-internal parameter so a test can use a small value. (Adding ZIP64 entries to the
one-entry helper is a later option.)

**Memory.** Peak memory is bounded by the sum of:

- the spools of all sheets: the compressed text, about 3.8 MB per million cells of the #1000 workload;
- with `finish`, the output `Vec` (with `finish_to` into a file, nothing), which reaches about the size of
  all spools plus its doubling slack (round 1 M5 (1));
- per sheet, the pending text: under 1 MiB before the sheet reaches D1's threshold, then one 1,024-row
  group, about 0.4 MB for the #1000 workload (ADR-0030 S2 measured 382 KiB on average), plus a deflate
  scratch of the same size. **This grows with the row width**: 1,024 rows of 16,384 columns is hundreds
  of MB (round 1 M5 (2)(3)). The writer does not cut inside a group, because D1's bytes are defined by
  its groups;
- the shared-string table (Shared only): the distinct strings, about 160 bytes each for short strings
  in the spike, plus, at finish, the table's XML (about 45 bytes per short string) and its compressed
  copy;
- at finish, one sheet's compressed bytes a second time while §7 assembles its one-entry zip;
- the private workbook: the template, the formats, merged ranges, hyperlinks, defined names and column
  settings the caller added.

It does not otherwise grow with the number of cells.

### 9. Targets

Measured with `-p ooxml-bench` only, through `tools/heavy.sh`, alternating the writer and
rust_xlsxwriter `constant_memory` three times each, with the load average at the start and end of
each run (owner rule 2026-12-27), on the #1000 workload (100k rows × 10 columns, no styles):

- **Time:** the writer's 1M-cell write to a `Vec`, `finish` included, is at most **2×** rust_xlsxwriter
  `constant_memory`, comparing medians of the three runs, with Shared strings and with Inline strings.
  The spike measured 1.11× (Shared) and 0.95× (Inline) as medians, 0.88–1.35× per round (Appendix A).
  The design adds the 1 MiB hold, D1's full flush per group (about 0.8% more size) and the checks of
  §6; it removes the per-row `String` (about 0.2 s).
- **Memory:** with Inline strings, peak allocation at 1M cells is at most **24 MiB**: 3.8 MB of spools,
  the output `Vec` with slack up to twice its size, the second copy of one sheet while §7 assembles it
  (3.8 MB), and about 1 MB of pending text and scratch: about 16 MiB, against the spike's 10.1 MiB
  without the copies (round 3 n2). With Shared strings it may grow further by the table
  of §8.
- These are W1's acceptance conditions. A new baseline entry `xlsx/write-new/row-writer` in
  `benches/baseline.rs` records both, and `docs/testing/performance-*.md` reports it the next time it is
  regenerated. If W1 misses a target, the unit stops and reports the numbers instead of changing the
  target.

### 10. Bindings

- Python: a native `RowWriter` class mirroring §1, and in `ooxml_rs.openpyxl`,
  `Workbook(write_only=True)` returns a write-only workbook over it: `create_sheet`, `ws.append`,
  `WriteOnlyCell` with a style, `column_dimensions[...].width`, `freeze_panes`, `save`. Strings are
  Inline by default, as upstream openpyxl 3.1.5 writes them (§13 OQ1). Other write-only features raise `UnsupportedFeatureError`. This reverses ADR-0039
  Q2's M1 answer, as its M4 row planned; ADR-0039 gets a post-acceptance note in that unit.
- wasm/JS: none. ADR-0021's ExcelJS `WorkbookWriter` keeps its own assembly in JavaScript.

### 11. Tests

- Round trip: for generated call sequences (proptest), the finished bytes open with
  `Workbook::from_bytes` and read back every written value, formula, style (as `Format`), row option,
  column setting and merged range; calamine reads the same values.
- §5: for every refusal of §3, §5, §6 and §8, `finish` after S, c, T equals `finish` after S, T byte for
  byte; the same sequence twice gives the same bytes; a `SheetId` and a `StyleId` of another writer are
  refused.
- §7: a sheet entry's bytes equal what `Package` writes for the inflated text, with the text just under
  and at 1 MiB, at level 6 and at another level; a workbook whose sheets were written interleaved
  equals one whose sheets were written one after the other with the same rows.
- §7: a sheet that uses every M1 group validates against `sml.xsd` (element order), and its
  hyperlinks resolve through the sheet's rels.
- §8: the size limit, with a small crate-internal value; peak allocation with 16,384-column rows is
  recorded (no target, the bound of §8 is documented).
- W5: every harness case of the write-only surface is read back by upstream openpyxl.
- Excel opens a written file without repair (owner's manual check through `cargo xtask manual-check`).
- Each new code path has a hand-written mutation that a test catches.

### 12. Units

| Unit | Scope | Depends on |
|---|---|---|
| W1 | core: `ChunkedEntry` and `Package::write_to_with_entries`; `RowWriter` with the private workbook, sheets, values without formulas or rich text, Shared and Inline strings, row options without a row style, `finish`/`finish_to`, §8's limit, the §5 and §7 tests, the baseline entry and §9's targets | — |
| W2 | `add_format` and `StyleId` (cell and row styles), dates, column settings, sheet settings | W1 |
| W3 | formulas, rich text, merged ranges, hyperlinks, autofilter, defined names, properties | W1 |
| W4 | Python native `RowWriter` | W2, W3 |
| W5 | `ooxml_rs.openpyxl` `Workbook(write_only=True)`, the ADR-0039 note, harness cases | W4 |

W2 and W3 can run in parallel. Each unit is one PR with its own review (round 1 m8).

### 13. Owner decisions (2027-01-01)

The owner answered these on 2027-01-01, each with the recommended option.

- **OQ1 — string default of `Workbook(write_only=True)`** (round 1 OQ1, asked again after round 2 M2).
  (A, recommended; **chosen**) Inline: upstream openpyxl 3.1.5, which CI pins, writes every string as
  `t="inlineStr"` in both modes and writes no shared-string part, so the file has the shape upstream
  writes and memory stays flat; (B) Shared, as the normal compatible path writes: smaller when strings
  repeat (about 3% larger with the spike's all-distinct strings), memory growing with distinct strings. The native `RowWriter` keeps `Shared` as
  its default (§4); only the openpyxl surface chooses Inline.
- **OQ2 — worker threads between calls.** (A, recommended; **chosen**) no: M1 deflates each completed
  group on the calling thread, inside the call that completes it, and starts no thread. The spike met
  the target without threads, a call's cost stays predictable, and a panic cannot happen on another
  thread. (B) a worker pool alive across calls with `parallel-deflate`: faster on many cores, but a
  background thread outlives calls and its panics must be carried to the next call. (B) can be a later
  measured change; the bytes would not change.
- **M1 scope.** (A, recommended; **chosen**) §2's table as written; (B) narrower (values, styles,
  column widths, freeze panes); (C) wider (conditional formats, data validations, …).
- **Wide rows.** (A, recommended; **chosen**) document §8's bound (memory grows with 1,024 rows of the
  widest row) and keep §7's equality with D1; (B) cut inside a group to keep memory flat, giving up
  that equality and its tests.

## Consequences

- The Phase6 write goal gets a path that does not depend on making the lossless tree cheaper.
  Candidates 1–4 of #1000 stay useful for edits, but the 2× goal no longer rests on them.
- A second way to write xlsx means a second encoder of cell values. Everything outside the rows goes
  through the existing `Workbook` code, and the round-trip test reads through `Workbook`, so a feature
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

