# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): validation, section "Other validation examples" (whole and decimal).
# https://openpyxl.readthedocs.io/en/3.1.5/validation.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/validation.rst)
# Adapted: saves to OUT; each snippet is registered on its own cell of one sheet. The documentation's
# `DataValidation(type="whole")` and `type="decimal"` (no formula) are in u42.
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
from openpyxl.worksheet.datavalidation import DataValidation

wb = Workbook()
ws = wb.active

# Any whole number above 100:
dv = DataValidation(type="whole",
                    operator="greaterThan",
                    formula1=100)
ws.add_data_validation(dv)
dv.add("A1")

# Any decimal number between 0 and 1:
dv = DataValidation(type="decimal",
                    operator="between",
                    formula1=0,
                    formula2=1)
ws.add_data_validation(dv)
dv.add("B1")
wb.save(OUT)
