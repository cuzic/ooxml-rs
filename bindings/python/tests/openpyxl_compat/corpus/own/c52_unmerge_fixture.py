import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


FIXTURE = "poi/61605.xlsx"  # merges B1:E1, B3:E3, ...
TOUCHED_SHEETS = ["Лист1"]
wb = openpyxl.load_workbook(os.path.join(FIXDIR, FIXTURE))
ws = wb.active
record("before", sorted(str(r) for r in ws.merged_cells.ranges))
ws.unmerge_cells("B1:E1")
ws.merge_cells("G1:H2")
record("after", sorted(str(r) for r in ws.merged_cells.ranges))
wb.save(OUT)
