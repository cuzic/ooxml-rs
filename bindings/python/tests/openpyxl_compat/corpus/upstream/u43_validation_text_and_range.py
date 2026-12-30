# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): validation, section "Other validation examples" (text length, cell range).
# https://openpyxl.readthedocs.io/en/3.1.5/validation.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/validation.rst)
# Adapted: saves to OUT; the documentation's stray ")" after the text length operator is dropped; the cell range list
# reads cells B1:B10 of the same sheet, which are given values.
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
from openpyxl.utils import quote_sheetname
from openpyxl.worksheet.datavalidation import DataValidation

wb = Workbook()
ws = wb.active
sheetname = ws.title
for i in range(1, 11):
    ws.cell(row=i, column=2, value=f"item{i}")

# Any string at most 15 characters:
dv = DataValidation(type="textLength",
                    operator="lessThanOrEqual",
                    formula1=15)
ws.add_data_validation(dv)
dv.add("C1:C5")

# Cell range validation:
dv = DataValidation(type="list",
                    formula1="{0}!$B$1:$B$10".format(quote_sheetname(sheetname))
                    )
ws.add_data_validation(dv)
dv.add("D1")
wb.save(OUT)
