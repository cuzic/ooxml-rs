# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): tutorial, section "Saving to a file (template)".
# https://openpyxl.readthedocs.io/en/3.1.5/tutorial.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/tutorial.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

# Adapted: 'document.xlsx' -> a fixture; saved to OUT (the extension is not forced, see the doc).
FIXTURE = "poi/70005-countifs.xlsx"
TOUCHED_SHEETS = []
from openpyxl import load_workbook
wb = load_workbook(os.path.join(FIXDIR, FIXTURE))
wb.template = True
wb.save(OUT)  # doc: wb.save('document_template.xltx')
