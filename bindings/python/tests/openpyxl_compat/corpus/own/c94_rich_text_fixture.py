import os

import openpyxl
from compat_harness import record
from openpyxl.cell.rich_text import CellRichText, TextBlock
from openpyxl.cell.text import InlineFont

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]

col = lambda c: c and f"{c.type}:{getattr(c, c.type)}"  # noqa: E731


def rt(v):
    if not isinstance(v, CellRichText):
        return ["plain", v]
    return ["rich", [x if isinstance(x, str) else [x.text, x.font.rFont, x.font.sz, x.font.b, x.font.i, x.font.u, x.font.vertAlign, col(x.font.color)] for x in v]]


path = os.path.join(INPUTS, "rich.xlsx")
for flag in (False, True):
    ws = openpyxl.load_workbook(path, rich_text=flag).active
    for ref in ("A1", "A2", "A3", "A4"):
        record(f"{ref} rich_text={flag}", (ws[ref].data_type, rt(ws[ref].value)))
    record(f"rows rich_text={flag}", [[str(v) for v in row] for row in ws.iter_rows(values_only=True)])
# rewrite one rich cell and keep the others: the rest of the table is untouched
wb = openpyxl.load_workbook(path, rich_text=True)
ws = wb.active
ws["A3"] = CellRichText(["edited ", TextBlock(InlineFont(b=True), "rich")])
record("A1 untouched", rt(ws["A1"].value))
wb.save(OUT)
ws2 = openpyxl.load_workbook(OUT, rich_text=True).active
for ref in ("A1", "A2", "A3", "A4"):
    record(f"{ref} saved", rt(ws2[ref].value))
