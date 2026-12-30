import io
import os

import openpyxl
from compat_harness import make_png, record
from openpyxl.drawing.image import Image

OUT = os.environ["OUT"]
STRUCTURAL = True

# ADR-0039 M3 IM: rows inserted above a picture: upstream leaves the anchor at its cell; the native refuses to move a
# one-cell anchor (RefusedError, nothing changed). Rows inserted below it work in both.
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "x"
ws.add_image(Image(io.BytesIO(make_png(12, 12))), "B4")
try:
    ws.insert_rows(2, 3)
    record("above", "inserted")
except Exception as e:
    record("above", type(e).__name__)
ws.insert_rows(10, 2)
wb.save(OUT)
