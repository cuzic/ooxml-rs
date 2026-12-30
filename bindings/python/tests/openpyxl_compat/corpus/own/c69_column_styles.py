import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Border, Font, PatternFill, Protection, Side

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "x"
ws["B2"] = "y"
ws.column_dimensions["A"].font = Font(bold=True)
ws.column_dimensions["A"].fill = PatternFill("solid", fgColor="FFFF00")
ws.column_dimensions["C"].border = Border(bottom=Side(style="thin"))
ws.column_dimensions["C"].alignment = Alignment(horizontal="center")
wb.save(OUT)
