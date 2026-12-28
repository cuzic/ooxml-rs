import json
import sys
from datetime import timezone

from pptx import Presentation
from pptx.enum.dml import MSO_FILL

NS = {"p": "http://schemas.openxmlformats.org/presentationml/2006/main",
      "a": "http://schemas.openxmlformats.org/drawingml/2006/main"}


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


def background_of(slide):
    fill = slide.background.fill
    if fill.type == MSO_FILL.SOLID:
        return str(fill.fore_color.rgb)
    return None


def slidenumber_of(slide):
    for shape in slide.shapes:
        el = shape._element
        ph = el.find("p:nvSpPr/p:nvPr/p:ph", NS)
        if ph is None or ph.get("type") != "sldNum":
            continue
        fld = el.find("p:txBody/a:p/a:fld", NS)
        info = {"rect": [shape.left, shape.top, shape.width, shape.height],
                "text": fld.find("a:t", NS).text if fld is not None else None}
        rpr = fld.find("a:rPr", NS) if fld is not None else None
        if rpr is not None:
            info["sz"] = int(rpr.get("sz")) // 100 if rpr.get("sz") is not None else None
            info["bold"] = rpr.get("b") == "1"
            info["b"] = rpr.get("b")
            clr = rpr.find("a:solidFill/a:srgbClr", NS)
            info["color"] = clr.get("val") if clr is not None else None
            for tag, key in (("latin", "font"), ("ea", "eastAsian"), ("cs", "complexScript")):
                face = rpr.find(f"a:{tag}", NS)
                info[key] = face.get("typeface") if face is not None else None
        ppr = el.find("p:txBody/a:p/a:pPr", NS)
        info["align"] = ppr.get("algn") if ppr is not None else None
        bodypr = el.find("p:txBody/a:bodyPr", NS)
        if bodypr is not None:
            info["anchor"] = bodypr.get("anchor")
            info["insets"] = [int(bodypr.get(k) or 0) for k in ("lIns", "tIns", "rIns", "bIns")]
        return info
    return None


deck = Presentation(sys.argv[1])
props = deck.core_properties
print(json.dumps({
    "size": [deck.slide_width, deck.slide_height],
    "title": props.title,
    "author": props.author,
    "created": props.created.replace(tzinfo=timezone.utc).isoformat(),
    "slides": [{
        "hidden": slide.element.get("show") in ("0", "false"),
        "background": background_of(slide),
        "slideNumber": slidenumber_of(slide),
        "notes": slide.notes_slide.notes_text_frame.text if slide.has_notes_slide else None,
        "shapes": [shape_info(shape) for shape in slide.shapes],
    } for slide in deck.slides],
}))
