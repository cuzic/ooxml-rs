"""python -I dump.py <xlsx> <out.json>: read back with openpyxl 3.1.5 (both data_only modes)."""
import datetime as dt
import json
import posixpath  # ADR-0039 M3 CM
import re
import sys
import zipfile
import xml.etree.ElementTree as ET
from decimal import Decimal

import openpyxl
from openpyxl.utils import get_column_letter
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
    if type(v).__name__ == "ArrayFormula":  # ADR-0039 A-read: the default repr holds an address
        return {"$ArrayFormula": [v.ref, v.text]}
    return {"$repr": repr(v)}


# ADR-0039 M3 CM: upstream loses a note's box size on load, so read it from the legacy drawing itself
def boxes(path):
    out = {}
    try:
        with zipfile.ZipFile(path) as z:
            rel = lambda x: {r.get("Id"): r.get("Target") for r in ET.fromstring(z.read(x))}  # noqa: E731
            r_ns = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}id"
            targets = rel("xl/_rels/workbook.xml.rels")
            for s in ET.fromstring(z.read("xl/workbook.xml")).iter("{http://schemas.openxmlformats.org/spreadsheetml/2006/main}sheet"):
                part = "xl/" + targets[s.get(r_ns)].lstrip("/").removeprefix("xl/")
                relpart = part.replace("worksheets/", "worksheets/_rels/") + ".rels"
                if relpart not in z.namelist():
                    continue
                for r in ET.fromstring(z.read(relpart)):
                    if r.get("Type", "").endswith("/vmlDrawing"):
                        t = r.get("Target")
                        vml = z.read(t.lstrip("/") if t.startswith("/") else posixpath.normpath(posixpath.join(posixpath.dirname(part), t))).decode("utf-8", "replace")
                        for shape in (m.group(0) for m in re.finditer(r"<(\w+):shape\b.*?</\1:shape>", vml, re.S)):
                            st, row, col = (re.search(x, shape) for x in (r"""style=["']([^"']*)["']""", r"<\w+:Row>(\d+)</\w+:Row>", r"<\w+:Column>(\d+)</\w+:Column>"))
                            wh = [re.search(rf"(?<![\w-]){k}:\s*([\d.]+)(px|pt)", st.group(1)) if st else None for k in ("width", "height")]
                            if row and col and all(wh):
                                px = [round(float(m.group(1)) * (4 / 3 if m.group(2) == "pt" else 1)) for m in wh]
                                out.setdefault(s.get("name"), {})[f"{get_column_letter(int(col.group(1)) + 1)}{int(row.group(1)) + 1}"] = px
    except (KeyError, ET.ParseError):
        pass
    return out


BOXES = len(sys.argv) > 3 and sys.argv[3] == "boxes"  # a case sets BOXES = True; fixtures with Excel notes differ otherwise


# ADR-0039 M3 CF: the rules of a sheet as plain values. Attributes whose absence means a default are normalised
# (showValue true, stopIfTrue/percent/bottom/reverse false): upstream writes some explicitly, the native does not.
def cf_dump(ws):
    col = lambda c: c and f"{c.type}:{getattr(c, c.type)}"  # noqa: E731
    side = lambda s: s and s.style and [s.style, col(s.color)]  # noqa: E731
    num = lambda v: float(v) if v is not None and not isinstance(v, str) else v  # noqa: E731
    cfvo = lambda xs: [[x.type, num(x.val)] for x in xs]  # noqa: E731

    def dxf(d):
        if d is None:
            return None
        f, fl, bd = d.font, d.fill, d.border
        return [  # font, fill, border, number format code (a list: known-differences.toml cannot pin a dict)
            f and [f.name, f.sz, bool(f.b), bool(f.i), f.u, bool(f.strike), col(f.color)],
            fl and [fl.fill_type, col(fl.fgColor), col(fl.bgColor)],
            bd and [side(bd.left), side(bd.right), side(bd.top), side(bd.bottom)],
            d.numFmt and d.numFmt.formatCode,
        ]

    def rule(r):
        out = [r.type, r.priority, r.operator, list(r.formula), bool(r.stopIfTrue), r.text, r.timePeriod, r.rank, bool(r.percent),
               bool(r.bottom), r.aboveAverage is not False, r.stdDev, bool(r.equalAverage), dxf(r.dxf)]
        if r.colorScale:
            out.append(["colorScale", cfvo(r.colorScale.cfvo), [col(c) for c in r.colorScale.color]])
        if r.dataBar:
            b = r.dataBar
            out.append(["dataBar", cfvo(b.cfvo), col(b.color), b.showValue is not False, b.minLength, b.maxLength])
        if r.iconSet:
            i = r.iconSet
            out.append(["iconSet", i.iconSet, cfvo(i.cfvo), i.showValue is not False, bool(i.percent), bool(i.reverse)])
        return out

    return {str(cf.sqref): [rule(r) for r in cf.rules] for cf in ws.conditional_formatting}


def dump(path, data_only):
    wb = openpyxl.load_workbook(path, data_only=data_only)
    out = {"sheets": wb.sheetnames, "active": wb.active.title, "names": sorted(f"{n}={d.attr_text}" for n, d in wb.defined_names.items()),
           "names_full": sorted(f"{n}={d.attr_text}|{d.comment}|{bool(d.hidden)}" for n, d in wb.defined_names.items())}  # ADR-0039 M3 DN
    box = boxes(path) if BOXES else {}  # ADR-0039 M3 CM
    for ws in wb.worksheets:
        if not isinstance(ws, Worksheet):
            continue
        cells = {}
        for (r, c), cell in sorted(ws._cells.items()):
            if cell.value is None:
                continue
            cells[cell.coordinate] = {"v": norm(cell.value), "dt": cell.data_type, "nf": cell.number_format}
            if cell.has_style:  # every group of every valued cell: fixtures' own styles are equal on both sides unless an edit changes them
                f, fl, bd, al = cell.font, cell.fill, cell.border, cell.alignment
                col = lambda c: c and f"{c.type}:{getattr(c, c.type)}"  # noqa: E731
                side = lambda s: s and s.style and [s.style, col(s.color)]  # noqa: E731
                cells[cell.coordinate]["font"] = [f.name, f.sz, f.b, f.i, f.u, f.strike, col(f.color), f.family, f.scheme, f.vertAlign, f.charset]
                cells[cell.coordinate]["fill"] = ([fl.fill_type, col(fl.fgColor), col(fl.bgColor)] if fl.fill_type else None) if hasattr(fl, "fgColor") else [  # ADR-0039 G
                    "gradient", fl.type, fl.degree, fl.left, fl.top, fl.right, fl.bottom, [[s.position, col(s.color)] for s in fl.stop]]
                cells[cell.coordinate]["border"] = [side(bd.left), side(bd.right), side(bd.top), side(bd.bottom), side(bd.diagonal), bd.diagonalUp, bd.diagonalDown]
                cells[cell.coordinate]["align"] = [al.horizontal, al.vertical, al.text_rotation, bool(al.wrap_text), bool(al.shrink_to_fit), al.indent]  # upstream writes a False as no attribute, the native keeps the file's
        out[ws.title] = {
            "cells": cells,
            "merges": sorted(str(m) for m in ws.merged_cells.ranges),
            "widths": {k: d.width for k, d in sorted(ws.column_dimensions.items()) if d.width},
            "heights": {str(k): d.height for k, d in sorted(ws.row_dimensions.items()) if d.height},
            "freeze": ws.freeze_panes,
            # ADR-0039 M3 CM (empty without notes: nothing flattens)
            "comments": {c.coordinate: [c.comment.text, c.comment.author] for c in ws._cells.values() if c.comment},
            "boxes": box.get(ws.title, {}),
        }
        if ws._images:  # ADR-0039 M3 IM: only when there are some
            out[ws.title]["images"] = images(ws)
        if len(ws.conditional_formatting):  # ADR-0039 M3 CF: only when there are some
            out[ws.title]["cf"] = cf_dump(ws)
        if ws.defined_names:  # ADR-0039 M3 DN: only when there are some, so the other cases' paths are unchanged
            out[ws.title]["names"] = sorted(f"{n}={d.attr_text}|{d.comment}|{bool(d.hidden)}" for n, d in ws.defined_names.items())
        # ADR-0039 M3 DV: only when there are some; defaults the files may state or omit are normalised (operator "between",
        # errorStyle "stop")
        dvs = [[str(d.sqref), d.type, d.operator or ("between" if d.type in ("whole", "decimal", "date", "time", "textLength") else None),
                d.formula1, d.formula2, bool(d.allowBlank), bool(d.showDropDown), bool(d.showInputMessage),
                bool(d.showErrorMessage), d.errorStyle or "stop", d.errorTitle, d.error, d.promptTitle, d.prompt]
               for d in ws.data_validations.dataValidation]
        if dvs:
            out[ws.title]["dvs"] = sorted(dvs, key=str)
    return out


# ADR-0039 M3 IM: [anchor kind, from col, from row, ext cx, ext cy, width, height, format, sha1 of the bytes]
def images(ws):
    import hashlib

    out = []
    for i in ws._images:
        a = i.anchor
        ext = getattr(a, "ext", None)
        out.append([type(a).__name__, a._from.col, a._from.row, ext and ext.width, ext and ext.height, i.width, i.height, i.format, hashlib.sha1(i._data()).hexdigest()])
    return out


json.dump({"formulas": dump(sys.argv[1], False), "cached": dump(sys.argv[1], True)}, open(sys.argv[2], "w"))
