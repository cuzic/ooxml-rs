# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): formatting (conditional formatting), section "Standard conditional formats (cells that contain particular text)".
# https://openpyxl.readthedocs.io/en/3.1.5/formatting.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/formatting.rst)
# Adapted: saves to OUT; the imports and the workbook of the page's earlier example are repeated.
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
from openpyxl.formatting.rule import Rule
from openpyxl.styles import Font, PatternFill
from openpyxl.styles.differential import DifferentialStyle
wb = Workbook()
ws = wb.active

# Highlight cells that contain particular text by using a special formula
red_text = Font(color="9C0006")
red_fill = PatternFill(bgColor="FFC7CE")
dxf = DifferentialStyle(font=red_text, fill=red_fill)
rule = Rule(type="containsText", operator="containsText", text="highlight", dxf=dxf)
rule.formula = ['NOT(ISERROR(SEARCH("highlight",A1)))']
ws.conditional_formatting.add('A1:F40', rule)
wb.save(OUT)
