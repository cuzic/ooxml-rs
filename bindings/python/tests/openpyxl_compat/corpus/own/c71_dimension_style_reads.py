import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Border, Font, PatternFill, Protection, Side

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "x"
ws.column_dimensions["B"].font = Font(bold=True)
ws.row_dimensions[2].number_format = "0.0"
record("unstyled col", ws.column_dimensions["D"].font.b)
record("col bold", ws.column_dimensions["B"].font.b)
record("row fmt", ws.row_dimensions[2].number_format)
record("cell not restyled", ws["A1"].font.b)
wb.save(OUT)
wb2 = openpyxl.load_workbook(OUT)
record("reloaded col", wb2.active.column_dimensions["B"].font.b)
record("reloaded row", wb2.active.row_dimensions[2].number_format)
