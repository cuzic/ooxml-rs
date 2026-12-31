"""``openpyxl.drawing.image.Image`` (3.1.5, drawing/image.py), ADR-0039 M3 IM, without Pillow.

The picture's bytes are read once, at construction, from a path, a file-like object or a ``PIL.Image.Image`` that
still carries its source file (detected by its ``fp``, never imported); the size comes from the picture's header.
PNG, JPEG and GIF are stored as given; any other format raises ``UnsupportedFeatureError``. A later change to the
object does not reach a workbook it was already added to (§ 10).
"""

from __future__ import annotations

import os

import ooxml_rs
from ooxml_rs import OoxmlError

from ..exceptions import unsupported


def _source_bytes(img):
    if isinstance(img, (str, os.PathLike)):
        with open(img, "rb") as f:
            return f.read()
    if hasattr(img, "read"):
        if getattr(img, "seekable", lambda: True)():
            img.seek(0)
        return img.read()
    if hasattr(img, "size") and hasattr(img, "fp"):  # a PIL.Image.Image
        fp = img.fp
        if fp is None or getattr(fp, "closed", False):
            raise unsupported("an Image from a PIL image without its source bytes (open it from a file or bytes)")
        fp.seek(0)
        return fp.read()
    raise unsupported(f"Image({type(img).__name__})")


class Image:
    """Image in a spreadsheet"""

    _id = 1
    anchor = "A1"

    def __init__(self, img):
        self.ref = img
        data = _source_bytes(img)
        try:
            fmt, size = ooxml_rs.Workbook.image_pixel_size(data)
        except OoxmlError:
            raise unsupported("an Image that is not a readable PNG, JPEG or GIF") from None
        if fmt not in ("png", "jpeg", "gif") or size is None:
            raise unsupported(f"an Image in {fmt} format (upstream converts it to PNG through Pillow)")
        self._bytes = data
        self.width, self.height = size
        self.format = fmt

    def _data(self):
        return self._bytes

    @property
    def path(self):
        return "/xl/media/image{0}.{1}".format(self._id, self.format)
