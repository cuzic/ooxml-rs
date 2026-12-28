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
ws["A1"] = Decimal("1.25")
ws["A2"] = Decimal("-0.5")
ws["A3"] = Decimal(3)
record("A1", ws["A1"].value)
record("A3.type", ws["A3"].data_type)
wb.save(OUT)
