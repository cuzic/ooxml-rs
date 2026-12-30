# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): formatting (conditional formatting), section "Builtin formats, ColorScale (convenience function)".
# https://openpyxl.readthedocs.io/en/3.1.5/formatting.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/formatting.rst)
# Adapted: saves to OUT; the rule is added to the sheet so the file holds it.
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
wb = Workbook()
ws = wb.active
from openpyxl.formatting.rule import ColorScaleRule
rule = ColorScaleRule(start_type='percentile', start_value=10, start_color='FFAA0000',
                      mid_type='percentile', mid_value=50, mid_color='FF0000AA',
                      end_type='percentile', end_value=90, end_color='FF00AA00')
ws.conditional_formatting.add('A1:A10', rule)  # adapted: added so the file holds it
wb.save(OUT)
