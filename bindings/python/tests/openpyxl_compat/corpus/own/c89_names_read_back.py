import os

import openpyxl
from compat_harness import record
from openpyxl.workbook.defined_name import DefinedName

OUT = os.environ["OUT"]

# ADR-0039 M3 DN: names read back from a saved file, destinations, reserved and external flags
import io

wb = openpyxl.Workbook()
ws = wb.active
ws.title = "My Sheet"
wb.defined_names["multi"] = DefinedName("multi", attr_text="'My Sheet'!$A$1:$B$2,'My Sheet'!$D$4")
wb.defined_names["const"] = DefinedName("const", attr_text="42")
wb.defined_names["hid"] = DefinedName("hid", attr_text="'My Sheet'!$A$1", hidden=True, comment="why")
ws.defined_names["loc"] = DefinedName("loc", attr_text="'My Sheet'!$C$3")
buf = io.BytesIO()
wb.save(buf)
back = openpyxl.load_workbook(io.BytesIO(buf.getvalue()))
for n, d in sorted(back.defined_names.items()):
    record(n, [d.attr_text, d.value, d.comment, d.hidden, d.localSheetId, d.type, list(d.destinations), d.is_reserved, d.is_external])
loc = back["My Sheet"].defined_names["loc"]
record("loc", [loc.attr_text, loc.localSheetId, list(loc.destinations)])
d = DefinedName("x", attr_text="[1]Sheet1!$A$1")
record("external", [d.is_external, d.is_reserved, DefinedName("_xlnm.Print_Area", attr_text="S!$A$1").is_reserved])
back.save(OUT)
