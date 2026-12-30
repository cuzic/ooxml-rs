# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): rich_text, section "Introduction" (CellRichText, TextBlock, InlineFont).
# https://openpyxl.readthedocs.io/en/3.1.5/rich_text.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/rich_text.rst)
# Adapted: the objects are put in cells and saved to OUT; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from openpyxl import Workbook
from openpyxl.cell.text import InlineFont
from openpyxl.cell.rich_text import TextBlock, CellRichText
rich_string1 = CellRichText(
   'This is a test ',
   TextBlock(InlineFont(b=True), 'xxx'),
  'yyy'
)

inline_font = InlineFont(rFont='Calibri', # Font name
                         sz=22,           # in 1/144 in. (1/2 point) units, must be integer
                         charset=None,    # character set (0 to 255), less required with UTF-8
                         family=None,     # Font family
                         b=True,          # Bold (True/False)
                         i=None,          # Italics (True/False)
                         strike=None,     # strikethrough
                         outline=None,
                         shadow=None,
                         condense=None,
                         extend=None,
                         color=None,
                         u=None,
                         vertAlign=None,
                         scheme=None,
                         )

wb = Workbook()
ws = wb.active
ws["A1"] = rich_string1
ws["A2"] = CellRichText(TextBlock(inline_font, "Calibri 22 bold"))
print(str(ws["A1"].value))
print(ws["A2"].value.as_list())
wb.save(OUT)
