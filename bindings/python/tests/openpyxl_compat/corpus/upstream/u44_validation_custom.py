# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): validation, section "Other validation examples" (custom rule).
# https://openpyxl.readthedocs.io/en/3.1.5/validation.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/validation.rst)
# Adapted: saves to OUT; the documentation's `formula1"=SOMEFORMULA"` lacks its "=" (a syntax error) and is written as
# `formula1="=SOMEFORMULA"`. The formula's leading "=" is not stored by ooxml-rs (known difference).
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
from openpyxl.worksheet.datavalidation import DataValidation

wb = Workbook()
ws = wb.active

# Custom rule:
dv = DataValidation(type="custom",
                    formula1="=SOMEFORMULA")
ws.add_data_validation(dv)
dv.add("A1")
wb.save(OUT)
