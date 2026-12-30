import os

import openpyxl
from compat_harness import record
from openpyxl.workbook.defined_name import DefinedName

OUT = os.environ["OUT"]

# ADR-0039 M3 DN: sheet scope, the same name in both scopes, scope following move_sheet, deleted sheet
wb = openpyxl.Workbook()
one = wb.active
two = wb.create_sheet("Two")
three = wb.create_sheet("Three")
wb.defined_names["n"] = DefinedName("n", attr_text="Sheet!$A$1")
two.defined_names["n"] = DefinedName("n", attr_text="Two!$A$1")
three.defined_names.add(DefinedName("only3", attr_text="Three!$B$2", comment="c"))
record("global", list(wb.defined_names))
record("two", list(two.defined_names))
record("one", list(one.defined_names))
record("n of two", two.defined_names["n"].attr_text)
wb.move_sheet("Three", offset=-2)
record("order", wb.sheetnames)
record("three still", [three.defined_names["only3"].attr_text, three.defined_names["only3"].comment])
del two.defined_names["n"]
record("global n kept", wb.defined_names["n"].attr_text)
wb.remove(one)
record("after remove", [list(wb.defined_names), list(three.defined_names)])
wb.save(OUT)
