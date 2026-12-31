import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.formula import ArrayFormula

OUT = os.environ["OUT"]


def attempt(label, build, *args, **kw):
    wb = openpyxl.Workbook()
    ws = wb.active
    build(ws)
    try:
        ws.move_range(*args, **kw)
        record(label, "moved")
    except Exception as e:
        record(label, "refused" if type(e).__name__ == "RefusedError" else type(e).__name__)


def merge(ws):
    ws["A1"] = 1
    ws.merge_cells("B2:C3")


def array(ws):
    ws["A1"] = 1
    ws["B2"] = ArrayFormula("B2:B3", "=A1:A2")


def partial(ws):
    ws["A1"] = 1
    ws["E1"] = "=SUM(A1:C3)"


def implicit(ws):
    ws["A1"] = 1
    ws["E1"] = "=A1:A2"


def plain(ws):
    ws["B2"] = 1


def formula_up(ws):
    ws["B2"] = "=A1"


def formula_down(ws):
    ws["B2"] = "=A1048576"


# ADR-0041 D4, known differences: refusals that upstream accepts (merge, array, partial reference, implicit
# intersection, destination off the sheet); an overflow below or to the right writes an invalid cell upstream
attempt("merge", merge, "A1:B2", rows=2, cols=0)
attempt("array", array, "A1", rows=2, cols=3)
attempt("partial", partial, "A1:C1", rows=1, cols=0)
attempt("implicit", implicit, "A1", rows=0, cols=2)
attempt("off the sheet", plain, "B2", rows=-5, cols=0)
attempt("translate above", formula_up, "B2", rows=-1, cols=0, translate=True)
attempt("translate below", formula_down, "B2", rows=1, cols=0, translate=True)
wb = openpyxl.Workbook()
wb.save(OUT)
