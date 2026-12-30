import os

import openpyxl
from compat_harness import record
from openpyxl.comments import Comment

OUT = os.environ["OUT"]
BOXES = True  # ADR-0039 M3 CM: the harness also compares the note boxes
FIXDIR = os.environ["FIXDIR"]

# ADR-0039 M3 CM: a loaded sheet with a threaded comment (C2) and a plain note (B3). Upstream reads the threaded
# comment's fallback note as a comment. (No FIXTURE: the notes parts change, which the locality check does not allow.)
wb = openpyxl.load_workbook(os.path.join(FIXDIR, "poi/64759.xlsx"))
ws = wb.worksheets[0]
for ref in ("B3", "C2"):
    c = ws[ref].comment
    record(ref, [c.author, c.text])
try:  # a threaded cell: upstream overwrites the legacy note, ooxml-rs refuses (the thread would be lost)
    ws["C2"].comment = Comment("over", "Ann")
    record("threaded", "written")
except Exception as e:
    record("threaded", type(e).__name__)
ws["B3"].comment = None  # removes a loaded note
ws["E5"].comment = Comment("added", "Ann")
wb.save(OUT)
