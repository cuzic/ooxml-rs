import json
import sys
import zipfile

import docx
from docx.text.paragraph import Paragraph
from docx.oxml import parse_xml
from docx.oxml.ns import qn

path = sys.argv[1]
# python-docx parses with lxml, which does not resolve entities by default; refuse a DOCTYPE anyway.
with zipfile.ZipFile(path) as archive:
    for name in ("word/document.xml", "docProps/core.xml", "word/footnotes.xml", "word/endnotes.xml"):
        head = archive.read(name).upper()
        if b"<!DOCTYPE" in head or b"<!ENTITY" in head:
            raise SystemExit("refusing " + name + " with a doctype")

def notes(part, tag):
    """The notes of word/footnotes.xml or endnotes.xml (separators left out): id, paragraph texts, mark runs."""
    with zipfile.ZipFile(path) as archive:
        root = parse_xml(archive.read(part))
    out = []
    for n in root.findall(qn(tag)):
        if n.get(qn("w:type")) in ("separator", "continuationSeparator"):
            continue
        paragraphs = [Paragraph(p, d) for p in n.findall(qn("w:p"))]
        first = paragraphs[0]
        mark = qn("w:footnoteRef" if tag == "w:footnote" else "w:endnoteRef")
        out.append({
            "id": n.get(qn("w:id")),
            "paragraphs": [p.text for p in paragraphs],
            "mark": len(list(n.iter(mark))),
            "markFirst": first.runs[0]._r.find(mark) is not None,
            "bold": [r.text for r in first.runs if r.bold],
            "align": first.alignment.name if first.alignment is not None else None,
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
sec = d.sections[0]
core = d.core_properties
print(json.dumps({
    "paragraphs": [
        {
            "style": p.style.name,
            "align": None if p.alignment is None else p.alignment.name,
            "text": p.text,
            "refs": references(p),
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
    "footnotes": notes("word/footnotes.xml", "w:footnote"),
    "endnotes": notes("word/endnotes.xml", "w:endnote"),
    "core": {"title": core.title, "author": core.author, "subject": core.subject,
             "created": core.created.isoformat() if core.created else None},
}))
