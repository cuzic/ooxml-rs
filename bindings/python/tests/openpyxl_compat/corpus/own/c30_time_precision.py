import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = dt.datetime(2024, 1, 1, 12, 0, 0, 1500)
ws["A2"] = dt.time(1, 2, 3, 4000)
wb.save(OUT)
