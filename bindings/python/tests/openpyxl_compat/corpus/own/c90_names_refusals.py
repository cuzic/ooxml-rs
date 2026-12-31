import os

import openpyxl
from compat_harness import record
from openpyxl.workbook.defined_name import DefinedName

OUT = os.environ["OUT"]

# ADR-0039 M3 DN: what the layer refuses that upstream writes (each is a known difference), and what both refuse
wb = openpyxl.Workbook()
ws = wb.active
tries = [
    ("builtin", lambda: wb.defined_names.add(DefinedName("_xlnm.Print_Area", attr_text="Sheet!$A$1"))),
    ("invalid name", lambda: wb.defined_names.add(DefinedName("1bad", attr_text="Sheet!$A$1"))),
    ("description", lambda: wb.defined_names.add(DefinedName("d", attr_text="1", description="x"))),
    ("no attr_text", lambda: wb.defined_names.add(DefinedName("t"))),
    ("name type", lambda: DefinedName(5, attr_text="1")),
]
for label, f in tries:
    try:
        f()
        record(label, "written")
    except Exception as e:
        record(label, "refused")
wb.defined_names["Mixed"] = DefinedName("Mixed", attr_text="Sheet!$A$1")
try:
    wb.defined_names["mixed"] = DefinedName("mixed", attr_text="Sheet!$A$2")
    record("case-only", "written")
except Exception:
    record("case-only", "refused")
wb.save(OUT)
