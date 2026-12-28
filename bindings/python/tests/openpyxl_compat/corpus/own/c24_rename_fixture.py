import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]
STRUCTURAL = True
FIXTURE = "poi/70005-countifs.xlsx"
TOUCHED_SHEETS = ["Sheet1"]
p = os.path.join(FIXDIR, FIXTURE)
wb = openpyxl.load_workbook(p)
wb.worksheets[0].title = "Renamed"
record("names", wb.sheetnames)
record("A3", wb["Renamed"]["A3"].value)
wb.save(OUT)
