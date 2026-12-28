import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

# ADR-0039 criterion 7: each date type written to an unformatted cell and to a cell with a date format of another kind.
vals = [dt.datetime(2024, 3, 5, 13, 45, 10), dt.date(2024, 3, 5), dt.time(13, 45, 10), dt.timedelta(hours=30, minutes=5)]
other = ["h:mm AM/PM", "[hh]:mm", "dd/mm/yyyy", "yyyy-mm-dd hh:mm"]
wb = openpyxl.Workbook()
ws = wb.active
for i, v in enumerate(vals, 1):
    ws.cell(i, 1).value = v                      # unformatted
    ws.cell(i, 2).number_format = other[i - 1]   # a date format of another kind
    ws.cell(i, 2).value = v
    ws.cell(i, 3).number_format = "0.00"         # not a date format
    ws.cell(i, 3).value = v
    for c in (1, 2, 3):
        record(f"nf{i}{c}", ws.cell(i, c).number_format)
        record(f"v{i}{c}", ws.cell(i, c).value)
        record(f"t{i}{c}", ws.cell(i, c).data_type)
wb.save(OUT)
