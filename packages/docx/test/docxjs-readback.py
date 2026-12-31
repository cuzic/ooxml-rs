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


d = docx.Document(path)
sec = d.sections[0]
core = d.core_properties
print(json.dumps({
    "body": d.element.body.xml,
    "paragraphs": [
        {
            "style": p.style.name,
            "align": None if p.alignment is None else p.alignment.name,
            "text": p.text,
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
    "updateFields": [e.get(W + "val") for e in d.settings.element.iter(W + "updateFields")],
    "page": [sec.page_width, sec.page_height, sec.orientation.name,
             sec.top_margin, sec.right_margin, sec.bottom_margin, sec.left_margin],
    "core": {"title": core.title, "author": core.author, "subject": core.subject,
             "created": core.created.isoformat() if core.created else None},
}))
