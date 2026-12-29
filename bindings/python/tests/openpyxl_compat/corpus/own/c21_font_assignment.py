import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import Font

wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "x"
ws["A1"].font = Font(bold=True)
ws["A2"] = "y"
ws["A2"].font = Font(name="Arial", sz=9, i=True, u="double", strike=True, color="FF0000")
ws["A3"] = "z"
ws["A3"].font = Font(bold=True, size=12, color="80112233")
ws["A3"].font = Font(name="Courier New")  # replaces the whole group
ws["A4"] = "w"
ws["A4"].font = Font()
wb.save(OUT)
