import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Border, Color, Font, NamedStyle, PatternFill, Protection, Side

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
for ref, name in (("A1", "Good"), ("A2", "Bad"), ("A3", "Neutral"), ("A4", "Percent"), ("A5", "Title"),
                  ("A6", "Headline 1"), ("A7", "Comma"), ("A8", "Normal")):
    ws[ref] = 1
    ws[ref].style = name
record("names", wb.named_styles)
for ref in ("A1", "A2", "A4", "A5", "A6", "A7", "A8"):
    c = ws[ref]
    record(ref, (c.style, c.font.b, c.font.sz, c.number_format, c.fill.patternType))
wb.save(OUT)
wb2 = openpyxl.load_workbook(OUT)
ws2 = wb2.active
for ref in ("A1", "A4", "A8"):
    record("reloaded " + ref, (ws2[ref].style, ws2[ref].number_format))
