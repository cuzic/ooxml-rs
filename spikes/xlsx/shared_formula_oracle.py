#!/usr/bin/env python3
"""ADR-0023 oracle 5, phase 1: LibreOffice expansion of a shared-formula group.

Takes no arguments and no external files. Writes a synthetic 2x2 shared-formula
workbook (zero-valued stale caches, constant inputs), has the pinned LibreOffice
recalculate it in a fresh profile, exports one flat ODS (FODS), and checks every
formula and value against hand-derived expectations.

Run only as `python3 -I spikes/xlsx/shared_formula_oracle.py` (CI, see
.github/workflows/xlsx-shared-formula-oracle.yml). Environment (all set by the
workflow, nothing is taken from the command line): RUNNER_TEMP, LO_VERSION,
LO_SHA256, GITHUB_SHA, GITHUB_REF, GITHUB_RUN_ID, LANG, TZ.

Local check without LibreOffice (stdlib only, synthetic data only):

    SHARED_FORMULA_ORACLE_SELFTEST=1 python3 -I spikes/xlsx/shared_formula_oracle.py

The self-test (positive control plus the negative tests: stale zero cache,
missing follower text, one-axis shift, DTD) also runs first in CI.

Sheet1 layout (all inputs are constants, the stale caches are 0):

    A1=1 B1=2 C1=5      D1:E2 is one shared group, master D1
    A2=3 B2=4 C2=6        D1: A1+$C1*100+B$4
    B4=7 C4=8             D2/E1/E2: the same text translated by the group
"""
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import zipfile
from xml.parsers import expat

SHEET = "Sheet1"
INPUTS = {"A1": 1, "B1": 2, "C1": 5, "A2": 3, "B2": 4, "C2": 6, "B4": 7, "C4": 8}
MASTER = "D1"
GROUP_REF = "D1:E2"
MASTER_TEXT = "A1+$C1*100+B$4"
# Hand-derived. Relative columns/rows move with the cell; $C and row 4 are fixed
# on one axis each (column absolute / row absolute), so the one-axis shift is
# visible. Values: 1+500+7, 2+500+8, 3+600+7, 4+600+8.
EXPECTED_FORMULAS = {
    "D1": "of:=[.A1]+[.$C1]*100+[.B$4]",
    "E1": "of:=[.B1]+[.$C1]*100+[.C$4]",
    "D2": "of:=[.A2]+[.$C2]*100+[.B$4]",
    "E2": "of:=[.B2]+[.$C2]*100+[.C$4]",
}
EXPECTED_VALUES = {"D1": 508.0, "E1": 510.0, "D2": 610.0, "E2": 612.0}
EXPECTED_VALUES.update({k: float(v) for k, v in INPUTS.items()})

# The only formula grammar accepted: of:= then single-cell local references,
# integer literals and + *.
FORMULA_SUBSET = re.compile(r"^of:=(?:\[\.\$?[A-Z]{1,3}\$?[0-9]+\]|[0-9]+|[+*])+$")

TABLE = "urn:oasis:names:tc:opendocument:xmlns:table:1.0"
OFFICE = "urn:oasis:names:tc:opendocument:xmlns:office:1.0"
META = "urn:oasis:names:tc:opendocument:xmlns:meta:1.0"


class Mismatch(Exception):
    pass


# --- deterministic input ---------------------------------------------------

def sheet_xml(master_text=MASTER_TEXT):
    def num(ref, v):
        return f'<c r="{ref}"><v>{v}</v></c>'

    def f(ref, body):
        return f'<c r="{ref}">{body}<v>0</v></c>'

    shared = f't="shared" ref="{GROUP_REF}" si="0"'
    rows = {
        1: [num("A1", 1), num("B1", 2), num("C1", 5),
            f("D1", f"<f {shared}>{master_text}</f>"), f("E1", '<f t="shared" si="0"/>')],
        2: [num("A2", 3), num("B2", 4), num("C2", 6),
            f("D2", '<f t="shared" si="0"/>'), f("E2", '<f t="shared" si="0"/>')],
        4: [num("B4", 7), num("C4", 8)],
    }
    body = "".join(f'<row r="{r}">{"".join(cs)}</row>' for r, cs in sorted(rows.items()))
    return ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
            '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
            '<dimension ref="A1:E4"/>'
            f"<sheetData>{body}</sheetData></worksheet>")


def build_xlsx():
    ns = "http://schemas.openxmlformats.org/"
    parts = [
        ("[Content_Types].xml",
         '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
         f'<Types xmlns="{ns}package/2006/content-types">'
         '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
         '<Default Extension="xml" ContentType="application/xml"/>'
         '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
         '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
         "</Types>"),
        ("_rels/.rels",
         '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
         f'<Relationships xmlns="{ns}package/2006/relationships">'
         f'<Relationship Id="rId1" Type="{ns}officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>'
         "</Relationships>"),
        ("xl/workbook.xml",
         '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
         f'<workbook xmlns="{ns}spreadsheetml/2006/main" xmlns:r="{ns}officeDocument/2006/relationships">'
         f'<sheets><sheet name="{SHEET}" sheetId="1" r:id="rId1"/></sheets></workbook>'),
        ("xl/_rels/workbook.xml.rels",
         '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
         f'<Relationships xmlns="{ns}package/2006/relationships">'
         f'<Relationship Id="rId1" Type="{ns}officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>'
         "</Relationships>"),
        ("xl/worksheets/sheet1.xml", sheet_xml()),
    ]
    import io
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        for name, text in parts:
            zi = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            zi.compress_type = zipfile.ZIP_STORED
            zi.create_system = 3
            zi.external_attr = 0o644 << 16
            z.writestr(zi, text.encode("utf-8"))
    return buf.getvalue()


# --- FODS verifier ----------------------------------------------------------

def col_name(i):
    s = ""
    i += 1
    while i:
        i, r = divmod(i - 1, 26)
        s = chr(65 + r) + s
    return s


def parse_fods(data):
    """Return ({cell: (formula|None, value_type|None, value|None)}, generator).

    Expat decides the encoding (BOM / XML declaration), so a UTF-16 DOCTYPE is
    seen like a UTF-8 one. Any DOCTYPE or entity declaration is rejected.
    """
    p = expat.ParserCreate(namespace_separator=" ")
    p.buffer_text = True

    def reject(*_a):
        raise Mismatch("DTD or entity declaration in FODS")

    p.StartDoctypeDeclHandler = reject
    p.EntityDeclHandler = reject
    p.ExternalEntityRefHandler = reject
    p.SkippedEntityHandler = reject

    cells = {}
    state = {"table": 0, "row": 0, "col": 0, "rep_r": 1, "in_gen": False, "gen": ""}

    def start(name, a):
        if name == f"{TABLE} table":
            state["table"] += 1
            state["row"] = 0
        elif state["table"] != 1:
            return
        elif name == f"{TABLE} table-row":
            state["col"] = 0
            state["rep_r"] = int(a.get(f"{TABLE} number-rows-repeated", "1"))
        elif name in (f"{TABLE} table-cell", f"{TABLE} covered-table-cell"):
            rep = int(a.get(f"{TABLE} number-columns-repeated", "1"))
            vt = a.get(f"{OFFICE} value-type")
            fm = a.get(f"{TABLE} formula")
            if vt is not None or fm is not None:
                if rep != 1 or state["rep_r"] != 1:
                    raise Mismatch("repeated cell with content")
                ref = f"{col_name(state['col'])}{state['row'] + 1}"
                cells[ref] = (fm, vt, a.get(f"{OFFICE} value"))
            state["col"] += rep
        elif name == f"{META} generator":
            state["in_gen"] = True

    def end(name):
        if name == f"{TABLE} table-row" and state["table"] == 1:
            state["row"] += state["rep_r"]
        elif name == f"{META} generator":
            state["in_gen"] = False

    def chars(t):
        if state["in_gen"]:
            state["gen"] += t

    p.StartElementHandler, p.EndElementHandler, p.CharacterDataHandler = start, end, chars
    try:
        p.Parse(data, True)
    except expat.ExpatError as e:
        raise Mismatch(f"FODS is not well-formed: {e}")
    if state["table"] != 1:
        raise Mismatch(f"expected exactly one table, found {state['table']}")
    return cells, state["gen"].strip()


def verify(cells):
    """Raise Mismatch unless cells equal the hand-derived expectations."""
    for ref in sorted(set(cells) - set(EXPECTED_VALUES)):
        raise Mismatch(f"unexpected cell {ref}: {cells[ref]!r}")
    for ref, want in EXPECTED_VALUES.items():
        if ref not in cells:
            raise Mismatch(f"{ref}: missing")
        fm, vt, val = cells[ref]
        if vt != "float":
            raise Mismatch(f"{ref}: value type {vt!r}, expected float")
        try:
            got = float(val)
        except (TypeError, ValueError):
            raise Mismatch(f"{ref}: value {val!r} is not numeric")
        if got != want:
            raise Mismatch(f"{ref}: value {got!r}, expected {want!r}")
        if ref in EXPECTED_FORMULAS:
            if not fm:
                raise Mismatch(f"{ref}: formula text missing")
            if not FORMULA_SUBSET.match(fm):
                raise Mismatch(f"{ref}: formula {fm!r} outside the accepted subset")
            if fm != EXPECTED_FORMULAS[ref]:
                raise Mismatch(f"{ref}: formula {fm!r}, expected {EXPECTED_FORMULAS[ref]!r}")
        elif fm is not None:
            raise Mismatch(f"{ref}: unexpected formula {fm!r}")


# --- self-test ---------------------------------------------------------------

def synthetic_fods(formulas=None, values=None, prolog=""):
    formulas = dict(EXPECTED_FORMULAS, **(formulas or {}))
    values = dict(EXPECTED_VALUES, **(values or {}))
    rows = []
    for r in range(1, 5):
        cs = []
        for c in range(5):
            ref = f"{col_name(c)}{r}"
            if ref not in values:
                cs.append("<table:table-cell/>")
                continue
            fa = f' table:formula="{formulas[ref]}"' if formulas.get(ref) is not None and ref in formulas else ""
            cs.append(f'<table:table-cell{fa} office:value-type="float" office:value="{values[ref]!r}"/>')
        rows.append(f"<table:table-row>{''.join(cs)}</table:table-row>")
    return (f'{prolog}<office:document xmlns:office="{OFFICE}" xmlns:table="{TABLE}" xmlns:meta="{META}">'
            "<office:meta><meta:generator>synthetic</meta:generator></office:meta>"
            f'<office:body><office:spreadsheet><table:table table:name="{SHEET}">{"".join(rows)}'
            "</table:table></office:spreadsheet></office:body></office:document>")


def self_test():
    head = '<?xml version="1.0" encoding="UTF-8"?>\n'
    ok = synthetic_fods(prolog=head).encode()
    verify(parse_fods(ok)[0])  # positive control

    def must_reject(label, data):
        try:
            verify(parse_fods(data)[0])
        except Mismatch:
            return
        raise AssertionError(f"verifier accepted: {label}")

    must_reject("stale zero cache", synthetic_fods(values={"D1": 0.0}, prolog=head).encode())
    must_reject("missing follower text", synthetic_fods(formulas={"E1": None}, prolog=head).encode())
    must_reject("one-axis shift",
                synthetic_fods(formulas={"E1": "of:=[.B1]+[.$C1]*100+[.B$4]"}, prolog=head).encode())
    must_reject("wrong value type", synthetic_fods(prolog=head).replace(
        'value-type="float" office:value="508.0"', 'value-type="string" office:value="508.0"').encode())
    must_reject("outside subset", synthetic_fods(formulas={"E1": "of:=[.B1]+SUM([.A1:.A2])"}, prolog=head).encode())
    dtd = '<!DOCTYPE office:document [<!ENTITY x "y">]>\n'
    must_reject("DTD utf-8", (head + dtd + synthetic_fods()).encode())
    u16 = '<?xml version="1.0" encoding="UTF-16"?>\n' + dtd + synthetic_fods()
    must_reject("DTD utf-16", u16.encode("utf-16"))
    must_reject("DTD utf-16le no declaration", (dtd + synthetic_fods()).encode("utf-16-le"))
    # the input itself carries stale zero caches and an empty follower <f/>
    x = sheet_xml()
    assert x.count("<v>0</v>") == 4 and x.count('<f t="shared" si="0"/>') == 3
    assert build_xlsx() == build_xlsx()
    print("self-test ok")


# --- LibreOffice run ------------------------------------------------------------

XCU = """<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<item oor:path="/org.openoffice.Office.Calc/Formula/Load"><prop oor:name="OOXMLRecalcMode" oor:op="fuse"><value>0</value></prop></item>
<item oor:path="/org.openoffice.Office.Calc/Formula/Load"><prop oor:name="ODFRecalcMode" oor:op="fuse"><value>0</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="MacroSecurityLevel" oor:op="fuse"><value>2</value></prop></item>
</oor:items>
"""


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def main():
    self_test()
    if os.environ.get("SHARED_FORMULA_ORACLE_SELFTEST") == "1":
        return 0
    temp = os.environ["RUNNER_TEMP"]
    lo_version = os.environ["LO_VERSION"]
    out = os.path.join(temp, "shared-formula-oracle")
    work = os.path.join(temp, "shared-formula-oracle-work")
    for d in (out, work):
        shutil.rmtree(d, ignore_errors=True)
        os.makedirs(d)
    exe = shutil.which("soffice") or sys.exit("soffice not found")
    version = subprocess.run([exe, "--version"], capture_output=True, text=True, check=True,
                             timeout=120).stdout.strip()
    if lo_version not in version:
        sys.exit(f"soffice reports {version!r}, expected {lo_version}")
    tgz = os.path.join(temp, f"LibreOffice_{lo_version}_Linux_x86-64_deb.tar.gz")
    with open(tgz, "rb") as f:
        tgz_sha = sha256(f.read())
    if tgz_sha != os.environ["LO_SHA256"]:
        sys.exit("tarball checksum differs from the pinned one")

    xlsx = build_xlsx()
    input_path = os.path.join(out, "input.xlsx")
    with open(input_path, "wb") as f:
        f.write(xlsx)

    profile = os.path.join(work, "profile")
    os.makedirs(os.path.join(profile, "user"))
    with open(os.path.join(profile, "user", "registrymodifications.xcu"), "w") as f:
        f.write(XCU)
    conv = os.path.join(work, "conv")
    os.makedirs(conv)
    subprocess.run([exe, f"-env:UserInstallation=file://{profile}", "--headless", "--convert-to",
                    "fods:OpenDocument Spreadsheet Flat XML", "--outdir", conv, input_path],
                   check=True, capture_output=True, timeout=300)
    produced = os.listdir(conv)
    if produced != ["input.fods"]:
        sys.exit(f"expected exactly input.fods, got {produced!r}")
    with open(os.path.join(conv, "input.fods"), "rb") as f:
        fods = f.read()
    with open(os.path.join(out, "raw.fods"), "wb") as f:
        f.write(fods)

    provenance = {
        "github_sha": os.environ.get("GITHUB_SHA"),
        "github_ref": os.environ.get("GITHUB_REF"),
        "github_run_id": os.environ.get("GITHUB_RUN_ID"),
        "libreoffice_version": version,
        "libreoffice_tarball_sha256": tgz_sha,
        "locale": {k: os.environ.get(k) for k in ("LANG", "LC_ALL")},
        "timezone": os.environ.get("TZ"),
        "input_sha256": sha256(xlsx),
        "fods_sha256": sha256(fods),
        "fods_generator": None,
        "status": "observed",
    }
    cells, provenance["fods_generator"] = None, None
    error = None
    try:
        cells, provenance["fods_generator"] = parse_fods(fods)
    except Mismatch as e:
        error = str(e)
    # Observations are written before they are compared with the expectations.
    rows = []
    for ref in sorted(cells or {}, key=lambda r: (int(re.sub(r"\D", "", r)), r)):
        fm, vt, val = cells[ref]
        rows.append({"cell": f"{SHEET}!{ref}", "formula": fm, "value_type": vt, "value": val})
    with open(os.path.join(out, "observed.json"), "w", encoding="utf-8") as f:
        json.dump({"provenance": provenance, "rows": rows}, f, indent=2)
        f.write("\n")
    with open(os.path.join(out, "rows.tsv"), "w", encoding="utf-8") as f:
        for r in rows:
            f.write(f"{r['cell']}\t{r['formula'] or ''}\t{r['value_type']}\t{r['value']}\n")
    if error is None:
        try:
            verify(cells)
        except Mismatch as e:
            error = str(e)
    provenance["status"] = "ok" if error is None else f"MISMATCH: {error}"
    with open(os.path.join(out, "provenance.json"), "w", encoding="utf-8") as f:
        json.dump(provenance, f, indent=2)
        f.write("\n")
    if error is not None:
        print(provenance["status"], file=sys.stderr)
        return 1
    print("shared-formula oracle ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
