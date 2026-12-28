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
ws["A1"] = "v"
ws["B2"] = 2
cp = wb.copy_worksheet(ws)
cp2 = wb.copy_worksheet(ws)
record("names", wb.sheetnames)
cp["A1"] = "changed"
record("orig", ws["A1"].value)
wb.save(OUT)
