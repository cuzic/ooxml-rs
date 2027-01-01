# xlsx performance re-measure, January 2027 (Phase6 status)

Second measurement, at `main` @ `2866a547` (2027-01-01), with the same benches as the first
baseline, [`performance-baseline-2026-11.md`](performance-baseline-2026-11.md) (`main` @ `c4116e9`).
Its "Method" section still describes the harness, inputs and heap counting. No crate source was
changed for this report.

**Every number is from one run, on a shared host** (load averages below). The 2026-11 run had a
1-minute load of 34–39; this one had 8–13. So part of every absolute speed-up against 2026-11 is
the quieter host. Ratios against the reference libraries, which ran in the same bench process,
are the quantity to compare.

## Summary

"×" is ooxml-rs time (or heap) divided by the reference's. 1M-cell sheet unless noted.

| Workload | ooxml-rs | Reference | Ratio | Phase6 goal | 2026-11 |
|---|---|---|---|---|---|
| Read every cell through the public API (`Workbook::from_bytes` + `Worksheet::cell` for each cell, drop included) | 1.93 s, heap 389 MiB | calamine 0.33 s, 77 MiB | 5.8× time, 5.0× heap | 2× | not feasible (lower bound ≈ 3.7 h) |
| Open plus a walk of the raw tree (no public API, no shared strings or styles) | 0.70 s, heap 362 MiB | calamine 0.33 s, 77 MiB | 2.1× time, 4.7× heap | 2× | 5.2× time, 19× heap |
| Open only (`Workbook::from_bytes`, drop included) | 1.46 s, heap 389 MiB | calamine's whole read 0.33 s | 4.4× | — | 5.4× |
| Write a new sheet (`write_string` column A + `write_number`, `to_bytes`) | 100k cells: 6.66 s (one cold run). Still superlinear: 10k cells take 0.137 s. 1M **not measured**; the bench's quadratic lower bound from 100k is ≈ 666 s. | rust_xlsxwriter `constant_memory`: 0.079 s at 100k, 0.89 s at 1M | ≈ 84× at 100k | 2× | ≈ 310× at 100k |
| Open, edit 1,000 cells, save | 1.64 s, heap 397 MiB | umya-spreadsheet 3.50 s, 300 MiB | 0.47× | — | 4.4× |
| Open, edit 100 cells, save | 1.74 s | umya-spreadsheet 3.49 s | 0.50× | — | 1.0× |
| Package open and save, nothing parsed (3.4 MiB file) | 0.73 ms | — | — | — | 1.4 ms |
| pptx: open, `set_text` on all 10,000 text bodies, save (1,000 slides) | 1.06 s, heap 42 MiB | — | — | — | 0.63 s, 87 MiB |

Public-API full read by another route (`read_range` bench, a different 1M-cell input of
10,000 rows × 100 columns, not run against calamine): open 1.15–1.31 s, then a warm
`Worksheet::cells()` walk with `value()` takes 0.14 s and a warm `read_range` 0.31–0.46 s.
Open dominates every read.

## Phase6 goals

- **Read within 2× of calamine: not met.** The public-API full read is 5.8×. Even the raw tree
  walk, which skips shared strings and styles, is 2.1×. Open (parsing the whole sheet into the
  tree) is 1.46 s of the 1.93 s.
- **Write within 2× of rust_xlsxwriter `constant_memory`: not met; the biggest gap.** 84× at 100k
  cells, and still superlinear (10× the cells take 49× as long). The breakdown's "one more row"
  stays flat at about 51 µs per 10-cell row up to 10,000 rows, but it writes numbers only. So the
  remaining superlinear cost is probably in the string path (`write_string`) or in `to_bytes`.
  That is an inference; it was not profiled.
- **Memory bounded by rows touched: not met.** Opening the 1M-cell sheet holds 389 MiB whether 0,
  100 or 1,000 cells are edited (396–397 MiB after the edits). There is no lazy row-level
  `sheetData` yet.

## What changed since 2026-11

From the breakdown (`cargo bench -p ooxml-bench --bench breakdown`):

- **Cell lookups are O(1) in rows.** `cell(last row, 0)` on the 100k-row sheet: 44 ms → 0.2 µs;
  one `set_number`: 20 ms → 2.7 µs. The cell-API full read went from infeasible to 1.93 s, and
  1,000 edits now beat umya-spreadsheet.
- **The tree is about 5× smaller.** `RawNode` 144 → 72 B, `XName` 48 → 8 B; 2.05 allocations per
  element (was 5.29 + 0.10); heap 8.6–9.7 bytes per XML byte (was 45–50). Parse is 2.6× a bare
  quick-xml pass (was 4.0–5.6×); drop is 12–17% of parse (was 46–80%).
- **Save after one edit of the 1M-cell sheet:** `to_bytes` 1.06 s → 0.12 s. A default-level
  deflate of the whole sheet still takes 0.72 s in isolation, so the save no longer pays it.
- **Open of 1M cells:** 1.35 s with drop excluded; parse 0.52 s, a second quick-xml scan 0.15 s,
  decompression 31 ms. The other ≈ 0.65 s is outside these phases (not broken down).
- **pptx** reads got faster (1,000-slide read-all-text 0.53 → 0.18 s, 66 MiB retained instead of
  211 MiB), but `set-text-all-save` on 1,000 slides went from 0.63 s to 1.06 s with less heap. Not
  investigated here.

## What remains for Phase6

1. **From-scratch write** (largest gap): find the superlinear term in the string-write or save
   path first, then the streaming writer from the roadmap scope.
2. **Lazy row-level `sheetData`**: the only route to the memory goal, and to cutting open, which
   dominates every read.
3. Open's unexplained ≈ 0.65 s (1M cells) outside parse, census scan and decompression.

## Host load per command

`uptime` load averages (1, 5, 15 min) at the start and end of each command. All ran through
`tools/heavy.sh`, one at a time, with `CARGO_BUILD_JOBS=4`, on 32 hardware threads. Available
memory was 35 GiB before each command; no waiting was needed.

| Command | Start (UTC) | Start load | End (UTC) | End load |
|---|---|---|---|---|
| `cargo bench -p ooxml-bench --no-run` (build) | 10:12:36 | 7.99, 8.82, 13.24 | 10:14:39 | 10.74, 9.90, 13.09 |
| `cargo bench -p ooxml-bench --bench baseline` | 10:14:39 | 10.74, 9.90, 13.09 | 10:19:00 | 7.96, 9.51, 12.23 |
| `cargo bench -p ooxml-bench --bench breakdown` | 10:19:00 | 7.96, 9.51, 12.23 | 10:20:57 | 10.62, 10.08, 12.12 |
| `cargo bench -p ooxml-bench --bench read_range` | 10:20:57 | 10.62, 10.08, 12.12 | 10:21:47 | 12.77, 11.02, 12.35 |
| `cargo bench -p ooxml-bench --bench range_write` | 10:21:47 | 12.77, 11.02, 12.35 | 10:24:36 | 10.67, 12.90, 13.01 |

Machine: 32 hardware threads, Linux 7.0, rustc 1.99.1, release profile. calamine 0.38.0,
rust_xlsxwriter 0.102.0, umya-spreadsheet 2.3.3. The fixture set has grown since 2026-11
(92 xlsx+pptx fixtures, was 46), so the fixture rows are not comparable.

## Raw output

### `--bench baseline`

| Case | Input | Median | Min | Runs | Heap peak | Throughput |
|---|---|---|---|---|---|---|
| `core/package-passthrough/fixtures` | 92 xlsx+pptx fixtures, 3.1 MiB | 6.76 ms | 6.49 ms | 15 | 1.1 MiB | 488.2 MB/s |
| `core/package-passthrough/generated` | 10k cells, 38.6 KiB | 44.4 µs | 43.4 µs | 15 | 120.1 KiB | 890.0 MB/s |
| `core/package-parse-sheet-passthrough` | 10k cells: open, parse sheet1.xml, save | 6.15 ms | 6.06 ms | 15 | 3.5 MiB |  |
| `core/xml-parse` | 10k cells: sheet1.xml 298.0 KiB | 5.77 ms | 5.69 ms | 15 | 2.9 MiB | 52.9 MB/s |
| `core/xml-serialize-unedited` | 10k cells: sheet1.xml 298.0 KiB | 7.2 µs | 7.1 µs | 15 | 298.1 KiB | 42380.9 MB/s |
| `core/xml-serialize-rerender` | 10k cells: sheet1.xml 298.0 KiB | 1.46 ms | 1.45 ms | 15 | 298.1 KiB | 208.9 MB/s |
| `core/xml-clone` | 10k cells: sheet1.xml 298.0 KiB | 1.44 ms | 1.43 ms | 15 | 2.5 MiB | 211.3 MB/s |
| `core/raw-walk-all-cells` | 10k cells: sheet1.xml 298.0 KiB | 178.1 µs | 173.2 µs | 15 | 0 B | 56134363.2 cells/s |
| `core/package-passthrough/generated` | 100k cells, 355.5 KiB | 96.2 µs | 92.8 µs | 15 | 941.0 KiB | 3782.9 MB/s |
| `core/package-parse-sheet-passthrough` | 100k cells: open, parse sheet1.xml, save | 62.86 ms | 61.02 ms | 15 | 33.9 MiB |  |
| `core/xml-parse` | 100k cells: sheet1.xml 3.1 MiB | 60.63 ms | 59.47 ms | 15 | 29.5 MiB | 53.7 MB/s |
| `core/xml-serialize-unedited` | 100k cells: sheet1.xml 3.1 MiB | 119.7 µs | 100.3 µs | 15 | 3.1 MiB | 27203.8 MB/s |
| `core/xml-serialize-rerender` | 100k cells: sheet1.xml 3.1 MiB | 15.62 ms | 15.47 ms | 15 | 3.1 MiB | 208.5 MB/s |
| `core/xml-clone` | 100k cells: sheet1.xml 3.1 MiB | 30.43 ms | 29.46 ms | 15 | 25.3 MiB | 107.1 MB/s |
| `core/raw-walk-all-cells` | 100k cells: sheet1.xml 3.1 MiB | 3.18 ms | 2.91 ms | 15 | 0 B | 31468915.5 cells/s |
| `core/package-passthrough/generated` | 1000k cells, 3.4 MiB | 730.7 µs | 699.2 µs | 15 | 12.5 MiB | 4937.6 MB/s |
| `core/package-parse-sheet-passthrough` | 1000k cells: open, parse sheet1.xml, save | 644.36 ms | 631.84 ms | 5 | 362.1 MiB |  |
| `core/xml-parse` | 1000k cells: sheet1.xml 33.1 MiB | 599.76 ms | 597.19 ms | 6 | 294.6 MiB | 57.8 MB/s |
| `core/xml-serialize-unedited` | 1000k cells: sheet1.xml 33.1 MiB | 26.39 ms | 25.89 ms | 15 | 33.1 MiB | 1313.7 MB/s |
| `core/xml-serialize-rerender` | 1000k cells: sheet1.xml 33.1 MiB | 175.44 ms | 169.59 ms | 15 | 33.1 MiB | 197.6 MB/s |
| `core/xml-clone` | 1000k cells: sheet1.xml 33.1 MiB | 354.89 ms | 346.96 ms | 9 | 252.5 MiB | 97.7 MB/s |
| `core/raw-walk-all-cells` | 1000k cells: sheet1.xml 33.1 MiB | 54.85 ms | 54.18 ms | 15 | 0 B | 18233105.6 cells/s |
| `xlsx/open/ooxml` | 10k cells | 13.49 ms | 13.40 ms | 15 | 3.7 MiB | 741489.0 cells/s |
| `xlsx/read-all/calamine` | 10k cells | 3.36 ms | 3.34 ms | 15 | 882.9 KiB | 2980222.6 cells/s |
| `xlsx/read-all/ooxml-raw-walk` | 10k cells (open + Package raw tree walk, no public API) | 6.20 ms | 6.14 ms | 15 | 3.5 MiB | 1613367.7 cells/s |
| `xlsx/read-all/ooxml-cell-api` | 10k cells (open + Worksheet::cell for every cell) | 16.42 ms | 16.31 ms | 15 | 3.7 MiB | 609149.5 cells/s |
| `xlsx/open/ooxml` | 100k cells | 141.82 ms | 138.87 ms | 15 | 36.6 MiB | 705102.3 cells/s |
| `xlsx/read-all/calamine` | 100k cells | 31.92 ms | 31.57 ms | 15 | 8.8 MiB | 3132939.3 cells/s |
| `xlsx/read-all/ooxml-raw-walk` | 100k cells (open + Package raw tree walk, no public API) | 65.84 ms | 64.06 ms | 15 | 33.9 MiB | 1518840.1 cells/s |
| `xlsx/read-all/ooxml-cell-api` | 100k cells (open + Worksheet::cell for every cell) | 179.32 ms | 173.22 ms | 15 | 36.6 MiB | 557659.2 cells/s |
| `xlsx/open/ooxml` | 1000k cells | 1.46 s | 1.44 s | 3 | 388.9 MiB | 683887.8 cells/s |
| `xlsx/read-all/calamine` | 1000k cells | 332.36 ms | 328.15 ms | 9 | 77.2 MiB | 3008802.7 cells/s |
| `xlsx/read-all/ooxml-raw-walk` | 1000k cells (open + Package raw tree walk, no public API) | 701.60 ms | 694.48 ms | 5 | 362.1 MiB | 1425305.9 cells/s |
| `xlsx/read-all/ooxml-cell-api` | 1000k cells (open + Worksheet::cell for every cell) | 1.93 s | 1.85 s | 3 | 388.9 MiB | 517287.0 cells/s |
| `xlsx/edit-save/ooxml` | 10k cells, 100 edits | 23.03 ms | 21.84 ms | 15 | 4.1 MiB | 4341.7 edits/s |
| `xlsx/edit-save/umya` | 10k cells, 100 edits | 27.67 ms | 26.93 ms | 15 | 3.5 MiB | 3614.0 edits/s |
| `xlsx/edit-save/ooxml` | 10k cells, 1000 edits | 23.39 ms | 22.74 ms | 15 | 4.4 MiB | 42747.3 edits/s |
| `xlsx/edit-save/umya` | 10k cells, 1000 edits | 26.88 ms | 26.33 ms | 15 | 3.5 MiB | 37200.3 edits/s |
| `xlsx/edit-save/ooxml` | 100k cells, 100 edits | 214.13 ms | 210.86 ms | 14 | 39.3 MiB | 467.0 edits/s |
| `xlsx/edit-save/umya` | 100k cells, 100 edits | 298.68 ms | 288.51 ms | 10 | 29.3 MiB | 334.8 edits/s |
| `xlsx/edit-save/ooxml` | 100k cells, 1000 edits | 217.26 ms | 214.18 ms | 14 | 39.3 MiB | 4602.7 edits/s |
| `xlsx/edit-save/umya` | 100k cells, 1000 edits | 289.69 ms | 284.35 ms | 11 | 29.3 MiB | 3451.9 edits/s |
| `xlsx/edit-save/ooxml` | 1000k cells, 100 edits | 1.74 s | 1.61 s | 3 | 396.6 MiB | 57.3 edits/s |
| `xlsx/edit-save/umya` | 1000k cells, 100 edits | 3.49 s | 3.49 s | 1 | 300.3 MiB | 28.7 edits/s |
| `xlsx/edit-save/ooxml` | 1000k cells, 1000 edits | 1.64 s | 1.63 s | 3 | 396.7 MiB | 611.3 edits/s |
| `xlsx/edit-save/umya` | 1000k cells, 1000 edits | 3.50 s | 3.50 s | 1 | 300.3 MiB | 285.5 edits/s |
| `xlsx/write-new/rust_xlsxwriter` | 10k cells | 12.63 ms | 10.67 ms | 15 | 1.9 MiB | 791652.4 cells/s |
| `xlsx/write-new/rust_xlsxwriter-constant-memory` | 10k cells | 9.37 ms | 9.30 ms | 15 | 519.2 KiB | 1067548.6 cells/s |
| `xlsx/write-new/ooxml` | 10k cells | 136.52 ms | 127.13 ms | 15 | 13.9 MiB | 73250.0 cells/s |
| `xlsx/write-new/rust_xlsxwriter` | 100k cells | 99.84 ms | 96.89 ms | 15 | 13.9 MiB | 1001561.5 cells/s |
| `xlsx/write-new/rust_xlsxwriter-constant-memory` | 100k cells | 78.89 ms | 78.08 ms | 15 | 1.1 MiB | 1267666.4 cells/s |
| `xlsx/write-new/ooxml` | 100k cells | 6.66 s | 6.66 s | 1 | 134.7 MiB | 15022.4 cells/s |
| `xlsx/write-new/rust_xlsxwriter` | 1000k cells | 1.07 s | 1.05 s | 3 | 170.7 MiB | 938139.8 cells/s |
| `xlsx/write-new/rust_xlsxwriter-constant-memory` | 1000k cells | 893.19 ms | 889.63 ms | 4 | 5.6 MiB | 1119588.6 cells/s |
| `xlsx/write-new/ooxml` | 1000k cells | skipped: lower bound ≈ 665.67 s (quadratic extrapolation from 100k cells; each write scans every row) | | | | |
| `pptx/open` | 34 pptx fixtures, 2.7 MiB | 5.93 ms | 5.76 ms | 15 | 751.5 KiB |  |
| `pptx/read-all-text` | 34 pptx fixtures, 2.7 MiB (open + every slide's shapes' text) | 21.30 ms | 20.51 ms | 15 | 1.7 MiB |  |
| `pptx/set-text-all-save` | 34 pptx fixtures, 2.7 MiB (open + set_text on every text body + save) | 39.77 ms | 39.20 ms | 15 | 2.2 MiB |  |
| `pptx/open` | generated deck: 100 slides × 10 shapes × 5 paragraphs, 147.3 KiB | 531.4 µs | 511.4 µs | 15 | 411.5 KiB |  |
| `pptx/read-all-text` | generated deck: 100 slides × 10 shapes × 5 paragraphs, 147.3 KiB (open + every slide's shapes' text) | 16.84 ms | 16.42 ms | 15 | 6.7 MiB |  |
| `pptx/set-text-all-save` | generated deck: 100 slides × 10 shapes × 5 paragraphs, 147.3 KiB (open + set_text on every text body + save) | 36.46 ms | 35.53 ms | 15 | 4.7 MiB |  |
| `pptx/open` | generated deck: 1000 slides × 10 shapes × 5 paragraphs, 1.2 MiB | 3.84 ms | 3.78 ms | 15 | 3.4 MiB |  |
| `pptx/read-all-text` | generated deck: 1000 slides × 10 shapes × 5 paragraphs, 1.2 MiB (open + every slide's shapes' text) | 178.13 ms | 175.27 ms | 15 | 65.9 MiB |  |
| `pptx/set-text-all-save` | generated deck: 1000 slides × 10 shapes × 5 paragraphs, 1.2 MiB (open + set_text on every text body + save) | 1.06 s | 1.05 s | 3 | 42.1 MiB |  |

### `--bench breakdown`

#### Type sizes

| Type | Bytes |
|---|---|
| `RawNode` | 72 |
| `RawItem` | 72 |
| `RawAttr` | 32 |
| `RawText` | 40 |
| `XName` | 8 |

#### XML tree cost (sheet1.xml)

| Cells | XML | Elements | Attributes | Text nodes | Allocations (+ reallocations) | Heap after parse | Heap / XML byte | Allocs / element (+ reallocs) | quick-xml events only | `XmlDocument::parse` (no drop) | drop | parse / events | drop / parse |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10000 | 298.0 KiB | 21007 | 13012 | 10000 | 43091 (+ 18) | 2.8 MiB | 9.7 | 2.05 (+ 0.00) | 1.92 ms | 4.97 ms | 618.3 µs | 2.6× | 12% |
| 100000 | 3.1 MiB | 210007 | 130012 | 100000 | 430091 (+ 22) | 28.4 MiB | 9.1 | 2.05 (+ 0.00) | 19.62 ms | 50.75 ms | 8.51 ms | 2.6× | 17% |
| 1000000 | 33.1 MiB | 2100007 | 1300012 | 1000000 | 4300091 (+ 25) | 285.6 MiB | 8.6 | 2.05 (+ 0.00) | 198.73 ms | 520.53 ms | 86.75 ms | 2.6× | 17% |

#### `Workbook::from_bytes` phases

All columns exclude dropping the result; the last column is the drop of the opened `Workbook`.

| Cells | `Package::from_bytes` | decompress sheet1.xml | parse sheet1.xml | quick-xml scan of sheet1.xml | `Workbook::from_bytes` total | drop of the `Workbook` |
|---|---|---|---|---|---|---|
| 10000 | 37.9 µs | 244.5 µs | 5.05 ms | 1.42 ms | 12.59 ms | 687.4 µs |
| 100000 | 54.4 µs | 2.36 ms | 50.15 ms | 14.51 ms | 129.00 ms | 8.93 ms |
| 1000000 | 267.3 µs | 30.80 ms | 524.47 ms | 151.14 ms | 1.35 s | 96.59 ms |

#### Per-call cost of the cell API (after open)

| Cells (rows) | `cell(0, 0)` | `cell(last row, 0)` | `cell_mut(last row, 1).set_number` (one edit) | `to_bytes` after one edit | of which: serialize sheet1.xml | of which: deflate sheet1.xml (zip default level) | deflate at level 1 |
|---|---|---|---|---|---|---|---|
| 10000 (1000) | 0.2 µs | 0.2 µs | 2.7 µs | 7.54 ms | 13.8 µs | 7.49 ms | 368.3 µs |
| 100000 (10000) | 0.2 µs | 0.2 µs | 2.8 µs | 65.03 ms | 137.7 µs | 67.74 ms | 4.00 ms |
| 1000000 (100000) | 0.2 µs | 0.2 µs | 2.7 µs | 124.11 ms | 3.19 ms | 722.72 ms | 41.83 ms |

#### From-scratch writes: cost of one row (10 cells) after k rows (single measurement each)

| k (rows already written) | one more row |
|---|---|
| 100 | 48.3 µs |
| 1000 | 50.4 µs |
| 5000 | 51.0 µs |
| 10000 | 51.1 µs |

#### PowerPoint: 1,000 generated slides

| Step | Time | Note |
|---|---|---|
| `Presentation::from_bytes` | 4.07 ms | |
| parse all 1,000 slides (`slide(i)`, first call) | 140.70 ms | 11.9 MiB of slide XML; 65.8 MiB retained in the package after parsing (6× the XML) |
| `shapes()` on every slide (already parsed) | 2.66 ms | 10004 shapes |
| `shapes()` + `text_body().text()` on every slide | 21.36 ms | 3474909 bytes of text; transient heap peak 1.8 KiB |

### `--bench read_range` (`OOXML_RANGE_BENCH_DIR` set to a scratch directory)

| 1M-cell input | Open (ms) | Warm cells()/value() (ms) | Warm read_range (ms) |
|---|---:|---:|---:|
| Numeric | 1151.93 | 136.99 | 311.86 |
| Shared strings | 1310.14 | 142.12 | 462.98 |
| 10,000 styles | 1259.01 | 140.86 | 376.62 |

### `--bench range_write` (best of 3; issue #521)

```text
case                                     10,000       40,000    ratio
journal/write_cells                     89.2 ms     364.4 ms     4.1x
journal/write_changed_cells             72.2 ms     382.2 ms     5.3x
sequential/write_cells                  40.1 ms     165.3 ms     4.1x
sequential/write_changed_cells          44.0 ms     176.2 ms     4.0x
```
