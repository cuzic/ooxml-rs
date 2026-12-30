# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): defined_names, section "Dynamic Named Ranges".
# https://openpyxl.readthedocs.io/en/3.1.5/defined_names.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/defined_names.rst)
# Adapted: saves to OUT; the documentation's workbook is built (and reloaded) here; print() is wrapped into record() by runner.py.
import io
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook, load_workbook
from openpyxl.workbook.defined_name import DefinedName

wb = Workbook()  # adapted: builds the documentation's "Example.xlsx"
ws = wb.active
ws["A1"], ws["A2"] = 1, 2
wb.defined_names["TestArea"] = DefinedName("TestArea", attr_text="Sheet!$A$1:$A$2")
buf = io.BytesIO()
wb.save(buf)

wb = load_workbook(io.BytesIO(buf.getvalue()))
ws = wb.active
area = ws.defined_names["TestArea"] if "TestArea" in ws.defined_names else wb.defined_names["TestArea"]  # adapted: the name is global here, so the documentation's lookup would raise KeyError
ws.print_area = area.value          # value is the cell range the defined name currently covers
wb.save(OUT)  # adapted: the documentation does not save
