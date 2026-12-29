import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Font, Protection

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
for ref in ("A1", "A2", "A3", "A4", "A5"):
    ws[ref] = "x"
ws["A1"].protection = Protection(locked=False)
ws["A2"].protection = Protection(hidden=True)
ws["A3"].protection = Protection(locked=False, hidden=True)
ws["A4"].protection = Protection(locked=False, hidden=True)
ws["A4"].protection = Protection()  # replaces the whole group
ws["A5"].protection = Protection(locked=True, hidden=False)
wb.save(OUT)
