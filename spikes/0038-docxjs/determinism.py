"""Spike S1 item 2: compare run1 and run2 outputs of every demo.

Usage: python3 -I determinism.py OUT   -> prints a JSON summary
Zip level: entry order, names, mtimes, compress type, flags. Part level: parts whose bytes
differ; for those, the attribute/text tokens that differ, classified by (part kind, attribute).
Parts are only split by regex into tokens (no XML parsing, no entity resolution).
"""
import collections, glob, json, os, re, sys, zipfile

TOK = re.compile(r'([\w:.-]+)="([^"]*)"|>([^<>]+)<')

def toks(b):
    s = b.decode("utf-8", "replace")
    return [(m.group(1) or "#text", m.group(2) if m.group(1) else m.group(3)) for m in TOK.finditer(s)]

def kind(name):
    n = re.sub(r"\d+", "N", name)
    return n

def main(out):
    zipdiff = collections.Counter(); partdiff = collections.Counter(); attr = collections.Counter()
    examples = {}; files = 0; sizes_diff = 0; names = []
    for d in sorted(glob.glob(f"{out}/run1/*")):
        for f in sorted(os.listdir(d)):
            if not f.endswith((".docx", ".docm", ".dotx")): continue
            p1 = os.path.join(d, f); p2 = p1.replace("/run1/", "/run2/")
            files += 1
            a, b = zipfile.ZipFile(p1), zipfile.ZipFile(p2)
            ia, ib = a.infolist(), b.infolist()
            na, nb = [i.filename for i in ia], [i.filename for i in ib]
            if na != nb: zipdiff["entry order/names differ"] += 1
            if [i.date_time for i in ia] != [i.date_time for i in ib]: zipdiff["mtimes differ"] += 1
            if len({i.date_time for i in ia}) > 1: zipdiff["mtimes within one file differ"] += 1
            for fld in ("compress_type", "flag_bits", "external_attr", "create_system", "extra", "comment"):
                if [getattr(i, fld) for i in ia] != [getattr(i, fld) for i in ib]: zipdiff[fld + " differ"] += 1
            differing = False
            for n in set(na) & set(nb):
                x, y = a.read(n), b.read(n)
                if x == y: continue
                differing = True
                partdiff[kind(n)] += 1
                tx, ty = toks(x), toks(y)
                if len(tx) != len(ty): attr[(kind(n), "token count differs")] += 1; continue
                for (k1, v1), (k2, v2) in zip(tx, ty):
                    if v1 != v2:
                        key = (kind(n), k1)
                        attr[key] += 1
                        examples.setdefault(key, (v1[:60], v2[:60]))
            if differing: sizes_diff += 1
    print(json.dumps({"files": files, "files_with_any_part_diff": sizes_diff, "zip": zipdiff,
        "parts_differing": partdiff,
        "tokens": [{"part": k[0], "attr": k[1], "n": v, "example": examples.get(k)} for k, v in sorted(attr.items(), key=lambda kv: -kv[1])]}, indent=1))

main(sys.argv[1])
