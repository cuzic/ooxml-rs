import os

import openpyxl
from compat_harness import record
from openpyxl.cell.rich_text import CellRichText, TextBlock
from openpyxl.cell.text import InlineFont
from openpyxl.styles.colors import Color

OUT = os.environ["OUT"]


def rt(v):
    """A rich value as plain data: what each run says (the fields the native can write)."""
    if not isinstance(v, CellRichText):
        return ["plain", v]
    col = lambda c: c and f"{c.type}:{getattr(c, c.type)}"  # noqa: E731
    return ["rich", [x if isinstance(x, str) else [x.text, x.font.rFont, x.font.sz, x.font.b, x.font.i, x.font.strike, x.font.u,
                                                  x.font.vertAlign, col(x.font.color), x.font.family, x.font.charset, x.font.scheme,
                                                  x.font.condense, x.font.extend] for x in v]]


wb = openpyxl.Workbook()
ws = wb.active
ws["A1"] = CellRichText([TextBlock(InlineFont(b=True), "a"), "b"])
ws["A2"] = CellRichText(["x ", TextBlock(InlineFont(rFont="Arial", sz=14, i=True, u="double", color=Color(rgb="FFFF0000")), "styled"), " y"])
ws["A3"] = CellRichText(TextBlock(InlineFont(vertAlign="superscript", family=2, charset=1, scheme="minor", condense=True, extend=True, strike=True), "sup"))
ws["A4"] = CellRichText(["only plain"])
ws["A5"] = CellRichText([TextBlock(InlineFont(), "empty font"), TextBlock(InlineFont(b=False, i=False), "false b and i")])
ws["A6"] = "not rich"
for ref in ("A1", "A2", "A3", "A4", "A5", "A6"):
    c = ws[ref]
    record(ref + " in session", (c.data_type, str(c.value), rt(c.value)))
wb.save(OUT)
for flag in (False, True):
    ws2 = openpyxl.load_workbook(OUT, rich_text=flag).active
    for ref in ("A1", "A2", "A3", "A4", "A5", "A6"):
        c = ws2[ref]
        record(f"{ref} reloaded rich_text={flag}", (c.data_type, str(c.value), rt(c.value)))
    record(f"values_only rich_text={flag}", [[str(v) for v in row] for row in ws2.iter_rows(values_only=True)])
