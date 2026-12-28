import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

wb = openpyxl.Workbook()
wb.create_sheet("Second")
wb.active = wb["Second"]
record("active", wb.active.title)
wb.save(OUT)
