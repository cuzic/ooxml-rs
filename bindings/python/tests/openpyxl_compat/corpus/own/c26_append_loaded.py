import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

wb = openpyxl.load_workbook(os.path.join(INPUTS, "refs.xlsx"))
ws = wb["Data"]
ws.append(["tail", 1, "=A1+1"])      # lands below the stored rows, as upstream's loader sets _current_row
record("max_row", ws.max_row)
record("dimensions", ws.dimensions)
ws.append({"A": "x", 3: dt.date(2024, 1, 2)})
record("max_row2", ws.max_row)
wb.save(OUT)
