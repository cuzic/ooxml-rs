import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

wb = openpyxl.Workbook()
try:
    wb.active["A1"] = dt.timedelta(hours=-5)
    record("write", "written")
except Exception as e:  # noqa: BLE001
    record("write", type(e).__name__)
wb.save(OUT)
