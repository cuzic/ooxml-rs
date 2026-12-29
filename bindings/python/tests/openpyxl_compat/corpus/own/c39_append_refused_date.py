import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "keep"
try:
    ws.append([1, 2, dt.date(1800, 1, 1)])
    record("append", "written")
except Exception as e:  # noqa: BLE001
    record("append", type(e).__name__)
ws.append(["next"])
record("max_row", ws.max_row)
wb.save(OUT)
