import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]

# ADR-0041 D4, known difference: OffSheet carries no direction; with offsets of mixed sign a reference that leaves
# above or left is a RefusedError here, upstream's TranslatorError
wb = openpyxl.Workbook()
ws = wb.active
ws["B2"] = "=A1"
try:
    ws.move_range("B2", rows=-1, cols=1, translate=True)
    record("mixed", "moved")
except Exception as e:
    record("mixed", "refused" if type(e).__name__ == "RefusedError" else type(e).__name__)
wb.save(OUT)
