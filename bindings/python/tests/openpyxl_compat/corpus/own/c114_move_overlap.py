import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]

# ADR-0041 D4: overlapping source and destination, in each direction (no formulas: upstream and the native agree)
wb = openpyxl.Workbook()
ws = wb.active
for r in range(1, 7):
    ws.append([r * 10 + c for c in range(1, 7)])
ws.move_range("B2:D4", rows=1, cols=1)
ws.move_range("C3:E5", rows=-1, cols=-1)
ws.move_range("A1:B2", rows=0, cols=1)
ws.move_range("A6:F6", rows=0, cols=0)
record("grid", [list(r) for r in ws.iter_rows(values_only=True)])
wb.save(OUT)
