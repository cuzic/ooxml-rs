# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): validation, section "Examples".
# https://openpyxl.readthedocs.io/en/3.1.5/validation.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/validation.rst)
# Adapted: saves to OUT; print() is wrapped into record() by runner.py; the cells are given values the documentation's
# comments describe; the documentation's "B4" in dv check is printed.
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
from openpyxl.worksheet.datavalidation import DataValidation

# Create the workbook and worksheet we'll be working with
wb = Workbook()
ws = wb.active

# Create a data-validation object with list validation
dv = DataValidation(type="list", formula1='"Dog,Cat,Bat"', allow_blank=True)

# Optionally set a custom error message
dv.error ='Your entry is not in the list'
dv.errorTitle = 'Invalid Entry'

# Optionally set a custom prompt message
dv.prompt = 'Please select from the list'
dv.promptTitle = 'List Selection'

# Add the data-validation object to the worksheet
ws.add_data_validation(dv)

# Create some cells, and add them to the data-validation object
c1 = ws["A1"]
c1.value = "Dog"
dv.add(c1)
c2 = ws["A2"]
c2.value = "An invalid value"
dv.add(c2)

# Or, apply the validation to a range of cells
dv.add('B1:B1048576') # This is the same as for the whole of column B

# Check with a cell is in the validator
print("B4" in dv)
wb.save(OUT)  # adapted: the documentation does not save
