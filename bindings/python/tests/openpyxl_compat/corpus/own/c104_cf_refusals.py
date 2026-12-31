import os

import openpyxl
from compat_harness import record
from openpyxl.formatting.rule import CellIsRule, FormulaRule, Rule
from openpyxl.styles import Alignment, Font
from openpyxl.styles.differential import DifferentialStyle

OUT = os.environ["OUT"]

# ADR-0039 M3 CF: what the layer refuses that upstream writes (each is a known difference); the sheet keeps only the good rule
wb = openpyxl.Workbook()
ws = wb.active
Other = wb.create_sheet("Other")
ws.conditional_formatting.add("A1:A3", CellIsRule(operator="greaterThan", formula=["1"], font=Font(bold=True)))
tries = [
    ("other sheet", lambda: ws.conditional_formatting.add("B1:B3", CellIsRule(operator="equal", formula=["Other!$A$1"]))),
    ("alignment", lambda: ws.conditional_formatting.add("C1:C3", Rule(type="expression", formula=["C1>0"],
                                                                      dxf=DifferentialStyle(alignment=Alignment(wrapText=True))))),
    ("bad range", lambda: ws.conditional_formatting.add("not a range", FormulaRule(formula=["1"]))),
    ("not a rule", lambda: ws.conditional_formatting.add("D1:D3", "rule")),
]
for label, f in tries:
    try:
        f()
        record(label, "written")
    except Exception:
        record(label, "refused")
record("rules", [str(cf.sqref) for cf in ws.conditional_formatting])
wb.save(OUT)
