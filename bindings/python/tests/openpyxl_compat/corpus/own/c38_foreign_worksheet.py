import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]

a, b = openpyxl.Workbook(), openpyxl.Workbook()
a.active["A1"] = "from a"
b.active["A1"] = "from b"
for name, call in (("remove", b.remove), ("copy", b.copy_worksheet), ("index", b.index)):
    try:
        call(a["Sheet"])
        record(name, "accepted")
    except ValueError:
        record(name, "ValueError")
record("b", b["Sheet"]["A1"].value)
b.save(OUT)
