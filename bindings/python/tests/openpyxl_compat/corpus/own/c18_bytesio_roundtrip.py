import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


import io

wb = openpyxl.Workbook()
wb.active["A1"] = "bytes"
wb.active.append([1, 2, 3])
buf = io.BytesIO()
wb.save(buf)
buf.seek(0)
wb2 = openpyxl.load_workbook(buf)
record("A1", wb2.worksheets[0]["A1"].value)
record("row2", [c.value for c in wb2.worksheets[0][2]])
wb2.worksheets[0]["D1"] = "more"
wb2.save(OUT)
