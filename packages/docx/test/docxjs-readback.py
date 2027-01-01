import io
import json
import sys
import zipfile

import docx

from docx.oxml import parse_xml
from docx.oxml.ns import qn
from docx.text.paragraph import Paragraph

path = io.BytesIO(sys.stdin.buffer.read()) if sys.argv[1] == "-" else sys.argv[1]
# python-docx parses with lxml, which does not resolve entities by default; refuse a DOCTYPE anyway.
with zipfile.ZipFile(path) as archive:
    for name in archive.namelist():
        if not name.endswith((".xml", ".rels")):
            continue
        head = archive.read(name).upper()
        if b"<!DOCTYPE" in head or b"<!ENTITY" in head:
            raise SystemExit("refusing " + name + " with a doctype")

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"


def links(p):
    return [{"text": h.text, "url": h.url, "fragment": h.fragment, "address": h.address} for h in p.hyperlinks]


def fields(p):
    # instrText of each complex field, with its begin marker's dirty flag
    out = []
    for begin in p._p.iter(W + "fldChar"):
        if begin.get(W + "fldCharType") == "begin":
            run = begin.getparent()
            instr = run.getnext().find(W + "instrText")
            out.append({"instr": instr.text.strip(), "dirty": begin.get(W + "dirty")})
    return out


def bookmarks(p):
    return [b.get(W + "name") for b in p._p.iter(W + "bookmarkStart")]


def notes(part, tag):
    """The notes of word/footnotes.xml or endnotes.xml (separators left out): id, paragraph texts, mark runs.
    A package without the part (a loaded document) has none."""
    with zipfile.ZipFile(path) as archive:
        if part not in archive.namelist():
            return []
        root = parse_xml(archive.read(part))
    out = []
    mark = qn("w:footnoteRef" if tag == "w:footnote" else "w:endnoteRef")
    for n in root.findall(qn(tag)):
        if n.get(qn("w:type")) in ("separator", "continuationSeparator"):
            continue
        paragraphs = [Paragraph(p, d) for p in n.findall(qn("w:p"))]
        first = paragraphs[0]
        out.append({
            "id": n.get(qn("w:id")),
            "paragraphs": [p.text for p in paragraphs],
            "mark": len(list(n.iter(mark))),
            "markFirst": first.runs[0]._r.find(mark) is not None,
            "bold": [r.text for r in first.runs if r.bold],
            "align": first.alignment.name if first.alignment is not None else None,
            "hyperlinks": [h.text for p in paragraphs for h in p.hyperlinks],
            "fields": [f for p in paragraphs for f in fields(p)],
            "bookmarks": [b for p in paragraphs for b in bookmarks(p)],
            "numbered": [p._p.pPr is not None and p._p.pPr.numPr is not None for p in paragraphs],
        })
    return out


def references(p):
    """The paragraph's runs in order: a reference is [kind, id], a run with text its text."""
    out = []
    for r in p._p.iter(qn("w:r")):
        for ref in r.findall(qn("w:footnoteReference")):
            out.append(["footnote", ref.get(qn("w:id"))])
        for ref in r.findall(qn("w:endnoteReference")):
            out.append(["endnote", ref.get(qn("w:id"))])
        text = "".join(t.text or "" for t in r.findall(qn("w:t")))
        if text:
            out.append(text)
    return out


d = docx.Document(path)
try:
    root = d.part.numbering_part.element
except (KeyError, NotImplementedError):  # a loaded document may have no numbering part
    root = None
definitions = {} if root is None else {a.get(qn("w:abstractNumId")): a for a in root.findall(qn("w:abstractNum"))}
instances = {} if root is None else {int(n.get(qn("w:numId"))): n for n in root.findall(qn("w:num"))}


def numbering(p):
    props = p._p.pPr
    if props is None or props.numPr is None:
        return {}
    num, level = props.numPr.numId.val, props.numPr.ilvl.val
    definition = definitions[instances[num].find(qn("w:abstractNumId")).get(qn("w:val"))]
    lvl = next(l for l in definition.findall(qn("w:lvl")) if int(l.get(qn("w:ilvl"))) == level)
    ind = lvl.find(qn("w:pPr") + "/" + qn("w:ind"))
    bold = lvl.find(qn("w:rPr") + "/" + qn("w:b")) is not None
    jc = lvl.find(qn("w:lvlJc"))
    return {"list": [num, level, lvl.find(qn("w:numFmt")).get(qn("w:val"))],
            "markerAlignment": jc.get(qn("w:val")) if jc is not None else None,
            "markerHighlight": lvl.find(qn("w:rPr") + "/" + qn("w:highlight")) is not None,
            "textHighlights": [h.get(qn("w:val")) for h in p._p.iter(qn("w:highlight"))],
            "marker": [bold, ind.get(qn("w:left")) if ind is not None else None]}


sec = d.sections[0]
core = d.core_properties
stories = lambda s: [[p.text for p in story.paragraphs] for story in
                     (s.header, s.first_page_header, s.even_page_header, s.footer, s.first_page_footer, s.even_page_footer)]


def story_media(story):
    from docx.oxml.ns import qn
    blobs = [len(story.part.related_parts[b.get(qn("r:embed"))].blob) for b in story._element.iter(qn("a:blip"))]
    return [blobs, len(story.tables), [[c.text for c in row.cells] for t in story.tables for row in t.rows]]


story_media_of = [[story_media(x) for x in (s.header, s.first_page_header, s.even_page_header, s.footer, s.first_page_footer, s.even_page_footer)]
                  for s in d.sections]
sections = [[s.start_type.name, s.different_first_page_header_footer, s.orientation.name, stories(s)] for s in d.sections]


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


def tab_stop(t):
    return [t.position.twips, t.alignment.name, t.leader.name]

# du4: run and paragraph formats python-docx can read, and the paragraph XML for what it cannot (borders, shading, outline level, bidi, language).
extra = [
    {
        "tabs": [tab_stop(t) for t in p.paragraph_format.tab_stops],
        "widow": p.paragraph_format.widow_control,
        "keep_next": p.paragraph_format.keep_together,
        "runs": [
            {"caps": r.font.all_caps, "small_caps": r.font.small_caps, "dstrike": r.font.double_strike,
             "sup": r.font.superscript, "sub": r.font.subscript, "size": None if r.font.size is None else r.font.size.pt}
            for r in p.runs
        ],
        "xml": p._p.xml,
    }
    for p in d.paragraphs
]

print(json.dumps({
    "even": d.settings.odd_and_even_pages_header_footer,
    "sections": sections,
    "storyMedia": story_media_of,
    "lists": [[int(s.get(qn("w:val"))) for s in n.iter(qn("w:startOverride"))] for n in instances.values()],
    "extra": extra,
    "body": d.element.body.xml,
    "blocks": [block.tag.split("}")[-1] for block in d._element.body],
    "tables": [table_info(table) for table in d.tables],
    "paragraphs": [
        {
            **numbering(p),
            "style": p.style.name,
            "align": None if p.alignment is None else p.alignment.name,
            "text": p.text,
            "refs": references(p),
            "hyperlinks": links(p),
            "fields": fields(p),
            "bookmarks": bookmarks(p),
            "runs": [
                {"text": r.text, "b": r.bold, "i": r.italic, "u": r.underline, "strike": r.font.strike,
                 "size": None if r.font.size is None else r.font.size.pt,
                 "color": None if r.font.color.rgb is None else str(r.font.color.rgb)}
                for r in p.runs
            ],
        }
        for p in d.paragraphs
    ],
    "footnotes": notes("word/footnotes.xml", "w:footnote"),
    "endnotes": notes("word/endnotes.xml", "w:endnote"),
    "updateFields": [e.get(W + "val") for e in d.settings.element.iter(W + "updateFields")],
    "page": [sec.page_width, sec.page_height, sec.orientation.name,
             sec.top_margin, sec.right_margin, sec.bottom_margin, sec.left_margin],
    # du8: inline pictures, in document order (EMU), and the XML attributes a size cannot show.
    "shapes": [[s.width, s.height] for s in d.inline_shapes],
    "xfrm": [dict(e.attrib) for e in d.element.body.iter("{http://schemas.openxmlformats.org/drawingml/2006/main}xfrm")],
    "docpr": [dict(e.attrib) for e in d.element.body.iter("{http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing}docPr")],
    "core": {"title": core.title, "author": core.author, "subject": core.subject,
             "created": core.created.isoformat() if core.created else None},
}))
