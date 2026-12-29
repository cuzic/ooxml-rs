import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Font, Protection

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "x"
ws["A1"].protection = Protection(locked=False, hidden=True)
for ref in ("A1", "A2"):  # a written cell and a cell with no element
    p = ws[ref].protection
    record(ref, (p.locked, p.hidden))
wb.save(OUT)
wb2 = openpyxl.load_workbook(OUT)
p = wb2.active["A1"].protection
record("reloaded", (p.locked, p.hidden))
