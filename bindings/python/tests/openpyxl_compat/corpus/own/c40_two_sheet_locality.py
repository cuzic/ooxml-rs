import os

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]
FIXTURE = "poi/57523.xlsx"  # two sheets; only the first is edited, the second part must stay byte-identical
TOUCHED_SHEETS = ["Node Master"]
wb = openpyxl.load_workbook(os.path.join(FIXDIR, FIXTURE))
ws = wb["Node Master"]
record("sheets", wb.sheetnames)
ws["AA1"] = "edited"
ws["AA2"] = 42
record("AA1", ws["AA1"].value)
wb.save(OUT)
