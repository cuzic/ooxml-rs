# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): styles, section "Using number formats".
# https://openpyxl.readthedocs.io/en/3.1.5/styles.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/styles.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

import datetime
from openpyxl import Workbook
wb = Workbook()
ws = wb.active
# set date using a Python datetime
ws['A1'] = datetime.datetime(2010, 7, 21)

print(ws['A1'].number_format)

ws["A2"] = 0.123456
ws["A2"].number_format = "0.00" # Display to 2dp
wb.save(OUT)
