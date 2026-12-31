# ADR-0041 spike: how Excel's cut and paste rewrites references

Excel M365 on Windows, driven headless through COM (`Range.Cut(Destination)`), 2026-12-30.
The Windows side runs the `.ps1` files from `C:\mvspike\`; everything else runs locally.

| File | What |
|---|---|
| `mvspike.ps1` → `mvspike.out` | named cases c1–c7, c9–c12 (cell formulas, partial overlaps, `#REF!`, other sheets, 3-D, CF, DV, whole columns, chart series) |
| `mvspike3.ps1` → `mvspike3.out` | c8 (names), c13 (filled formulas), c14 (relative name), c15 (whole rows) |
| `mvspike4.ps1` → `mvspike4.out` | c16, c17 (mixed `$`, relative names, `Print_Area`, `Print_Titles`, hyperlink `SubAddress`) |
| `mvspike5.ps1`–`mvspike7.ps1` → `mvspike5.out`–`mvspike7.out` | c18–c24 (implicit intersection `@`, function arguments, whole columns, relative name (resolves to its own cell, not a moved one), `#REF!` across sheets, `SUM(A:A)` partial) |
| `mvspike8.ps1` → `mvspike8.out` | c25–c27 whole-column/row moves, c28 relative name reaching a moved cell |
| `gen.py` → `cases.txt` (+ `cases.json`) | 240 random moves × 70 random references (seed 41) |
| `mvspike2.ps1` → `out2.txt` | Excel's text of every reference after the move (`case|index|formula`) |
| `gen3.py` → `cases3.txt`, `mvspike3r.ps1` → `out3.txt`, `fit3.py` | 120 random moves × 28 whole-row/column references |
| `fit.py`, `fit2.py` | check ADR-0041 § 2.1 rules F, X, U against `out2.txt` (run `python3 gen.py` first) |

Result (`fit.py`, `fit2.py`): F 217/217, X 133/133, U 5949 disjoint + 7791 partial without an edge
inside, all equal to Excel. The 2710 references classed E: Excel changed 1016 of them.

Whole rows and columns (`fit3.py`): disjoint 1689, U 1490, and all 181 that the edge rule classes E
are unchanged in Excel; their edges at the sheet border are not edge lines in ADR-0041 § 2.1.
