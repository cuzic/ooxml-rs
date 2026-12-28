#!/usr/bin/env python3
"""ADR-0039 section 9 harness (S1): run every case with real openpyxl 3.1.5 and with the prototype shim.

usage: harness.py [--py PYTHON] [--work DIR] [case-name ...]
PYTHON must have openpyxl==3.1.5 and the ooxml_rs wheel installed. The cases and fixtures are read
only through `python -I` subprocesses.
"""
import argparse
import ast
import fnmatch
import json
import os
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
FIXDIR = REPO / "reference" / "fixtures" / "xlsx"


def sh(py, *args, env=None, timeout=300):
    e = {"PATH": os.environ.get("PATH", ""), "PYTHONWARNINGS": "ignore", **(env or {})}
    return subprocess.run([py, "-I", *map(str, args)], env=e, capture_output=True, text=True, timeout=timeout)


def meta(case):
    out = {}
    for n in ast.parse(case.read_text()).body:
        if isinstance(n, ast.Assign) and len(n.targets) == 1 and getattr(n.targets[0], "id", "").isupper():
            try:
                out[n.targets[0].id] = ast.literal_eval(n.value)
            except ValueError:
                pass
    return out


def run_case(py, mode, case, work, inputs):
    d = work / mode
    d.mkdir(parents=True, exist_ok=True)
    out, rec = d / f"{case.stem}.xlsx", d / f"{case.stem}.rec"
    rec.unlink(missing_ok=True)
    env = {"OUT": str(out), "RECORD": str(rec), "INPUTS": str(inputs), "FIXDIR": str(FIXDIR)}
    p = sh(py, HERE / "runner.py", mode, case, HERE / "proto", HERE, env=env)
    log = [json.loads(line) for line in rec.read_text().splitlines()] if rec.exists() else []
    status = {0: "ok", 42: "unsupported", 43: "refused"}.get(p.returncode, "error")
    return status, out, log, p.stderr.strip()


def readback(py, xlsx, work):
    j = work / (xlsx.parent.name + "-" + xlsx.stem + ".json")
    p = sh(py, HERE / "dump.py", xlsx, j)
    if p.returncode:
        return {"$error": p.stderr.strip()[-300:]}
    return json.loads(j.read_text())


def same(a, b):
    if isinstance(a, bool) != isinstance(b, bool):
        return False
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return a == b
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(same(a[k], b[k]) for k in a)
    if isinstance(a, list):
        return len(a) == len(b) and all(same(x, y) for x, y in zip(a, b))
    return a == b


def flatten(prefix, o, out):
    if isinstance(o, dict) and not any(k.startswith("$") for k in o):
        for k, v in o.items():
            flatten(f"{prefix}|{k}", v, out)
    else:
        out[prefix] = o
    return out


def diff(up, co, meta_, cached_input):
    """Differences between two read-back dumps, applying the data_only rule (ADR section 9)."""
    diffs = []
    fa, fb = flatten("formulas", up["formulas"], {}), flatten("formulas", co["formulas"], {})
    for mode in ("formulas", "cached"):
        if mode == "cached" and meta_.get("STRUCTURAL"):
            continue
        a, b = flatten(mode, up[mode], {}), flatten(mode, co[mode], {})
        for k in sorted(a.keys() | b.keys()):
            if k in a and k in b and same(a[k], b[k]):
                continue
            if mode == "cached" and k not in a:
                # upstream drops cached values; ooxml-rs keeps them (rule), only for unchanged formula cells
                parts = k.split("|")
                sheet, cell = parts[1], parts[3] if len(parts) > 4 and parts[2] == "cells" else None
                fkey = f"formulas|{sheet}|cells|{cell}|v"
                inp = cached_input.get(sheet, {}).get("cells", {}).get(cell)
                if cell and inp and fkey in fa and same(fa[fkey], fb.get(fkey)) and same(b.get(f"cached|{sheet}|cells|{cell}|v"), inp["v"]):
                    continue  # the rule covers v, dt and nf of that cell
            diffs.append((k, a.get(k, "<absent>"), b.get(k, "<absent>")))
    return diffs


def classify(case, diffs, known):
    covered = lambda path: any(k["case"] == case and fnmatch.fnmatchcase(path, k["path"]) for k in known)
    rest = [d for d in diffs if not covered(d[0])]
    return rest


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--py", default=sys.executable)
    ap.add_argument("--work")
    ap.add_argument("--json")
    ap.add_argument("-v", action="store_true")
    ap.add_argument("cases", nargs="*")
    a = ap.parse_args()
    work = Path(a.work or tempfile.mkdtemp(prefix="opx-s1-"))
    work.mkdir(parents=True, exist_ok=True)
    inputs = work / "inputs"
    inputs.mkdir(exist_ok=True)
    r = sh(a.py, HERE / "gen_inputs.py", inputs)
    assert r.returncode == 0, r.stderr
    known = tomllib.loads((HERE / "known_differences.toml").read_text()).get("difference", [])
    cases = sorted((HERE / "cases" / "own").glob("*.py"))
    if a.cases:
        cases = [c for c in cases if c.stem in a.cases]
    rows = []
    for case in cases:
        m = meta(case)
        us, uout, ulog, uerr = run_case(a.py, "real", case, work, inputs)
        cs, cout, clog, cerr = run_case(a.py, "compat", case, work, inputs)
        if us != "ok":
            rows.append((case.stem, "fail", f"upstream run failed: {uerr[-200:]}"))
            continue
        if cs == "unsupported":
            rows.append((case.stem, "unsupported", cerr.replace("UNSUPPORTED: ", "")[:110]))
            continue
        if cs == "refused":
            if m.get("KNOWN_REFUSAL") and m["KNOWN_REFUSAL"] in cerr:
                rows.append((case.stem, "known", f"compat refuses with {m['KNOWN_REFUSAL']} (ADR section 2, section 10)"))
                continue
            rows.append((case.stem, "fail", f"compat refused: {cerr.splitlines()[-1][:160]}"))
            continue
        if cs != "ok":
            rows.append((case.stem, "fail", f"compat run raised: {cerr.splitlines()[-1][:160] if cerr else '?'}"))
            continue
        diffs = []
        for i, (x, y) in enumerate(zip(ulog, clog)):
            if not same(x, y):
                diffs.append((f"record|{i}|{x[0]}", x[1], y[1]))
        if len(ulog) != len(clog):
            diffs.append(("record|length", len(ulog), len(clog)))
        up, co = readback(a.py, uout, work), readback(a.py, cout, work)
        if "$error" in up or "$error" in co:
            rows.append((case.stem, "fail", f"readback: {up.get('$error') or co.get('$error')}"))
            continue
        cached_input = {}
        if m.get("FIXTURE"):
            cached_input = readback(a.py, FIXDIR / m["FIXTURE"], work)["cached"]
        diffs += diff(up, co, m, cached_input)
        rest = classify(case.stem, diffs, known)
        if not diffs:
            rows.append((case.stem, "pass", ""))
        elif not rest:
            ks = sorted({k["reason"] for k in known if k["case"] == case.stem})
            rows.append((case.stem, "known", "; ".join(ks)[:110]))
        else:
            if a.v:
                for d in rest:
                    print("   ", d, file=sys.stderr)
            k, x, y = rest[0]
            rows.append((case.stem, "fail", f"{len(rest)} diff(s); first {k}: upstream={x!r} compat={y!r}"[:230]))
    w = max(len(r[0]) for r in rows)
    print(f"{'case'.ljust(w)}  result       detail")
    for n, s, d in rows:
        print(f"{n.ljust(w)}  {s.ljust(11)}  {d}")
    tally = {s: sum(1 for r in rows if r[1] == s) for s in ("pass", "known", "unsupported", "fail")}
    print("\n" + ", ".join(f"{k}={v}" for k, v in tally.items()) + f" (total {len(rows)})")
    if a.json:
        Path(a.json).write_text(json.dumps(rows))
    return 1 if tally["fail"] else 0


if __name__ == "__main__":
    sys.exit(main())
