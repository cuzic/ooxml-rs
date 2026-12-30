import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.datavalidation import DataValidation

OUT = os.environ["OUT"]

# ADR-0039 M3 DV: what the layer refuses that upstream writes (known differences). A refusal leaves the Python object as it
# was; upstream, which does not refuse, has changed it.
wb = openpyxl.Workbook()
ws = wb.active
one = DataValidation(type="whole", operator="equal", formula1="1")
ws.add_data_validation(one)
one.add("A1:A5")
two = DataValidation(type="whole", operator="equal", formula1="2")
ws.add_data_validation(two)
two.add("C1")
try:
    two.add("A3")  # overlaps `one`
    record("overlap", "written")
except Exception:
    record("overlap", "refused")
record("two sqref", str(two.sqref))
bad = DataValidation(type="list", formula1='"a,b"', operator="equal")  # upstream writes the operator
ws.add_data_validation(bad)
try:
    bad.add("E1")
    record("list operator", "written")
except Exception:
    record("list operator", "refused")
record("bad sqref", str(bad.sqref))
wb.save(OUT)
