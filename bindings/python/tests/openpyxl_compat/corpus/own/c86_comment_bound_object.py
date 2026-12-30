import os

import openpyxl
from compat_harness import record
from openpyxl.comments import Comment

OUT = os.environ["OUT"]
BOXES = True  # ADR-0039 M3 CM: the harness also compares the note boxes

# ADR-0039 M3 CM: a bound Comment is copied on assignment to another cell; a later change to a bound Comment does
# not reach the file in ooxml-rs (upstream holds the object and writes it at save)
wb = openpyxl.Workbook()
ws = wb.active
c = Comment("orig", "Ann", 60, 120)
ws["A1"].comment = c
record("bound", c.parent is not None)
ws["B1"].comment = c  # a copy
record("copy", ws["B1"].comment is not c)
c.text = "changed later"
ws["C1"].comment = c  # copies the changed text
record("text", c.text)
wb.save(OUT)
