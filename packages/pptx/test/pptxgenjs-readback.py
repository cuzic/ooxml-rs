import json
import sys
from datetime import timezone

from lxml import etree
from pptx import Presentation
from pptx.enum.dml import MSO_FILL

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
