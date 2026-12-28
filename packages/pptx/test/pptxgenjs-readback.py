import json
import sys
import zipfile
import xml.etree.ElementTree as ET
from datetime import timezone

args = sys.argv[1:]
if "--deps-dir" in args:
    at = args.index("--deps-dir")
    sys.path.insert(0, args[at + 1])
    args = args[:at] + args[at + 2:]
path = args[0]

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


def theme_fonts(path):
    with zipfile.ZipFile(path) as archive:
        data = archive.read("ppt/theme/theme1.xml")
    ns = {"a": "http://schemas.openxmlformats.org/drawingml/2006/main"}
    root = ET.fromstring(data)
    major = root.find(".//a:majorFont/a:latin", ns)
    minor = root.find(".//a:minorFont/a:latin", ns)
    return {
        "major": major.get("typeface") if major is not None else None,
        "minor": minor.get("typeface") if minor is not None else None,
    }


deck = Presentation(path)
props = deck.core_properties
print(json.dumps({
    "size": [deck.slide_width, deck.slide_height],
    "title": props.title,
    "author": props.author,
    "created": props.created.replace(tzinfo=timezone.utc).isoformat(),
    "rtl": deck.part._element.get("rtl") in ("1", "true"),
    "themeFonts": theme_fonts(path),
    "slides": [{
        "hidden": slide.element.get("show") in ("0", "false"),
        "notes": slide.notes_slide.notes_text_frame.text if slide.has_notes_slide else None,
        "shapes": [shape_info(shape) for shape in slide.shapes],
    } for slide in deck.slides],
}))
