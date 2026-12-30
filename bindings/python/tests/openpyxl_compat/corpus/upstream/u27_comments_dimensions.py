# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): comments, section "Loading and saving comments" (comment dimensions).
# https://openpyxl.readthedocs.io/en/3.1.5/comments.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/comments.rst)
# Adapted: saves to OUT; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
BOXES = True  # ADR-0039 M3 CM: the harness also compares the note boxes

from openpyxl import Workbook
from openpyxl.comments import Comment
from openpyxl.utils import units

wb=Workbook()
ws=wb.active

comment = Comment("Text", "Author")
comment.width = 300
comment.height = 50

ws["A1"].comment = comment

wb.save(OUT)  # adapted: 'commented_book.xlsx' is OUT
