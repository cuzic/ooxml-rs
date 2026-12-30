import os

import openpyxl
from compat_harness import record
from openpyxl.comments import Comment

OUT = os.environ["OUT"]
BOXES = True  # ADR-0039 M3 CM: the harness also compares the note boxes

# ADR-0039 M3 CM: a comment on the anchor of a merged range works; on another cell of it, upstream raises
# AttributeError (its MergedCell has `comment` as a class attribute) and ooxml-rs refuses (RefusedError)
wb = openpyxl.Workbook()
ws = wb.active
ws.merge_cells("A1:B2")
ws["A1"].comment = Comment("on the anchor", "Ann")
try:
    ws["B2"].comment = Comment("not here", "Ann")
except Exception as e:
    record("write", type(e).__name__)
record("anchor", ws["A1"].comment.text)
wb.save(OUT)
