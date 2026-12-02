"""ADR-0026 independent XML validation of attributes, ordering and byte locality."""
import json
import re
from zipfile import ZipFile
from xml.parsers import expat

import readback

P = "http://schemas.openxmlformats.org/presentationml/2006/main"
MC = "http://schemas.openxmlformats.org/markup-compatibility/2006"
TRANSITION = P + "}transition"
WRAPPER = MC + "}AlternateContent"
OPENING = re.compile(rb"""<(?:[^"'<>]|"[^"]*"|'[^']*')*>""")

ATTRIBUTE = re.compile(rb"""[ \t\r\n]+([^ \t\r\n=]+)[ \t\r\n]*=[ \t\r\n]*(?:"[^"]*"|'[^']*')""")


def unaffected_spellings(opening):
    return [attr.group() for attr in ATTRIBUTE.finditer(opening)
            if attr.group(1) not in (b"advClick", b"advTm")]


def inspect(data):
    if re.search(rb"<!\s*(?:DOCTYPE|ENTITY)\b", data, re.I) or b"\0" in data:
        raise ValueError("unsupported XML in slide")
    parser = expat.ParserCreate(namespace_separator="}")
    parser.SetParamEntityParsing(expat.XML_PARAM_ENTITY_PARSING_NEVER)
    stack, direct, carriers = [], [], []

    def start(name, attrs):
        if len(stack) == 1:
            direct.append(name)
        if name == TRANSITION and (len(stack) == 1 or len(stack) == 3 and stack[1] == WRAPPER):
            opening = OPENING.match(data, parser.CurrentByteIndex)
            assert opening is not None
            carriers.append((opening.span(), dict(attrs)))
        stack.append(name)

    def end(_):
        stack.pop()

    parser.StartElementHandler = start
    parser.EndElementHandler = end
    parser.Parse(data, True)
    return direct, carriers


def mask(data, carriers, replacement):
    for (start, end), _ in reversed(carriers):
        data = data[:start] + replacement + data[end:]
    return data


def main(outdir, fixtures, site=None):
    manifest = json.loads((outdir / "advance.json").read_text(encoding="utf-8"))
    for name, source, part, click, delay, count, inserted in manifest:
        before_path = fixtures / source
        after_path = outdir / (name + ".pptx")
        with ZipFile(before_path) as before, ZipFile(after_path) as after:
            assert before.namelist() == after.namelist(), name
            for other in before.namelist():
                if other != part:
                    assert before.read(other) == after.read(other), (name, other)
            before_xml = before.read(part)
            after_xml = after.read(part)
        _, old = inspect(before_xml)
        order, new = inspect(after_xml)
        assert len(new) == count, name
        for _, attrs in new:
            assert attrs.get("advClick") == (None if click else "0"), name
            assert attrs.get("advTm") == (None if delay is None else str(delay)), name
        if inserted:
            assert not old and len(new) == 1, name
            assert new[0][1] == {"advClick": "0", "advTm": str(delay)}, name
            assert order.index(P + "}clrMapOvr") < order.index(TRANSITION) < order.index(P + "}timing"), name
            assert mask(after_xml, new, b"") == before_xml, name
        else:
            assert len(old) == len(new), name
            for ((a, b), _), ((c, d), _) in zip(old, new):
                assert unaffected_spellings(before_xml[a:b]) == unaffected_spellings(after_xml[c:d]), name
            assert mask(before_xml, old, b"<transition>") == mask(after_xml, new, b"<transition>"), name
        assert readback.dump(str(before_path), site) == readback.dump(str(after_path), site), name
    print(f"ADR-0026 PowerPoint advance: {len(manifest)} XML and python-pptx read-back cases")
