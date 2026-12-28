import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]
STRUCTURAL = True


wb = openpyxl.load_workbook(os.path.join(INPUTS, "refs.xlsx"))
wb["Data"].title = "Renamed"
record("sheetnames", wb.sheetnames)
record("other", wb["Other"]["A1"].value)
wb.save(OUT)
