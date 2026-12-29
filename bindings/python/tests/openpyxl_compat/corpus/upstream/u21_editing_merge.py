# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): editing_worksheets, section "Merge / Unmerge cells".
# https://openpyxl.readthedocs.io/en/3.1.5/editing_worksheets.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/editing_worksheets.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from openpyxl.workbook import Workbook

wb = Workbook()
ws = wb.active

ws.merge_cells('A2:D2')
ws.unmerge_cells('A2:D2')

# or equivalently
ws.merge_cells(start_row=2, start_column=1, end_row=4, end_column=4)
ws.unmerge_cells(start_row=2, start_column=1, end_row=4, end_column=4)
wb.save(OUT)  # adapted: the doc does not save
