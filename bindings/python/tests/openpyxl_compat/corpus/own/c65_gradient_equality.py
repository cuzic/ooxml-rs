import io
import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


from copy import copy

from openpyxl.styles import GradientFill

a = GradientFill(stop=("000000", "FFFFFF"))
b = GradientFill(type="linear", degree=0, stop=("000000", "FFFFFF"))
record("eq", a == b)
record("hash", hash(a) == hash(b))
record("positions", [s.position for s in GradientFill(stop=("000000", "FFFFFF", "FF0000", "00FF00")).stop])
record("copy", copy(a) == a)
for bad in (lambda: GradientFill(type="radial"), lambda: GradientFill(stop=("000000", "FFFFFF", "FF0000"), degree="x")):
    try:
        bad()
    except Exception as e:
        record("bad", type(e).__name__)
wb = openpyxl.Workbook()
wb.active["A1"].fill = a
wb.save(OUT)
