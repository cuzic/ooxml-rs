# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): comments, section "Loading and saving comments" (the prose: loaded comments sit on their cells and are saved back).
# https://openpyxl.readthedocs.io/en/3.1.5/comments.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/comments.rst)
# Adapted: saves to OUT; print() is wrapped into record() by runner.py. No code in the documentation here: this writes a workbook, loads it (comments are attached to their cells
# automatically), and saves it again. The dimensions are lost upon reading, as the page says (upstream reads the
# defaults back).
import io
import os

OUT = os.environ["OUT"]
BOXES = True  # ADR-0039 M3 CM: the harness also compares the note boxes

from openpyxl import Workbook, load_workbook
from openpyxl.comments import Comment

wb = Workbook()
wb.active["B3"].comment = Comment("Kept text", "Ann", 60, 200)
buf = io.BytesIO()
wb.save(buf)
wb = load_workbook(io.BytesIO(buf.getvalue()))
c = wb.active["B3"].comment
print(c.text, c.author)
wb.save(OUT)
