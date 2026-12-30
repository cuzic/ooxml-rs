# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): formatting (conditional formatting), section "Builtin formats, DataBar (convenience function)".
# https://openpyxl.readthedocs.io/en/3.1.5/formatting.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/formatting.rst)
# Adapted: saves to OUT; the rule is added to the sheet so the file holds it.
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
wb = Workbook()
ws = wb.active
from openpyxl.formatting.rule import DataBarRule
rule = DataBarRule(start_type='percentile', start_value=10, end_type='percentile', end_value='90',
                   color="FF638EC6", showValue="None", minLength=None, maxLength=None)
ws.conditional_formatting.add('A1:A10', rule)  # adapted: added so the file holds it
wb.save(OUT)
