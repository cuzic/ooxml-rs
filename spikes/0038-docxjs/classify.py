"""Spike S1 item 6: draft classification of upstream demos against ADR-0038 M1.

Usage: python3 -I classify.py DEMO_DIR > classification.json
(DEMO_DIR = the tag's demo/ copy; files are only regex-read.)

Per demo: `new X(` classes, names imported from "docx" and its sub-entries, and
option keys (identifier followed by ':' outside strings/comments). Class: the
latest milestone among everything used (M1 < M2 < later < not planned).
The M1 name set below is the draft contract taken from ADR-0038 § Milestones
(no generated table exists yet); names outside it and outside LATER/NOT_PLANNED
are reported as "later (unlisted)" so the owner can move them.
"""
import collections, json, os, re, sys

M1_NAMES = set("""Document Packer Paragraph TextRun Tab PageBreak ImageRun Table TableRow TableCell
ExternalHyperlink InternalHyperlink Bookmark PageReference SequentialIdentifier FootnoteReferenceRun
EndnoteReferenceRun TableOfContents Header Footer PageNumber convertInchesToTwip convertMillimetersToTwip
HeadingLevel AlignmentType WidthType ShadingType BorderStyle LevelFormat TabStopType TabStopPosition
UnderlineType VerticalAlign VerticalAlignTable HeightRule LineRuleType PageOrientation TableLayoutType
TextDirection ImageType VerticalMergeType HorizontalPositionAlign TextEffect PageBreakBefore LeaderType
HighlightColor ShadingType PageTextDirectionType SectionType NumberFormat PrettifyType
FootnoteReferenceRun StyleLevel""".split())
M2_NAMES = {"patchDocument", "PatchType", "IPatch", "ImagePatch"}
LATER_NAMES = set("""Comments Comment CommentRangeStart CommentRangeEnd CommentReference InsertedTextRun DeletedTextRun
InsertedTableRow DeletedTableRow InsertedTableCell DeletedTableCell MoveFrom MoveTo
Textbox Shape ShapeRun MathRun ChartRun CheckBox SymbolRun Watermark
HorizontalPositionRelativeFrom VerticalPositionRelativeFrom TextWrappingType TextWrappingSide
FrameAnchorType FrameWrap DropCapType Column Columns LineNumberRestartFormat PageBorderDisplay PageBorderOffsetFrom
PageBorderZOrder TableAnchorType RelativeHorizontalPosition RelativeVerticalPosition OverlapType
EmphasisMarkType RevisionType FootnoteReferenceRun_ OutlineLevel
Math MathFraction MathRadical MathSum MathRoundBrackets MathSquareBrackets MathSubScript MathSuperScript MathRun
ConcreteNumbering AbstractNumbering Numbering Styles DefaultStylesFactory File XmlComponent
TabStop LeftTabStop RightTabStop MaxRightTabStop ContinuationSeparatorRun SeparatorRun
SimpleField SimpleMailMergeField Math ColumnBreak LineBreak NoBreakHyphen SoftHyphen DayShort DayLong MonthShort MonthLong YearShort YearLong
Run FootNotes ParagraphProperties Attributes ThematicBreak""".split())
NOT_PLANNED_ENTRIES = {"docx/layout", "docx/html", "docx/macros", "docx/bibliography", "docx/signature-lines", "docx/editor"}
LATER_ENTRIES = {"docx/shapes", "docx/charts", "docx/math", "docx/watermarks", "docx/embedded-files"}
DENY_KEYS = {"customProperties": "outside M1 (ADR)", "externalStyles": "outside M1 (ADR)", "externalNumbering": "outside M1 (ADR)",
             "pageNumbers": "outside M1 (ADR)", "floating": "floating images, later", "comments": "comments, later",
             "trackRevisions": "tracked changes, later", "compatibility": "not listed in M1", "fonts": "embedded fonts, later",
             "background": "not listed in M1", "lineNumbers": "not listed in M1", "column": "columns not listed in M1", "columns": "columns not listed in M1",
             "borders": None, "footnoteProperties": "not listed in M1"}
ORDER = ["M1", "M2", "later", "not planned"]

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

def classify(path):
    raw = open(path, encoding="utf-8").read()
    imp = imports(raw)
    code = strip(raw)
    classes = collections.Counter(re.findall(r"\bnew\s+([A-Z]\w*)\s*\(", code))
    keys = collections.Counter(k for k in re.findall(r"\b([a-zA-Z_]\w*)\s*:", code))
    why = {}
    level = 0
    def bump(l, reason):
        nonlocal level
        level = max(level, l); why.setdefault(ORDER[l], []).append(reason)
    for nm, ent in imp.items():
        if ent in NOT_PLANNED_ENTRIES: bump(3, f"import {nm} from {ent}")
        elif ent in LATER_ENTRIES: bump(2, f"import {nm} from {ent}")
        elif nm in M2_NAMES: bump(1, nm)
        elif nm in M1_NAMES: pass
        elif nm in LATER_NAMES: bump(2, f"{nm}")
        elif nm[0].islower() or nm.isupper(): pass
        else: bump(2, f"{nm} (unlisted)")
    for c in classes:
        if c not in M1_NAMES and c not in imp and not re.search(r"\bclass\s+" + c + r"\b", code) and c not in ("Date", "Error", "Uint8Array", "Map", "Set"): bump(2, f"new {c} (unlisted)")
    for k, why_k in DENY_KEYS.items():
        if k in keys and why_k: bump(2, f"option {k}: {why_k}")
    if "macros" in keys: bump(3, "option macros (docx/macros, .docm)")
    if "Document.load" in code or re.search(r"\bpatchDocument\s*\(", code): bump(1, "patchDocument")
    return {"classes": dict(classes), "imports": imp, "option_keys": dict(keys), "class": ORDER[level], "reasons": why}

def main(demo):
    res = {}
    for dp, _, fs in os.walk(demo):
        if "/assets" in dp: continue
        for f in fs:
            if f.endswith(".ts") and dp != demo:
                rel = os.path.relpath(os.path.join(dp, f), demo)
                res[rel[:-3].replace("/", "__")] = classify(os.path.join(dp, f))
    json.dump(dict(sorted(res.items())), sys.stdout, indent=1)

main(sys.argv[1])
