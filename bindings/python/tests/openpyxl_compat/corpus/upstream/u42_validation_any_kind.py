# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): validation, section "Other validation examples" (a type without a formula).
# https://openpyxl.readthedocs.io/en/3.1.5/validation.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/validation.rst)
# Adapted: saves to OUT. KNOWN_UNSUPPORTED: a whole, decimal, date or time validation with no formula raises (nothing is
# written); upstream writes the type alone; the native writes only the forms ADR-0014 §5 defines (ADR-0039 § 10).
import os

OUT = os.environ["OUT"]
KNOWN_UNSUPPORTED = "without the formulas its type needs"

from openpyxl import Workbook
from openpyxl.worksheet.datavalidation import DataValidation

wb = Workbook()
ws = wb.active

# Any whole number:
dv = DataValidation(type="whole")
ws.add_data_validation(dv)
dv.add("A1")

# Any decimal number:
dv = DataValidation(type="decimal")
ws.add_data_validation(dv)
dv.add("B1")

# Any date:
dv = DataValidation(type="date")
ws.add_data_validation(dv)
dv.add("C1")

# or time:
dv = DataValidation(type="time")
ws.add_data_validation(dv)
dv.add("D1")
wb.save(OUT)
