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
# Structure edits on a fixture whose formulas carry cached values (openpyxl-written inputs do not; see c12).
p = os.path.join(FIXDIR, FIXTURE)
wb = openpyxl.load_workbook(p)
ws = wb.worksheets[0]
ws.insert_rows(1)
ws.delete_cols(2)
for row in ws.iter_rows(values_only=True):
    record("row", list(row))
wb.save(OUT)
