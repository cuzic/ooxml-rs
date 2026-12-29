import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]
STRUCTURAL = True
KNOWN_REFUSAL = "StaleCell"


from ooxml_rs import RefusedError  # noqa: F401  (compat layer only; real openpyxl moves the cell)

wb = openpyxl.Workbook()
ws = wb.active
ws["A5"] = "moved"
c = ws["A5"]
ws.insert_rows(1)
c.value = "after"          # upstream: the Cell moved with its content; compat: StaleCell
record("A6", ws["A6"].value)
record("A5", ws["A5"].value)
wb.save(OUT)
