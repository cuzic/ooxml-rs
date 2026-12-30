import os

import openpyxl
from compat_harness import record
from openpyxl.comments import Comment

OUT = os.environ["OUT"]
BOXES = True  # ADR-0039 M3 CM: the harness also compares the note boxes

# ADR-0039 M3 CM: assign, read back, replace, remove (`= None`), `= None` where there is nothing
wb = openpyxl.Workbook()
ws = wb.active
record("empty", ws["A1"].comment)
ws["A1"].comment = Comment("first", "Ann")
c = ws["A1"].comment
record("first", [c.text, c.author, c.width, c.height])
ws["A1"].comment = Comment("second", "Bob", 90, 250)  # replaces the note, size included
c = ws["A1"].comment
record("second", [c.text, c.author, c.width, c.height])
ws["B2"].comment = None  # nothing there: a no-op
record("noop", ws["B2"].comment)
ws["A1"].comment = None
record("removed", ws["A1"].comment)
ws["C3"].comment = Comment("multi\nline & <xml> \u00e9", "Ann", 200, 100)
ws["D4"].comment = Comment("kept", "Ann")
ws["D4"].comment = Comment("kept again", "Ann", 144, 79)  # a second assignment on one cell
wb.save(OUT)
wb2 = openpyxl.load_workbook(OUT)
record("reloaded", [(ref, wb2.active[ref].comment.text, wb2.active[ref].comment.author) for ref in ("C3", "D4")])
