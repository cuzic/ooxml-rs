# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): styles, section "Creating a Named Style".
# https://openpyxl.readthedocs.io/en/3.1.5/styles.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/styles.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "NamedStyle"  # ADR-0039 section 6/10: outside the M1 feature list, fails closed (M2 candidate)

from openpyxl import Workbook
from openpyxl.styles import NamedStyle, Font, Border, Side
wb = Workbook()
ws = wb.active
highlight = NamedStyle(name="highlight")
highlight.font = Font(bold=True, size=20)
bd = Side(style='thick', color="000000")
highlight.border = Border(left=bd, top=bd, right=bd, bottom=bd)

wb.add_named_style(highlight)

ws['A1'].style = highlight

ws['D5'].style = 'highlight'
wb.save(OUT)
