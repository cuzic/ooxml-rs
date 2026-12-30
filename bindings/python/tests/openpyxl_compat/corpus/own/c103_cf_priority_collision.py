import os

import openpyxl
from compat_harness import record
from openpyxl.formatting.rule import FormulaRule, Rule
from openpyxl.styles import PatternFill

OUT = os.environ["OUT"]

# ADR-0039 M3 CF: a user's explicit priority that is taken, and a rule whose computed number is taken by an earlier
# explicit one. Upstream writes the duplicate numbers; the native refuses them, so the layer takes the next free number.
wb = openpyxl.Workbook()
ws = wb.active
fill = PatternFill(start_color="FFC7CE", end_color="FFC7CE", fill_type="solid")
first = Rule(type="expression", formula=["A1>0"], priority=2)
ws.conditional_formatting.add("A1:A3", first)
same = Rule(type="expression", formula=["B1>0"], priority=2)  # taken by `first`
ws.conditional_formatting.add("B1:B3", same)
# the second add above made upstream's counter 2, so this rule's computed number is 3: taken by `same` in the layer
auto = FormulaRule(formula=["C1>0"], fill=fill)
ws.conditional_formatting.add("C1:C3", auto)
record("priorities", [first.priority, same.priority, auto.priority])
wb.save(OUT)
