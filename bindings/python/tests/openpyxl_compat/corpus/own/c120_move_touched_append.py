import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]

# ADR-0041 D4 (M1): the cells upstream creates for the source block raise append's row and the extent; the
# destination is part of the extent and an emptied source cell no longer is
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = 1
ws["A6"] = 6
ws.move_range("A5:B9", rows=1, cols=1)
ws.append(["x"])
record("first", [ws.max_row, ws.max_column, ws.dimensions, ws["A10"].value])
ws2 = wb.create_sheet("Two")
ws2["A1"] = 1
ws2.move_range("A1", rows=5)
record("min", [ws2.min_row, ws2.dimensions])
ws3 = wb.create_sheet("Three")
ws3["B1"] = 1
ws3["A1"].value
ws3.move_range("A1", rows=9)
record("far", [ws3.max_row, ws3.dimensions])
ws4 = wb.create_sheet("Four")
ws4["A1:C10"]  # hands out the cells: upstream creates them
ws4.move_range("A5:C10", rows=1)
record("partial", [ws4.min_row, ws4.max_row, ws4.dimensions])
ws4.insert_rows(1)
record("partial then insert", [ws4.min_row, ws4.max_row, ws4.dimensions])
ws5 = wb.create_sheet("Five")
ws5["A1:C3"]
ws5.move_range("C1:C3", cols=5)
record("columns", [ws5.min_column, ws5.max_column, ws5.dimensions])
ws5.move_range("A1:A3", cols=2)
record("left piece", [ws5.min_column, ws5.max_column, ws5.dimensions])
ws6 = wb.create_sheet("Six")
ws6["A1:E1"]
ws6.move_range("B1:D1", cols=9)
ws6.move_range("E1", cols=-12 + 11)
record("middle", [ws6.min_column, ws6.max_column, ws6.dimensions])
wb.save(OUT)
