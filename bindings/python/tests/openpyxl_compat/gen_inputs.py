"""python -I gen_inputs.py <dir>: build input workbooks with real openpyxl 3.1.5 (trusted, ours)."""
import datetime as dt
import os
import sys

import openpyxl

d = sys.argv[1]
wb = openpyxl.Workbook()
ws = wb.active
fmts = ["dd/mm/yyyy", "yyyy-mm-dd hh:mm", "h:mm AM/PM", "[hh]:mm", "0.00"]
for i, f in enumerate(fmts, 1):
    ws.cell(1, i, 0).number_format = f
ws["A3"] = "x"
wb.save(os.path.join(d, "datefmts.xlsx"))

wb = openpyxl.Workbook()
ws = wb.active
ws.title = "Data"
for r in range(1, 6):
    ws.cell(r, 1, r)
    ws.cell(r, 2, f"=A{r}*2")
ws["D1"] = "=SUM(B1:B5)"
ws2 = wb.create_sheet("Other")
ws2["A1"] = "=Data!B3"
ws2["A2"] = "=SUM(Data!A1:A5)"
wb.save(os.path.join(d, "refs.xlsx"))

# ADR-0039 A-read: an array formula over B1:B3 (B2/B3 hold plain values as a cached result would) and a plain neighbour
from openpyxl.worksheet.formula import ArrayFormula

wb = openpyxl.Workbook()
ws = wb.active
for r in range(1, 4):
    ws.cell(r, 1, r)
ws["B1"] = ArrayFormula("B1:B3", "=A1:A3*2")
ws["B2"] = 4
ws["B3"] = 6
ws["C1"] = "=A1"
wb.save(os.path.join(d, "array.xlsx"))
