# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): formula, section "Translating formulae from one location to another".
# https://openpyxl.readthedocs.io/en/3.1.5/formula.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/formula.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "Translator"  # ADR-0039 section 6/10: outside the M1 feature list, fails closed (M2 candidate)

# Adapted: `ws` is a new worksheet with B2:E7 filled (the doc assumes it).
import openpyxl
wb = openpyxl.Workbook()
ws = wb.active
for r in range(2, 8):
    for c in range(2, 6):
        ws.cell(r, c, r * c)
from openpyxl.formula.translate import Translator
ws['F2'] = "=SUM(B2:E2)"
# move the formula one colum to the right
ws['G2'] = Translator("=SUM(B2:E2)", origin="F2").translate_formula("G2")
print(ws['G2'].value)
wb.save(OUT)
