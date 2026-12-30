# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): formatting (conditional formatting), section "the basic syntax for creating a formatting rule".
# https://openpyxl.readthedocs.io/en/3.1.5/formatting.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/formatting.rst)
# Adapted: saves to OUT; the rule is added to the sheet so the file holds it (the page only builds it).
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
wb = Workbook()
ws = wb.active
from openpyxl.formatting import Rule
from openpyxl.styles import Font, PatternFill, Border
from openpyxl.styles.differential import DifferentialStyle
dxf = DifferentialStyle(font=Font(bold=True), fill=PatternFill(start_color='EE1111', end_color='EE1111'))
rule = Rule(type='cellIs', dxf=dxf, formula=["10"])
rule.operator = 'greaterThan'  # adapted: the page gives no operator, which a cellIs rule needs
ws.conditional_formatting.add('A1:A10', rule)
wb.save(OUT)
