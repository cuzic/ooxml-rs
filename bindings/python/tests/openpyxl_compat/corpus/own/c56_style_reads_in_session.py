import os
from copy import copy

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import Alignment, Border, Font, PatternFill, Side

wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "x"
for ref in ("A1", "C7"):  # a stored cell without style, and one never stored: both read as the default xf
    for group in ("font", "fill", "border", "alignment"):
        record(f"default {ref} {group}", getattr(ws[ref], group))
ws["A1"].font = Font(name="Arial", size=10, bold=True, color="00FF00")
ws["A1"].fill = PatternFill("solid", fgColor="FFFF00", bgColor="0000FF")
ws["A1"].border = Border(top=Side("thin", "FF0000"))
ws["A1"].alignment = Alignment(horizontal="center", wrap_text=True)
for group in ("font", "fill", "border", "alignment"):  # read in the same session, before any save
    record(f"assigned A1 {group}", getattr(ws["A1"], group))
# upstream cannot assign the proxy itself (unhashable): copy() is its idiom
ws["B1"].font = copy(ws["A1"].font)
ws["B1"].fill = copy(ws["A1"].fill)
ws["B1"].border = copy(ws["A1"].border)
ws["B1"].alignment = copy(ws["A1"].alignment)
record("copied B1 font", ws["B1"].font)
record("copied B1 border", ws["B1"].border)
wb.save(OUT)
