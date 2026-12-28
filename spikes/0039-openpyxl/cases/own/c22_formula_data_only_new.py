import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


# A formula in a new workbook: neither side has a cached value; data_only=True read-back must agree.
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = 4
ws["A2"] = "=A1*2"
record("A2", ws["A2"].value)
wb.save(OUT)
