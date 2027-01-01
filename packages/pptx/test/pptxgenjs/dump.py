"""ADR-0037 § Conformance "Semantic comparison": the semantic dump of one deck.

Usage: python3 -I dump.py FILE.pptx [FILE.pptx ...]
(python-pptx==1.0.2, the oracle pin in crates/ooxml-pptx/tests/oracle/requirements.txt, plus lxml)

Writes one JSON document to stdout: a list with one dump per file, in argument
order. Per deck: slide size, core properties (and the company from app.xml),
section names. Per slide: layout name, hidden flag, background, section, notes
text. Per shape in z-order: kind (sp, pic, table frame), placeholder type and
layout placeholder name (not idx), position and size, rotation and flips,
preset and adjustments, fill and line (type, colour, alpha, width, dash),
shadow, body properties (anchor, insets, wrap, vert, autofit, and every other
attribute or child as found), paragraphs
(alignment, level, bullet, spacing) and runs (text, size, bold, italic,
underline, strike, baseline, colour, font, link target), table cells (text
with runs, spans, fills, borders, margins), picture SHA-256, crop, stretch
fill rectangle and alt text.

Where python-pptx has no accessor (alpha, shadow, bullets) the script reads
the shape's XML with lxml. Relationship ids, slide ids and cNvPr ids of
pictures' blips are not dumped (they name parts, not meaning). Nothing else
is excluded here; known differences are applied by the harness
(known-differences.json).

Both inputs are untrusted (third-party demo output and ours): a package with
a DTD in any XML part is refused, and lxml never resolves entities.
"""

import hashlib
import json
import sys
import zipfile

from lxml import etree
from pptx import Presentation
from pptx.enum.shapes import MSO_SHAPE_TYPE
from pptx.opc.constants import RELATIONSHIP_TYPE as RT

P = "http://schemas.openxmlformats.org/presentationml/2006/main"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
P14 = "http://schemas.microsoft.com/office/powerpoint/2010/main"
NS = {"p": P, "a": A, "r": R, "p14": P14}

SAFE_PARSER = etree.XMLParser(
    resolve_entities=False, no_network=True, dtd_validation=False,
    load_dtd=False, huge_tree=False,
)


_XP_CACHE = {}


def xp(el, path):
    """XPath with the p/a/r/p14 map (python-pptx elements lack namespaces)."""
    func = _XP_CACHE.get(path)
    if func is None:
        func = _XP_CACHE[path] = etree.XPath(path, namespaces=NS)
    return func(el)


def one(el, path):
    found = xp(el, path)
    return found[0] if found else None


def opt_int(v):
    if v is None:
        return None
    try:
        return int(v)
    except ValueError:
        try:
            return int(float(v))
        except ValueError:
            return None


def opt_bool(v):
    if v is None:
        return None
    return v not in ("0", "false", "False")


# ---------------------------------------------------------------- colours

def color_of(el):
    """Dump an a:solidFill/a:highlight/... colour holder, or None."""
    if el is None:
        return None
    srgb = one(el, "./a:srgbClr")
    scheme = one(el, "./a:schemeClr")
    scrgb = one(el, "./a:scrgbClr")
    sysclr = one(el, "./a:sysClr")
    if srgb is not None:
        clr, val = srgb, {"srgb": (srgb.get("val") or "").upper()}
    elif scheme is not None:
        clr, val = scheme, {"scheme": scheme.get("val")}
    elif scrgb is not None:
        clr, val = scrgb, {"scrgb": [scrgb.get(k) for k in ("r", "g", "b")]}
    elif sysclr is not None:
        clr, val = sysclr, {"sys": sysclr.get("lastClr")}
    else:
        return None
    alpha = one(clr, "./a:alpha")
    val["alpha"] = opt_int(alpha.get("val")) if alpha is not None else None
    # lumMod, lumOff, tint, shade, ... in document order (alpha is above).
    mods = [[etree.QName(m).localname, m.get("val")] for m in clr
            if isinstance(m.tag, str) and etree.QName(m).localname != "alpha"]
    val["mods"] = mods or None
    return val


def fill_of(parent, part=None, media=None):
    """Dump the fill child (solid/gradient/blip/pattern/none) of a parent."""
    if parent is None:
        return None
    if one(parent, "./a:noFill") is not None:
        return {"type": "none"}
    solid = one(parent, "./a:solidFill")
    if solid is not None:
        return {"type": "solid", "color": color_of(solid)}
    grad = one(parent, "./a:gradFill")
    if grad is not None:
        stops = []
        for gs in xp(grad, "./a:gsLst/a:gs"):
            stops.append({"pos": opt_int(gs.get("pos")), "color": color_of(gs)})
        ang = None
        lin = one(grad, "./a:lin")
        if lin is not None:
            ang = {"ang": opt_int(lin.get("ang")), "scaled": opt_bool(lin.get("scaled"))}
        return {"type": "gradient", "rotWithShape": opt_bool(grad.get("rotWithShape")),
                "lin": ang, "stops": stops}
    blip = one(parent, "./a:blipFill")
    if blip is not None:
        b = one(blip, "./a:blip")
        target = media_target(part, media, b.get(f"{{{R}}}embed")) if b is not None else None
        return {"type": "blip", "sha256": target["sha256"] if target else None}
    patt = one(parent, "./a:pattFill")
    if patt is not None:
        return {"type": "pattern", "prst": patt.get("prst"),
                "fg": color_of(one(patt, "./a:fgClr")),
                "bg": color_of(one(patt, "./a:bgClr"))}
    return None


def end_of(el):
    """An a:headEnd/a:tailEnd arrowhead, or None."""
    if el is None:
        return None
    return {"type": el.get("type"), "w": el.get("w"), "len": el.get("len")}


def stroke_of(ln):
    """Dump a line element (a:ln, a:lnL, ...): fill kind, width, dash, ends."""
    if ln is None:
        return None
    dash = one(ln, "./a:prstDash")
    # No fill child at all: the theme default line applies (upstream writes
    # a bare <a:ln/> for `line: { type: 'none' }`).
    return {"fill": fill_of(ln) or {"type": "default"},
            "w": opt_int(ln.get("w")), "cap": ln.get("cap"), "cmpd": ln.get("cmpd"),
            # Line join (PR #964 round 2 m1): a:round, a:bevel or a:miter.
            "join": next((etree.QName(c).localname for c in ln if isinstance(c.tag, str)
                          and etree.QName(c).localname in ("round", "bevel", "miter")), None),
            "dash": dash.get("val") if dash is not None else (
                "custom" if one(ln, "./a:custDash") is not None else None),
            "head": end_of(one(ln, "./a:headEnd")),
            "tail": end_of(one(ln, "./a:tailEnd"))}


def line_of(parent):
    """Dump the a:ln child of a parent (spPr), or None."""
    return stroke_of(one(parent, "./a:ln") if parent is not None else None)


def shadow_of(parent):
    """Dump the a:effectLst shadow of a parent, or None."""
    fx = one(parent, "./a:effectLst") if parent is not None else None
    if fx is None:
        return None
    for kind in ("outerShdw", "innerShdw"):
        sh = one(fx, f"./a:{kind}")
        if sh is not None:
            return {"kind": "outer" if kind == "outerShdw" else "inner",
                    "blurRad": opt_int(sh.get("blurRad")),
                    "dist": opt_int(sh.get("dist")),
                    "dir": opt_int(sh.get("dir")),
                    "algn": sh.get("algn"),
                    "rotWithShape": opt_bool(sh.get("rotWithShape")),
                    "sx": opt_int(sh.get("sx")), "sy": opt_int(sh.get("sy")),
                    "kx": opt_int(sh.get("kx")), "ky": opt_int(sh.get("ky")),
                    "color": color_of(sh)}
    return None


# ---------------------------------------------------------------- links

def link_of(hl, part):
    """Dump an a:hlinkClick/a:hlinkMouseOver element against part rels."""
    if hl is None:
        return None
    rid = hl.get(f"{{{R}}}id")
    tgt = None
    if rid is not None and rid in part.rels:
        rel = part.rels[rid]
        tgt = {"url": rel.target_ref} if rel.is_external else {"part": rel.target_ref}
    return {"target": tgt, "tooltip": hl.get("tooltip"),
            "action": hl.get("action")}


# ---------------------------------------------------------------- text

def spacing_of(ppr, tag):
    spc = one(ppr, f"./a:{tag}") if ppr is not None else None
    if spc is None:
        return None
    pts = one(spc, "./a:spcPts")
    pct = one(spc, "./a:spcPct")
    if pts is not None:
        return {"pts": opt_int(pts.get("val"))}
    if pct is not None:
        return {"pct": opt_int(pct.get("val"))}
    return {}


def bullet_appearance_of(ppr):
    """a:buSzPct/buSzPts/buSzTx and a:buFont/buFontTx (PR #964 round 2 m1)."""
    pct, pts = one(ppr, "./a:buSzPct"), one(ppr, "./a:buSzPts")
    size = ({"pct": opt_int(pct.get("val"))} if pct is not None
            else {"pts": opt_int(pts.get("val"))} if pts is not None
            else {"text": True} if one(ppr, "./a:buSzTx") is not None else None)
    font = one(ppr, "./a:buFont")
    face = (font.get("typeface") if font is not None
            else "+text" if one(ppr, "./a:buFontTx") is not None else None)
    return {"size": size, "font": face}


def bullet_of(ppr):
    if ppr is None:
        return None
    ch = one(ppr, "./a:buChar")
    if ch is not None:
        return {"type": "char", "char": ch.get("char"), **bullet_appearance_of(ppr)}
    num = one(ppr, "./a:buAutoNum")
    if num is not None:
        return {"type": "autoNum", "numType": num.get("type"),
                "startAt": opt_int(num.get("startAt")), **bullet_appearance_of(ppr)}
    if one(ppr, "./a:buBlip") is not None:
        return {"type": "blip"}
    if one(ppr, "./a:buNone") is not None:
        return {"type": "none"}
    return None


def run_props_of(rpr, part):
    if rpr is None:
        return {}
    fonts = {}
    for tag, key in (("latin", "latin"), ("ea", "eastAsian"), ("cs", "cs")):
        f = one(rpr, f"./a:{tag}")
        if f is not None:
            fonts[key] = f.get("typeface")
    return {
        "sz": opt_int(rpr.get("sz")),
        "b": opt_bool(rpr.get("b")), "i": opt_bool(rpr.get("i")),
        # Attributes of a:rPr (ST_TextUnderlineType, ST_TextStrikeType), not child elements.
        "u": rpr.get("u"),
        "strike": rpr.get("strike"),
        "baseline": opt_int(rpr.get("baseline")),
        "cap": rpr.get("cap"), "spc": opt_int(rpr.get("spc")), "kern": opt_int(rpr.get("kern")),
        "color": color_of(one(rpr, "./a:solidFill")),
        "uFill": color_of(one(rpr, "./a:uFill/a:solidFill")),
        "highlight": color_of(one(rpr, "./a:highlight")),
        "font": fonts or None,
        "link": link_of(one(rpr, "./a:hlinkClick"), part),
    }


def paragraph_of(p, part):
    ppr = one(p, "./a:pPr")
    tabs = None
    if ppr is not None:
        tl = one(ppr, "./a:tabLst")
        if tl is not None:
            tabs = [{"pos": opt_int(t.get("pos")), "algn": t.get("algn")}
                    for t in xp(tl, "./a:tab")]
    runs = []
    for child in p:
        tag = etree.QName(child).localname
        if tag == "r":
            t = one(child, "./a:t")
            rec = {"text": t.text if t is not None and t.text else ""}
            rec.update(run_props_of(one(child, "./a:rPr"), part))
            runs.append(rec)
        elif tag == "br":
            runs.append({"break": True})
        elif tag == "fld":
            t = one(child, "./a:t")
            rec = {"field": child.get("type"), "text": t.text if t is not None and t.text else ""}
            rec.update(run_props_of(one(child, "./a:rPr"), part))
            runs.append(rec)
    end = one(p, "./a:endParaRPr")
    return {
        "align": ppr.get("algn") if ppr is not None else None,
        "level": opt_int(ppr.get("lvl")) if ppr is not None else None,
        "marL": opt_int(ppr.get("marL")) if ppr is not None else None,
        "marR": opt_int(ppr.get("marR")) if ppr is not None else None,
        "indent": opt_int(ppr.get("indent")) if ppr is not None else None,
        "rtl": opt_bool(ppr.get("rtl")) if ppr is not None else None,
        "spaceBefore": spacing_of(ppr, "spcBef"),
        "spaceAfter": spacing_of(ppr, "spcAft"),
        "lineSpacing": spacing_of(ppr, "lnSpc"),
        "tabs": tabs,
        "bullet": bullet_of(ppr),
        "runs": runs,
        "endPara": run_props_of(end, part) if end is not None else None,
    }


def body_pr_of(txBody):
    bpr = one(txBody, "./a:bodyPr") if txBody is not None else None
    if bpr is None:
        return None
    if one(bpr, "./a:noAutofit") is not None:
        autofit = {"mode": "none"}
    elif one(bpr, "./a:spAutoFit") is not None:
        autofit = {"mode": "shape"}
    else:
        norm = one(bpr, "./a:normAutofit")
        autofit = ({"mode": "text",
                    "fontScale": opt_int(norm.get("fontScale")),
                    "lnSpcReduction": opt_int(norm.get("lnSpcReduction"))}
                   if norm is not None else None)
    return {"anchor": bpr.get("anchor"),
            "anchorCtr": opt_bool(bpr.get("anchorCtr")),
            "insets": {"l": opt_int(bpr.get("lIns")), "t": opt_int(bpr.get("tIns")),
                       "r": opt_int(bpr.get("rIns")), "b": opt_int(bpr.get("bIns"))},
            "wrap": bpr.get("wrap"), "vert": bpr.get("vert"),
            "autofit": autofit,
            "other": body_pr_other_of(bpr)}


BODY_PR_READ_ATTRS = {"anchor", "anchorCtr", "lIns", "tIns", "rIns", "bIns", "wrap", "vert"}
BODY_PR_READ_CHILDREN = {"noAutofit", "spAutoFit", "normAutofit"}


def body_pr_other_of(bpr):
    """Attributes and children of a:bodyPr that body_pr_of does not read
    (rot, numCol, vertOverflow, a:prstTxWarp, ...; PR #971 round 1 m1):
    attribute name -> value, child local name -> its exclusive C14N, or None."""
    other = {k: v for k, v in sorted(bpr.attrib.items()) if k not in BODY_PR_READ_ATTRS}
    for c in bpr:
        if isinstance(c.tag, str) and etree.QName(c).localname not in BODY_PR_READ_CHILDREN:
            other[etree.QName(c).localname] = etree.tostring(
                c, method="c14n", exclusive=True, with_comments=False).decode()
    return other or None


def list_style_of(txBody, part):
    """a:lstStyle levels (upstream writes slide-number run formatting here)."""
    lst = one(txBody, "./a:lstStyle") if txBody is not None else None
    if lst is None or len(lst) == 0:
        return None
    out = []
    for lvl in lst:
        if not isinstance(lvl.tag, str):
            continue
        out.append({"level": etree.QName(lvl).localname, "align": lvl.get("algn"),
                    "marL": opt_int(lvl.get("marL")), "indent": opt_int(lvl.get("indent")),
                    "rtl": opt_bool(lvl.get("rtl")),
                    "defRPr": run_props_of(one(lvl, "./a:defRPr"), part)})
    return out


def paragraphs_of(txBody, part):
    if txBody is None:
        return []
    return [paragraph_of(p, part) for p in xp(txBody, "./a:p")]


# ---------------------------------------------------------------- shapes

def xfrm_of(el):
    xfrm = one(el, "./p:spPr/a:xfrm | ./p:xfrm")
    if xfrm is None:
        return {"x": None, "y": None, "cx": None, "cy": None,
                "rot": 0, "flipH": False, "flipV": False}
    off = one(xfrm, "./a:off")
    ext = one(xfrm, "./a:ext")
    return {"x": opt_int(off.get("x")) if off is not None else None,
            "y": opt_int(off.get("y")) if off is not None else None,
            "cx": opt_int(ext.get("cx")) if ext is not None else None,
            "cy": opt_int(ext.get("cy")) if ext is not None else None,
            "rot": opt_int(xfrm.get("rot")) or 0,
            "flipH": xfrm.get("flipH") == "1",
            "flipV": xfrm.get("flipV") == "1"}


def geometry_of(spPr):
    if spPr is None:
        return None
    prst = one(spPr, "./a:prstGeom")
    if prst is not None:
        adj = []
        for gd in xp(prst, "./a:avLst/a:gd"):
            adj.append({"name": gd.get("name"), "fmla": gd.get("fmla")})
        return {"preset": prst.get("prst"), "adj": adj or None}
    if one(spPr, "./a:custGeom") is not None:
        return {"preset": "custom"}
    return None


def cnv_pr_of(el):
    cNvPr = one(el, "./p:nvSpPr/p:cNvPr | ./p:nvPicPr/p:cNvPr | "
                    "./p:nvGraphicFramePr/p:cNvPr | ./p:nvGrpSpPr/p:cNvPr")
    if cNvPr is None:
        return {"id": None, "name": None, "descr": None, "el": None}
    return {"id": opt_int(cNvPr.get("id")), "name": cNvPr.get("name"),
            "descr": cNvPr.get("descr") or None, "el": cNvPr}


def shape_link_of(el, part):
    info = cnv_pr_of(el)
    if info["el"] is None:
        return None
    return link_of(one(info["el"], "./a:hlinkClick"), part)


def placeholder_of(shape):
    if not shape.is_placeholder:
        return None
    try:
        ph_type = shape.placeholder_format.type
        ph_type = ph_type if isinstance(ph_type, int) else int(ph_type)
    except Exception:
        ph_type = None
    name = None
    try:
        inherited = shape.part.slide_layout.placeholders.get(idx=shape.placeholder_format.idx)
        name = inherited.name if inherited is not None else None
    except Exception:
        pass
    return {"type": ph_type, "layoutName": name}


def sp_of(shape, part, media):
    el = shape._element
    spPr = one(el, "./p:spPr")
    txBody = one(el, "./p:txBody")
    cNvSpPr = one(el, "./p:nvSpPr/p:cNvSpPr")
    tx_box = cNvSpPr.get("txBox") if cNvSpPr is not None else None
    return {"geometry": geometry_of(spPr),
            # `isTextBox` (PptxGenJS src/gen-xml.ts:422); xsd:boolean.
            "txBox": tx_box in ("1", "true"),
            # A p:style's lnRef/fillRef would supply a missing dash or fill
            # (PR #976 round 1 n1); neither library writes one today.
            "style": one(el, "./p:style") is not None,
            "fill": fill_of(spPr, part, media), "line": line_of(spPr),
            "shadow": shadow_of(spPr),
            "bodyPr": body_pr_of(txBody),
            "listStyle": list_style_of(txBody, part),
            "paragraphs": paragraphs_of(txBody, part)}


def pic_of(shape, part, media):
    el = shape._element
    blipFill = one(el, "./p:blipFill")
    blip = one(blipFill, "./a:blip") if blipFill is not None else None
    srcRect = one(blipFill, "./a:srcRect") if blipFill is not None else None
    stretch = one(blipFill, "./a:stretch") is not None if blipFill is not None else False
    # a:stretch/a:fillRect (PR #971 round 1 m2): absent attributes are 0.
    fill_rect = one(blipFill, "./a:stretch/a:fillRect") if blipFill is not None else None
    alphaMod = one(blip, "./a:alphaModFix") if blip is not None else None
    embed = blip.get(f"{{{R}}}embed") if blip is not None else None

    def rel_media(rid):
        return media_target(part, media, rid)

    try:
        blob = shape.image.blob
        sha256 = hashlib.sha256(blob).hexdigest()
        ext, content_type = shape.image.ext, shape.image.content_type
    except Exception:
        # Types python-pptx cannot parse (the SVG fallback blip holds SVG
        # bytes): hash the rel target bytes instead.
        fb = rel_media(embed)
        sha256 = fb["sha256"] if fb else None
        ext = fb["ext"] if fb else None
        content_type = fb["contentType"] if fb else None
    svgBlip = one(blip, "./a:extLst/a:ext[@uri='{96DAC541-7B7A-43D3-8B79-37D633B846F1}']/*") \
        if blip is not None else None
    svg = None
    if svgBlip is not None:
        svg = rel_media(svgBlip.get(f"{{{R}}}embed"))
    crop_pptx = {}
    for attr in ("crop_left", "crop_top", "crop_right", "crop_bottom",
                 "crop_width", "crop_height"):
        try:
            crop_pptx[attr] = getattr(shape, attr)
        except Exception:
            crop_pptx[attr] = None
    spPr = one(el, "./p:spPr")
    return {"sha256": sha256, "ext": ext, "contentType": content_type,
            "svg": svg,
            "crop": crop_pptx,
            "stretch": stretch,
            "fillRect": ({k: opt_int(fill_rect.get(k)) or 0 for k in ("l", "t", "r", "b")}
                         if fill_rect is not None else None),
            "alphaMod": opt_int(alphaMod.get("amt")) if alphaMod is not None else None,
            "altText": cnv_pr_of(el)["descr"],
            "geometry": geometry_of(spPr), "fill": fill_of(spPr, part, media),
            "line": line_of(spPr), "shadow": shadow_of(spPr)}


BORDER_TAGS = (("l", "a:lnL"), ("r", "a:lnR"), ("t", "a:lnT"),
               ("b", "a:lnB"), ("tlToBr", "a:lnTlToBr"), ("blToTr", "a:lnBlToTr"))


def cell_of(tc, part):
    tcPr = one(tc, "./a:tcPr")
    borders = {}
    if tcPr is not None:
        for key, tag in BORDER_TAGS:
            borders[key] = stroke_of(one(tcPr, f"./{tag}"))
    txBody = one(tc, "./a:txBody")
    return {
        # Merge attributes are on a:tc, not a:tcPr (PR #976 round 1 M1).
        "gridSpan": opt_int(tc.get("gridSpan")),
        "rowSpan": opt_int(tc.get("rowSpan")),
        "hMerge": opt_bool(tc.get("hMerge")),
        "vMerge": opt_bool(tc.get("vMerge")),
        "margins": ({"l": opt_int(tcPr.get("marL")), "r": opt_int(tcPr.get("marR")),
                     "t": opt_int(tcPr.get("marT")), "b": opt_int(tcPr.get("marB"))}
                    if tcPr is not None else None),
        "anchor": tcPr.get("anchor") if tcPr is not None else None,
        "vert": tcPr.get("vert") if tcPr is not None else None,
        "fill": fill_of(tcPr), "borders": borders,
        "bodyPr": body_pr_of(txBody),
        "listStyle": list_style_of(txBody, part),
        "paragraphs": paragraphs_of(txBody, part),
    }


def table_of(shape, part):
    el = shape._element
    tbl = one(el, "./a:graphic/a:graphicData/a:tbl")
    if tbl is None:
        return {"error": "no a:tbl in graphicFrame"}
    tblPr = one(tbl, "./a:tblPr")
    grid = [opt_int(c.get("w")) for c in xp(tbl, "./a:tblGrid/a:gridCol")]
    rows = []
    for tr in xp(tbl, "./a:tr"):
        rows.append({"h": opt_int(tr.get("h")),
                     "cells": [cell_of(tc, part) for tc in xp(tr, "./a:tc")]})
    return {"firstRow": opt_bool(tblPr.get("firstRow")) if tblPr is not None else None,
            "bandRow": opt_bool(tblPr.get("bandRow")) if tblPr is not None else None,
            "styleId": (lambda e: e.text if e is not None else None)(
                one(tblPr, "./a:tableStyleId") if tblPr is not None else None),
            "grid": grid, "rows": rows}


KIND_BY_TYPE = {
    MSO_SHAPE_TYPE.AUTO_SHAPE: "sp",
    MSO_SHAPE_TYPE.TEXT_BOX: "sp",
    MSO_SHAPE_TYPE.PLACEHOLDER: "sp",
    MSO_SHAPE_TYPE.PICTURE: "pic",
    MSO_SHAPE_TYPE.TABLE: "table",
    MSO_SHAPE_TYPE.GROUP: "group",
    MSO_SHAPE_TYPE.CHART: "chart",
    MSO_SHAPE_TYPE.MEDIA: "media",
    MSO_SHAPE_TYPE.LINE: "line",
    MSO_SHAPE_TYPE.FREEFORM: "sp",
}


def shape_of(shape, part, media):
    el = shape._element
    st = shape.shape_type
    kind = KIND_BY_TYPE.get(st, f"other:{int(st)}")
    info = cnv_pr_of(el)
    rec = {"kind": kind,
           "id": info["id"], "name": info["name"],
           "rect": xfrm_of(el),
           "placeholder": placeholder_of(shape),
           "link": shape_link_of(el, part)}
    if kind == "sp":
        rec.update(sp_of(shape, part, media))
    elif kind == "pic":
        rec.update(pic_of(shape, part, media))
    elif kind == "table":
        rec.update(table_of(shape, part))
    elif kind == "group":
        rec["children"] = [shape_of(s, part, media) for s in shape.shapes]
    return rec


# ---------------------------------------------------------------- deck

def background_of(slide, media):
    cSld = one(slide._element, "./p:cSld")
    bgd = one(cSld, "./p:bg") if cSld is not None else None
    if bgd is None:
        return {"type": "none"}
    bgPr = one(bgd, "./p:bgPr")
    if bgPr is not None:
        fill = fill_of(bgPr, slide.part, media)
        if fill is not None:
            return fill
    if one(bgd, "./p:bgRef") is not None:
        return {"type": "ref"}
    return {"type": "none"}


def notes_of(slide):
    has_notes = any(r.reltype == RT.NOTES_SLIDE for r in slide.part.rels.values())
    if not has_notes:
        return None
    try:
        tf = slide.notes_slide.notes_text_frame
    except Exception:
        return None
    return "\n".join(p.text for p in tf.paragraphs)


def sections_of(pres):
    """Return (ordered section names, slide id -> section name)."""
    pres_el = pres.part._element
    sections = []
    owner = {}
    for sec in xp(pres_el, ".//p14:sectionLst/p14:section"):
        name = sec.get("name")
        sections.append(name)
        for s in xp(sec, "./p14:sldIdLst/p14:sldId"):
            owner[opt_int(s.get("id"))] = name
    return sections, owner


def iso(v):
    return v.isoformat() if v is not None and hasattr(v, "isoformat") else v


def core_of(pres):
    cp = pres.core_properties
    return {
        "title": cp.title, "subject": cp.subject, "author": cp.author,
        "comments": cp.comments, "keywords": cp.keywords,
        "lastModifiedBy": cp.last_modified_by,
        "revision": cp.revision, "version": cp.version,
        "category": cp.category, "contentStatus": cp.content_status,
        "identifier": cp.identifier, "language": cp.language,
        "created": iso(cp.created), "modified": iso(cp.modified),
        "lastPrinted": iso(cp.last_printed),
    }


def company_of(path):
    """`pres.company` lives in docProps/app.xml, which python-pptx ignores."""
    try:
        with zipfile.ZipFile(path) as zf:
            try:
                raw = zf.read("docProps/app.xml")
            except KeyError:
                return None
    except zipfile.BadZipFile:
        return None
    try:
        root = etree.fromstring(raw, parser=SAFE_PARSER)
    except etree.XMLSyntaxError:
        return None
    ns = {"ep": "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties",
          "vt": "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"}
    el = root.find("./ep:Company", ns)
    return el.text if el is not None else None


def media_of(path):
    """Map 'ppt/media/...' -> {sha256, size, contentType} straight from the zip."""
    out = {}
    try:
        zf = zipfile.ZipFile(path)
    except zipfile.BadZipFile:
        return out
    with zf:
        try:
            ct_raw = zf.read("[Content_Types].xml")
        except KeyError:
            ct_raw = None
        defaults, overrides = {}, {}
        if ct_raw is not None:
            try:
                ct = etree.fromstring(ct_raw, parser=SAFE_PARSER)
                cns = "http://schemas.openxmlformats.org/package/2006/content-types"
                for d in ct.findall(f"{{{cns}}}Default"):
                    defaults[(d.get("Extension") or "").lower()] = d.get("ContentType")
                for o in ct.findall(f"{{{cns}}}Override"):
                    overrides[(o.get("PartName") or "").lstrip("/")] = o.get("ContentType")
            except etree.XMLSyntaxError:
                pass
        for name in zf.namelist():
            if not name.startswith("ppt/media/"):
                continue
            blob = zf.read(name)
            ext = name.rsplit(".", 1)[-1].lower() if "." in name else ""
            out[name] = {"sha256": hashlib.sha256(blob).hexdigest(),
                         "contentType": overrides.get(name, defaults.get(ext))}
    return out


def media_target(part, media, rid):
    """The media part a relationship names: hash, extension, content type."""
    if part is None or rid is None or rid not in part.rels:
        return None
    rel = part.rels[rid]
    if rel.is_external:
        return {"url": rel.target_ref}
    entry = media.get(rel.target_partname.lstrip("/"))
    if entry is None:
        return None
    return {"ext": rel.target_partname.rsplit(".", 1)[-1].lower(),
            "sha256": entry["sha256"], "contentType": entry["contentType"]}


def slide_of(slide, section_name, media):
    return {"layout": slide.slide_layout.name,
            "hidden": (slide._element.get("show") == "0"),
            "section": section_name,
            "background": background_of(slide, media),
            "notes": notes_of(slide),
            "shapes": [shape_of(s, slide.part, media) for s in slide.shapes]}


def refuse_dtd(path):
    """Refuse a package with a DTD in any XML part (AGENTS.md safety rules).

    Every part is checked whatever its name or content type: a part is XML to
    this check when it starts with `<` after optional BOM and whitespace
    (UTF-16 parts are decoded first).
    """
    with zipfile.ZipFile(path) as zf:
        for name in zf.namelist():
            data = zf.read(name)
            if data[:2] in (b"\xff\xfe", b"\xfe\xff"):  # UTF-16 XML
                data = data.decode("utf-16", "replace").encode("utf-8")
            head = data.lstrip(b"\xef\xbb\xbf \t\r\n")
            if head.startswith(b"<") and b"<!DOCTYPE" in data.upper():
                raise SystemExit(f"{path}: {name} has a DTD; refusing to read it")


def theme_fonts_of(pres):
    """Major/minor Latin, East Asian and complex-script faces of master 1's theme."""
    try:
        theme = pres.slide_masters[0].part.part_related_by(RT.THEME)
    except (IndexError, KeyError):
        return None
    root = etree.fromstring(theme.blob, parser=SAFE_PARSER)
    out = {}
    for kind in ("major", "minor"):
        font = one(root, f".//a:fontScheme/a:{kind}Font")
        out[kind] = None if font is None else {
            tag: (lambda e: e.get("typeface") if e is not None else None)(one(font, f"./a:{tag}"))
            for tag in ("latin", "ea", "cs")}
    return out


def dump(path):
    refuse_dtd(path)
    pres = Presentation(path)
    media = media_of(path)
    sections, owner = sections_of(pres)
    return {"deck": {"slideSize": {"cx": int(pres.slide_width),
                                   "cy": int(pres.slide_height)},
                     "core": core_of(pres),
                     "company": company_of(path),
                     "rtl": opt_bool(pres.part._element.get("rtl")),
                     "themeFonts": theme_fonts_of(pres),
                     "sections": sections},
            "slides": [slide_of(s, owner.get(s.slide_id), media)
                       for s in pres.slides]}


def main(argv):
    if len(argv) < 2:
        raise SystemExit("usage: dump.py FILE.pptx [FILE.pptx ...]")
    json.dump([dump(path) for path in argv[1:]], sys.stdout, indent=1, default=str)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main(sys.argv)
