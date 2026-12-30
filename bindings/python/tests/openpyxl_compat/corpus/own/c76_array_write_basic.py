import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.formula import ArrayFormula

OUT = os.environ["OUT"]

# ADR-0039 A-write: ws["E2"] = ArrayFormula(ref, text) writes a static array formula; it reads back as one
wb = openpyxl.Workbook()
ws = wb.active
for r in range(2, 12):
    ws.cell(r, 3, r)
    ws.cell(r, 4, 2)
ws["E2"] = ArrayFormula("E2:E11", "=SUM(C2:C11*D2:D11)")
v = ws["E2"].value
record("type", type(v).__name__)
record("ref", v.ref)
record("text", v.text)
wb.save(OUT)
wb2 = openpyxl.load_workbook(OUT)
v2 = wb2.active["E2"].value
record("reloaded", (type(v2).__name__, v2.ref, v2.text))
