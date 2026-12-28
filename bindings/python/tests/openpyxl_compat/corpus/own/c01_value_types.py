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
vals = [1, 2.5, True, False, "text", "", " lead", -3, 10**15, 0.1]
for i, v in enumerate(vals, 1):
    ws.cell(i, 1, v)
for i in range(1, len(vals) + 1):
    record(f"A{i}", ws.cell(i, 1).value)
wb.save(OUT)
