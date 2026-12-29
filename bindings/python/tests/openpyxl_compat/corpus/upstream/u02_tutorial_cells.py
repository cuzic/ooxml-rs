# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): tutorial, section "Playing with data (accessing one / many cells, values only)".
# https://openpyxl.readthedocs.io/en/3.1.5/tutorial.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/tutorial.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

# Adapted: the documentation's 100x100 `ws.cell` loop (a warning about memory) is not run;
# the printed Cell reprs go through record().
from openpyxl import Workbook
wb = Workbook()
ws = wb.active
c = ws['A4']
ws['A4'] = 4
d = ws.cell(row=4, column=2, value=10)
cell_range = ws['A1':'C2']
print(cell_range)
colC = ws['C']
col_range = ws['C:D']
row10 = ws[10]
row_range = ws[5:10]
print(colC, col_range, row10, row_range)
for row in ws.iter_rows(min_row=1, max_col=3, max_row=2):
   for cell in row:
       print(cell)
for col in ws.iter_cols(min_row=1, max_col=3, max_row=2):
    for cell in col:
        print(cell)
ws = wb.active
ws['C9'] = 'hello world'
print(tuple(ws.rows))
print(tuple(ws.columns))
for row in ws.values:
   for value in row:
     print(value)
for row in ws.iter_rows(min_row=1, max_col=3, max_row=2, values_only=True):
  print(row)
wb.save(OUT)
