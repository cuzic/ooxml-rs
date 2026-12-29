# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): usage, section "Example: Creating a simple spreadsheet (data and header font)".
# https://openpyxl.readthedocs.io/en/3.1.5/usage.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/usage.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]

# Adapted: the bar-chart half of the example (openpyxl.chart) is outside M1 and is not run;
# the saved file is the workbook before add_chart.
from openpyxl import Workbook

wb = Workbook()
ws = wb.active
treeData = [["Type", "Leaf Color", "Height"], ["Maple", "Red", 549], ["Oak", "Green", 783], ["Pine", "Green", 1204]]
for row in treeData:
    ws.append(row)
from openpyxl.styles import Font

ft = Font(bold=True)
for row in ws["A1:C1"]:
    for cell in row:
        cell.font = ft
wb.save(OUT)  # doc: wb.save("TreeData.xlsx")
