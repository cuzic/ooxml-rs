import os

import openpyxl
from compat_harness import record
from openpyxl.workbook.defined_name import DefinedName

OUT = os.environ["OUT"]

# ADR-0039 M3 DN: assignment replaces, add, del, membership, the dict errors
wb = openpyxl.Workbook()
ws = wb.active
wb.defined_names["a"] = DefinedName("a", attr_text="Sheet!$A$1", comment="first", hidden=True)
wb.defined_names.add(DefinedName("b", attr_text="Sheet!$B$2:$B$4"))
record("keys", list(wb.defined_names))
wb.defined_names["a"] = DefinedName("a", attr_text="Sheet!$A$2")  # replaces: no comment, not hidden
a = wb.defined_names["a"]
record("a", [a.name, a.attr_text, a.comment, a.hidden])
record("contains", ["a" in wb.defined_names, "zz" in wb.defined_names, len(wb.defined_names)])
del wb.defined_names["b"]
record("keys after del", list(wb.defined_names))
for label, f in [
    ("del missing", lambda: wb.defined_names.__delitem__("zz")),
    ("key mismatch", lambda: wb.defined_names.__setitem__("x", DefinedName("y", attr_text="1"))),
    ("not a DefinedName", lambda: wb.defined_names.__setitem__("x", "Sheet!$A$1")),
    ("get missing", lambda: wb.defined_names["zz"]),
]:
    try:
        f()
    except Exception as e:
        record(label, type(e).__name__)
record("pop", wb.defined_names.pop("a").attr_text)
record("empty", len(wb.defined_names))
wb.defined_names["kept"] = DefinedName("kept", attr_text="Sheet!$C$1", hidden=True, comment="note")
wb.save(OUT)
