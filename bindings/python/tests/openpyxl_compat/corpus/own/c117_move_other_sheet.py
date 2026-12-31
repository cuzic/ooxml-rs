import os

import openpyxl
from compat_harness import record
from openpyxl.workbook.defined_name import DefinedName

OUT = os.environ["OUT"]

# ADR-0041 D4, known difference: a formula on another sheet and a defined name follow the moved block
# (upstream rewrites nothing: worksheet/worksheet.py L771-816)
wb = openpyxl.Workbook()
ws = wb.active
ws.title = "Data"
other = wb.create_sheet("Other")
ws["B2"] = 1
ws["C3"] = 2
other["A1"] = "=Data!B2+Data!C3"
wb.defined_names["blk"] = DefinedName("blk", attr_text="Data!$B$2:$C$3")
ws.move_range("B2:C3", rows=3, cols=1)
record("moved", [ws["C5"].value, ws["D6"].value])
wb.save(OUT)
