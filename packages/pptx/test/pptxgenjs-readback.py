import json
import os
import sys
from datetime import timezone
from importlib.util import find_spec
from pathlib import Path

# CI activates the oracle on PATH. For standalone node --test runs, a
# checkout can also keep a venv with crates/ooxml-pptx/tests/oracle/requirements.txt
# installed under target/pptx-oracle. Keep isolated mode in both cases.
if find_spec("pptx") is None:
    oracle = Path(__file__).resolve().parents[3] / "target/pptx-oracle"
    if (oracle / "pyvenv.cfg").is_file() and Path(sys.prefix).resolve() != oracle.resolve():
        python = oracle / "bin/python3"
        os.execv(python, [str(python), "-I", *sys.argv])

from pptx import Presentation
from pptx.enum.dml import MSO_FILL
from pptx.oxml.ns import qn


def para_props(paragraph):
    props = {}
    if paragraph.level:
        props["level"] = paragraph.level
    spacing = paragraph.line_spacing
    if spacing is not None:
        props["line_spacing"] = spacing if isinstance(spacing, float) else spacing.emu
    if paragraph.space_before is not None:
        props["space_before"] = paragraph.space_before.emu
    if paragraph.space_after is not None:
        props["space_after"] = paragraph.space_after.emu
    pPr = paragraph._p.find(qn("a:pPr"))
    if pPr is None:
        return props
    if pPr.find(qn("a:buNone")) is not None:
        props["bullet"] = "none"
    elif (char := pPr.find(qn("a:buChar"))) is not None:
        props["bullet"] = {"char": char.get("char")}
    elif (auto := pPr.find(qn("a:buAutoNum"))) is not None:
        props["bullet"] = {"scheme": auto.get("type"), "startAt": int(auto.get("startAt", "1"))}
    if pPr.get("marL") is not None:
        props["marL"] = int(pPr.get("marL"))
    if pPr.get("indent") is not None:
        props["indent"] = int(pPr.get("indent"))
    tabs = pPr.find(qn("a:tabLst"))
    if tabs is not None:
        props["tabStops"] = [{"pos": int(t.get("pos")), "algn": t.get("algn")} for t in tabs.findall(qn("a:tab"))]
    return props


def shape_info(shape):
    info = {"rect": [shape.left, shape.top, shape.width, shape.height], "text": shape.text}
    if shape.fill.type == MSO_FILL.SOLID:
        info["fill"] = str(shape.fill.fore_color.rgb)
    if shape.text:
        info["paragraphs"] = [
            [[r.text, r.font.size.pt, str(r.font.color.rgb), r.font.bold] for r in p.runs]
            for p in shape.text_frame.paragraphs
        ]
        props = [para_props(p) for p in shape.text_frame.paragraphs]
        if any(props):
            info["paraProps"] = props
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
