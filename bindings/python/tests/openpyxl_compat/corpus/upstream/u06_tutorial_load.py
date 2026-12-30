# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): tutorial, section "Loading from a file".
# https://openpyxl.readthedocs.io/en/3.1.5/tutorial.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/tutorial.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

# Adapted: 'empty_book.xlsx' / 'range names' / D18 -> a fixture, its first sheet and cell D3.
FIXTURE = "poi/70005-countifs.xlsx"
TOUCHED_SHEETS = []
from openpyxl import load_workbook
wb = load_workbook(filename = os.path.join(FIXDIR, FIXTURE))
sheet_ranges = wb['Sheet1']
print(sheet_ranges['D3'].value)
wb.save(OUT)
