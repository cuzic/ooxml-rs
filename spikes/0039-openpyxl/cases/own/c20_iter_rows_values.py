import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
for r in range(1, 7):
    ws.append([r, r * 2, f"s{r}", r / 4])
record("vals", [list(r) for r in ws.iter_rows(values_only=True)])
record("sub", [list(r) for r in ws.iter_rows(min_row=2, max_row=3, min_col=2, max_col=3, values_only=True)])
record("cells", [[c.coordinate for c in row] for row in ws["A1:B2"]])
record("col", [c.value for c in ws["C"]])
record("row", [c.value for c in ws[2]])
record("dims", ws.dimensions)
wb.save(OUT)
