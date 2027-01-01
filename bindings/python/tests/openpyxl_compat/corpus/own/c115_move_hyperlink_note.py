import os

import openpyxl
from compat_harness import record
from openpyxl.comments import Comment

OUT = os.environ["OUT"]

# ADR-0041 D4: the note moves with its cell; the hyperlink moves too in the native (upstream's saved file keeps it
# on the source cell: cell/cell.py L243, a known difference)
wb = openpyxl.Workbook()
ws = wb.active
ws["B2"] = "x"
ws["B2"].hyperlink = "https://example.com/m"
ws["B2"].comment = Comment("hi", "me")
wb.save(OUT)
wb = openpyxl.load_workbook(OUT)  # a note added since the last save refuses every move on its sheet (c121): reload first
ws = wb.active
ws.move_range("B2", rows=2, cols=1)
wb.save(OUT)
ws2 = openpyxl.load_workbook(OUT).active
record("note", [(a, ws2[a].comment and ws2[a].comment.text) for a in ("B2", "C4")])
record("link", [(a, ws2[a].hyperlink and ws2[a].hyperlink.target) for a in ("B2", "C4")])
