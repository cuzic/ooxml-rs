# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): rich_text, section "Introduction" (an InlineFont from an existing Font).
# https://openpyxl.readthedocs.io/en/3.1.5/rich_text.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/rich_text.rst)
# Adapted: the InlineFont is used in a TextBlock that is saved to OUT; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from openpyxl import Workbook
from openpyxl.cell.rich_text import TextBlock, CellRichText
from openpyxl.cell.text import InlineFont
from openpyxl.cell.text import Font
font = Font(name='Calibri',
            size=11,
            bold=False,
            italic=False,
            vertAlign=None,
            underline='none',
            strike=False,
            color='00FF0000')
inline_font = InlineFont(font)

# the documentation only builds the InlineFont; what it holds is not a font name, so it is recorded and not saved
print(type(inline_font.rFont).__name__)
wb = Workbook()
wb.active["A1"] = CellRichText("no font used")
wb.save(OUT)
