import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.utils.exceptions import IllegalCharacterError

wb = openpyxl.Workbook()
ws = wb.active
for i, s in enumerate(["ok", "bad\x00", "bad\x07x", "tab\there", "nl\nok", "\x1f"], 1):
    try:
        ws.cell(i, 1, s)
        record(f"row{i}", "written")
    except IllegalCharacterError:
        record(f"row{i}", "IllegalCharacterError")
try:
    ws["B1"] = object()
except ValueError as e:
    record("object", str(e).split(" ")[0:2])
wb.save(OUT)
