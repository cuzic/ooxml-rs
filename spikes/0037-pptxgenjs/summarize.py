"""Spike S1a (ADR-0037): print the noise summary table.

Usage: python3 -I summarize.py COMPARE_DIR

Reads <module>-noise-a.json and <module>-noise-b.json written by run-all.sh
(compare.py output) and prints max and p95 of both metrics per module.
"""

import glob
import json
import os
import sys


def main(argv):
    if len(argv) != 2:
        raise SystemExit("usage: summarize.py COMPARE_DIR")
    rows = []
    for path in sorted(glob.glob(os.path.join(argv[1], "*.json"))):
        base = os.path.basename(path)[:-len(".json")]
        if base.endswith("-noise-a"):
            module, noise = base[: -len("-noise-a")], "A"
        elif base.endswith("-noise-b"):
            module, noise = base[: -len("-noise-b")], "B"
        else:
            module, noise = base, "?"
        if noise == "A":
            noise = "A (rerender)"
        elif noise == "B":
            noise = "B (resave)"
        s = json.load(open(path))["summary"]
        rows.append((module, noise, s["compared"], s["maxMean"], s["p95Mean"],
                     s["maxFrac"], s["p95Frac"]))
    print(f"{'module':<12} {'noise':<11} {'n':>3} {'max mean':>10} {'p95 mean':>10} "
          f"{'max frac':>10} {'p95 frac':>10}")
    for module, noise, n, max_mean, p95_mean, max_frac, p95_frac in rows:
        fmt = lambda v: f"{v:.6f}" if v is not None else "-"
        print(f"{module:<12} {noise:<11} {n:>3} {fmt(max_mean):>10} {fmt(p95_mean):>10} "
              f"{fmt(max_frac):>10} {fmt(p95_frac):>10}")


if __name__ == "__main__":
    main(sys.argv)
