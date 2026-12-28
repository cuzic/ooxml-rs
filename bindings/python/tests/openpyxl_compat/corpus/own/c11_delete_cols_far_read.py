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
ws.append([1, 2, 3, 4])
ws.append([5, 6, 7, 8])
_ = ws["Z9"].value
record("max_col_before", ws.max_column)
ws.delete_cols(2, 1)
record("max_col_after", ws.max_column)
record("max_row_after", ws.max_row)
ws.append(["x"])
record("rows", [list(r) for r in ws.iter_rows(min_row=1, max_row=4, max_col=4, values_only=True)])
wb.save(OUT)
