import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]

# ADR-0039 M3 H: assignment replaces; None removes; None without a link is a no-op
wb = openpyxl.Workbook()
ws = wb.active
ws["A1"].hyperlink = "https://example.com/one"
ws["A1"].hyperlink = "https://example.com/two"
ws["A2"].hyperlink = "https://example.com/gone"
ws["A2"].hyperlink = None
ws["A3"].hyperlink = None
record("A3", ws["A3"].hyperlink)
wb.save(OUT)
ws2 = openpyxl.load_workbook(OUT).active
record("links", [(a, ws2[a].hyperlink and ws2[a].hyperlink.target) for a in ("A1", "A2", "A3", "A4")])
record("A1", ws2["A1"].hyperlink.target)
record("A2", ws2["A2"].hyperlink)
