import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"], ws["B1"], ws["C1"] = "keep", "gone", "gone"
ws["A3"], ws["B3"] = "x", "y"
ws.merge_cells("A1:C1")
ws.merge_cells(start_row=5, start_column=2, end_row=6, end_column=3)
ws.merge_cells("A3:B3")
ws.unmerge_cells("A3:B3")
record("merged", sorted(str(r) for r in ws.merged_cells.ranges))
record("bounds", sorted(r.bounds for r in ws.merged_cells.ranges))
record("A1", ws["A1"].value)
record("B1", ws["B1"].value)
record("dims", [ws.max_row, ws.max_column, ws.dimensions])
try:
    ws.unmerge_cells("A1:B2")
except ValueError as e:
    record("unmerge-not-merged", str(e))
wb.save(OUT)
