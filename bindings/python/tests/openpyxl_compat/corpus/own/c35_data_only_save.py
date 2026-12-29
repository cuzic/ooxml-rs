import os
import datetime as dt

import openpyxl
from compat_harness import record

OUT = os.environ["OUT"]
INPUTS = os.environ["INPUTS"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "data_only workbook"

# upstream turns formulas into their cached values on save; ooxml-rs keeps formulas, so M1 refuses the save.
wb = openpyxl.load_workbook(os.path.join(FIXDIR, "poi/70005-countifs.xlsx"), data_only=True)
wb.save(OUT)
