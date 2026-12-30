import os

import openpyxl
from compat_harness import record
from openpyxl.cell.rich_text import CellRichText, TextBlock
from openpyxl.cell.text import InlineFont

OUT = os.environ["OUT"]

wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = CellRichText([TextBlock(InlineFont(b=True), "moves")])
ws["A2"] = "plain"
ws.insert_rows(1)  # the layer's record of the rich cells is dropped for the sheet; upstream moves the object
record("A1", ws["A1"].value)
record("A2 in session", (type(ws["A2"].value).__name__, str(ws["A2"].value)))
wb.save(OUT)
ws2 = openpyxl.load_workbook(OUT, rich_text=True).active
record("A2 reloaded", (type(ws2["A2"].value).__name__, str(ws2["A2"].value), ws2["A2"].value[0].font.b))
