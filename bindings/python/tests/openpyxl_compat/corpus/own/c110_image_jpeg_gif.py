import io
import os

import openpyxl
from compat_harness import make_gif, make_jpeg, record
from openpyxl.drawing.image import Image

OUT = os.environ["OUT"]

# ADR-0039 M3 IM: JPEG and GIF are stored as given
wb = openpyxl.Workbook()
ws = wb.active
j = Image(io.BytesIO(make_jpeg(30, 20)))
g = Image(io.BytesIO(make_gif(5, 4)))
record("sizes", [[j.width, j.height, j.format], [g.width, g.height, g.format]])
ws.add_image(j, "C3")
ws.add_image(g, "A1")
wb.save(OUT)
