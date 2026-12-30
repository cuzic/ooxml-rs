# ADR-0041 spike: how Excel's cut and paste rewrites references

Excel M365 on Windows, driven headless through COM (`Range.Cut(Destination)`), 2026-12-30.
The Windows side runs the `.ps1` files from `C:\mvspike\`; everything else runs locally.

| File | What |
|---|---|
| `mvspike.ps1` → `mvspike.out` | named cases c1–c7, c9–c12 (cell formulas, partial overlaps, `#REF!`, other sheets, 3-D, CF, DV, whole columns, chart series) |
| `mvspike3.ps1` → `mvspike3.out` | c8 (names), c13 (filled formulas), c14 (relative name), c15 (whole rows) |
| `mvspike4.ps1` → `mvspike4.out` | c16, c17 (mixed `$`, relative names, `Print_Area`, `Print_Titles`, hyperlink `SubAddress`) |
| `gen.py` → `cases.txt` (+ `cases.json`) | 240 random moves × 70 random references (seed 41) |
| `mvspike2.ps1` → `out2.txt` | Excel's text of every reference after the move (`case|index|formula`) |
| `fit.py`, `fit2.py` | check ADR-0041 § 2.1 rules F, X, U against `out2.txt` (run `python3 gen.py` first) |

Result (`fit.py`, `fit2.py`): F 217/217, X 133/133, U 5949 disjoint + 7791 partial without an edge
inside, all equal to Excel. The 2710 references classed E: Excel changed 1016 of them.
