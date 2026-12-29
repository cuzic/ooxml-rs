import io
import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from openpyxl.styles import GradientFill
from openpyxl.styles.colors import Color
from openpyxl.styles.fills import Stop

wb = openpyxl.Workbook()
ws = wb.active
ws["A1"].fill = GradientFill(stop=("000000", "FFFFFF"))
ws["A2"].fill = GradientFill(degree=90, stop=("FF0000", "00FF00", "0000FF"))
ws["A3"].fill = GradientFill(type="path", left=0.25, top=0.5, right=0.25, bottom=0.5, stop=("FFFF00", "00FFFF"))
ws["A4"].fill = GradientFill(degree=45, stop=[Stop(Color(theme=4, tint=0.4), 0), Stop(Color(indexed=10), 1)])
buf = io.BytesIO()
wb.save(buf)
buf.seek(0)
wb2 = openpyxl.load_workbook(buf)  # the reads below see what a saved file holds
ws2 = wb2.active
for ref in ("A1", "A2", "A3", "A4", "A5"):
    f = ws2[ref].fill
    record(f"{ref} geometry", [getattr(f, k, None) for k in ("type", "degree", "left", "top", "right", "bottom")])
    record(f"{ref} stop", [(s.position, s.color.type, s.color.value if s.color.type != "theme" else (s.color.theme, s.color.tint)) for s in getattr(f, "stop", [])])
g = ws2["A2"].fill
record("equal", g == GradientFill(degree=90, stop=("FF0000", "00FF00", "0000FF")))
record("not equal", g == GradientFill(degree=91, stop=("FF0000", "00FF00", "0000FF")))
ws2["B2"].fill = GradientFill(type=g.type, degree=g.degree, stop=g.stop)  # rebuilt from the read fields
wb2.save(OUT)
