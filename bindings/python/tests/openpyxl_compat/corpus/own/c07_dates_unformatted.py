import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = dt.datetime(2024, 3, 5, 13, 45, 10)
ws["A2"] = dt.date(2024, 3, 5)
ws["A3"] = dt.time(13, 45, 10)
ws["A4"] = dt.timedelta(hours=30, minutes=5)
wb.save(OUT)
