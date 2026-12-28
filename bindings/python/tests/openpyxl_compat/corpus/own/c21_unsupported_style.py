import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import Font

wb = openpyxl.Workbook()
wb.active["A1"] = "x"
wb.active["A1"].font = Font(bold=True)
wb.save(OUT)
