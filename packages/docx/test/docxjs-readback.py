import io
import json
import sys
import zipfile

import docx

from docx.oxml.ns import qn

path = io.BytesIO(sys.stdin.buffer.read()) if sys.argv[1] == "-" else sys.argv[1]
# python-docx parses with lxml, which does not resolve entities by default; refuse a DOCTYPE anyway.
with zipfile.ZipFile(path) as archive:
    for name in archive.namelist():
        if not name.endswith((".xml", ".rels")):
            continue
        head = archive.read(name).upper()
        if b"<!DOCTYPE" in head or b"<!ENTITY" in head:
            raise SystemExit("refusing " + name + " with a doctype")

d = docx.Document(path)
root = d.part.numbering_part.element
definitions = {a.get(qn("w:abstractNumId")): a for a in root.findall(qn("w:abstractNum"))}
instances = {int(n.get(qn("w:numId"))): n for n in root.findall(qn("w:num"))}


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
    "lists": [[int(s.get(qn("w:val"))) for s in n.iter(qn("w:startOverride"))] for n in instances.values()],
    "extra": extra,
    "body": d.element.body.xml,
    "paragraphs": [
        {
            **numbering(p),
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
