import io
import os

import openpyxl
from compat_harness import record
from openpyxl.worksheet.datavalidation import DataValidation

OUT = os.environ["OUT"]

# ADR-0039 M3 DV: validations of several kinds, written, saved, reloaded and read through ws.data_validations
wb = openpyxl.Workbook()
ws = wb.active
dvs = [
    DataValidation(type="list", formula1='"a,b,c"', allow_blank=True, showDropDown=True, sqref="A1:A9"),
    DataValidation(type="whole", operator="notBetween", formula1="1", formula2="9", showErrorMessage=True,
                   errorStyle="warning", errorTitle="et", error="em", sqref="B1 B3:B5"),
    DataValidation(type="decimal", operator="greaterThanOrEqual", formula1=0.5, showInputMessage=True,
                   promptTitle="pt", prompt="pm", sqref="C1"),
    DataValidation(type="custom", formula1="LEN(D1)>2", showErrorMessage=True, errorStyle="information", error="x", sqref="D1:D3"),
    DataValidation(type="date", operator="between", formula1="1", formula2="40000", sqref="E1"),
    DataValidation(type="list", formula1="$A$1:$A$3", sqref="F1"),
]
for dv in dvs:
    ws.add_data_validation(dv)
buf = io.BytesIO()
wb.save(buf)
back = openpyxl.load_workbook(io.BytesIO(buf.getvalue()))
for dv in sorted(back.active.data_validations.dataValidation, key=lambda d: str(d.sqref)):
    record(str(dv.sqref), [dv.type, dv.formula1, dv.formula2, bool(dv.allowBlank), bool(dv.showDropDown),
                           bool(dv.showInputMessage), bool(dv.showErrorMessage), dv.errorTitle, dv.error,
                           dv.promptTitle, dv.prompt])
record("count", len(back.active.data_validations.dataValidation))
record("in", ["B4" in dvs[1], "B2" in dvs[1], "A5" in dvs[0]])
back.save(OUT)
