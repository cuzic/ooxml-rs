import json
import sys
import zipfile

import docx

path = sys.argv[1]
# python-docx parses with lxml, which does not resolve entities by default; refuse a DOCTYPE anyway.
with zipfile.ZipFile(path) as archive:
    for name in ("word/document.xml", "docProps/core.xml"):
        head = archive.read(name).upper()
        if b"<!DOCTYPE" in head or b"<!ENTITY" in head:
            raise SystemExit("refusing " + name + " with a doctype")

d = docx.Document(path)
sec = d.sections[0]
core = d.core_properties


def table_info(table):
    from docx.oxml.ns import qn
    width = table._tbl.tblPr.find(qn("w:tblW"))
    return {
        "width": [width.get(qn("w:type")), width.get(qn("w:w"))] if width is not None else None,
        "grid": [c.width.twips for c in table.columns],
        "cells": [[cell.text for cell in row.cells] for row in table.rows],
        "spans": [[tc.grid_span for tc in row._tr.tc_lst] for row in table.rows],
        "nested": [table_info(inner) for row in table.rows for cell in row.cells for inner in cell.tables],
        "bold": [run.text for row in table.rows for cell in row.cells
                 for paragraph in cell.paragraphs for run in paragraph.runs if run.bold],
    }


print(json.dumps({
    "body": [block.tag.split("}")[-1] for block in d._element.body],
    "tables": [table_info(table) for table in d.tables],
    "paragraphs": [
        {
            "style": p.style.name,
            "align": None if p.alignment is None else p.alignment.name,
            "text": p.text,
            "runs": [
                {"text": r.text, "b": r.bold, "i": r.italic, "u": r.underline, "strike": r.font.strike,
                 "size": None if r.font.size is None else r.font.size.pt,
                 "color": None if r.font.color.rgb is None else str(r.font.color.rgb)}
                for r in p.runs
            ],
        }
        for p in d.paragraphs
    ],
    "page": [sec.page_width, sec.page_height, sec.orientation.name,
             sec.top_margin, sec.right_margin, sec.bottom_margin, sec.left_margin],
    "core": {"title": core.title, "author": core.author, "subject": core.subject,
             "created": core.created.isoformat() if core.created else None},
}))
