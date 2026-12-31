# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): defined_names, section "Creating a Worksheet Definition".
# https://openpyxl.readthedocs.io/en/3.1.5/defined_names.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/defined_names.rst)
# Adapted: saves to OUT; the documentation's workbook is built (and reloaded) here; print() is wrapped into record() by runner.py.
import io
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
from openpyxl.workbook.defined_name import DefinedName
from openpyxl.utils import quote_sheetname, absolute_coordinate
wb = Workbook()  # adapted: the documentation continues from the previous section's workbook

# create a local named range (only valid for a specific sheet)
ws = wb["Sheet"]
ws.title = "My Sheet"
# make sure sheetnames  and cell referencesare quoted correctly
ref = f"{quote_sheetname(ws.title)}!{absolute_coordinate('A6')}"

defn = DefinedName("private_range", attr_text=ref)
ws.defined_names.add(defn)
print(ws.defined_names["private_range"].attr_text)
wb.save(OUT)  # adapted: the documentation does not save
