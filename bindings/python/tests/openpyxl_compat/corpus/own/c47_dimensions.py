import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "x"
ws.column_dimensions["A"].width = 20
ws.column_dimensions["C"].width = 7.5
ws.column_dimensions["C"].hidden = True
ws.column_dimensions["E"].hidden = True
ws.row_dimensions[2].height = 30
ws.row_dimensions[4].hidden = True
ws.row_dimensions[6].height = 12.5
ws.row_dimensions[6].hidden = True
record("A", [ws.column_dimensions["A"].width, ws.column_dimensions["A"].hidden])
record("C", [ws.column_dimensions["C"].width, ws.column_dimensions["C"].hidden])
record("row2", [ws.row_dimensions[2].height, ws.row_dimensions[2].hidden])
record("row4", [ws.row_dimensions[4].height, ws.row_dimensions[4].hidden])
wb.save(OUT)
