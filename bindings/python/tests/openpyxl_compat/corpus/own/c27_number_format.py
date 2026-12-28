import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = 0.5
ws["A1"].number_format = "0.00%"
ws["B2"].number_format = "#,##0"
record("A1", ws["A1"].number_format)
record("B2", ws["B2"].number_format)
record("C3", ws["C3"].number_format)
ws["A1"].value = 0.25
record("A1 after value", ws["A1"].number_format)
wb.save(OUT)
