import json
import os
import sys
import zipfile
import xml.etree.ElementTree as ET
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

args = sys.argv[1:]
if "--deps-dir" in args:
    at = args.index("--deps-dir")
    sys.path.insert(0, args[at + 1])
    args = args[:at] + args[at + 2:]
path = args[0]

from lxml import etree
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

NS = {
    "a": "http://schemas.openxmlformats.org/drawingml/2006/main",
    "p": "http://schemas.openxmlformats.org/presentationml/2006/main",
}


def one(parent, path):
    found = etree.XPath(path, namespaces=NS)(parent)
    assert len(found) <= 1, path
    return found[0] if found else None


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
    spPr = one(shape._element, "./p:spPr")
    if spPr is not None:
        xfrm = one(spPr, "./a:xfrm")
        if xfrm is not None:
            if xfrm.get("rot") is not None:
                info["rot"] = int(xfrm.get("rot"))
            for flip in ("flipH", "flipV"):
                if xfrm.get(flip) == "1":
                    info[flip] = True
        guides = etree.XPath("./a:prstGeom/a:avLst/a:gd", namespaces=NS)(spPr)
        if guides:
            info["adj"] = [[g.get("name"), g.get("fmla")] for g in guides]
        ln = one(spPr, "./a:ln")
        if ln is not None:
            for tag, key, attr in (("a:prstDash", "dash", "val"), ("a:headEnd", "head", "type"),
                                  ("a:tailEnd", "tail", "type")):
                el = one(ln, "./" + tag)
                if el is not None:
                    info[key] = el.get(attr)
        fx = one(spPr, "./a:effectLst")
        if fx is not None:
            for kind in ("outerShdw", "innerShdw"):
                sh = one(fx, "./a:" + kind)
                if sh is not None:
                    color = one(sh, "./a:srgbClr")
                    alpha = one(color, "./a:alpha") if color is not None else None
                    info["shadow"] = {
                        "type": "outer" if kind == "outerShdw" else "inner",
                        "blur": int(sh.get("blurRad")),
                        "dist": int(sh.get("dist")),
                        "dir": int(sh.get("dir")),
                        "color": color.get("val") if color is not None else None,
                        "alpha": int(alpha.get("val")) if alpha is not None else None,
                    }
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
