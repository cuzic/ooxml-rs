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
    "extra": extra,
    "body": d.element.body.xml,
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
