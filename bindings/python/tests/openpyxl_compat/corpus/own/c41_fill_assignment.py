import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import PatternFill

wb = openpyxl.Workbook()
ws = wb.active
for ref in ("A1", "A2", "A3", "A4", "A5", "A6"):
    ws[ref] = "x"
ws["A1"].fill = PatternFill("solid", fgColor="FFFF00")
ws["A2"].fill = PatternFill(fill_type="solid", start_color="80112233", end_color="FF0000")
ws["A3"].fill = PatternFill(patternType="lightGrid", fgColor="00FF00", bgColor="0000FF")
ws["A4"].fill = PatternFill("gray125")
ws["A5"].fill = PatternFill("solid", fgColor="FFFF00")
ws["A5"].fill = PatternFill()  # replaces the whole group
ws["A6"].fill = PatternFill(patternType="none")
wb.save(OUT)
