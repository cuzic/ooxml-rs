import json
import sys
import zipfile

import docx

path = sys.argv[1]
# python-docx parses with lxml, which does not resolve entities by default; refuse a DOCTYPE anyway.
with zipfile.ZipFile(path) as archive:
    for name in archive.namelist():
        if not name.endswith((".xml", ".rels")):
            continue
        head = archive.read(name).upper()
        if b"<!DOCTYPE" in head or b"<!ENTITY" in head:
            raise SystemExit("refusing " + name + " with a doctype")

d = docx.Document(path)
sec = d.sections[0]
core = d.core_properties
print(json.dumps({
    "even": d.settings.odd_and_even_pages_header_footer,
    "sections": [
        [s.start_type.name, s.different_first_page_header_footer, s.orientation.name,
         [[p.text for p in story.paragraphs] for story in
          (s.header, s.first_page_header, s.even_page_header, s.footer, s.first_page_footer, s.even_page_footer)]]
        for s in d.sections
    ],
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
