import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


FIXTURE = "poi/57523.xlsx"  # theme colours, 14 xfs under a named cell style (xfId != 0)
TOUCHED_SHEETS = []
wb = openpyxl.load_workbook(os.path.join(FIXDIR, FIXTURE))
for ws, refs in ((wb["Node Master"], ["A1", "S1", "A2", "B2", "D2", "E2", "V2", "Y2", "C6"]),
                 (wb["Attribute Master"], ["A1", "B1", "C1", "Q1", "U1", "A2", "B2", "X2"])):
    for ref in refs:
        c = ws[ref]
        for group in ("font", "fill", "border", "alignment"):
            record(f"{ws.title} {ref} {group}", getattr(c, group))
wb.save(OUT)
