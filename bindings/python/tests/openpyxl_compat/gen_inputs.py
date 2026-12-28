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
