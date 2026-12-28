import json
import sys
from datetime import timezone

from pptx import Presentation
from pptx.enum.dml import MSO_FILL


def shape_info(shape):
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


def section_info(path):
    import xml.etree.ElementTree as ET
    import zipfile

    with zipfile.ZipFile(path) as archive:
        xml = archive.read("ppt/presentation.xml")
    if b"<!DOCTYPE" in xml.upper() or b"<!ENTITY" in xml.upper():
        raise SystemExit("refusing to parse presentation.xml with a doctype")
    root = ET.fromstring(xml)
    ns = {
        "p": "http://schemas.openxmlformats.org/presentationml/2006/main",
        "p14": "http://schemas.microsoft.com/office/powerpoint/2010/main",
    }
    print(json.dumps({
        "order": [e.get("id") for e in root.findall("./p:sldIdLst/p:sldId", ns)],
        "sections": [{
            "name": s.get("name"),
            "slides": [e.get("id") for e in s.findall("./p14:sldIdLst/p14:sldId", ns)],
        } for s in root.findall("./p:extLst/p:ext/p14:sectionLst/p14:section", ns)],
    }))


if len(sys.argv) > 2 and sys.argv[2] == "--sections":
    section_info(sys.argv[1])
    sys.exit()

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
