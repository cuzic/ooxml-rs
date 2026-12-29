# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): simple_formulae, section "Array Formulae".
# https://openpyxl.readthedocs.io/en/3.1.5/simple_formulae.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/simple_formulae.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "ArrayFormula"  # ADR-0039 (m3): writing ArrayFormula is refused

from openpyxl import Workbook
from openpyxl.worksheet.formula import ArrayFormula

wb = Workbook()
ws = wb.active
ws["E2"] = ArrayFormula("E2:E11", "=SUM(C2:C11*D2:D11)")
wb.save(OUT)  # adapted: the doc does not save
