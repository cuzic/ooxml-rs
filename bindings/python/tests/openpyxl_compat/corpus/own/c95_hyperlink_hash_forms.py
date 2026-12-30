import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]

# ADR-0039 M3 H: "#Sheet2!A1" jumps inside the workbook; a URL with a fragment reads back with the fragment (known differences)
wb = openpyxl.Workbook()
ws = wb.active
wb.create_sheet("Sheet2")
ws["A1"].hyperlink = "#Sheet2!A1"
ws["A2"].hyperlink = "https://example.com/p#sec"
ws["B1"] = "=A1*2"
ws["B1"].hyperlink = "https://example.com/f"
record("B1 value", ws["B1"].value)
wb.save(OUT)
ws2 = openpyxl.load_workbook(OUT).active
for a in ("A1", "A2", "B1"):
    h = ws2[a].hyperlink
    record(a, (h.target, h.location))
