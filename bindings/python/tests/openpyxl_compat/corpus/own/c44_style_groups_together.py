import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import Alignment, Border, Font, PatternFill, Side

wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "title"
ws["A1"].font = Font(bold=True, size="14")
ws["A1"].fill = PatternFill("solid", fgColor="DDDDDD")
ws["A1"].border = Border(bottom=Side("medium"))
ws["A1"].alignment = Alignment(horizontal="center")
ws["A1"].number_format = "0.00"
ws["A1"].fill = PatternFill("solid", fgColor="FFFF00")  # the other groups stay
ws["B1"] = 1.5
ws["B1"].number_format = "#,##0.0"
ws["B1"].alignment = Alignment(horizontal="right")
record("A1", ws["A1"].number_format)
record("B1", ws["B1"].number_format)
wb.save(OUT)
