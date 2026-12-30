import os

import openpyxl
from compat_harness import record
from openpyxl.styles import Alignment, Border, Color, Font, NamedStyle, PatternFill, Protection, Side

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]


def attempt(label, f):
    try:
        f()
        record(label, "ok")
    except Exception as e:
        record(label, (type(e).__name__, str(e)))


wb = openpyxl.Workbook()
ws = wb.active
wb.add_named_style(NamedStyle(name="x"))
attempt("duplicate", lambda: wb.add_named_style(NamedStyle(name="x")))
attempt("duplicate Normal", lambda: wb.add_named_style(NamedStyle(name="Normal")))
attempt("not a NamedStyle", lambda: wb.add_named_style("x"))


def unknown():
    ws["A1"].style = "no such style"


attempt("unknown name", unknown)
record("names", wb.named_styles)
record("A1", ws["A1"].style)
ws["A1"] = 1
wb.save(OUT)
