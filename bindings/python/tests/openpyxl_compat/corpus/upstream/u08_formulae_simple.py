# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): simple_formulae, section "Using formulae".
# https://openpyxl.readthedocs.io/en/3.1.5/simple_formulae.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/simple_formulae.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "FORMULAE"  # ADR-0039 section 6/10: outside the M1 feature list, fails closed (M2 candidate)

from openpyxl import Workbook
wb = Workbook()
ws = wb.active
# add a simple formula
ws["A1"] = "=SUM(1, 1)"
wb.save(OUT)  # doc: wb.save("formula.xlsx")
from openpyxl.utils import FORMULAE
print("HEX2DEC" in FORMULAE)
