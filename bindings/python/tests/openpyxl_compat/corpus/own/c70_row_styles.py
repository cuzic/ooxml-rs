import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Border, Font, PatternFill, Protection, Side

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["B1"] = "x"
ws.row_dimensions[1].fill = PatternFill("solid", fgColor="00FF00")
ws.row_dimensions[1].number_format = "0.00"
ws.row_dimensions[3].font = Font(italic=True)
ws.row_dimensions[3].protection = Protection(locked=False)
wb.save(OUT)
