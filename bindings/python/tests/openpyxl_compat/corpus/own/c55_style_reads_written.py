import io
import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import Alignment, Border, Font, PatternFill, Side

wb = openpyxl.Workbook()
ws = wb.active
for ref in ("A1", "A2", "A3", "A4"):
    ws[ref] = "x"
ws["A1"].font = Font(name="Arial", size=12, bold=True, italic=True, underline="double", color="FF0000")
ws["A1"].fill = PatternFill("solid", fgColor="FFFF00", bgColor="0000FF")
ws["A1"].border = Border(left=Side("thin", "00FF00"), bottom=Side("double", "FF0000"), diagonal=Side("hair", "80112233"), diagonalUp=True)
ws["A1"].alignment = Alignment(horizontal="center", vertical="top", wrap_text=True, indent=2, text_rotation=45)
ws["A2"].font = Font(name="Courier New", size=9.5, strike=True)
ws["A2"].fill = PatternFill("lightGrid", start_color="00FF00")
ws["A3"].alignment = Alignment(shrink_to_fit=True, horizontal="right")

buf = io.BytesIO()
wb.save(buf)
buf.seek(0)
wb2 = openpyxl.load_workbook(buf)  # the reads below see what a saved file holds
ws2 = wb2.active
for ref in ("A1", "A2", "A3", "A4", "B9"):
    c = ws2[ref]
    for group in ("font", "fill", "border", "alignment"):
        record(f"{ref} {group}", getattr(c, group))
wb2.save(OUT)
