# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): defined_names, section "Creating a Global Definition".
# https://openpyxl.readthedocs.io/en/3.1.5/defined_names.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/defined_names.rst)
# Adapted: saves to OUT; the documentation's workbook is built (and reloaded) here; print() is wrapped into record() by runner.py.
import io
import os

OUT = os.environ["OUT"]

from openpyxl import Workbook
from openpyxl.workbook.defined_name import DefinedName
from openpyxl.utils import quote_sheetname, absolute_coordinate
wb = Workbook()
ws = wb.active
# make sure sheetnames and cell references are quoted correctly
ref = f"{quote_sheetname(ws.title)}!{absolute_coordinate('A1:A5')}"  # adapted: the documentation's string lacks the f prefix

defn = DefinedName("global_range", attr_text=ref)
wb.defined_names["global_range"] = defn

# key and `name` must be the same, the `.add()` method makes this easy
wb.defined_names.add(defn)  # adapted: the documentation passes the undefined `new_range`
wb.save(OUT)  # adapted: the documentation does not save
