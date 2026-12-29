import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

for target in ("Sheet", "B", "C"):
    for off in range(-5, 6):
        wb = openpyxl.Workbook()
        wb.create_sheet("B")
        wb.create_sheet("C")
        wb.move_sheet(target, off)
        record(f"{target}{off}", wb.sheetnames)
wb.save(OUT)
