"""Imported by cases: record(label, value) appends a JSON-normalised line to $RECORD."""
import datetime as dt
import json
import os
from decimal import Decimal


# style values are compared by fields, not repr (ADR-0039 section 9); upstream's cell.font is a StyleProxy
_STYLE_FIELDS = {
    "Font": "name sz b i u strike color charset family scheme vertAlign outline shadow condense extend",
    "PatternFill": "patternType fgColor bgColor",
    "Border": "left right top bottom diagonal diagonalUp diagonalDown outline vertical horizontal start end diagonal_direction",
    "Side": "style color",
    "Alignment": "horizontal vertical textRotation wrapText shrinkToFit indent relativeIndent justifyLastLine readingOrder",
}
_FLOATS = ("indent", "relativeIndent", "readingOrder", "family")  # upstream's Float descriptors; the layer keeps ints


def norm_style(v):
    if type(v).__name__ == "StyleProxy":
        v = v._StyleProxy__target
    name = type(v).__name__
    if name == "Color":  # only the field of its own type: upstream's other fields are descriptor objects
        return {"$Color": {"type": v.type, v.type: getattr(v, v.type), "tint": v.tint}}
    if name in _STYLE_FIELDS:
        out = {k: float(x) if k in _FLOATS and isinstance(x, (int, float)) else norm(x)
               for k in _STYLE_FIELDS[name].split() for x in [getattr(v, k)]}
        if name == "Border":  # a file without `<left/>` loads as None upstream; the native always has a Side: empty == absent
            out = {k: None if x == {"$Side": {"style": None, "color": None}} else x for k, x in out.items()}
        return {"$" + name: out}
    return None


def norm(v):
    s = norm_style(v)
    if s is not None:
        return s
    if isinstance(v, bool) or v is None or isinstance(v, (int, float, str)):
        return v
    if isinstance(v, Decimal):
        return float(v)  # normalised: upstream keeps Decimal in memory, native reads back a float
    if isinstance(v, (dt.datetime, dt.date, dt.time)):
        return {"$" + type(v).__name__: v.isoformat()}
    if isinstance(v, dt.timedelta):
        return {"$timedelta": v.total_seconds()}
    if isinstance(v, (list, tuple)):
        return [norm(x) for x in v]
    if isinstance(v, dict):
        return {str(k): norm(x) for k, x in v.items()}
    if type(v).__name__ == "ArrayFormula":  # ADR-0039 A-read: the default repr holds an address
        return {"$ArrayFormula": [v.ref, v.text]}
    return {"$repr": repr(v)}


def record(label, value):
    with open(os.environ["RECORD"], "a", encoding="utf-8") as f:
        f.write(json.dumps([label, norm(value)]) + "\n")


# ADR-0039 M3 IM: tiny valid pictures for the image cases (no Pillow on the compat side)
def make_png(w, h, ppm=None):
    import struct
    import zlib

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    raw = b"".join(b"\x00" + b"\x80\x40\x20" * w for _ in range(h))
    phys = chunk(b"pHYs", struct.pack(">IIB", ppm, ppm, 1)) if ppm else b""
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + phys
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


def make_jpeg(w, h):  # headers only (JFIF 72 dpi, one baseline component): enough to open and to store
    import struct

    return (b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x01\x00\x48\x00\x48\x00\x00"
            + b"\xff\xc0\x00\x0b\x08" + struct.pack(">HH", h, w) + b"\x01\x01\x11\x00"
            + b"\xff\xda\x00\x08\x01\x01\x00\x00\x3f\x00\x00\xff\xd9")


def make_gif(w, h):
    import struct

    return (b"GIF89a" + struct.pack("<HH", w, h) + b"\x00\x00\x00" + b"\x2c\x00\x00\x00\x00" + struct.pack("<HH", w, h)
            + b"\x00\x02\x02\x44\x01\x00\x3b")


def make_bmp(w, h):
    import struct

    row = (b"\x10\x20\x30" * w).ljust((w * 3 + 3) // 4 * 4, b"\x00")
    pix = row * h
    return (b"BM" + struct.pack("<IHHI", 54 + len(pix), 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(pix), 2835, 2835, 0, 0) + pix)
