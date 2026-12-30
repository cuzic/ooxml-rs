import os

import openpyxl
from compat_harness import record
from openpyxl.formatting.rule import CellIsRule, ColorScaleRule, DataBarRule, FormulaRule, IconSetRule
from openpyxl.styles import Border, Font, PatternFill, Side

OUT = os.environ["OUT"]

# ADR-0039 M3 CF: every factory on its own range; the priority each rule gets and what the sheet reads back
wb = openpyxl.Workbook()
ws = wb.active
red = PatternFill(start_color="EE1111", end_color="EE1111", fill_type="solid")
rules = [
    ("A1:A10", CellIsRule(operator=">", formula=["5"], font=Font(bold=True, color="9C0006"), fill=red)),
    ("B1:B10", CellIsRule(operator="between", formula=["1", "9"], stopIfTrue=True,
                          border=Border(left=Side(style="thin", color="FF0000"), bottom=Side(style="thin", color="FF0000")))),
    ("C1:C10", FormulaRule(formula=["MOD(ROW(),2)=0"], fill=red)),
    ("D1:D10", ColorScaleRule(start_type="min", start_color="AA0000", end_type="max", end_color="00AA00")),
    ("E1:E10", ColorScaleRule(start_type="percentile", start_value=10, start_color="AA0000", mid_type="num", mid_value=50,
                              mid_color="0000AA", end_type="percentile", end_value=90, end_color="00AA00")),
    ("F1:F10", IconSetRule("4Arrows", "percent", [0, 25, 50, 75])),
    ("G1:G10", DataBarRule(start_type="min", end_type="max", color="638EC6", minLength=5, maxLength=95)),
]
for rng, rule in rules:
    ws.conditional_formatting.add(rng, rule)
    record(rng, rule.priority)
record("ranges", [str(cf.sqref) for cf in ws.conditional_formatting])
record("types", [[r.type for r in cf.rules] for cf in ws.conditional_formatting])
record("priorities", [[r.priority for r in cf.rules] for cf in ws.conditional_formatting])
wb.save(OUT)
