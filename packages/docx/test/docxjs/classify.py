"""Classify the vendored docx 9.21.0 demos as M1 / M2 / later / not planned (ADR-0038 § Conformance).

Usage: python3 -I classify.py DEMO_DIR CONTRACT NAMES [--check CLASSIFICATION]   > classification.json
       python3 -I classify.py --extract UPSTREAM_SRC                                > upstream-names.json
  DEMO_DIR     upstream/demo (the vendored copy)
  CONTRACT     packages/docx/docxjs-option-contracts.mjs (the generated M1 contract)
  NAMES        upstream-names.json, extracted once from src/ of the docx 9.21.0 tag (the source is not vendored)
  --check      regenerate and fail when CLASSIFICATION differs (CI job docx-docxjs)

Adapted from spikes/0038-docxjs/classify.py: the M1 names and options now come from the contract.
Regex only (comments and strings stripped); an option key is matched by name, not by the object it
belongs to. A key that upstream declares only under the later / not-planned entries (charts, shapes,
bibliography, ...) is not counted: a demo that needs such an entry already imports from it (review m1 of #956). A demo takes the latest milestone among everything it uses (M1 < M2 < later < not planned):
- an import from a not-planned / later sub-entry, or patchDocument (M2);
- an imported name or `new X(` that the contract does not export (later);
- an option key that upstream declares (`readonly key?:` in src) but the contract lists nowhere (later;
  M2 for keys declared under src/patcher/ in a demo that calls patchDocument);
- `Enum.MEMBER` whose value is outside the contract's values or in enumValuesNotInPlan (later);
- a Packer call with a prettify argument other than false/NONE (the contract refuses it).
- a demo in USAGE_OUTSIDE_CONTRACT: its names are in the contract, its usage is not (later, with the reason).
Shorthand properties (`{ wrapText }`) count as option keys. Values passed as plain strings instead of enum members are not checked.
"""
import collections, json, os, re, sys

NOT_PLANNED_ENTRIES = {"docx/layout", "docx/html", "docx/macros", "docx/bibliography", "docx/signature-lines", "docx/editor"}
LATER_ENTRIES = {"docx/shapes", "docx/charts", "docx/math", "docx/watermarks", "docx/embedded-files"}
M2_NAMES = {"patchDocument", "PatchType", "IPatch", "ImagePatch"}
ENTRY_EXTRA = {"Packer", "TabStopPosition"}  # exported by the entry, not listed in the contract
# Demos whose option names are all in the contract but whose usage is not: the same name is an option of another
# object, or the value has a shape the contract does not take (review m2 of #963). Each is `later`, with its reason.
# Each entry is (reason, (section, key, option)): the contract option the demo uses that the contract lacks; `main` fails
# when the contract gains it (review m1 of #963), so the demo is moved by hand. None: a value shape, not an option.
USAGE_OUTSIDE_CONTRACT = {
    "footnotes-and-endnotes__notes-with-their-content": ("FootnoteReferenceRun({ children }): the contract takes the id only", ("classes", "FootnoteReferenceRun", "children")),
    "footnotes-and-endnotes__tables-in-notes": ("EndnoteReferenceRun({ children }): the contract takes the id only", ("classes", "EndnoteReferenceRun", "children")),
    "lists__lists-with-their-own-definitions": ("numbering.reference is an object (a definition), not a string", None),
    "styles__character-styles": ("TextRun `style` (a character style): `style` is a Paragraph option in the contract", ("classes", "TextRun", "style")),
    "styles__default-and-paragraph-styles": ("styles run.underline.color: `color` is a contract option of other objects", ("nested", "styles.run.underline", "color")),
    "styles__paragraph-styles": ("styles run.underline.color: `color` is a contract option of other objects", ("nested", "styles.run.underline", "color")),
    "text__highlighting-text": ("TextRun font: { name }: `name` is a contract option of other objects", ("nested", "TextRun.font", "name")),
}
ORDER = ["M1", "M2", "later", "not planned"]

def check_usage_table(c):
    # a renamed contract class or nested key must fail here, not pass silently (review n1 of #963)
    missing = [i for i, (_, p) in USAGE_OUTSIDE_CONTRACT.items() if p and (p[1] not in c[p[0]])]
    if missing: sys.exit(f"the contract has no {missing} entry named in USAGE_OUTSIDE_CONTRACT: update the table")
    stale = [i for i, (_, p) in USAGE_OUTSIDE_CONTRACT.items() if p and p[2] in c[p[0]].get(p[1], [])]
    if stale: sys.exit(f"the contract now has the option USAGE_OUTSIDE_CONTRACT lists for {stale}: reclassify them")

def load_contract(path):
    s = open(path, encoding="utf-8").read()
    c = json.loads(s[s.index("{"):s.rindex("}") + 1])
    check_usage_table(c)
    names = set(c["classes"]) | {k for k, v in c["enums"].items() if v} | set(c["functions"]) | ENTRY_EXTRA
    keys = {k for v in c["classes"].values() for k in v} | {k for v in c["nested"].values() for k in v}
    keys |= {seg.rstrip("[]") for path in c["nested"] for seg in path.split(".")}
    enums = {k: set(v) - set(c["enumValuesNotInPlan"].get(k, [])) for k, v in c["enums"].items() if v}
    return names, keys, enums

def extract_upstream(src):
    """Option names and enum values of upstream's src/: names[kind] = sorted keys; kind is core or patcher."""
    keys, pkeys, enums = set(), set(), {}
    skip = {e.split("/")[1] for e in NOT_PLANNED_ENTRIES | LATER_ENTRIES}
    for dp, _, fs in os.walk(src):
        top = os.path.relpath(dp, src).split(os.sep)[0]
        for f in fs:
            if not f.endswith(".ts") or f.endswith(".spec.ts"): continue
            s = open(os.path.join(dp, f), encoding="utf-8").read()
            found = set(re.findall(r"\breadonly\s+(\w+)\??\s*:", s))
            if top == "patcher": pkeys.update(found)
            elif top not in skip: keys.update(found)
            for m in re.finditer(r"export const (\w+) = \{([^}]*)\}", s):
                enums.setdefault(m.group(1), {}).update(dict(re.findall(r"\b(\w+):\s*\"([^\"]*)\"", m.group(2))))
    return {"keys": sorted(keys - pkeys), "patcherKeys": sorted(pkeys),
            "enums": {k: dict(sorted(v.items())) for k, v in sorted(enums.items())}}

def load_upstream(path):
    n = json.load(open(path, encoding="utf-8"))
    return set(n["keys"]), set(n["patcherKeys"]), n["enums"]

def strip(src):
    out, i, n = [], 0, len(src)
    while i < n:
        c, nx = src[i], src[i + 1] if i + 1 < n else ""
        if c == "/" and nx == "*": j = src.find("*/", i + 2); i = n if j < 0 else j + 2
        elif c == "/" and nx == "/": j = src.find("\n", i); i = n if j < 0 else j
        elif c in "\"'`":
            j = i + 1
            while j < n and src[j] != c:
                j += 2 if src[j] == "\\" else 1
            out.append('""'); i = j + 1
        else: out.append(c); i += 1
    return "".join(out)

def imports(raw):
    res = {}
    for m in re.finditer(r'import\s*(?:type\s*)?\{([^}]*)\}\s*from\s*"(docx[^"]*)"', raw):
        for nm in m.group(1).split(","):
            nm = nm.strip().split(" as ")[0].replace("type ", "").strip()
            if nm: res[nm] = m.group(2)
    return res

def shorthand_keys(code):
    stack, out = [], []
    for m in re.finditer(r"[{}()\[\]]|[{,]\s*([a-zA-Z_]\w*)\s*(?=[,}])", code):
        t = m.group(0)
        if m.group(1) is None:
            if t in "{([": stack.append(t)
            elif stack: stack.pop()
        else:
            if t[0] == "{": stack.append("{")
            if stack and stack[-1] == "{": out.append(m.group(1))
    return out

def classify(demo_id, path, names, ckeys, cenums, ukeys, pkeys, uenums):
    raw = open(path, encoding="utf-8").read()
    imp, code = imports(raw), strip(raw)
    classes = collections.Counter(re.findall(r"\bnew\s+([A-Z]\w*)\s*\(", code))
    # type annotations (`item: string`) and fields of the demo's own interfaces are not options
    # shorthand properties (`{ children, wrapText }`): a bare identifier directly inside `{ }` (not in `( )` or `[ ]`)
    shorthand = shorthand_keys(re.sub(r"import\s*(?:type\s*)?\{[^}]*\}", "", code))
    local = set(re.findall(r"\breadonly\s+(\w+)\??\s*:", code)) | {"length"}  # Array.from({ length })
    keys = collections.Counter(k for k in re.findall(r"\b([a-zA-Z_]\w*)\s*:(?!\s*(?:string|number|boolean|readonly|Date)\b)", code)
                               if k not in local) + collections.Counter(k for k in shorthand if k not in local)
    why, level = {}, 0
    def bump(l, reason):
        nonlocal level
        level = max(level, l)
        if reason not in why.setdefault(ORDER[l], []): why[ORDER[l]].append(reason)
    for nm, ent in imp.items():
        if ent in NOT_PLANNED_ENTRIES: bump(3, f"import {nm} from {ent}")
        elif ent in LATER_ENTRIES: bump(2, f"import {nm} from {ent}")
        elif nm in M2_NAMES: bump(1, nm)
        elif nm in names: pass
        elif nm[0].islower() or nm.startswith("I") and nm[1:2].isupper(): pass  # helpers and option interfaces
        else: bump(2, f"{nm} not in contract")
    for c in classes:
        if c not in names and c not in imp and not re.search(r"\bclass\s+" + c + r"\b", code) \
                and c not in ("Date", "Error", "Uint8Array", "Map", "Set", "Promise"):
            bump(2, f"new {c} not in contract")
    patch = re.search(r"\bpatchDocument\s*\(", code)
    for k in sorted(keys):
        if k in ckeys: continue
        if patch and k in pkeys: bump(1, f"patchDocument option {k}")
        elif k in ukeys or k in pkeys: bump(2, f"option {k} not in contract")
    for e, m in sorted(set(re.findall(r"\b([A-Z]\w*)\.([A-Z][A-Z0-9_]*)\b", code))):
        if e in cenums and e in imp:
            v = uenums.get(e, {}).get(m)
            if v is not None and v not in cenums[e]: bump(2, f"{e}.{m} not in contract")
    if re.search(r"\bPacker\.\w+\(\s*\w+\s*,\s*(?!false\b|PrettifyType\.NONE\b)[^)\s]", code): bump(2, "Packer prettify argument")
    if "macros" in keys: bump(3, "option macros (docx/macros, .docm)")
    if patch: bump(1, "patchDocument")
    if demo_id in USAGE_OUTSIDE_CONTRACT: bump(2, USAGE_OUTSIDE_CONTRACT[demo_id][0])
    return {"class": ORDER[level], "reasons": why}

def main(demo, contract, names_file):
    names, ckeys, cenums = load_contract(contract)
    ukeys, pkeys, uenums = load_upstream(names_file)
    res = {}
    for dp, _, fs in os.walk(demo):
        if "/assets" in dp: continue
        for f in fs:
            if f.endswith(".ts") and dp != demo:
                rel = os.path.relpath(os.path.join(dp, f), demo)
                res[rel[:-3].replace("/", "__")] = classify(rel[:-3].replace("/", "__"), os.path.join(dp, f), names, ckeys, cenums, ukeys, pkeys, uenums)
    # len(res) < 50: the unit tests classify a directory of one demo, which holds none of these
    assert set(USAGE_OUTSIDE_CONTRACT) <= set(res) or len(res) < 50, "USAGE_OUTSIDE_CONTRACT names a demo that does not exist"
    counts = collections.Counter(v["class"] for v in res.values())
    return {"counts": {k: counts[k] for k in ORDER}, "demos": dict(sorted(res.items()))}

if __name__ == "__main__":
    a = sys.argv[1:]
    if a[0] == "--extract":
        json.dump(extract_upstream(a[1]), sys.stdout, indent=1); print()
    else:
        out = main(*a[:3])
        if len(a) > 3 and a[3] == "--check":
            if json.load(open(a[4], encoding="utf-8")) != out:
                sys.exit("classification.json is out of date: regenerate with classify.py (without --check)")
            print("classification.json is up to date", out["counts"])
        else:
            json.dump(out, sys.stdout, indent=1); print()
