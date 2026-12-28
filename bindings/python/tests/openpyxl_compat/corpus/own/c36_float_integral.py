import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = 2.0
ws["A2"] = 2
record("A1", ws["A1"].value)
record("A2", ws["A2"].value)
wb.save(OUT)
