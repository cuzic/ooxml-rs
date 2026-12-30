# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): formatting (conditional formatting), section "Builtin formats, IconSet (full syntax)".
# https://openpyxl.readthedocs.io/en/3.1.5/formatting.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/formatting.rst)
# Adapted: saves to OUT; the rule is added to the sheet so the file holds it.
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
wb = Workbook()
ws = wb.active
from openpyxl.formatting.rule import IconSet, FormatObject
first = FormatObject(type='percent', val=0)
second = FormatObject(type='percent', val=33)
third = FormatObject(type='percent', val=67)
iconset = IconSet(iconSet='3TrafficLights1', cfvo=[first, second, third], showValue=None, percent=None, reverse=None)
# assign the icon set to a rule
from openpyxl.formatting.rule import Rule
rule = Rule(type='iconSet', iconSet=iconset)
ws.conditional_formatting.add('A1:A10', rule)  # adapted: added so the file holds it
wb.save(OUT)
