import json
import sys
from datetime import timezone

from pptx import Presentation
from pptx.enum.dml import MSO_FILL
from pptx.enum.text import PP_ALIGN

ALIGN = {PP_ALIGN.LEFT: "l", PP_ALIGN.CENTER: "ctr", PP_ALIGN.RIGHT: "r", PP_ALIGN.JUSTIFY: "just"}
BORDERS = (("left", "lnL"), ("top", "lnT"), ("right", "lnR"), ("bottom", "lnB"))
DRAWING = "http://schemas.openxmlformats.org/drawingml/2006/main"


def run_info(run):
    return [run.text, run.font.size.pt, str(run.font.color.rgb), run.font.bold]


def border_info(tc_pr, tag):
    if tc_pr is None:
        return None
    ln = tc_pr.find(f"{{{DRAWING}}}{tag}")
    if ln is None:
        return None
    if ln.find(f"{{{DRAWING}}}noFill") is not None:
        return "none"
    fill = ln.find(f"{{{DRAWING}}}solidFill")
    if fill is None:
        return ["?", int(ln.get("w"))]
    srgb = fill.find(f"{{{DRAWING}}}srgbClr")
    if srgb is not None:
        return [int(ln.get("w")), srgb.get("val")]
    scheme = fill.find(f"{{{DRAWING}}}schemeClr")
    return [int(ln.get("w")), "scheme:" + scheme.get("val")]


def cell_info(cell):
    frame = cell.text_frame
    tc_pr = cell._tc.find(f"{{{DRAWING}}}tcPr")
    return {
        "text": cell.text,
        "align": [ALIGN.get(p.alignment) for p in frame.paragraphs],
        "margins": [int(m) if m is not None else None for m in
                    (cell.margin_left, cell.margin_top, cell.margin_right, cell.margin_bottom)],
        "borders": {side: border_info(tc_pr, tag) for side, tag in BORDERS},
        "paragraphs": [[run_info(r) for r in p.runs] for p in frame.paragraphs],
    }


def table_info(shape):
    table = shape.table
    return {
        "rect": [shape.left, shape.top, shape.width, shape.height],
        "table": {
            "grid": [int(column.width) for column in table.columns],
            "rowHeights": [int(row.height) for row in table.rows],
            "cells": [[cell_info(cell) for cell in row.cells] for row in table.rows],
        },
    }


def shape_info(shape):
    if getattr(shape, "has_table", False):
        return table_info(shape)
    info = {"rect": [shape.left, shape.top, shape.width, shape.height], "text": shape.text}
    if shape.fill.type == MSO_FILL.SOLID:
        info["fill"] = str(shape.fill.fore_color.rgb)
    if shape.text:
        info["paragraphs"] = [
            [[r.text, r.font.size.pt, str(r.font.color.rgb), r.font.bold] for r in p.runs]
            for p in shape.text_frame.paragraphs
        ]
    else:
        info["line"] = [str(shape.line.color.rgb), shape.line.width.pt]
    return info


deck = Presentation(sys.argv[1])
props = deck.core_properties
print(json.dumps({
    "size": [deck.slide_width, deck.slide_height],
    "title": props.title,
    "author": props.author,
    "created": props.created.replace(tzinfo=timezone.utc).isoformat(),
    "slides": [{
        "hidden": slide.element.get("show") in ("0", "false"),
        "notes": slide.notes_slide.notes_text_frame.text if slide.has_notes_slide else None,
        "shapes": [shape_info(shape) for shape in slide.shapes],
    } for slide in deck.slides],
}))
