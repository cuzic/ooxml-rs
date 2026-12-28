"""python -I dump.py <xlsx> <out.json>: read back with openpyxl 3.1.5 (both data_only modes)."""
import datetime as dt
import json
import sys
from decimal import Decimal

import openpyxl
from openpyxl.worksheet.worksheet import Worksheet


def norm(v):
    if v is None or isinstance(v, (bool, int, float, str)):
        return v
    if isinstance(v, Decimal):
        return float(v)
    if isinstance(v, (dt.datetime, dt.date, dt.time)):
        return {"$" + type(v).__name__: v.isoformat()}
    if isinstance(v, dt.timedelta):
        return {"$timedelta": v.total_seconds()}
    return {"$repr": repr(v)}


def dump(path, data_only):
    wb = openpyxl.load_workbook(path, data_only=data_only)
    out = {"sheets": wb.sheetnames, "active": wb.active.title, "names": sorted(f"{n}={d.attr_text}" for n, d in wb.defined_names.items())}
    for ws in wb.worksheets:
        if not isinstance(ws, Worksheet):
            continue
        cells = {}
        for (r, c), cell in sorted(ws._cells.items()):
            if cell.value is None:
                continue
            cells[cell.coordinate] = {"v": norm(cell.value), "dt": cell.data_type, "nf": cell.number_format}
            if cell.has_style and cell._style.fontId and cell.font.scheme is None:  # scripted fonts (no scheme), not the fixtures' own
                f = cell.font
                cells[cell.coordinate]["font"] = [f.name, f.sz, f.b, f.i, f.u, f.strike, f.color and (f.color.rgb if isinstance(f.color.rgb, str) else f"theme{f.color.theme}"),
                                                  f.family, f.scheme, f.vertAlign, f.charset]
        out[ws.title] = {
            "cells": cells,
            "merges": sorted(str(m) for m in ws.merged_cells.ranges),
            "widths": {k: d.width for k, d in sorted(ws.column_dimensions.items()) if d.width},
            "heights": {str(k): d.height for k, d in sorted(ws.row_dimensions.items()) if d.height},
            "freeze": ws.freeze_panes,
        }
    return out


json.dump({"formulas": dump(sys.argv[1], False), "cached": dump(sys.argv[1], True)}, open(sys.argv[2], "w"))
