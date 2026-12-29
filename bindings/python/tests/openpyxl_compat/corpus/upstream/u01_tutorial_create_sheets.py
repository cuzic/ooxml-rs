# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): tutorial, section "Create a workbook".
# https://openpyxl.readthedocs.io/en/3.1.5/tutorial.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/tutorial.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from openpyxl import Workbook
wb = Workbook()
ws = wb.active
ws1 = wb.create_sheet("Mysheet") # insert at the end (default)
# or
ws2 = wb.create_sheet("Mysheet", 0) # insert at first position
# or
ws3 = wb.create_sheet("Mysheet", -1) # insert at the penultimate position
ws.title = "New Title"
ws3 = wb["New Title"]
print(wb.sheetnames)
for sheet in wb:
    print(sheet.title)
source = wb.active
target = wb.copy_worksheet(source)
print(wb.sheetnames)
wb.save(OUT)
