import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]

# #934: a row emptied by delete_cols but kept for its height still counts in max_row/dimensions here;
# upstream computes both from _cells only
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = 1
ws["B3"] = 2
ws.row_dimensions[3].height = 30
ws.delete_cols(2)
record("max_row", ws.max_row)
record("dimensions", ws.dimensions)
wb.save(OUT)
