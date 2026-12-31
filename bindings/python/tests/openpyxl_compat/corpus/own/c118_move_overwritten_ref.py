import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]

# ADR-0041 D4, known difference: a reference to a cell the move overwrites becomes #REF! (upstream leaves it)
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = 1
ws["C1"] = 2
ws["E1"] = "=C1"
ws["F1"] = "=A1"
ws.move_range("A1", rows=0, cols=2)
record("moved", [ws["C1"].value, ws["A1"].value])
wb.save(OUT)
