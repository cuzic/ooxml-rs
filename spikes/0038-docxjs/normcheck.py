"""Spike S1 item 2: normalize run1/run2 of every demo into OUT/norm/, report which still differ.
Usage: python3 -I normcheck.py OUT"""
import collections, glob, io, os, re, sys, zipfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "packages", "docx", "test", "docxjs"))
import normalize as N
out = sys.argv[1]; eq = tot = 0; bad = collections.Counter(); badfiles = []
for p in sorted(glob.glob(out + "/run1/*/*.do*")) + sorted(glob.glob(out + "/run1/*/*.dotx")):
    q = p.replace("/run1/", "/run2/"); tot += 1
    a = N.normalize(open(p, "rb").read()); b = N.normalize(open(q, "rb").read())
    d = os.path.basename(os.path.dirname(p)); os.makedirs(f"{out}/norm/{d}", exist_ok=True)
    open(f"{out}/norm/{d}/{os.path.basename(p)}", "wb").write(a)
    if a == b: eq += 1; continue
    za, zb = zipfile.ZipFile(io.BytesIO(a)), zipfile.ZipFile(io.BytesIO(b))
    diff = [n for n in za.namelist() if n in zb.namelist() and za.read(n) != zb.read(n)]
    for n in diff: bad[re.sub(r"\d+", "N", n)] += 1
    badfiles.append((d, diff))
print(eq, "/", tot, "identical after normalization"); print(dict(bad)); print(badfiles)
