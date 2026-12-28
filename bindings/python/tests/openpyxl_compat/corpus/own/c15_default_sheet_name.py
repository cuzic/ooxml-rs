import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
record("names", wb.sheetnames)
record("title", wb.active.title)
wb.active["A1"] = 1
wb.save(OUT)
