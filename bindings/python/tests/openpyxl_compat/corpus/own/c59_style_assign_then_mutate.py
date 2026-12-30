import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Font

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


# ADR-0039 § 10: upstream's cell holds the assigned object, so a later change to it reaches the cell; ooxml-rs snapshots
wb = openpyxl.Workbook()
ws = wb.active
ft = Font(name="Arial", size=10)
ws["A1"].font = ft
ft.name = "Tahoma"
record("A1 font name", ws["A1"].font.name)
wb.save(OUT)
