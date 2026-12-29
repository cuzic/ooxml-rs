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
ws.append(["a", "b"])
ws.append([1, 2])
record("max_row", ws.max_row)
_ = ws["C10"].value          # a read creates the cell upstream
record("max_row_after_read", ws.max_row)
record("max_col_after_read", ws.max_column)
ws.append(["after"])
record("dims", ws.dimensions)
wb.save(OUT)
