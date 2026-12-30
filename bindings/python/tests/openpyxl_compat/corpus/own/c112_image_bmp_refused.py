import io
import os

import openpyxl
from compat_harness import make_bmp, make_png, record
from openpyxl.drawing.image import Image

OUT = os.environ["OUT"]

# ADR-0039 M3 IM: upstream converts a BMP to PNG through Pillow; ooxml-rs has no Pillow and refuses it at Image()
wb = openpyxl.Workbook()
ws = wb.active
try:
    ws.add_image(Image(io.BytesIO(make_bmp(6, 4))), "B2")
    record("bmp", "added")
except Exception as e:
    record("bmp", type(e).__name__)
ws.add_image(Image(io.BytesIO(make_png(3, 3))), "D4")  # the session stays usable
wb.save(OUT)
