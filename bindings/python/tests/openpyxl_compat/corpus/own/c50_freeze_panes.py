import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "x"
record("initial", ws.freeze_panes)
ws.freeze_panes = "B2"
record("B2", ws.freeze_panes)
ws.freeze_panes = ws["C1"]
record("C1", ws.freeze_panes)
ws.freeze_panes = "A4"
record("A4", ws.freeze_panes)
ws.freeze_panes = "A1"
record("A1", ws.freeze_panes)
ws.freeze_panes = "D5"
ws.freeze_panes = None
record("None", ws.freeze_panes)
ws2 = wb.create_sheet("Frozen")
ws2["A1"] = 1
ws2.freeze_panes = "C3"
wb.save(OUT)
