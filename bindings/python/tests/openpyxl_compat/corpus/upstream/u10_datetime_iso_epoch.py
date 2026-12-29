# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): datetime, section "Using the ISO 8601 format; The 1900 and 1904 date systems".
# https://openpyxl.readthedocs.io/en/3.1.5/datetime.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/datetime.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

import openpyxl
wb = openpyxl.Workbook()
wb.iso_dates = True
wb.active["A1"] = __import__("datetime").datetime(2020, 1, 2, 3, 4, 5)  # adapted: a value to show the flag
if wb.epoch == openpyxl.utils.datetime.CALENDAR_WINDOWS_1900:
    print("This workbook is using the 1900 date system.")
wb.epoch = openpyxl.utils.datetime.CALENDAR_MAC_1904
wb.save(OUT)
