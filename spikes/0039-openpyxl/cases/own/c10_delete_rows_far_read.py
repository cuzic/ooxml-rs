import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]
STRUCTURAL = True


wb = openpyxl.Workbook()
ws = wb.active
for r in range(1, 6):
    ws.append([r, f"row{r}"])
_ = ws["A100"].value
record("max_row_before", ws.max_row)
ws.delete_rows(2, 2)
record("max_row_after", ws.max_row)
ws.append(["tail"])
record("rows", [list(r) for r in ws.iter_rows(min_row=1, max_row=6, max_col=2, values_only=True)])
wb.save(OUT)
