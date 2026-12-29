# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): tutorial, section "Saving as a stream".
# https://openpyxl.readthedocs.io/en/3.1.5/tutorial.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/tutorial.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

from tempfile import NamedTemporaryFile
from openpyxl import Workbook
wb = Workbook()
with NamedTemporaryFile() as tmp:
        wb.save(tmp.name)
        tmp.seek(0)
        stream = tmp.read()
print(stream[:2])  # adapted: the doc keeps `stream`; record its zip magic
wb.save(OUT)
