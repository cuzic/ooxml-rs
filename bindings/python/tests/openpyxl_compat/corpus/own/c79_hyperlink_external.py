import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.hyperlink import Hyperlink

OUT = os.environ["OUT"]

# ADR-0039 M3 H: a str is an external target; Hyperlink carries tooltip and display; an empty cell takes the target as value
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = "keep me"
ws["A1"].hyperlink = "https://example.com/a"
ws["A2"].hyperlink = "https://example.com/b"
ws["A3"].hyperlink = Hyperlink(ref="", target="https://example.com/c", tooltip="tip", display="shown")
record("A2 value", ws["A2"].value)
record("A3 ref after assign", ws["A3"].hyperlink.ref)
wb.save(OUT)
wb2 = openpyxl.load_workbook(OUT)
ws2 = wb2.active
for a in ("A1", "A2", "A3", "A4"):
    h = ws2[a].hyperlink
    record(a, None if h is None else (h.ref, h.target, h.location, h.tooltip, h.display))
    record(a + " value", ws2[a].value)
