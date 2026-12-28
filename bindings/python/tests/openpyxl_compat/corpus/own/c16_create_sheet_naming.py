import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
a = wb.create_sheet()
b = wb.create_sheet()
c = wb.create_sheet("Data")
d = wb.create_sheet("data")
e = wb.create_sheet("First", 0)
record("names", wb.sheetnames)
record("is_same", wb["Data"] is c)
wb["Data"]["A1"] = 1
wb.remove(b)
record("after_remove", wb.sheetnames)
wb.move_sheet("Data", offset=-1)
record("after_move", wb.sheetnames)
wb.save(OUT)
