import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


FIXTURE = "poi/62272.xlsx"  # has a pageSetup with paperSize, scale, fitTo*, orientation and printer attributes
TOUCHED_SHEETS = ["Tabelle1"]
wb = openpyxl.load_workbook(os.path.join(FIXDIR, FIXTURE))
ws = wb["Tabelle1"]
ps = ws.page_setup
record("loaded", [ps.orientation, ps.paperSize, ps.scale, ps.fitToWidth, ps.fitToHeight])
ps.orientation = ws.ORIENTATION_LANDSCAPE
ps.paperSize = ws.PAPERSIZE_A3
ps.fitToHeight = 0
record("changed", [ps.orientation, ps.paperSize, ps.scale, ps.fitToWidth, ps.fitToHeight])
wb.save(OUT)
