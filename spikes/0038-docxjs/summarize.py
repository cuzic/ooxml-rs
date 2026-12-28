"""Spike S1 item 3: noise statistics over the LibreOffice batch.

Usage: python3 -I summarize.py OUT   (needs Pillow; OUT/lo/out/<id>/{a1,a2,b}/page-N.png from lo-batch.sh)
Writes OUT/lo/summary.json and prints: page counts, noise A (a1 vs a2: same file rendered twice),
noise B (a1 vs b: upstream file vs LibreOffice re-save), per-page max and nearest-rank p95/p99,
and the documents whose page count changed in B. Metrics as compare.py: mean abs RGB diff (0..1) and
fraction of pixels whose max channel diff exceeds 0.1.
"""
import glob, json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import compare

def pct(xs, p):
    xs = sorted(xs); import math
    return xs[min(len(xs) - 1, max(0, math.ceil(len(xs) * p) - 1))] if xs else None

def run(out):
    rows = {}; A = {"mean": [], "frac": []}; B = {"mean": [], "frac": []}; pc_changed = []; unrendered = []
    for d in sorted(glob.glob(out + "/lo/out/*")):
        id_ = os.path.basename(d)
        pa1, pa2, pb = (compare.slides(f"{d}/{x}") for x in ("a1", "a2", "b"))
        r = {"pages_a1": len(pa1), "pages_a2": len(pa2), "pages_b": len(pb), "A": [], "B": []}
        if not pa1: unrendered.append(id_)
        for n in sorted(pa1):
            if n in pa2:
                m, f, *_ = compare.metrics(pa1[n], pa2[n]); r["A"].append([m, f]); A["mean"].append(m); A["frac"].append(f)
            if n in pb:
                m, f, sa, sb = compare.metrics(pa1[n], pb[n])
                if m is None: r["B"].append(["size", str(sa), str(sb)]); continue
                r["B"].append([m, f]); B["mean"].append(m); B["frac"].append(f)
        if len(pa1) != len(pb): pc_changed.append((id_, len(pa1), len(pb)))
        rows[id_] = r
    tot = sum(r["pages_a1"] for r in rows.values())
    s = {"documents": len(rows), "unrendered": unrendered, "pages": tot, "pages_per_doc_max": max((r["pages_a1"] for r in rows.values()), default=0),
         "A": {k: {"n": len(v), "max": max(v, default=None), "p95": pct(v, .95), "p99": pct(v, .99)} for k, v in A.items()},
         "B": {k: {"n": len(v), "max": max(v, default=None), "p95": pct(v, .95), "p99": pct(v, .99)} for k, v in B.items()},
         "pagecount_changed_by_resave": pc_changed,
         "B_top10_by_frac": sorted(((max((p[1] for p in r["B"] if p[0] != "size"), default=0), i) for i, r in rows.items()), reverse=True)[:10]}
    json.dump({"summary": s, "rows": rows}, open(out + "/lo/summary.json", "w"), indent=1)
    print(json.dumps(s, indent=1))

run(sys.argv[1])
