"""Spike S1 (ADR-0038): compare two render directories page by page.

Usage: python3 -I compare.py A_DIR B_DIR   (needs Pillow)

Pairs page-<N>.png files by page number and computes, per pair:
  (a) the mean absolute difference over RGB channels in 0..1;
  (b) the fraction of pixels whose max channel difference exceeds 0.1.
Outputs JSON to stdout, with a summary (max and p95 of both metrics over
the comparable pairs; p95 is nearest-rank).
"""

import json
import os
import re
import sys

SLIDE_RE = re.compile(r"^page-(\d+)\.png$")


def slides(d):
    out = {}
    for f in sorted(os.listdir(d)):
        m = SLIDE_RE.match(f)
        if m:
            out[int(m.group(1))] = os.path.join(d, f)
    return out


def metrics(pa, pb):
    from PIL import Image, ImageChops

    a = Image.open(pa).convert("RGB")
    b = Image.open(pb).convert("RGB")
    if a.size != b.size:
        return None, None, a.size, b.size
    d = ImageChops.difference(a, b)
    hist = d.histogram()  # 3 x 256 bins
    n = a.size[0] * a.size[1]
    total = sum(v * c for ch in range(3) for v, c in enumerate(hist[ch * 256:(ch + 1) * 256]))
    r, g, bl = d.split()
    mx = ImageChops.lighter(ImageChops.lighter(r, g), bl)
    changed = sum(mx.histogram()[26:])  # > 25.5
    return total / (n * 3 * 255), changed / n, a.size, b.size


def percentile(xs, p):
    if not xs:
        return None
    xs = sorted(xs)
    return xs[min(len(xs) - 1, max(0, -(-len(xs) * p // 1) - 1))]


def main(argv):
    if len(argv) != 3:
        raise SystemExit("usage: compare.py A_DIR B_DIR")
    ad, bd = argv[1], argv[2]
    a, b = slides(ad), slides(bd)
    pairs = []
    for n in sorted(set(a) | set(b)):
        rec = {"page": n}
        if n not in a:
            rec["error"] = f"missing in {ad}"
        elif n not in b:
            rec["error"] = f"missing in {bd}"
        else:
            mean, frac, sa, sb = metrics(a[n], b[n])
            rec["a"], rec["b"] = os.path.basename(a[n]), os.path.basename(b[n])
            rec["sizeA"], rec["sizeB"] = list(sa), list(sb)
            if mean is None:
                rec["sizeMismatch"] = True
            rec["meanAbsDiff"], rec["fracChanged"] = mean, frac
        pairs.append(rec)
    means = [p["meanAbsDiff"] for p in pairs if p.get("meanAbsDiff") is not None]
    fracs = [p["fracChanged"] for p in pairs if p.get("fracChanged") is not None]
    doc = {"a": os.path.abspath(ad), "b": os.path.abspath(bd), "pairs": pairs,
           "summary": {"pages": len(pairs), "compared": len(means),
                       "maxMean": max(means) if means else None,
                       "p95Mean": percentile(means, 0.95),
                       "maxFrac": max(fracs) if fracs else None,
                       "p95Frac": percentile(fracs, 0.95)}}
    json.dump(doc, sys.stdout, indent=1)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main(sys.argv)
