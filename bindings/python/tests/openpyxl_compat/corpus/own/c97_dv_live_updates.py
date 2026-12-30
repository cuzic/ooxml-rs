import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.datavalidation import DataValidation

OUT = os.environ["OUT"]

# ADR-0039 M3 DV: a registered validation keeps the file equal to what upstream writes at save: cells added after
# registration, an attribute changed after registration, a validation with no cell written nothing
wb = openpyxl.Workbook()
ws = wb.active
dv = DataValidation(type="list", formula1='"x,y"')
ws.add_data_validation(dv)
dv.add("A1")
dv.add(ws["A2"])
dv.add("A1")  # already in
dv.error = "later"
dv.showErrorMessage = True
dv.add("C3:C4")
dv.formula1 = '"x,y,z"'
empty = DataValidation(type="whole", operator="equal", formula1="3")
ws.add_data_validation(empty)  # no cell: not written
late = DataValidation(type="textLength", operator="lessThan", formula1="5")
ws.add_data_validation(late)
late.add("E1")
late.sqref = "E1:E3"
record("sqref", [str(dv.sqref), str(empty.sqref), str(late.sqref)])
record("len", len(ws.data_validations.dataValidation))
wb.save(OUT)
