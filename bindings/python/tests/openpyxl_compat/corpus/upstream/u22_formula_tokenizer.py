# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): formula, section "Parsing Formulas".
# https://openpyxl.readthedocs.io/en/3.1.5/formula.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/formula.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "Tokenizer"  # ADR-0039 section 6/10: outside the M1 feature list, fails closed (M2 candidate)

from openpyxl.formula import Tokenizer
tok = Tokenizer("""=IF($A$1,"then True",MAX(DEFAULT_VAL,'Sheet 2'!B1))""")
print("\n".join("%12s%11s%9s" % (t.value, t.type, t.subtype) for t in tok.items))
import openpyxl
openpyxl.Workbook().save(OUT)  # adapted: the example saves nothing
