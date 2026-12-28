import json
import sys
from datetime import timezone

if len(sys.argv) == 3 and sys.argv[2] == "--links":
    import posixpath
    import xml.etree.ElementTree as ET
    import zipfile

    DRAWING = "http://schemas.openxmlformats.org/drawingml/2006/main"
    PRESENT = "http://schemas.openxmlformats.org/presentationml/2006/main"
    REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    HLINK = f"{{{DRAWING}}}hlinkClick"
    CNVPR = f"{{{PRESENT}}}cNvPr"
    RPR = f"{{{DRAWING}}}rPr"
    RID = f"{{{REL}}}id"

    with zipfile.ZipFile(sys.argv[1]) as archive:
        names = sorted(n for n in archive.namelist()
                       if n.startswith("ppt/slides/slide") and n.endswith(".xml"))
        slides = []
        for name in names:
            rels_name = f"ppt/slides/_rels/{name.rsplit('/', 1)[1]}.rels"
            try:
                rels_root = ET.fromstring(archive.read(rels_name))
            except KeyError:
                rels_root = None
            rels = {}
            if rels_root is not None:
                for rel in rels_root:
                    kind = rel.get("Type", "").rsplit("/", 1)[-1]
                    if kind in ("hyperlink", "slide"):
                        rels[rel.get("Id")] = {
                            "type": kind,
                            "target": rel.get("Target"),
                            "mode": rel.get("TargetMode", "Internal"),
                        }
            links = []

            def walk(elem):
                for child in elem:
                    if child.tag == HLINK:
                        rel = rels.get(child.get(RID), {})
                        target = rel.get("target")
                        if rel.get("type") == "slide" and target:
                            target = posixpath.normpath(posixpath.join("ppt/slides", target))
                        links.append({
                            "on": "shape" if elem.tag == CNVPR else "run" if elem.tag == RPR else "?",
                            "target": target,
                            "action": child.get("action"),
                            "tooltip": child.get("tooltip"),
                        })
                    walk(child)

            walk(ET.fromstring(archive.read(name)))
            slides.append({"rels": list(rels.values()), "links": links})
    print(json.dumps({"slides": slides}))
    sys.exit()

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
