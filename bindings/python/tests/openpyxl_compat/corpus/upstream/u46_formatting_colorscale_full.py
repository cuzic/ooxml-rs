# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): formatting (conditional formatting), section "Builtin formats, ColorScale (full syntax)".
# https://openpyxl.readthedocs.io/en/3.1.5/formatting.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/formatting.rst)
# Adapted: saves to OUT; the rule is added to the sheet so the file holds it.
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
wb = Workbook()
ws = wb.active
from openpyxl.formatting.rule import ColorScale, FormatObject
from openpyxl.styles import Color
first = FormatObject(type='min')
last = FormatObject(type='max')
# colors match the format objects:
colors = [Color('AA0000'), Color('00AA00')]
cs2 = ColorScale(cfvo=[first, last], color=colors)
# a three color scale would extend the sequences
mid = FormatObject(type='num', val=40)
colors.insert(1, Color('00AA00'))
cs3 = ColorScale(cfvo=[first, mid, last], color=colors)
# create a rule with the color scale
from openpyxl.formatting.rule import Rule
rule = Rule(type='colorScale', colorScale=cs3)
ws.conditional_formatting.add('A1:A10', rule)  # adapted: added so the file holds it
wb.save(OUT)
