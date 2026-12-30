import os

import openpyxl
from compat_harness import record
from openpyxl.formatting.rule import CellIsRule
from openpyxl.styles import PatternFill

OUT = os.environ["OUT"]

# ADR-0039 M3 CF + owner decision 4 (2026-12-27): a conditional format follows its cells through insert_rows (the native
# moves it); upstream leaves it where it was
wb = openpyxl.Workbook()
ws = wb.active
for i in range(1, 6):
    ws.cell(row=i, column=1, value=i)
ws.conditional_formatting.add("A3:A5", CellIsRule(operator="greaterThan", formula=["3"], fill=PatternFill(start_color="FFC7CE", end_color="FFC7CE", fill_type="solid")))
ws.insert_rows(1, 2)
wb.save(OUT)
