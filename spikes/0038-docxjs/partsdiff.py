"""Spike S1 item 1: diff every demo's normalized parts outside document/header/footer/footnote/endnote
against the normalized blank base, and correlate with the option keys the demo uses.

Usage: python3 -I partsdiff.py OUT   (needs lxml; OUT has blank-base/blank.docx, norm/, classification.json)
Writes OUT/partsdiff.json and prints a summary. XML is parsed with entities off; DTD parts skipped.
"""
import collections, glob, json, os, re, sys, zipfile
from lxml import etree

P = etree.XMLParser(resolve_entities=False, no_network=True, load_dtd=False)
SKIP = re.compile(r"^word/(document|footnotes|endnotes)\.xml$|^word/(header|footer)\d+\.xml$|^word/_rels/(document|footnotes|endnotes|header\d+|footer\d+)\.xml\.rels$|^\[Content_Types\]\.xml$|^word/(media|embeddings|fonts|charts|drawings|diagrams)/|^word/_rels/(fontTable|chart)|^word/(comments|commentsExtended|commentsIds|people)")

def parse(b):
    if b"<!DOCTYPE" in b: return None
    return etree.fromstring(b, P)

def lname(e): return etree.QName(e).localname

def style_map(r):
    return {s.get("{*}styleId") or next((v for k, v in s.attrib.items() if k.endswith("styleId")), None): etree.tostring(s, method="c14n") for s in r if lname(s) == "style"}

def children_sigs(r):
    return {lname(c) + (":" + next(iter(c.attrib.values()), "") if len(c.attrib) == 1 else ""): etree.tostring(c, method="c14n") for c in r if isinstance(c.tag, str)}

def num_sigs(r):
    out = {}
    for c in r:
        if not isinstance(c.tag, str): continue
        k = lname(c) + ":" + next((v for kk, v in c.attrib.items() if kk.endswith("Id")), "")
        out[k] = etree.tostring(c, method="c14n")
    return out

def keyed(part, r):
    if part == "word/styles.xml":
        return {(c.get("{http://schemas.openxmlformats.org/wordprocessingml/2006/main}styleId") or lname(c)): etree.tostring(c, method="c14n") for c in r if isinstance(c.tag, str)}
    if part == "word/numbering.xml": return num_sigs(r)
    if part == "word/fontTable.xml":
        return {c.get("{http://schemas.openxmlformats.org/wordprocessingml/2006/main}name") or lname(c): etree.tostring(c, method="c14n") for c in r if isinstance(c.tag, str)}
    return children_sigs(r)

def main(out):
    base = zipfile.ZipFile(out + "/blank-base/blank.docx")
    bparts = {n: base.read(n) for n in base.namelist() if not SKIP.match(n)}
    cls = json.load(open(out + "/classification.json"))
    res = {}
    for d in sorted(glob.glob(out + "/norm/*")):
        id_ = os.path.basename(d); f = glob.glob(d + "/*")[0]
        z = zipfile.ZipFile(f)
        parts = {n: z.read(n) for n in z.namelist() if not SKIP.match(n)}
        r = {"added_parts": sorted(set(parts) - set(bparts)), "removed_parts": sorted(set(bparts) - set(parts)), "changed": {}}
        for n in sorted(set(parts) & set(bparts)):
            if parts[n] == bparts[n]: continue
            a, b = parse(bparts[n]), parse(parts[n])
            if a is None or b is None: r["changed"][n] = "DTD-skipped"; continue
            ka, kb = keyed(n, a), keyed(n, b)
            if ka == kb and ka: r["changed"][n] = {"same_children_other_diff": True}; continue
            r["changed"][n] = {"added": sorted(set(kb) - set(ka)), "removed": sorted(set(ka) - set(kb)), "modified": sorted(k for k in set(ka) & set(kb) if ka[k] != kb[k]),
                               "attrs_changed": dict(a.attrib) != dict(b.attrib)}
        res[id_] = r
    json.dump(res, open(out + "/partsdiff.json", "w"), indent=1)
    # summary
    print("demos:", len(res))
    ex = collections.Counter(); chg = collections.Counter(); add = collections.Counter()
    for r in res.values():
        for n in r["added_parts"]: add[re.sub(r"\d+", "N", n)] += 1
        for n in r["removed_parts"]: ex[n] += 1
        for n in r["changed"]: chg[n] += 1
    print("demos with part changed vs blank:", dict(chg)); print("added part kinds:", dict(add)); print("removed:", dict(ex))
    print("demos with no difference at all outside document/hdr/ftr/notes:", sum(1 for r in res.values() if not r["added_parts"] and not r["removed_parts"] and not r["changed"]))
    # option lift: for each changed part, option keys present in the most differing demos
    KEYMIN = 3
    for part in chg:
        dem = {k for k, r in res.items() if part in r["changed"]}
        non = set(res) - dem
        cnt = collections.Counter(); cnn = collections.Counter()
        for k in dem:
            for o in cls[k]["option_keys"]: cnt[o] += 1
        for k in non:
            for o in cls[k]["option_keys"]: cnn[o] += 1
        cand = [(o, c, cnn[o]) for o, c in cnt.items() if c >= max(KEYMIN, len(dem) // 3) and cnn[o] <= len(non) // 10]
        print(f"\n{part}: {len(dem)} demos; keys frequent in them and rare elsewhere (key, in-diff, in-same): {sorted(cand, key=lambda x: -x[1])[:12]}")
main(sys.argv[1])
