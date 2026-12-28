import os
import datetime as dt
from decimal import Decimal

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]
STRUCTURAL = True


# Upstream leaves formulas pointing at the old coordinates; ooxml-rs rewrites them (ADR section 10).
wb = openpyxl.load_workbook(os.path.join(INPUTS, "refs.xlsx"))
ws = wb["Data"]
ws.insert_rows(2)
ws.delete_cols(1)
record("D1", wb["Data"]["C1"].value)
record("other", wb["Other"]["A1"].value)
wb.save(OUT)
