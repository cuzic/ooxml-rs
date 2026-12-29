import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


# Cells B1..E1 already carry date/time formats other than the defaults (inputs/datefmts.xlsx).
wb = openpyxl.load_workbook(os.path.join(INPUTS, "datefmts.xlsx"))
ws = wb.worksheets[0]
ws["A1"] = dt.datetime(2024, 3, 5, 13, 45, 10)
ws["B1"] = dt.date(2024, 3, 5)
ws["C1"] = dt.time(13, 45, 10)
ws["D1"] = dt.timedelta(hours=30)
ws["E1"] = dt.date(2024, 3, 5)   # E1 holds 0.00: a non-date format
wb.save(OUT)
