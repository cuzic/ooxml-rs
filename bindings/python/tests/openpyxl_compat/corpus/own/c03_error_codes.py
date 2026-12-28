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
for i, code in enumerate(["#N/A", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#NULL!", "#n/a", "#OTHER"], 1):
    ws.cell(i, 1, code)
    record(code, ws.cell(i, 1).value)
    record(code + ".type", ws.cell(i, 1).data_type)
wb.save(OUT)
