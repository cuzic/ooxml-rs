# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): rich_text, section "Rich Text assignment to cells".
# https://openpyxl.readthedocs.io/en/3.1.5/rich_text.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/rich_text.rst)
# Adapted: rich_string1 is built as in the section before; the workbook is saved to OUT and read back with
# rich_text=True and without; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from openpyxl import Workbook, load_workbook
from openpyxl.cell.rich_text import TextBlock, CellRichText
from openpyxl.cell.text import InlineFont
red = InlineFont(color='00FF0000')
rich_string1 = CellRichText(['When the color ', TextBlock(red, 'red'), ' is used, you can expect ', TextBlock(red, 'danger')])
rich_string1[3].text = "fun"

from openpyxl import Workbook
wb = Workbook()
ws = wb.active
ws['A1'] = rich_string1
ws['A2'] = 'Simple string'
wb.save(OUT)

plain = load_workbook(OUT).active
print([plain['A1'].value, plain['A2'].value])
rich = load_workbook(OUT, rich_text=True).active
print(type(rich['A1'].value).__name__, type(rich['A2'].value).__name__)
print([str(x) for x in rich['A1'].value], [x.font.color.rgb for x in rich['A1'].value if isinstance(x, TextBlock)])
