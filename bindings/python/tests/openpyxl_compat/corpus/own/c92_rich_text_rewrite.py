import os

import openpyxl
from compat_harness import record
from openpyxl.cell.rich_text import CellRichText, TextBlock
from openpyxl.cell.text import InlineFont

OUT = os.environ["OUT"]

wb = openpyxl.Workbook()
ws = wb.active
r1 = CellRichText(["one ", TextBlock(InlineFont(b=True), "bold")])
ws["A1"] = r1
ws["A2"] = CellRichText([TextBlock(InlineFont(i=True), "to overwrite")])
ws["A3"] = CellRichText(["to restyle"])
record("same object back", ws["A1"].value is r1)
ws["A2"] = "now plain"  # a later write drops the record of the cell
record("A2 after a string", (type(ws["A2"].value).__name__, ws["A2"].value))
ws["A3"].number_format = "0.00"  # a style write is not a value write: the cell still reads as what was assigned
record("A3 after a number format", (type(ws["A3"].value).__name__, str(ws["A3"].value)))
ws["A1"] = CellRichText([TextBlock(InlineFont(b=True), "second")])
record("A1 replaced", (type(ws["A1"].value).__name__, str(ws["A1"].value)))
ws.append([CellRichText([TextBlock(InlineFont(b=True), "appended")]), 2])
record("appended", (type(ws["A4"].value).__name__, str(ws["A4"].value), ws["B4"].value))
ws["A1"] = None
record("A1 cleared", ws["A1"].value)
wb.save(OUT)
record("A3 reloaded", openpyxl.load_workbook(OUT, rich_text=True).active["A3"].value)
