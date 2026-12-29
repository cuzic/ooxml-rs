import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


FIXTURE = "poi/57523.xlsx"  # the first sheet is frozen below row 1
TOUCHED_SHEETS = ["Node Master"]
wb = openpyxl.load_workbook(os.path.join(FIXDIR, FIXTURE))
ws = wb.worksheets[0]
record("loaded", ws.freeze_panes)
ws.freeze_panes = "C3"
record("changed", ws.freeze_panes)
wb.save(OUT)
