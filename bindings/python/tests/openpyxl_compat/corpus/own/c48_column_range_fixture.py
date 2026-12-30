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
cd = ws.column_dimensions
record("A", [cd["A"].width, cd["A"].min, cd["A"].max])
record("keys", sorted(cd.keys()))
cd["A"].width = 9
cd["D"].width = 11
wb.save(OUT)
