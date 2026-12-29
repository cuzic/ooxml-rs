import os

import openpyxl
from compat_harness import record

INPUTS = os.environ["INPUTS"]
OUT = os.environ["OUT"]

# ADR-0039 A-read: an array formula reads as ArrayFormula(ref, "=text")
wb = openpyxl.load_workbook(os.path.join(INPUTS, "array.xlsx"))
ws = wb.active
v = ws["B1"].value
record("type", type(v).__name__)
record("ref", v.ref)
record("text", v.text)
record("data_type", ws["B1"].data_type)
record("plain formula", ws["C1"].value)
wb.save(OUT)
