import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.hyperlink import Hyperlink

OUT = os.environ["OUT"]

# ADR-0039 M3 H: an internal link has a location and no target
wb = openpyxl.Workbook()
ws = wb.active
wb.create_sheet("Other")
ws["B2"].hyperlink = Hyperlink(ref="", location="Other!A1", tooltip="go", display="Other")
ws["B3"] = "text stays"
ws["B3"].hyperlink = Hyperlink(ref="", location="'Other'!B2")
wb.save(OUT)
ws2 = openpyxl.load_workbook(OUT).active
for a in ("B2", "B3"):
    h = ws2[a].hyperlink
    record(a, (h.ref, h.target, h.location, h.tooltip, h.display))
    record(a + " value", ws2[a].value)
