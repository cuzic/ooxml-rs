import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import Alignment

wb = openpyxl.Workbook()
ws = wb.active
for ref in ("A1", "A2", "A3", "A4", "A5"):
    ws[ref] = "x"
ws["A1"].alignment = Alignment(horizontal="center", vertical="top", wrap_text=True)
ws["A2"].alignment = Alignment(horizontal="left", indent=2, text_rotation=45, shrink_to_fit=True)
ws["A3"].alignment = Alignment(wrapText=True, textRotation=255)
ws["A4"].alignment = Alignment(horizontal="right", wrap_text=True)
ws["A4"].alignment = Alignment(vertical="bottom", wrap_text=False)  # replaces the whole group
ws["A5"].alignment = Alignment()
wb.save(OUT)
