# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): styles, section "Edit Page Setup".
# https://openpyxl.readthedocs.io/en/3.1.5/styles.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/styles.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "ORIENTATION_LANDSCAPE"  # ADR-0039 section 6/10: outside the M1 feature list, fails closed (M2 candidate)

from openpyxl.workbook import Workbook

wb = Workbook()
ws = wb.active

ws.page_setup.orientation = ws.ORIENTATION_LANDSCAPE
ws.page_setup.paperSize = ws.PAPERSIZE_TABLOID
ws.page_setup.fitToHeight = 0
ws.page_setup.fitToWidth = 1
wb.save(OUT)
