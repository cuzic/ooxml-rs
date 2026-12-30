# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): defined_names, section "Accessing Global Definitions".
# https://openpyxl.readthedocs.io/en/3.1.5/defined_names.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/defined_names.rst)
# Adapted: saves to OUT; the documentation's workbook is built (and reloaded) here; print() is wrapped into record() by runner.py.
import io
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook, load_workbook
from openpyxl.workbook.defined_name import DefinedName

wb = Workbook()
ws = wb.active
ws["A1"], ws["A2"], ws["A3"] = 1, 2, 3
wb.defined_names["my_range"] = DefinedName("my_range", attr_text="Sheet!$A$1:$A$3")
buf = io.BytesIO()
wb.save(buf)
wb = load_workbook(io.BytesIO(buf.getvalue()))  # adapted: the documentation opens an existing file

defn = wb.defined_names["my_range"]
# the destinations attribute contains a list of ranges in the definitions
dests = defn.destinations # returns a generator of (worksheet title, cell range) tuples

cells = []
for title, coord in dests:
    ws = wb[title]
    cells.append(ws[coord])
print([[c.value for c in row] for row in cells[0]])  # adapted: the documentation only collects the cells
wb.save(OUT)  # adapted: the documentation does not save
