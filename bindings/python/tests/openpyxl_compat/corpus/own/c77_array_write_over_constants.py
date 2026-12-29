import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.formula import ArrayFormula

OUT = os.environ["OUT"]

# ADR-0039 A-write: a constant already in a result cell stays as written (it reads as the cached result)
wb = openpyxl.Workbook()
ws = wb.active
ws["B1"] = 1
ws["B2"] = 2
ws["A2"] = 7
ws["A1"] = ArrayFormula("A1:A2", "=B1:B2*2")
record("A2", ws["A2"].value)
wb.save(OUT)
wb2 = openpyxl.load_workbook(OUT)
record("A1 reloaded", wb2.active["A1"].value.text)
record("A2 reloaded", wb2.active["A2"].value)
