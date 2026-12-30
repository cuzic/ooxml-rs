# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): comments, section "Adding a comment to a cell".
# https://openpyxl.readthedocs.io/en/3.1.5/comments.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/comments.rst)
# Adapted: saves to OUT; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
BOXES = True  # ADR-0039 M3 CM: the harness also compares the note boxes

from openpyxl import Workbook
from openpyxl.comments import Comment
wb = Workbook()
ws = wb.active
comment = ws["A1"].comment
print(comment)
comment = Comment('This is the comment text', 'Comment Author')
print(comment.text)
print(comment.author)
ws["A1"].comment = comment  # adapted: the example stops before assigning; assigned so the file holds it
wb.save(OUT)
