#!/usr/bin/env python3
"""ADR-0039 section 9 harness: run every corpus case with real openpyxl 3.1.5 and with ooxml_rs.openpyxl.

usage: harness.py [--py PYTHON] [--work DIR] [--write | --check] [-v] [case-name ...]
PYTHON must have openpyxl==3.1.5 and the ooxml_rs wheel installed. Cases and fixtures are third-party-style
input: they only run in `python -I` subprocesses. --write regenerates docs/compat/openpyxl.md, --check fails
when it differs. Exit status 1 when any case is `fail`.
"""
import argparse
import ast
import json
import os
import subprocess
import sys
import tempfile
import zipfile
import xml.etree.ElementTree as ET
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10 (the CI abi3 floor)
    import tomli as tomllib

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
SCOREBOARD = REPO / "docs" / "compat" / "openpyxl.md"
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
    p = sh(py, HERE / "runner.py", mode, case, HERE, env=env)
    log = [json.loads(line) for line in rec.read_text().splitlines()] if rec.exists() else []
    status = {0: "ok", 42: "unsupported", 43: "refused"}.get(p.returncode, "error")
    return status, out, log, p.stderr.strip()


def readback(py, xlsx, work, boxes=False):  # boxes: ADR-0039 M3 CM, a case with BOXES = True compares note box sizes
    j = work / (xlsx.parent.name + "-" + xlsx.stem + ".json")
    p = sh(py, HERE / "dump.py", xlsx, j, *(["boxes"] if boxes else []))
    if p.returncode:
        return {"$error": p.stderr.strip()[-300:]}
    return json.loads(j.read_text())


def same(a, b, strict=False):
    """Equality of JSON values; strict (the record logs) also tells `2` from `2.0`."""
    if isinstance(a, bool) != isinstance(b, bool):
        return False
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return a == b and (not strict or type(a) is type(b))
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(same(a[k], b[k], strict) for k in a)
    if isinstance(a, list):
        return len(a) == len(b) and all(same(x, y, strict) for x, y in zip(a, b))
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


def decode(v):
    """TOML has no null: `{ "$null" = true }` stands for None; `"<absent>"` is kept as is."""
    if v == {"$null": True}:
        return None
    return [decode(x) for x in v] if isinstance(v, list) else v


USED = set()  # (case, path) pairs of `expect` that matched a diff, for the stale-entry warning


def covered(case, path, compat, known):
    """A diff is known when an entry of the case pins its path and the compat value is exactly the pinned one:
    a changed behaviour is a `fail` again."""
    for k in known:
        if k["case"] == case and path in k["expect"] and same(decode(k["expect"][path]), compat, True):
            USED.add((case, path))
            return True
    return False


def classify(case, diffs, known):
    return [d for d in diffs if not covered(case, d[0], d[2], known)]


LOCAL_FILES = {"xl/workbook.xml", "xl/styles.xml", "xl/sharedStrings.xml", "xl/_rels/workbook.xml.rels",
               "[Content_Types].xml", "xl/calcChain.xml", "docProps/app.xml"}
NS_MAIN = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
NS_REL = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"


def sheet_parts(z):
    """sheet name -> part name, from the (repository-owned) fixture's workbook.xml and its rels."""
    wbx = ET.fromstring(z.read("xl/workbook.xml"))
    rels = {r.get("Id"): r.get("Target") for r in ET.fromstring(z.read("xl/_rels/workbook.xml.rels"))}
    return {s.get("name"): "xl/" + rels[s.get(NS_REL + "id")].lstrip("/").removeprefix("xl/")
            for s in wbx.iter(NS_MAIN + "sheet")}


def locality(fixture, out, touched):
    """ADR-0001 check (section 9): every part the case did not declare touched is byte-identical to the input.
    Workbook-level parts (workbook.xml, styles, shared strings, ...) may change; worksheet parts of sheets not in
    TOUCHED_SHEETS may not."""
    with zipfile.ZipFile(fixture) as a, zipfile.ZipFile(out) as b:
        pa, pb = {n: a.read(n) for n in a.namelist()}, {n: b.read(n) for n in b.namelist()}
        free = {part for name, part in sheet_parts(a).items() if name in touched}
    bad = [n for n in sorted(pa) if n not in LOCAL_FILES and n not in free and pb.get(n) != pa[n]]
    return [(f"locality|{n}", "identical", "changed or missing") for n in bad]


INTROSPECT = (
    "import json; from ooxml_rs.openpyxl import _core; "
    "print(json.dumps({c: sorted(n for n in vars(getattr(_core, c)) if not n.startswith('_')) "
    "for c in ('Workbook', 'Worksheet', 'Cell')}))"
)


def scoreboard(py, rows):
    attrs = json.loads(sh(py, "-c", INTROSPECT).stdout)
    tally = {s: sum(1 for r in rows if r[1] == s) for s in ("pass", "known", "unsupported", "fail")}
    out = [
        "# openpyxl compatibility scoreboard (ADR-0039)",
        "",
        "Generated by `bindings/python/tests/openpyxl_compat/harness.py --write`; CI runs it with `--check`.",
        "Each corpus case runs with openpyxl 3.1.5 and with `ooxml_rs.openpyxl`; both outputs are read back with",
        "openpyxl 3.1.5 and compared (ADR-0039 section 9). Known differences are listed in",
        "`bindings/python/tests/openpyxl_compat/known-differences.toml`.",
        "",
        ", ".join(f"{k}={v}" for k, v in tally.items()) + f" (total {len(rows)})",
        "",
        "| case | result | detail |",
        "| --- | --- | --- |",
    ]
    out += [f"| {n} | {st} | {d.replace('|', '/')} |" for n, st, d in rows]
    out += ["", "## Supported attributes (M1, unit C1)", "", "| class | attributes |", "| --- | --- |"]
    out += [f"| {c} | {', '.join(f'`{n}`' for n in names)} |" for c, names in attrs.items()]
    out += ["| module | `load_workbook` |", ""]
    return "\n".join(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--py", default=sys.executable)
    ap.add_argument("--work")
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("-v", action="store_true")
    ap.add_argument("--dump-diffs", help="write every diff of every case to this JSON file (to author known-differences)")
    ap.add_argument("cases", nargs="*")
    a = ap.parse_args()
    work = Path(a.work or tempfile.mkdtemp(prefix="opx-compat-"))
    work.mkdir(parents=True, exist_ok=True)
    inputs = work / "inputs"
    inputs.mkdir(exist_ok=True)
    r = sh(a.py, HERE / "gen_inputs.py", inputs)
    assert r.returncode == 0, r.stderr
    known = tomllib.loads((HERE / "known-differences.toml").read_text()).get("difference", [])
    for k in known:  # no glob entries: every known difference pins its values
        if "expect" not in k:
            sys.exit(f"known-differences.toml: entry of {k.get('case')!r} has no `expect` (globs are not allowed)")
    classified = set()
    cases = sorted(HERE.glob("corpus/*/*.py"), key=lambda c: (c.parent.name != "own", c.name))
    if a.cases:
        cases = [c for c in cases if c.stem in a.cases]
    rows = []
    alldiffs = {}
    for case in cases:
        m = meta(case)
        us, uout, ulog, uerr = run_case(a.py, "real", case, work, inputs)
        cs, cout, clog, cerr = run_case(a.py, "compat", case, work, inputs)
        if us != "ok":
            rows.append((case.stem, "fail", f"upstream run failed: {uerr[-200:]}"))
            continue
        if cs == "unsupported":
            if m.get("KNOWN_UNSUPPORTED") and m["KNOWN_UNSUPPORTED"] in cerr:
                rows.append((case.stem, "known", f"compat raises UnsupportedFeatureError: {m['KNOWN_UNSUPPORTED']} (ADR section 10)"))
                continue
            rows.append((case.stem, "unsupported", cerr.replace("UNSUPPORTED: ", "").splitlines()[0][:110]))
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
            if not same(x, y, True):
                diffs.append((f"record|{i}|{x[0]}", x[1], y[1]))
        if len(ulog) != len(clog):
            diffs.append(("record|length", len(ulog), len(clog)))
        up, co = readback(a.py, uout, work, m.get("BOXES")), readback(a.py, cout, work, m.get("BOXES"))
        if "$error" in up or "$error" in co:
            rows.append((case.stem, "fail", f"readback: {up.get('$error') or co.get('$error')}"))
            continue
        cached_input = {}
        if m.get("FIXTURE"):
            cached_input = readback(a.py, FIXDIR / m["FIXTURE"], work)["cached"]
            diffs += locality(FIXDIR / m["FIXTURE"], cout, m.get("TOUCHED_SHEETS", []))
        diffs += diff(up, co, m, cached_input)
        rest = classify(case.stem, diffs, known)
        classified.add(case.stem)
        alldiffs[case.stem] = diffs
        if not diffs:
            rows.append((case.stem, "pass", ""))
        elif not rest:
            ks = sorted({k["reason"] for k in known if k["case"] == case.stem})
            rows.append((case.stem, "known", "; ".join(ks)[:160]))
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
    code = 1 if tally["fail"] else 0
    if not a.cases:  # n2: a pinned path that no diff used is stale (compat now matches upstream there)
        for k in known:
            if k["case"] in classified:
                for path in k["expect"]:
                    if (k["case"], path) not in USED:
                        print(f"warning: known-differences.toml: {k['case']}: unused path {path!r}", file=sys.stderr)
    if a.dump_diffs:
        Path(a.dump_diffs).write_text(json.dumps(alldiffs))
    if a.cases:
        return code  # the scoreboard covers the whole corpus
    board = scoreboard(a.py, rows)
    if a.write:
        SCOREBOARD.write_text(board, encoding="utf-8")
    elif a.check and (not SCOREBOARD.exists() or SCOREBOARD.read_text(encoding="utf-8") != board):
        print(f"{SCOREBOARD} is out of date: run harness.py --write", file=sys.stderr)
        code = 1
    return code


if __name__ == "__main__":
    sys.exit(main())
