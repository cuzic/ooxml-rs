import io
import os

import openpyxl
from compat_harness import record
from openpyxl.formatting.rule import CellIsRule, FormulaRule, Rule
from openpyxl.styles import PatternFill

OUT = os.environ["OUT"]

# ADR-0039 M3 CF: the priority of a rule added after others, after a reload (loaded rules count), and with a free explicit number
wb = openpyxl.Workbook()
ws = wb.active
fill = PatternFill(start_color="FFC7CE", end_color="FFC7CE", fill_type="solid")
for i in range(3):
    ws.conditional_formatting.add(f"A{i + 1}", CellIsRule(operator="equal", formula=[str(i)], fill=fill))
buf = io.BytesIO()
wb.save(buf)
wb = openpyxl.load_workbook(io.BytesIO(buf.getvalue()))
ws = wb.active
record("loaded", [[r.priority for r in cf.rules] for cf in ws.conditional_formatting])
late = FormulaRule(formula=["A1>0"], fill=fill)
ws.conditional_formatting.add("B1:B3", late)
record("after load", late.priority)
explicit = Rule(type="expression", formula=["B1>0"], priority=50)
ws.conditional_formatting.add("C1:C3", explicit)
record("explicit", explicit.priority)
nxt = FormulaRule(formula=["C1>0"], fill=fill)
ws.conditional_formatting.add("D1:D3", nxt)
record("next", nxt.priority)
wb.save(OUT)
