import io
import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import GradientFill
from openpyxl.styles.colors import Color
from openpyxl.styles.fills import Stop

wb = openpyxl.Workbook()
ws = wb.active
for ref in ("A1", "A2", "A3", "A4", "A5"):
    ws[ref] = "x"
ws["A1"].fill = GradientFill(stop=("000000", "FFFFFF"))
ws["A2"].fill = GradientFill(type="linear", degree=90, stop=("FF0000", "00FF00", "0000FF"))
ws["A3"].fill = GradientFill(type="path", left=0.25, top=0.5, right=0.25, bottom=0.5, stop=("FFFF00", "00FFFF"))
ws["A4"].fill = GradientFill(degree=45, stop=[Stop(Color(theme=4, tint=0.4), 0), Stop(Color(indexed=10), 0.3), Stop("80112233", 1)])
ws["A5"].fill = GradientFill(stop=("000000", "FFFFFF"))
ws["A5"].fill = openpyxl.styles.PatternFill("gray125")  # a pattern replaces the gradient
wb.save(OUT)
