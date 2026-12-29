import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws.merge_cells("A1:D10")
try:
    ws.append(["after"])  # upstream replaces the covered A2 with a plain cell; the native refuses a write into a covered cell
    record("append", "ok")
except Exception as e:  # noqa: BLE001
    record("append", type(e).__name__)
record("max_row", ws.max_row)
record("dims", ws.dimensions)
wb.save(OUT)
