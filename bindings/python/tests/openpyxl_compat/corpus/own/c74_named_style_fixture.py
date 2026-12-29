import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Border, Color, Font, NamedStyle, PatternFill, Protection, Side

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


FIXTURE = "poi/57523.xlsx"  # 14 xfs under a named cell style (xfId != 0)
TOUCHED_SHEETS = ["Node Master"]
wb = openpyxl.load_workbook(os.path.join(FIXDIR, FIXTURE))
ws = wb["Node Master"]
record("has Normal", "Normal" in wb.named_styles)
for ref in ("A1", "S1", "A2", "B2", "V2"):
    record(ref, ws[ref].style)
ws["A3"].style = "Percent"  # a built-in, added on first use
ws["A4"].style = ws["A3"].style  # by the name read from another cell
record("A3", ws["A3"].style)
record("A4", ws["A4"].style)
wb.save(OUT)
