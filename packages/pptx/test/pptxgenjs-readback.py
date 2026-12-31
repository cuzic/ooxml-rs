import json
import posixpath
import re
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


def section_info(path):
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


def link_info(path):
    DRAWING = "http://schemas.openxmlformats.org/drawingml/2006/main"
    PRESENT = "http://schemas.openxmlformats.org/presentationml/2006/main"
    REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    HLINK = f"{{{DRAWING}}}hlinkClick"
    CNVPR = f"{{{PRESENT}}}cNvPr"
    RPR = f"{{{DRAWING}}}rPr"
    RID = f"{{{REL}}}id"

    with zipfile.ZipFile(path) as archive:
        names = sorted((n for n in archive.namelist()
                        if re.fullmatch(r"ppt/slides/slide\d+\.xml", n)),
                       key=lambda n: int(re.search(r"(\d+)\.xml$", n).group(1)))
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


# Needs no python-pptx, so it runs before the pptx imports.
if "--sections" in args:
    args.remove("--sections")
    section_info(args[0])
    sys.exit()
if "--links" in args:
    args.remove("--links")
    link_info(args[0])
    sys.exit()

from lxml import etree
from pptx import Presentation
from pptx.enum.dml import MSO_FILL
from pptx.enum.shapes import MSO_SHAPE_TYPE
from pptx.enum.text import PP_ALIGN

ALIGN = {PP_ALIGN.LEFT: "l", PP_ALIGN.CENTER: "ctr", PP_ALIGN.RIGHT: "r", PP_ALIGN.JUSTIFY: "just"}
BORDERS = (("left", "lnL"), ("top", "lnT"), ("right", "lnR"), ("bottom", "lnB"))
DRAWING = "http://schemas.openxmlformats.org/drawingml/2006/main"


def run_info(run):
    return [run.text, run.font.size.pt, str(run.font.color.rgb), run.font.bold]


def border_info(tc_pr, tag):
    if tc_pr is None:
        return None
    ln = tc_pr.find(f"{{{DRAWING}}}{tag}")
    if ln is None:
        return None
    if ln.find(f"{{{DRAWING}}}noFill") is not None:
        return "none"
    fill = ln.find(f"{{{DRAWING}}}solidFill")
    if fill is None:
        return ["?", int(ln.get("w"))]
    srgb = fill.find(f"{{{DRAWING}}}srgbClr")
    if srgb is not None:
        return [int(ln.get("w")), srgb.get("val")]
    scheme = fill.find(f"{{{DRAWING}}}schemeClr")
    return [int(ln.get("w")), "scheme:" + scheme.get("val")]


def cell_info(cell):
    frame = cell.text_frame
    tc_pr = cell._tc.find(f"{{{DRAWING}}}tcPr")
    return {
        "text": cell.text,
        "align": [ALIGN.get(p.alignment) for p in frame.paragraphs],
        "margins": [int(m) if m is not None else None for m in
                    (cell.margin_left, cell.margin_top, cell.margin_right, cell.margin_bottom)],
        "borders": {side: border_info(tc_pr, tag) for side, tag in BORDERS},
        "paragraphs": [[run_info(r) for r in p.runs] for p in frame.paragraphs],
    }


def table_info(shape):
    table = shape.table
    return {
        "rect": [shape.left, shape.top, shape.width, shape.height],
        "table": {
            "grid": [int(column.width) for column in table.columns],
            "rowHeights": [int(row.height) for row in table.rows],
            "cells": [[cell_info(cell) for cell in row.cells] for row in table.rows],
        },
    }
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
    if getattr(shape, "has_table", False):
        return table_info(shape)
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


if "--pictures" in args:
    # python-pptx's own picture API: crop_* come from a:srcRect, the shape type from a:prstGeom.
    deck = Presentation(path)
    print(json.dumps([[{
        "name": shape.name,
        "crop": [shape.crop_left, shape.crop_top, shape.crop_right, shape.crop_bottom],
        "prst": shape._element.spPr.prstGeom.get("prst"),
        "size": [shape.width, shape.height],
        "svg": len(shape._element.xpath(".//*[local-name()='svgBlip']")),
        "image": shape.image.content_type,
    } for shape in slide.shapes if shape.shape_type == MSO_SHAPE_TYPE.PICTURE] for slide in deck.slides]))
    sys.exit()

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
        "background": background_of(slide),
        "slideNumber": slidenumber_of(slide),
        "notes": slide.notes_slide.notes_text_frame.text if slide.has_notes_slide else None,
        "shapes": [shape_info(shape) for shape in slide.shapes],
    } for slide in deck.slides],
}))
