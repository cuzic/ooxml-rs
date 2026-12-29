import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import Border, Side

wb = openpyxl.Workbook()
ws = wb.active
for ref in ("A1", "A2", "A3", "A4", "A5"):
    ws[ref] = "x"
thin = Side(style="thin")
ws["A1"].border = Border(left=thin, right=thin, top=thin, bottom=thin)
ws["A2"].border = Border(bottom=Side(border_style="double", color="FF0000"), diagonal=Side("dashed", "80112233"), diagonalUp=True)
ws["A3"].border = Border(top=Side(style="thick", color="00FF00"), diagonalDown=True, diagonal=Side("hair"))
ws["A4"].border = Border(left=thin)
ws["A4"].border = Border(right=Side("medium"))  # replaces the whole group
ws["A5"].border = Border()
wb.save(OUT)
