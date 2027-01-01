"""Spike S1 (ADR-0038 § Semantic comparison): python-docx dump of a .docx (body, sections, notes, used styles with their definitions, docDefaults, settings).

Usage: python3 -I dump.py FILE.docx > dump.json   (needs python-docx, lxml)

Dates, ids (rsid, bookmark ids, drawing ids, relationship ids), part names and
zip metadata are left out. Direct properties are dumped as canonical dicts of
the OOXML property elements; runs also get `eff` (effective b/i/u/strike/sz/
color/font/highlight/caps/vertAlign resolved through character style,
paragraph style, basedOn chain and docDefaults). Parts holding a DOCTYPE are
skipped. python-docx's parser does not resolve entities.
"""
import hashlib, json, sys
from docx import Document
from docx.oxml.ns import qn
from lxml import etree

W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
WP = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
SKIP_ATTR = {"rsidR", "rsidRPr", "rsidRDefault", "rsidP", "rsidTr", "rsidSect", "paraId", "textId"}

def X(el, expr): return etree._Element.xpath(el, expr, namespaces={"w": W})

def ln(e): return etree.QName(e).localname

def props(e):
    """Canonical dict of a property element: child local name -> attrs / nested."""
    if e is None: return None
    out = {}
    for c in e:
        if not isinstance(c.tag, str): continue
        a = {ln_a(k): v for k, v in c.attrib.items() if ln_a(k) not in SKIP_ATTR}
        sub = props(c) if len(c) else None
        v = {**a, **({"_": sub} if sub else {})} if (a or sub) else True
        out.setdefault(ln(c), v) if ln(c) not in out else out.__setitem__(ln(c), [out[ln(c)], v] if not isinstance(out[ln(c)], list) else out[ln(c)] + [v])
    return out

def ln_a(k): return etree.QName(k).localname

class Ctx:
    def __init__(self, d):
        self.d = d
        st = d.part.package  # noqa
        self.styles = {}
        for s in d.styles.element.findall(qn("w:style")):
            self.styles[s.get(qn("w:styleId"))] = s
        dd = d.styles.element.find(qn("w:docDefaults"))
        self.dd_r = dd.find(".//" + qn("w:rPr")) if dd is not None else None
        self.tbl_styles = set()  # w:tblStyle of every table met in any story (body, headers, footers, notes)
        self.numbering = None
        try: self.numbering = d.part.numbering_part.element
        except Exception: pass

    def default_id(self, kind):
        """styleId of the default style of a type (`w:default` on, e.g. Normal, TableNormal), or None."""
        for sid, s in self.styles.items():
            if s.get(qn("w:type")) == kind and s.get(qn("w:default")) in ("1", "true", "on"): return sid
        return None

    def chain(self, sid):
        out = []
        while sid and sid in self.styles and len(out) < 20:
            out.append(self.styles[sid])
            b = self.styles[sid].find(qn("w:basedOn"))
            sid = b.get(qn("w:val")) if b is not None else None
        return out

    def eff(self, rpr_el, pstyle, rstyle):
        # lowest priority first: docDefaults, paragraph style chain, run style chain, direct;
        # a paragraph without pStyle (or a run without rStyle) gets the default style of its type (review M1 of #963)
        pstyle = pstyle or self.default_id("paragraph"); rstyle = rstyle or self.default_id("character")
        layers = [self.dd_r] + [s.find(qn("w:rPr")) for s in reversed(self.chain(pstyle))] \
            + [s.find(qn("w:rPr")) for s in reversed(self.chain(rstyle))] + [rpr_el]
        res = {}
        for l in layers:
            if l is None: continue
            for c in l:
                if not isinstance(c.tag, str): continue
                n = ln(c)
                if n in ("b", "i", "strike", "caps", "smallCaps", "dstrike"):
                    res[n] = c.get(qn("w:val"), "true") not in ("0", "false", "off")
                elif n in ("u", "color", "highlight", "vertAlign", "sz", "szCs", "lang"):
                    res[n] = c.get(qn("w:val"))
                elif n == "rFonts":
                    res["font"] = {ln_a(k): v for k, v in c.attrib.items()}
        return res

    def num(self, numid, ilvl):
        if self.numbering is None or numid is None: return None
        n = X(self.numbering, f'w:num[@w:numId="{numid}"]')
        if not n: return {"numId_missing": True}
        a = n[0].find(qn("w:abstractNumId")).get(qn("w:val"))
        lvl = X(self.numbering, f'w:abstractNum[@w:abstractNumId="{a}"]/w:lvl[@w:ilvl="{ilvl}"]')
        ov = X(n[0], f'w:lvlOverride[@w:ilvl="{ilvl}"]/w:startOverride/@w:val')
        if not lvl: return {"lvl_missing": True}
        g = lambda t: (lvl[0].find(qn(t)).get(qn("w:val")) if lvl[0].find(qn(t)) is not None else None)
        return {"fmt": g("w:numFmt"), "text": g("w:lvlText"), "start": g("w:start"),
                "startOverride": ov[0] if ov else None, "level": int(ilvl),
                "lvl": props(lvl[0])}  # the whole level: lvlJc, suff, isLgl, pPr, rPr, ...

def rel_target(part, rid):
    r = part.rels.get(rid)
    if r is None: return None
    return r.target_ref if r.is_external else "internal:" + str(r.target_part.partname).rsplit(".", 1)[-1] + ":" + hashlib.sha256(r.target_part.blob).hexdigest()[:12]

def run_dump(ctx, part, r, pstyle):
    rpr = r.find(qn("w:rPr"))
    rs = rpr.find(qn("w:rStyle")).get(qn("w:val")) if rpr is not None and rpr.find(qn("w:rStyle")) is not None else None
    items = []
    for c in r:
        if not isinstance(c.tag, str): continue
        n = ln(c)
        if n == "t": items.append(c.text or "")
        elif n == "tab": items.append("\t")
        elif n == "br": items.append({"br": c.get(qn("w:type"), "line")})
        elif n == "cr": items.append("\n")
        elif n == "noBreakHyphen": items.append("\u2011")
        elif n == "footnoteReference": items.append({"footnoteRef": c.get(qn("w:id"))})
        elif n == "endnoteReference": items.append({"endnoteRef": c.get(qn("w:id"))})
        elif n == "instrText": items.append({"instr": (c.text or "").strip()})
        elif n == "fldChar": items.append({"fldChar": c.get(qn("w:fldCharType"))})
        elif n == "sym": items.append({"sym": dict((ln_a(k), v) for k, v in c.attrib.items())})
        elif n in ("lastRenderedPageBreak", "rPr"): pass
        elif n == "drawing":
            ext = c.find(".//" + "{%s}extent" % WP)
            blip = c.find(".//{%s}blip" % A)
            d = {"drawing": "inline" if c.find("{%s}inline" % WP) is not None else "anchor",
                 "cx": ext.get("cx") if ext is not None else None, "cy": ext.get("cy") if ext is not None else None}
            if blip is not None:
                rid = blip.get("{%s}embed" % R)
                try:
                    ip = part.related_parts[rid]
                    d["image"] = {"sha256": hashlib.sha256(ip.blob).hexdigest()[:16], "ct": ip.content_type}
                except Exception: d["image"] = "missing"
            items.append(d)
        else: items.append({"other": n})
    out = {"style": rs, "props": props(rpr), "eff": ctx.eff(rpr, pstyle, rs), "items": items}
    return out

def para_dump(ctx, part, p):
    ppr = p.find(qn("w:pPr"))
    ps = ppr.find(qn("w:pStyle")).get(qn("w:val")) if ppr is not None and ppr.find(qn("w:pStyle")) is not None else None
    d = {"t": "p", "style": ps, "props": props(ppr), "content": []}
    npr = ppr.find(qn("w:numPr")) if ppr is not None else None
    if npr is not None:
        nid = npr.find(qn("w:numId")); il = npr.find(qn("w:ilvl"))
        d["numbering"] = ctx.num(nid.get(qn("w:val")) if nid is not None else None, il.get(qn("w:val")) if il is not None else "0")
    def walk(e, into):
        for c in e:
            if not isinstance(c.tag, str): continue
            n = ln(c)
            if n == "r": into.append({"run": run_dump(ctx, part, c, ps)})
            elif n == "hyperlink":
                h = {"hyperlink": {"anchor": c.get(qn("w:anchor")),
                                   "target": rel_target(part, c.get("{%s}id" % R)) if c.get("{%s}id" % R) else None, "content": []}}
                walk(c, h["hyperlink"]["content"]); into.append(h)
            elif n == "bookmarkStart": into.append({"bookmark": c.get(qn("w:name"))})
            elif n == "fldSimple": 
                h = {"fldSimple": c.get(qn("w:instr")), "content": []}; walk(c, h["content"]); into.append(h)
            elif n in ("sdt",):
                sc = c.find(qn("w:sdtContent"))
                s = {"sdt": props(c.find(qn("w:sdtPr"))), "content": []}
                if sc is not None: walk(sc, s["content"])
                into.append(s)
            elif n in ("ins", "del", "smartTag"): 
                h = {n: dict((ln_a(k), v) for k, v in c.attrib.items() if ln_a(k) not in ("id", "date")), "content": []}; walk(c, h["content"]); into.append(h)
            elif n in ("pPr", "bookmarkEnd", "proofErr"): pass
            else: into.append({"other": n})
    walk(p, d["content"])
    return d

def block(ctx, part, e):
    n = ln(e)
    if n == "p": return para_dump(ctx, part, e)
    if n == "tbl":
        tp = e.find(qn("w:tblPr")); ts = tp.find(qn("w:tblStyle")) if tp is not None else None
        eff = {}  # tblPr children resolved through the table style chain (TableNormal when none), direct last
        for l in [s.find(qn("w:tblPr")) for s in reversed(ctx.chain(ts.get(qn("w:val")) if ts is not None else ctx.default_id("table")))] + [tp]:
            for k, v in (props(l) or {}).items(): eff[k] = v
        eff.pop("tblStyle", None)
        if ts is not None: ctx.tbl_styles.add(ts.get(qn("w:val")))
        t = {"t": "tbl", "props": props(tp), "eff": eff,
             "grid": [g.get(qn("w:w")) for g in e.findall(qn("w:tblGrid") + "/" + qn("w:gridCol"))], "rows": []}
        for tr in e.findall(qn("w:tr")):
            row = {"props": props(tr.find(qn("w:trPr"))), "cells": []}
            for tc in tr.findall(qn("w:tc")):
                row["cells"].append({"props": props(tc.find(qn("w:tcPr"))), "content": blocks(ctx, part, tc)})
            t["rows"].append(row)
        return t
    if n == "sdt":
        sc = e.find(qn("w:sdtContent"))
        return {"t": "sdt", "props": props(e.find(qn("w:sdtPr"))), "content": blocks(ctx, part, sc) if sc is not None else []}
    if n == "sectPr": return {"t": "sectPr", **sect_props(e)}
    return {"t": "other", "name": n}

def blocks(ctx, part, e):
    return [block(ctx, part, c) for c in e if isinstance(c.tag, str) and ln(c) not in ("tcPr", "sdtPr", "sdtEndPr")]

def sect_props(sp):
    return {"props": props(sp)}

def style_dump(ctx, sid):
    """A style definition: name, type, basedOn/next/link and its pPr/rPr/tblPr/trPr/tcPr as canonical dicts."""
    e = ctx.styles[sid]
    def val(t):
        c = e.find(qn("w:" + t))
        return c.get(qn("w:val")) if c is not None else None
    out = {"name": val("name"), "type": e.get(qn("w:type")), "basedOn": val("basedOn"), "next": val("next"), "link": val("link")}
    for t in ("pPr", "rPr", "tblPr", "trPr", "tcPr"):
        out[t] = props(e.find(qn("w:" + t)))
    return out

def hf_text(ctx, hf):
    try:
        if hf.is_linked_to_previous: return "linked"
        return blocks(ctx, hf.part, hf._element)
    except Exception as ex: return f"ERR:{type(ex).__name__}"

def note_parts(ctx, d, reltype):
    out = {}
    for rel in d.part.rels.values():
        if rel.reltype.endswith("/" + reltype):
            root = etree.fromstring(rel.target_part.blob, etree.XMLParser(resolve_entities=False, no_network=True)) if b"<!DOCTYPE" not in rel.target_part.blob else None
            if root is None: return "SKIPPED_DOCTYPE"
            for n in root:
                if isinstance(n.tag, str):
                    out[n.get(qn("w:id"))] = {"type": n.get(qn("w:type")), "content": blocks(ctx, rel.target_part, n)}
    return out

def dump(path):
    try:
        d = Document(path)
    except ValueError as ex:  # .docm: python-docx refuses the macro-enabled main content type
        if "macroEnabled" not in str(ex): raise
        import io, zipfile
        zi = zipfile.ZipFile(path); bio = io.BytesIO()
        with zipfile.ZipFile(bio, "w") as zo:
            for i in zi.infolist():
                b = zi.read(i)
                if i.filename == "[Content_Types].xml":
                    b = b.replace(b"application/vnd.ms-word.document.macroEnabled.main+xml", b"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml")
                zo.writestr(i.filename, b)
        bio.seek(0); d = Document(bio)
    ctx = Ctx(d)
    cp = d.core_properties
    out = {"core": {k: getattr(cp, k) for k in ("title", "subject", "author", "keywords", "comments", "category", "last_modified_by", "revision", "language", "content_status")}}
    body = d.element.body
    out["body"] = blocks(ctx, d.part, body)
    out["sections"] = []
    for s in d.sections:
        sec = {"start": str(s.start_type), "orientation": str(s.orientation),
               "page_w": s.page_width.twips if s.page_width is not None else None, "page_h": s.page_height.twips if s.page_height is not None else None,
               "margins": {k: (getattr(s, k).twips if getattr(s, k) is not None else None) for k in ("left_margin", "right_margin", "top_margin", "bottom_margin", "gutter", "header_distance", "footer_distance")},
               "different_first_page": s.different_first_page_header_footer,
               "header": hf_text(ctx, s.header), "footer": hf_text(ctx, s.footer),
               "first_header": hf_text(ctx, s.first_page_header), "first_footer": hf_text(ctx, s.first_page_footer),
               "even_header": hf_text(ctx, s.even_page_header), "even_footer": hf_text(ctx, s.even_page_footer)}
        out["sections"].append(sec)
    out["footnotes"] = note_parts(ctx, d, "footnotes")
    out["endnotes"] = note_parts(ctx, d, "endnotes")
    used = set()
    def collect(x):
        if isinstance(x, dict):
            if "style" in x and x["style"]: used.add(x["style"])
            for v in x.values(): collect(v)
        elif isinstance(x, list):
            for v in x: collect(v)
    collect(out)
    used |= ctx.tbl_styles  # every table met above, in the body, headers, footers and notes
    for kind in ("paragraph", "character", "table", "numbering"):  # the defaults apply to everything without a style
        if ctx.default_id(kind): used.add(ctx.default_id(kind))
    out["styles_used"] = {s: style_dump(ctx, s) for s in sorted(used) if s in ctx.styles}
    # docDefaults, every style a used style is based on, and the settings part (rsids left out)
    based = {b.get(qn("w:styleId")) for s in used for b in ctx.chain(s)} - used
    out["styles_based_on"] = {s: style_dump(ctx, s) for s in sorted(based)}
    dd = d.styles.element.find(qn("w:docDefaults"))
    out["doc_defaults"] = props(dd)
    st = props(d.settings.element) or {}
    out["settings"] = {k: v for k, v in st.items() if k != "rsids"}
    # python-docx's own reading of paragraph-format lengths (item 4): twips or ERR
    pf = []
    for p in d.paragraphs:
        f = p.paragraph_format; row = {}
        for k in ("left_indent", "right_indent", "first_line_indent", "space_before", "space_after", "line_spacing"):
            try:
                v = getattr(f, k); row[k] = None if v is None else (v.twips if hasattr(v, "twips") else v)
            except Exception as ex: row[k] = f"ERR:{type(ex).__name__}"
        pf.append(row)
    out["pyd_paragraph_format"] = pf
    return out

if __name__ == "__main__":
    json.dump(dump(sys.argv[1]), sys.stdout, indent=1, sort_keys=True, ensure_ascii=False)
    sys.stdout.write("\n")
