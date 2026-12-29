# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): styles, section "Colours".
# https://openpyxl.readthedocs.io/en/3.1.5/styles.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/styles.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from openpyxl.styles import Font
font = Font(color="FF0000")
font = Font(color="00FF00")
print(font.color.rgb)
from openpyxl.styles.colors import Color
c = Color(indexed=32)
c = Color(theme=6, tint=0.5)
# adapted: apply the colours so that the output carries them
import openpyxl
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = 1
ws["A1"].font = font
ws["A2"] = 2
ws["A2"].font = Font(color=c)
ws["A3"] = 3
ws["A3"].font = Font(color=Color(indexed=32))
wb.save(OUT)
