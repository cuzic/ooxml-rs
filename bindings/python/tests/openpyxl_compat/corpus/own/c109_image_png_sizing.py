import io
import os

import openpyxl
from compat_harness import make_png, record
from openpyxl.drawing.image import Image

OUT = os.environ["OUT"]

# ADR-0039 M3 IM: the size is the pixel size, whatever the picture's own DPI (72 dpi = 2835 pixels per metre)
wb = openpyxl.Workbook()
ws = wb.active
a = Image(io.BytesIO(make_png(40, 30, 2835)))
record("a", [a.width, a.height, a.format, a.anchor])
ws.add_image(a, "B2")
b = Image(io.BytesIO(make_png(16, 8)))  # no pHYs
ws.add_image(b, "D5")
c = Image(io.BytesIO(make_png(10, 10, 5000)))  # about 127 dpi
c.anchor = "A9"
ws.add_image(c)
record("anchors", [a.anchor, b.anchor, c.anchor])
wb.save(OUT)
