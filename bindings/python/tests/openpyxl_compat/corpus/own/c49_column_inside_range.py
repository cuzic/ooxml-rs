import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


FIXTURE = "poi/64759.xlsx"  # <col min="1" max="3" width="17.5">
TOUCHED_SHEETS = ["File"]
wb = openpyxl.load_workbook(os.path.join(FIXDIR, FIXTURE))
ws = wb.active
ws.column_dimensions["B"].width = 30  # inside the stored A:C range
wb.save(OUT)
