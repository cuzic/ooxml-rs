import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]

# ADR-0041 D4, known difference: translate=True with an absolute reference into the source range: the native
# follows the cell (as Excel's cut), upstream's Translator keeps it (formula/translate.py)
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = 5
ws["B1"] = "=$A$1+A1"
ws.move_range("A1:B1", rows=2, cols=1, translate=True)
record("moved", [ws["B3"].value, ws["C3"].value])
wb.save(OUT)
