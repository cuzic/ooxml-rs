import os
from copy import copy

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


# ADR-0039 M2 C/V: styles of a real file (theme colours, family, scheme, charset) copied to other cells, and a changed copy
FIXTURE = "poi/57523.xlsx"
TOUCHED_SHEETS = ["Attribute Master"]
wb = openpyxl.load_workbook(os.path.join(FIXDIR, FIXTURE))
ws = wb["Attribute Master"]
for src, dst in (("B1", "A9"), ("A2", "B9"), ("C1", "C9")):
    for group in ("font", "fill", "border"):
        setattr(ws[dst], group, copy(getattr(ws[src], group)))
ft = copy(ws["B1"].font)
ft.name = "Tahoma"  # a value not attached to a cell is mutable
ws["D9"].font = ft
for ref in ("A9", "B9", "C9", "D9"):
    for group in ("font", "fill", "border"):
        record(f"{ref} {group}", getattr(ws[ref], group))
wb.save(OUT)
