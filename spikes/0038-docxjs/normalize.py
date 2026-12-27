"""Spike S1 items 1-2: normalize an upstream .docx so equal inputs give equal bytes.

Usage: python3 -I normalize.py IN.docx OUT.docx

- zip: entries sorted by name with [Content_Types].xml first, _rels/.rels second;
  mtime 1980-01-01, deflate, create_system 3 (unix), external_attr 0o100644<<16.
- dates: dcterms:created/modified and w:date -> 2000-01-01T00:00:00Z.
- random ids -> sequential, in sorted-part order, over the whole package:
  relationship ids that are not rId<digits> (nanoid, 21 chars after "rId") become
  rId<n> per .rels file (n above the largest numeric id there); EmbeddedFile/SignatureLine/PowerPlusWaterMarkObject/WordPictureWatermark<nanoid>, bare 21-char id="..." values,
  WordPictureWatermark<nanoid>, {GUID} (fontKey, itemID) and w:salt / w:hash values
  become <prefix>N / fixed strings.
- nested zips (word/embeddings/*.xlsx|docx) are normalized recursively (zip fields only).
- obfuscated fonts (word/fonts/*.odttf) keep their bytes: they depend on the random fontKey.
Parts are only touched as bytes with regexes; nothing is parsed or resolved.
"""
import io, posixpath, re, sys, zipfile

FIXED = (1980, 1, 1, 0, 0, 0)
DATE = b"2000-01-01T00:00:00Z"

def write_zip(entries):
    bio = io.BytesIO()
    order = sorted(entries, key=lambda n: (n != "[Content_Types].xml", n != "_rels/.rels", n))
    with zipfile.ZipFile(bio, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for n in order:
            zi = zipfile.ZipInfo(n, FIXED)
            zi.compress_type = zipfile.ZIP_DEFLATED
            zi.create_system = 3
            zi.external_attr = 0o100644 << 16
            z.writestr(zi, entries[n])
    return bio.getvalue()

def normalize(data, nested=False):
    zin = zipfile.ZipFile(io.BytesIO(data))
    ents = {i.filename: zin.read(i) for i in zin.infolist() if not i.is_dir()}
    if nested: return write_zip(ents)
    # dates
    for n, b in list(ents.items()):
        if n == "docProps/core.xml":
            b = re.sub(rb"(<dcterms:(?:created|modified)[^>]*>)[^<]*", rb"\g<1>" + DATE, b)
        b = re.sub(rb'(w:date=")[^"]*"', rb'\g<1>' + DATE + b'"', b)
        ents[n] = b
    # relationship ids
    for rels in sorted(n for n in ents if n.endswith(".rels")):
        ids = re.findall(rb'Id="([^"]*)"', ents[rels])
        used = [int(m.group(1)) for i in ids if (m := re.fullmatch(rb"rId(\d+)", i))]
        nxt = max(used, default=0) + 1
        owner = posixpath.normpath(posixpath.join(posixpath.dirname(rels), "..", posixpath.basename(rels)[:-5])) if rels != "_rels/.rels" else None
        for i in ids:
            if re.fullmatch(rb"rId\d+", i): continue
            new = b"rId%d" % nxt; nxt += 1
            q = b'"' + i + b'"'
            for n in (rels, owner):
                if n in ents: ents[n] = ents[n].replace(q, b'"' + new + b'"')
            # chart/header parts may reference the id from sibling parts: only the owner uses it
    # other random ids, sequential per pattern over sorted part names
    pats = [(rb"EmbeddedFile[\w-]{21}", b"EmbeddedFile%d"), (rb"WordPictureWatermark[\w-]{21}", b"WordPictureWatermark%d"),
            (rb"SignatureLine[\w-]{21}", b"SignatureLine%d"), (rb"PowerPlusWaterMarkObject[\w-]{21}", b"PowerPlusWaterMarkObject%d"),
            (rb'(?<=\bid=")[\w-]{21}(?=")', b"id%d"),
            (rb"\{[0-9A-F]{8}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{12}\}", None)]
    for pat, fmt in pats:
        seen = {}
        for n in sorted(ents):
            def sub(m):
                v = m.group(0)
                if v not in seen:
                    seen[v] = (fmt % (len(seen) + 1)) if fmt else b"{00000000-0000-0000-0000-%012d}" % (len(seen) + 1)
                return seen[v]
            if n.endswith((".xml", ".rels")): ents[n] = re.sub(pat, sub, ents[n])
    if "word/settings.xml" in ents:
        ents["word/settings.xml"] = re.sub(rb'w:(salt|hash)="[^"]*"', rb'w:\1="NORMALIZED"', ents["word/settings.xml"])
    for n, b in list(ents.items()):
        if n.startswith("word/embeddings/") and n.endswith((".xlsx", ".docx")):
            try: ents[n] = normalize(b, nested=True)
            except zipfile.BadZipFile: pass
    return write_zip(ents)

if __name__ == "__main__":
    open(sys.argv[2], "wb").write(normalize(open(sys.argv[1], "rb").read()))
