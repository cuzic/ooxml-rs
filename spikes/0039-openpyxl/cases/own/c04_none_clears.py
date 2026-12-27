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
ws["A1"] = "keep"
ws["A2"] = "gone"
ws["A2"] = None
ws.cell(3, 1, 7)
ws.cell(3, 1, None)
record("A2", ws["A2"].value)
record("A3", ws["A3"].value)
record("max_row", ws.max_row)
wb.save(OUT)
