# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): editing_worksheets, section "Inserting and deleting rows and columns".
# https://openpyxl.readthedocs.io/en/3.1.5/editing_worksheets.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/editing_worksheets.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

# Adapted: `ws` is a worksheet filled with a number grid (A1:J12) made here.
from openpyxl import Workbook
wb = Workbook()
ws = wb.active
for r in range(1, 13):
    ws.append([r * 10 + c for c in range(1, 11)])
ws.insert_rows(7)
ws.delete_cols(6, 3)
for row in ws.iter_rows(values_only=True):
    print(row)
wb.save(OUT)
