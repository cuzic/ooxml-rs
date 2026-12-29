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
import openpyxl
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = 1
ws["A1"].font = font
wb.save(OUT)
