import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.formula import ArrayFormula

OUT = os.environ["OUT"]

# ADR-0039 A-write: the anchor must be the ref's first cell; ooxml-rs refuses (upstream writes it as it is)
wb = openpyxl.Workbook()
ws = wb.active
try:
    ws["E3"] = ArrayFormula("E2:E11", "=SUM(C2:C11)")
except Exception as e:
    record("write", type(e).__name__)
wb.save(OUT)
