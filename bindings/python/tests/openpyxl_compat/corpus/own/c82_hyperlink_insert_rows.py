import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]

# ADR-0039 M3 H, known difference: the native moves a link with its cell on insert_rows;
# upstream leaves the link's ref where it was assigned (§ 10)
wb = openpyxl.Workbook()
ws = wb.active
ws["A2"] = "x"
ws["A2"].hyperlink = "https://example.com/moved"
ws.insert_rows(1)
wb.save(OUT)
ws2 = openpyxl.load_workbook(OUT).active
record("links", [(a, ws2[a].hyperlink and ws2[a].hyperlink.target) for a in ("A1", "A2", "A3", "A4")])
