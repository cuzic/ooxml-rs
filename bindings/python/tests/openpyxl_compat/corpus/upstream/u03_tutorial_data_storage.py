# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): tutorial, section "Data storage".
# https://openpyxl.readthedocs.io/en/3.1.5/tutorial.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/tutorial.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from openpyxl import Workbook
wb = Workbook()
ws = wb.active
c = ws['A4']
d = ws.cell(row=4, column=2, value=10)
c.value = 'hello, world'
print(c.value)
d.value = 3.14
print(d.value)
wb.save(OUT)
