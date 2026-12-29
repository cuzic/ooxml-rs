import os

import openpyxl
from compat_harness import record

INPUTS = os.environ["INPUTS"]
OUT = os.environ["OUT"]

# ADR-0039 A-read: data_only reads the cached values, never an ArrayFormula
wb = openpyxl.load_workbook(os.path.join(INPUTS, "array.xlsx"), data_only=True)
ws = wb.active
record("B1", ws["B1"].value)
record("B2", ws["B2"].value)
openpyxl.Workbook().save(OUT)  # data_only workbooks cannot be saved here
