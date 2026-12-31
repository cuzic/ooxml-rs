# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): comments, section "Adding a comment to a cell" (the same comment on several cells).
# https://openpyxl.readthedocs.io/en/3.1.5/comments.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/comments.rst)
# Adapted: saves to OUT; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
BOXES = True  # ADR-0039 M3 CM: the harness also compares the note boxes

from openpyxl import Workbook
from openpyxl.comments import Comment
wb=Workbook()
ws=wb.active
comment = Comment("Text", "Author")
ws["A1"].comment = comment
ws["B2"].comment = comment
print(ws["A1"].comment is comment)
print(ws["B2"].comment is comment)
wb.save(OUT)  # adapted: the example saves nothing
