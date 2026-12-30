import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Border, Color, Font, NamedStyle, PatternFill, Protection, Side

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "a"
ws["B1"] = "b"
ws["C1"] = "c"
side = Side(style="thin", color="FF336699")
ns = NamedStyle(
    name="report",
    font=Font(bold=True, size=14, color="FFAA0000"),
    fill=PatternFill("solid", fgColor="FFEEEEEE"),
    border=Border(left=side, right=side, top=side, bottom=side),
    alignment=Alignment(horizontal="center", wrap_text=True),
    number_format="0.00",
    protection=Protection(locked=False),
)
wb.add_named_style(ns)
record("names", wb.named_styles)
ws["A1"].style = ns  # by object
ws["B1"].style = "report"  # by name
for ref in ("A1", "B1", "C1"):
    c = ws[ref]
    record(ref, (c.style, c.font.b, c.font.sz, c.number_format, c.alignment.horizontal, c.protection.locked))
wb.save(OUT)
wb2 = openpyxl.load_workbook(OUT)
record("reloaded names", wb2.named_styles)
ws2 = wb2.active
for ref in ("A1", "B1", "C1"):
    c = ws2[ref]
    record("reloaded " + ref, (c.style, c.font.b, c.font.sz, c.number_format, c.alignment.horizontal, c.protection.locked))
