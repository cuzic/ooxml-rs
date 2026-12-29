import os

import openpyxl
from compat_harness import record

INPUTS = os.environ["INPUTS"]
OUT = os.environ["OUT"]

# ADR-0039 A-read: the other cells of the ref read as their stored values; iter_rows returns the same objects
wb = openpyxl.load_workbook(os.path.join(INPUTS, "array.xlsx"))
ws = wb.active
record("B2", ws["B2"].value)
record("B3", ws["B3"].value)
for (a, b) in ws.iter_rows(min_row=1, max_row=3, max_col=2, values_only=True):
    record("row", [a, getattr(b, "ref", b), getattr(b, "text", None)])
wb.save(OUT)
