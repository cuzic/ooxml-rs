import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


FIXTURE = "poi/70005-countifs.xlsx"
TOUCHED_SHEETS = ["Sheet1"]
p = os.path.join(FIXDIR, FIXTURE)
wf = openpyxl.load_workbook(p)
wv = openpyxl.load_workbook(p, data_only=True)
for row in wf.worksheets[0].iter_rows():
    for c in row:
        record(c.coordinate + ".f", c.value)
        record(c.coordinate + ".v", wv.worksheets[0][c.coordinate].value)
wb = openpyxl.load_workbook(p)
wb.worksheets[0]["H1"] = "added"
wb.save(OUT)
