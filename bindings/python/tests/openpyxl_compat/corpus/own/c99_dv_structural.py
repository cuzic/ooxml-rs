import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.datavalidation import DataValidation

OUT = os.environ["OUT"]

# ADR-0039 M3 DV: the native moves validations with insert_rows (upstream leaves them where they were) and the
# registered object is detached from then on
wb = openpyxl.Workbook()
ws = wb.active
dv = DataValidation(type="list", formula1='"p,q"', sqref="A5:A6")
ws.add_data_validation(dv)
ws.insert_rows(1, 2)
try:
    dv.add("C1")
    record("after insert", "changed")
except Exception as e:
    record("after insert", "refused")
other = DataValidation(type="list", formula1='"r,s"')
ws.add_data_validation(other)
other.add("E1")
record("sqref", [str(dv.sqref), str(other.sqref)])
wb.save(OUT)
