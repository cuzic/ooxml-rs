# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): rich_text, section "Whitespace" and "Editing Rich Text".
# https://openpyxl.readthedocs.io/en/3.1.5/rich_text.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/rich_text.rst)
# Adapted: the strings are put in cells and saved to OUT; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from openpyxl import Workbook
from openpyxl.cell.rich_text import TextBlock, CellRichText
from openpyxl.cell.text import InlineFont
red = InlineFont(color='00FF0000')
rich_string1 = CellRichText(['When the color ', TextBlock(red, 'red'), ' is used, you can expect ', TextBlock(red, 'danger')])

t = CellRichText()
t.append('xx')
t.append(TextBlock(red, "red"))

print(str(t))

l = rich_string1.as_list()
print(l)
print(l.index("danger"))
rich_string1[3].text = "fun"
print(str(rich_string1))

wb = Workbook()
ws = wb.active
ws["A1"] = rich_string1
ws["A2"] = t
wb.save(OUT)
