"""Write golden/<demo>.json from one sandbox run of the vendored demos (ADR-0038 § Conformance).

Usage: PYTHON -I make-golden.py RUN_DIR   (PYTHON: python-docx 1.2.0 + lxml)
RUN_DIR holds <topic>__<name>/ per demo, as spikes/0038-docxjs/in-container.sh writes it.
Each output is normalized (spikes/0038-docxjs/normalize.py) and dumped (dump.py). A demo that reads
an asset missing from upstream/demo/assets is written as {"skipped": "asset", "needs": [...]}.
The outputs are untrusted: they are read only by python-docx / lxml (no entity resolution).
"""
import glob, io, json, os, re, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "..", "..", "spikes", "0038-docxjs"))
from normalize import normalize
from dump import dump

def main(run):
    demo, gold = os.path.join(HERE, "upstream", "demo"), os.path.join(HERE, "golden")
    os.makedirs(gold, exist_ok=True)
    for old in glob.glob(os.path.join(gold, "*.json")): os.remove(old)
    counts = {}
    for ts in sorted(glob.glob(os.path.join(demo, "*", "*.ts"))):
        rel = os.path.relpath(ts, demo)[:-3]; id = rel.replace("/", "__")
        needs = sorted(p for p in set(re.findall(r"demo/assets/([\w./-]+)", open(ts, encoding="utf-8").read()))
                       if not os.path.exists(os.path.join(demo, "assets", p)))
        d = os.path.join(run, id)
        outs = sorted(glob.glob(os.path.join(d, "My Document.doc[xm]")))
        if needs: res = {"skipped": "asset", "needs": needs}
        elif open(os.path.join(d, "exit.txt")).read().strip() != "0" or len(outs) != 1:
            raise SystemExit(f"{id}: exit {open(os.path.join(d, 'exit.txt')).read().strip()}, outputs {outs}")
        else:
            with tempfile.NamedTemporaryFile(suffix=os.path.splitext(outs[0])[1]) as t:
                t.write(normalize(open(outs[0], "rb").read())); t.flush()
                res = dump(t.name)
        key = "skipped" if "skipped" in res else "dumped"; counts[key] = counts.get(key, 0) + 1
        with open(os.path.join(gold, id + ".json"), "w", encoding="utf-8") as f:
            json.dump(res, f, indent=1, sort_keys=True, ensure_ascii=False); f.write("\n")
    print(counts)

main(sys.argv[1])
