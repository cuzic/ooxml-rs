# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): styles, section "Colours" (indexed and theme colours).
# https://openpyxl.readthedocs.io/en/3.1.5/styles.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/styles.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

KNOWN_UNSUPPORTED = "Color"  # ADR-0039 C2: a Color object is refused
from openpyxl.styles.colors import Color
c = Color(indexed=32)
c = Color(theme=6, tint=0.5)
import openpyxl
openpyxl.Workbook().save(OUT)  # adapted: the example saves nothing
