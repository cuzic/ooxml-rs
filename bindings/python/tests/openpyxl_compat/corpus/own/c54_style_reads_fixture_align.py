import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


FIXTURE = "poi/61605.xlsx"  # alignment (centre, wrap), a charset, theme colours; the merged B1:E1 is read at its anchor
TOUCHED_SHEETS = []
wb = openpyxl.load_workbook(os.path.join(FIXDIR, FIXTURE))
ws = wb.worksheets[0]
for ref in ("B1", "B2", "B3", "B4", "B5", "B6", "B8", "B11", "B13", "C13", "B14"):
    c = ws[ref]
    for group in ("font", "fill", "border", "alignment"):
        record(f"{ref} {group}", getattr(c, group))
record("missing G20 font", ws["G20"].font)  # a cell with no stored element reads as cellXfs[0]
record("missing G20 alignment", ws["G20"].alignment)
wb.save(OUT)
