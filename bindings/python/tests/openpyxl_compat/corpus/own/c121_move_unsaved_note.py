import os

import openpyxl
from compat_harness import record
from openpyxl.comments import Comment

OUT = os.environ["OUT"]

# a note added since the last save does not block a move (ADR-0041 D4 limit c121, lifted by #958)
wb = openpyxl.Workbook()
ws = wb.active
ws["Z9"].comment = Comment("n", "me")
ws["A1"] = 1
try:
    ws.move_range("A1", rows=2)
    record("move", "moved")
except Exception as e:
    record("move", "refused" if type(e).__name__ == "RefusedError" else type(e).__name__)
wb.save(OUT)
