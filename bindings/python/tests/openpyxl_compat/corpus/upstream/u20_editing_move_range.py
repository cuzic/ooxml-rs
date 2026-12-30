# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): editing_worksheets, section "Moving ranges of cells".
# https://openpyxl.readthedocs.io/en/3.1.5/editing_worksheets.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/editing_worksheets.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "move_range"  # ADR-0039 section 7: P6 is outside M1, move_range is refused

# Adapted: `ws` is a grid (A1:J12) with formulas in G4:H10 made here.
from openpyxl import Workbook
wb = Workbook()
ws = wb.active
for r in range(1, 13):
    ws.append([r * 10 + c for c in range(1, 11)])
for r in range(4, 11):
    ws[f"G{r}"] = f"=A{r}+B{r}"
    ws[f"H{r}"] = f"=C{r}*2"
ws.move_range("D4:F10", rows=-1, cols=2)
ws.move_range("G4:H10", rows=1, cols=1, translate=True)
for row in ws.iter_rows(values_only=True):
    print(row)
wb.save(OUT)
