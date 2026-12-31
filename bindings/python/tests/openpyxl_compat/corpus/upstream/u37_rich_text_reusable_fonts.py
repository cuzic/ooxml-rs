# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): rich_text, section "Introduction" (InlineFont objects used later).
# https://openpyxl.readthedocs.io/en/3.1.5/rich_text.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/rich_text.rst)
# Adapted: the rich string is put in a cell and saved to OUT; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from openpyxl import Workbook
from openpyxl.cell.rich_text import TextBlock, CellRichText
from openpyxl.cell.text import InlineFont
big = InlineFont(sz="30.0")
medium = InlineFont(sz="20.0")
small = InlineFont(sz="10.0")
bold = InlineFont(b=True)
b = TextBlock
rich_string2 = CellRichText(
      b(big, 'M'),
      b(medium, 'i'),
      b(small, 'x'),
      b(medium, 'e'),
      b(big, 'd')
)

wb = Workbook()
ws = wb.active
ws["A1"] = rich_string2
print(str(ws["A1"].value))
print([x.font.sz for x in ws["A1"].value])
wb.save(OUT)
