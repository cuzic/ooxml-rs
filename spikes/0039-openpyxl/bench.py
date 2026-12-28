#!/usr/bin/env python3
"""ADR-0039 S1 section 8 measurements. Run through tools/heavy.sh; prints a markdown table.

usage: bench.py [--py PYTHON] [--work DIR] [--reps 3]
Every number carries the 1-minute load average sampled right before and after the run (== `uptime`).
"""
import argparse
import json
import os
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent


def load():
    return float(Path("/proc/loadavg").read_text().split()[0])


def child(py, mode, bench, work, variant=None):
    env = {"PATH": os.environ.get("PATH", ""), "PYTHONWARNINGS": "ignore", "OPX_INVALIDATION": variant or "workbook"}
    l0 = load()
    p = subprocess.run([py, "-I", HERE / "bench_child.py", mode, bench, work, HERE / "proto"], env=env, capture_output=True, text=True)
    if p.returncode:
        sys.exit(p.stderr)
    return json.loads(p.stdout)["seconds"], (l0 + load()) / 2


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--py", default=sys.executable)
    ap.add_argument("--work")
    ap.add_argument("--only", help="bench key: write|read|rmw")
    ap.add_argument("--reps", type=int, default=3)
    a = ap.parse_args()
    work = a.work or tempfile.mkdtemp(prefix="opx-bench-")
    os.makedirs(work, exist_ok=True)
    subprocess.run([a.py, "-I", HERE / "gen_bench_inputs.py", work], check=True, env={"PATH": os.environ["PATH"]})
    plan = [
        ("write 10,000 cells (`ws.cell(r,c).value = v`)", "write", [("openpyxl 3.1.5", "real", None), ("proto", "compat", "workbook")]),
        ("iter_rows read 100,000 cells", "read", [("openpyxl 3.1.5", "real", None), ("proto", "compat", "workbook")]),
        ("read-modify-write 10,000 rows", "rmw", [("openpyxl 3.1.5", "real", None), ("proto invalidate per-workbook", "compat", "workbook"),
                                                  ("proto invalidate per-sheet", "compat", "sheet"), ("proto invalidate per-cell", "compat", "cell")]),
    ]
    print("| benchmark | variant | median s | runs s | load avg (1 min) |\n| --- | --- | --- | --- | --- |")
    for title, bench, variants in plan:
        if a.only and a.only != bench:
            continue
        for name, mode, var in variants:
            res = [child(a.py, mode, bench, work, var) for _ in range(a.reps)]
            secs = [r[0] for r in res]
            print(f"| {title} | {name} | {statistics.median(secs):.3f} | {', '.join(f'{s:.3f}' for s in secs)} | {', '.join(f'{r[1]:.2f}' for r in res)} |", flush=True)


if __name__ == "__main__":
    main()
