import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "data_only workbook"

# upstream data_only is a load-time conversion: a formula written afterwards still reads back as a formula;
# ooxml-rs reads what the native read gives (cached value, none for a new formula).
wb = openpyxl.load_workbook(os.path.join(FIXDIR, "poi/70005-countifs.xlsx"), data_only=True)
ws = wb.worksheets[0]
ws["Z1"] = "=1+1"
record("Z1 value", ws["Z1"].value)
record("Z1 type", ws["Z1"].data_type)
openpyxl.Workbook().save(OUT)
