# ADR-0039 spike S1: openpyxl compat harness, prototype and first scoreboard

Throwaway spike code (Python only, no Rust change). Prototype of `ooxml_rs.openpyxl` limited to what the
**current** native API supports; styles, merges, widths, panes, number formats and `read_only` raise
`UnsupportedFeatureError`.

## Layout

| Path | What |
| --- | --- |
| `proto/opx_proto.py` | the prototype (proxies, value binding, touched-rectangle bookkeeping, `StaleCell`, invalidation flag `OPX_INVALIDATION=workbook\|sheet\|cell`) and `install_shim()` |
| `harness.py`, `runner.py`, `dump.py`, `gen_inputs.py`, `compat_harness.py` | ADR section 9 harness (`python -I` subprocesses; `record(label, value)`) |
| `known_differences.toml` | glob over the diff path, reason, upstream file:line |
| `cases/own/*.py` | 24 boundary cases |
| `bench.py`, `bench_child.py`, `gen_bench_inputs.py` | section 8 measurements |

## Run

```sh
python3 -m venv V && V/bin/pip install openpyxl==3.1.5 maturin==1.16.0
(cd bindings/python && tools/heavy.sh V/bin/maturin build --release -o W)   # needs cargo on PATH
V/bin/pip install W/*.whl
V/bin/python spikes/0039-openpyxl/harness.py [-v] [case ...]
tools/heavy.sh V/bin/python spikes/0039-openpyxl/bench.py [--only write|read|rmw] [--reps 3]
```

Both outputs are read back with openpyxl 3.1.5 (`data_only=False` and `True`; the cached-value rule of
section 9 is applied to unchanged formula cells of fixture cases; structural cases compare `data_only=False` only).
Only values, `data_type`, `number_format`, merges, widths/heights, freeze pane, sheet names and defined names are
dumped. The ADR-0001 locality check on fixture outputs is **not** run in S1.

## First scoreboard (wheel built from this branch's base)

```
case                       result       detail
c01_value_types            known        empty string: upstream drops it on save/read-back, ooxml-rs keeps an empty shared string (NEW, not in ADR sect
c02_equals_strings         known        '==x' becomes Formula('=x') upstream; the native Formula strips a leading '=' of its text (NEW)
c03_error_codes            pass         
c04_none_clears            pass         
c05_decimal                pass         
c06_illegal_characters     pass         
c07_dates_unformatted      known        G-W6 missing: native write uses EnsureDate formats (22/14/21/46), not upstream's yyyy-mm-dd h:mm:ss etc.
c08_dates_other_format     known        G-W6 missing: native overwrites a differing date format; upstream keeps the existing date format
c09_read_then_append       pass         
c10_delete_rows_far_read   pass         
c11_delete_cols_far_read   pass         
c12_structure_formulas     known        references rewritten on insert/delete (decision 4)
c13_sheet_rename_refs      fail         compat run raised: ooxml_rs._errors.MalformedFileError: cell A1: "" is not a number
c14_stale_cell             known        compat refuses with StaleCell (ADR section 2, section 10)
c15_default_sheet_name     pass         
c16_create_sheet_naming    pass         
c17_copy_worksheet_naming  pass         
c18_bytesio_roundtrip      pass         
c19_data_only_fixture      pass         
c20_iter_rows_values       pass         
c21_unsupported_style      unsupported  openpyxl.styles.Font is not supported by ooxml_rs.openpyxl (S1 prototype)
c22_formula_data_only_new  pass         
c23_structure_fixture      known        references rewritten, and row heights move with their rows (upstream keeps row_dimensions in place; NEW detail
c24_rename_fixture         pass         

pass=15, known=7, unsupported=1, fail=1 (total 24)
```

`unsupported` = c21 (`Font`). `fail` = c13, see gap 1. Known differences carry a reason in `known_differences.toml`;
those marked NEW are not in ADR section 10.

## Measurements (section 8)

Median of 3 runs, each in a fresh `python -I` process, run through `tools/heavy.sh`. The machine was shared with
other agents: load average (1 min, sampled before/after each run) is in the last column. Treat ratios, not
absolutes, as the result.

| benchmark | variant | median s | runs s | load avg (1 min) |
| --- | --- | --- | --- | --- |
| write 10,000 cells (`ws.cell(r,c).value = v`) | openpyxl 3.1.5 | 0.014 | 0.013, 0.014, 0.014 | 16.48, 16.48, 16.48 |
| write 10,000 cells (`ws.cell(r,c).value = v`) | proto | 0.208 | 0.228, 0.202, 0.208 | 16.48, 16.48, 16.48 |
| iter_rows read 100,000 cells | openpyxl 3.1.5 | 0.054 | 0.054, 0.057, 0.049 | 16.48, 16.18, 15.88 |
| iter_rows read 100,000 cells | proto | 0.171 | 0.167, 0.174, 0.171 | 15.88, 15.88, 15.88 |
| read-modify-write 10,000 rows | openpyxl 3.1.5 | 0.019 | 0.019, 0.018, 0.019 | 8.51, 8.51, 8.51 |
| read-modify-write 10,000 rows | proto invalidate per-workbook | 32.236 | 32.236, 31.901, 32.749 | 8.22, 7.65, 7.08 |
| read-modify-write 10,000 rows | proto invalidate per-sheet | 34.008 | 32.499, 34.008, 35.051 | 6.25, 6.11, 6.63 |
| read-modify-write 10,000 rows | proto invalidate per-cell | 0.210 | 0.206, 0.220, 0.210 | 6.74, 6.74, 6.74 |

(The first RMW attempt crashed because the input had no column C cells; fixed in `gen_bench_inputs.py`. Write and
read rows come from the first run, RMW rows from the second.)

Extra native microbenchmark (no proto; `write_cells` one cell then `read_cell` another, n rows written with
`write_range` first, load avg 9.6): n=1000 1.95 s, n=2000 7.7 s, n=4000 45.9 s, i.e. **quadratic**.

## Gaps found beyond ADR section 7

1. **Native read rejects formula cells with an empty `<v/>`** (`MalformedFileError: cell A1: "" is not a number`),
   which is exactly what openpyxl writes for every formula. Any script that loads an openpyxl-made workbook and
   reads a formula cell fails (c13). A reader fix (treat empty `<v>` as no cached value) is needed before M1.
2. **A native read after a write costs O(sheet size)** (microbenchmark above; 1.5 ms per read at 10,000 rows,
   10 ms at 4,000 session-written rows). The proto's cache hides it; any layer without a cache would not.
   Worth a Rust-side issue (View/journal read path invalidated by every write).
3. Number-format **read** (G-R1) is needed even for plain value writes of dates, and for `cell.number_format`;
   without it the layer cannot apply upstream's `is_date_format` rule (`is_date_format` is already in the proto).
4. Empty string `""`: upstream drops it on read-back, ooxml-rs stores an empty string (c01, NEW known difference).
5. `Formula("=x")`: the native `Formula` strips one leading `=`, so upstream's `"==x"` differs (c02, NEW).
6. Row heights move with rows on `insert_rows`/`delete_rows` natively; upstream leaves `row_dimensions` in place (c23, NEW).
7. No native API for the active sheet (`wb.active =`): Python-side only, not persisted.
8. `_state_lock` had to be an `RLock`: compound calls (`move_sheet` resolving a name, `cell(value=)`) re-enter. The ADR says `Lock`;
   either use an RLock or split the public/private paths.
9. Not reproduced: upstream's `_move_cells` creates the whole rectangle (columns from 1) on insert/delete, which can lower `min_column`.
   The touched-rectangle model matched upstream on `max_row`/`max_column`/`append` in c09, c10, c11, but `min_column` after a structural edit may differ.
10. c14 shows the ADR criterion-9 byte-identity check is not in the harness yet (only the refusal is observed).

## Recommendations against the ADR thresholds

- **Per-cell write**: proto 0.208 s vs openpyxl 0.014 s = about 15x (> 10x) at the same load. Per ADR section 8, add the
  consecutive-write batching into one `write_cells` flushed before reads (or any other call). Note the cost is mostly
  Python lock/binding overhead per call, not Rust.
- **iter_rows read of 100,000 cells**: 0.171 s vs 0.054 s = about 3x with one prefetch; acceptable.
- **Read-modify-write (10,000 rows)**: per-workbook 32.2 s, per-sheet 34.0 s, **per-written-cell 0.21 s** (about 150x better; openpyxl 0.019 s).
  Far beyond the 3x threshold: **adopt per-written-cell invalidation** in section 2 (structural edits, renames and sheet
  operations still clear everything). Safe because the native layer does not recalculate cached values on a cell write.
  Caveat: this also depends on gap 2; even the best variant is ~11x openpyxl, so batching writes helps here too.
- Style-batching measurement (section 8 last bullet) not possible: no style writes exist natively yet (G-W1).
- Fix gap 1 and decide gaps 4 to 6 (known difference or layer behaviour) before the M1 corpus can pass.
