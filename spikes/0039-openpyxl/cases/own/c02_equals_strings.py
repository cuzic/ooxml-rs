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
ws["A1"] = "=1+2"
ws["A2"] = "="
ws["A3"] = "=SUM(A1:A1)"
ws["A4"] = "==x"
ws["A5"] = " =1"
ws["B1"] = 5
ws["B2"] = "=B1*2"
for r in range(1, 6):
    record(f"A{r}", ws.cell(r, 1).value)
    record(f"A{r}.type", ws.cell(r, 1).data_type)
record("B2", ws["B2"].value)
wb.save(OUT)
