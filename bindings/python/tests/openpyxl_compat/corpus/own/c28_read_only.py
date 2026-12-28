import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

wb = openpyxl.load_workbook(os.path.join(INPUTS, "refs.xlsx"), read_only=True)
ws = wb["Data"]
record("rows", [list(r) for r in ws.iter_rows(values_only=True)])
try:
    ws["A1"].value = 9
except Exception as e:  # noqa: BLE001
    record("write", type(e).__name__)
try:
    wb.save(OUT)
except Exception as e:  # noqa: BLE001
    record("save", type(e).__name__)
wb.close()
openpyxl.Workbook().save(OUT)
