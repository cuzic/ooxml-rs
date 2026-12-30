"""ADR-0039 M3 unit IM: ``Image``, ``img.width``/``img.height`` and ``ws.add_image(img, "B2")`` without Pillow."""

from __future__ import annotations

import io
import re
import struct
import zipfile
import zlib

import pytest

from ooxml_rs import OoxmlError, RefusedError
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.drawing.image import Image
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError


def _png(w, h, ppm=None):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    phys = chunk(b"pHYs", struct.pack(">IIB", ppm, ppm, 1)) if ppm else b""
    raw = b"".join(b"\x00" + b"\x01\x02\x03" * w for _ in range(h))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + phys
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


def _jpeg(w, h):
    return (b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x01\x00\x48\x00\x48\x00\x00\xff\xc0\x00\x0b\x08"
            + struct.pack(">HH", h, w) + b"\x01\x01\x11\x00\xff\xda\x00\x08\x01\x01\x00\x00\x3f\x00\x00\xff\xd9")


def _bmp():
    pix = b"\x00" * 16
    return b"BM" + struct.pack("<IHHI", 54 + len(pix), 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, 2, 2, 1, 24, 0, len(pix), 2835, 2835, 0, 0) + pix


def _bytes(wb):
    return wb._native.to_bytes()


def _zip(wb):
    return zipfile.ZipFile(io.BytesIO(_bytes(wb)))


def _anchors(wb):
    """`(from col, from row, cx, cy)` of every one-cell anchor of the saved drawings."""
    z = _zip(wb)
    out = []
    for n in sorted(n for n in z.namelist() if re.fullmatch(r"xl/drawings/drawing\d+\.xml", n)):
        xml = z.read(n).decode()
        for m in re.finditer(r"<(?:\w+:)?oneCellAnchor[ >].*?</(?:\w+:)?oneCellAnchor>", xml, re.S):
            s = m.group(0)
            col, row = (int(re.search(rf"<(?:\w+:)?{t}>(\d+)<", s).group(1)) for t in ("col", "row"))
            cx, cy = (int(x) for x in re.search(r'<(?:\w+:)?ext cx="(\d+)" cy="(\d+)"', s).groups())
            out.append((col, row, cx, cy))
    return out


def _media(wb):
    z = _zip(wb)
    return [z.read(n) for n in sorted(z.namelist()) if n.startswith("xl/media/")]


def test_pixel_size_ignores_the_pictures_dpi_and_the_anchor_is_width_times_9525():
    wb = Workbook()
    ws = wb.active
    a, b = Image(io.BytesIO(_png(40, 30, 2835))), Image(io.BytesIO(_png(16, 8)))  # 72 dpi, and none
    assert (a.width, a.height, a.format, a.anchor) == (40, 30, "png", "A1")
    ws.add_image(a, "B2")
    ws.add_image(b, "D5")
    assert _anchors(wb) == [(1, 1, 40 * 9525, 30 * 9525), (3, 4, 16 * 9525, 8 * 9525)]
    assert a.anchor == "B2"


def test_bytes_are_stored_as_given_for_png_jpeg_and_gif(tmp_path):
    png, jpeg = _png(3, 2), _jpeg(30, 20)
    gif = b"GIF89a" + struct.pack("<HH", 5, 4) + b"\x00\x00\x00\x2c\x00\x00\x00\x00" + struct.pack("<HH", 5, 4) + b"\x00\x02\x02\x44\x01\x00\x3b"
    p = tmp_path / "x.png"
    p.write_bytes(png)
    wb = Workbook()
    for src, at in ((str(p), "A1"), (io.BytesIO(jpeg), "C3"), (io.BytesIO(gif), "E5")):
        wb.active.add_image(Image(src), at)
    assert sorted(_media(wb), key=len) == sorted([png, jpeg, gif], key=len)
    assert [(i.width, i.height, i.format) for i in (Image(io.BytesIO(jpeg)), Image(io.BytesIO(gif)))] == [(30, 20, "jpeg"), (5, 4, "gif")]


def test_a_file_like_is_read_from_its_start():
    f = io.BytesIO(_png(7, 5))
    f.seek(10)
    assert (Image(f).width, Image(f).height) == (7, 5)


def test_a_pil_like_image_with_source_bytes_is_accepted_and_one_without_is_refused():
    class Pil:  # duck-typed PIL.Image.Image: no import of Pillow
        size = (1, 1)

        def __init__(self, fp):
            self.fp = fp

    assert Image(Pil(io.BytesIO(_png(9, 4)))).width == 9
    for fp in (None, io.BytesIO()):
        if fp is not None:
            fp.close()
        with pytest.raises(UnsupportedFeatureError):
            Image(Pil(fp))


@pytest.mark.parametrize("data", [_bmp(), b"RIFF....WEBP", b"", b"\x89PNG\r\n\x1a\ntruncated"])
def test_other_formats_and_unreadable_pictures_raise_unsupported(data):
    with pytest.raises(UnsupportedFeatureError):
        Image(io.BytesIO(data))


def test_width_and_height_are_read_when_the_image_is_added():
    wb = Workbook()
    ws = wb.active
    img = Image(io.BytesIO(_png(20, 10)))
    img.width, img.height = img.width * 5, 33.5
    ws.add_image(img, "B2")
    img.width, img.height = 1, 1  # later changes do not reach the file (§ 10)
    assert _anchors(wb) == [(1, 1, 100 * 9525, int(33.5 * 9525))]


def test_a_refused_add_changes_nothing_and_the_session_stays_usable():
    wb = Workbook()
    ws = wb.active
    before = _bytes(wb)
    img = Image(io.BytesIO(_png(4, 4)))
    img.width = 0
    with pytest.raises(OoxmlError):
        ws.add_image(img, "B2")
    assert _bytes(wb) == before
    for bad in (-1, "7", True):
        img.width = bad
        with pytest.raises(UnsupportedFeatureError):
            ws.add_image(img, "B2")
        assert _bytes(wb) == before
    img.width = 4
    with pytest.raises(UnsupportedFeatureError):
        ws.add_image("not an image", "B2")
    with pytest.raises(UnsupportedFeatureError):
        ws.add_image(img, 5)
    assert _bytes(wb) == before
    ws.add_image(img, "B2")
    assert len(_anchors(wb)) == 1


def test_a_structural_edit_at_or_above_the_picture_is_refused_and_one_below_it_is_not():
    wb = Workbook()
    ws = wb.active
    ws.add_image(Image(io.BytesIO(_png(12, 12))), "B4")
    before = _bytes(wb)
    with pytest.raises(RefusedError):  # the native refuses to move a one-cell anchor (§ 10)
        ws.insert_rows(2, 3)
    assert _bytes(wb) == before
    ws.insert_rows(10, 2)  # below the picture: it stays
    assert _anchors(wb)[0][:2] == (1, 3)


def test_the_saved_workbook_reloads_and_keeps_the_picture():
    wb = Workbook()
    wb.active.add_image(Image(io.BytesIO(_png(6, 6))), "C2")
    assert len(_media(load_workbook(io.BytesIO(_bytes(wb))))) == 1


def test_layer_does_not_import_pillow(tmp_path):
    """Decision 2: the layer works with PIL unimportable (Pillow is only the upstream oracle's dependency)."""
    import subprocess
    import sys

    code = (
        "import sys; sys.modules['PIL'] = None\n"
        "import io\n"
        "from ooxml_rs.openpyxl import Workbook\n"
        "from ooxml_rs.openpyxl.drawing.image import Image\n"
        f"png = bytes.fromhex({_png(3, 2).hex()!r})\n"
        "wb = Workbook(); ws = wb.active\n"
        "ws.add_image(Image(io.BytesIO(png)), 'B2')\n"
        "assert sys.modules['PIL'] is None\n"
    )
    r = subprocess.run([sys.executable, "-I", "-c", code], capture_output=True, text=True)
    assert r.returncode == 0, r.stderr
