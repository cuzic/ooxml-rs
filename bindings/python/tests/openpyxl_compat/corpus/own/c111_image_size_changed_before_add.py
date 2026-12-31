import io
import os

import openpyxl
from compat_harness import make_png, record
from openpyxl.drawing.image import Image

OUT = os.environ["OUT"]

# ADR-0039 M3 IM: width and height are read when the image is added (a float is int(v * 9525) EMU)
wb = openpyxl.Workbook()
ws = wb.active
img = Image(io.BytesIO(make_png(20, 10)))
img.width = img.width * 5
img.height = 33.5
ws.add_image(img, "B2")
other = Image(io.BytesIO(make_png(20, 10)))
other.width, other.height = 7, 9
ws.add_image(other, "F2")
record("sizes", [img.width, img.height, other.width, other.height])
wb.save(OUT)
