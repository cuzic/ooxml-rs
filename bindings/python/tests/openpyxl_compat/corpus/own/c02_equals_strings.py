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
try:
    ws["A4"] = "==x"
    record("A4 write", "ok")
except Exception as e:  # noqa: BLE001  (compat: the native formula parser refuses "=x")
    record("A4 write", type(e).__name__)
ws["A5"] = " =1"
ws["B1"] = 5
ws["B2"] = "=B1*2"
for r in (1, 2, 3, 5):
    record(f"A{r}", ws.cell(r, 1).value)
    record(f"A{r}.type", ws.cell(r, 1).data_type)
record("B2", ws["B2"].value)
wb.save(OUT)
