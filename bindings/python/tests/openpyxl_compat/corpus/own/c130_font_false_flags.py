import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Font

OUT = os.environ["OUT"]

# #873 (u11): an explicit False flag is written as val="0" (strike, condense, extend); bold=False and italic=False write nothing
wb = openpyxl.Workbook()
ws = wb.active
for i, kw in enumerate([dict(bold=False), dict(italic=False), dict(strike=False), dict(condense=False), dict(extend=False),
                        dict(strike=True, extend=False, name="Arial")], 1):
    ws.cell(i, 1, i).font = Font(**kw)
wb.save(OUT)
wb2 = openpyxl.load_workbook(OUT)
for i in range(1, 7):
    f = wb2.active.cell(i, 1).font
    record(f"A{i}", (f.b, f.i, f.strike, f.condense, f.extend))
