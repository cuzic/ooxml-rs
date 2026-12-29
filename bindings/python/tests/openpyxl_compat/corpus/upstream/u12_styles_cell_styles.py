# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): styles, section "Cell Styles; Copying styles".
# https://openpyxl.readthedocs.io/en/3.1.5/styles.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/styles.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "Color"  # ADR-0039 C1b/C2: a Color object is refused

from openpyxl.styles import colors
from openpyxl.styles import Font, Color
from openpyxl import Workbook
wb = Workbook()
ws = wb.active

a1 = ws['A1']
d4 = ws['D4']
ft = Font(color="FF0000")
a1.font = ft
d4.font = ft

# a1.font.italic = True # is not allowed # doctest: +SKIP (error demonstration, not run)

# If you want to change the color of a Font, you need to reassign it::

a1.font = Font(color="FF0000", italic=True) # the change only affects A1

from copy import copy

ft1 = Font(name='Arial', size=14)
ft2 = copy(ft1)
ft2.name = "Tahoma"
print(ft1.name)
print(ft2.name)
print(ft2.size) # copied from the
wb.save(OUT)
