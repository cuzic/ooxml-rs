import os

import openpyxl
from compat_harness import record
from openpyxl.formatting.rule import Rule
from openpyxl.styles import Font, PatternFill
from openpyxl.styles.differential import DifferentialStyle
from openpyxl.styles.numbers import NumberFormat

OUT = os.environ["OUT"]

# ADR-0039 M3 CF: Rule(type=...) with DifferentialStyle(font, fill, numFmt); an equal style is shared by two rules,
# the same range twice (one block per call), and the types the native writes from their own attributes
wb = openpyxl.Workbook()
ws = wb.active
style = DifferentialStyle(font=Font(italic=True, color="1F4E79"), fill=PatternFill(bgColor="DDEBF7"),
                          numFmt=NumberFormat(numFmtId=165, formatCode="0.0%"))
ws.conditional_formatting.add("A1:A10", Rule(type="top10", rank=3, dxf=style))
ws.conditional_formatting.add("B1:B10", Rule(type="top10", rank=20, percent=True, bottom=True, dxf=style))
ws.conditional_formatting.add("C1:C10", Rule(type="aboveAverage", aboveAverage=False, dxf=style))
ws.conditional_formatting.add("D1:D10", Rule(type="duplicateValues", dxf=style))
ws.conditional_formatting.add("E1:E10", Rule(type="uniqueValues", dxf=style))
ws.conditional_formatting.add("F1:F10", Rule(type="timePeriod", timePeriod="lastWeek", formula=["AND(F1>=TODAY()-7,F1<TODAY())"], dxf=style))
ws.conditional_formatting.add("G1:G10", Rule(type="beginsWith", operator="beginsWith", text="x", formula=['LEFT(G1,LEN("x"))="x"'], dxf=style))
ws.conditional_formatting.add("H1:H10", Rule(type="containsBlanks", formula=["LEN(TRIM(H1))=0"], dxf=style))
ws.conditional_formatting.add("A1:A10", Rule(type="expression", formula=["A1>1"], dxf=style))
record("A rules", [r.type for r in ws.conditional_formatting["A1:A10"]])
wb.save(OUT)
