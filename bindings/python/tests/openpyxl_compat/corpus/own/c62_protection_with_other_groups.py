import os
from copy import copy

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Font, Protection

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "x"
ws["A1"].font = Font(name="Arial", size=10, bold=True)
ws["A1"].alignment = Alignment(horizontal="center")
ws["A1"].protection = Protection(locked=False)
ws["A1"].number_format = "0.00"
ws["B1"] = "y"
ws["B1"].protection = copy(ws["A1"].protection)  # a read value goes back in
record("B1", (ws["B1"].protection.locked, ws["B1"].protection.hidden))
record("A1 keeps", (ws["A1"].font.b, ws["A1"].alignment.horizontal, ws["A1"].number_format))
wb.save(OUT)
