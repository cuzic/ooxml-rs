# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): defined_names, section "Accessing Worksheet Definitions".
# https://openpyxl.readthedocs.io/en/3.1.5/defined_names.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/defined_names.rst)
# Adapted: saves to OUT; the documentation's workbook is built (and reloaded) here; print() is wrapped into record() by runner.py.
import io
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook, load_workbook
from openpyxl.workbook.defined_name import DefinedName

wb = Workbook()
ws = wb.active
ws["A1"] = 7
ws.defined_names["private_range"] = DefinedName("private_range", attr_text="Sheet!$A$1")
buf = io.BytesIO()
wb.save(buf)
wb = load_workbook(io.BytesIO(buf.getvalue()))  # adapted: the documentation opens an existing file

ws = wb["Sheet"]
defn = ws.defined_names["private_range"]
print(defn.attr_text, list(wb.defined_names))  # adapted: shows the name is not a global one
wb.save(OUT)  # adapted: the documentation does not save
