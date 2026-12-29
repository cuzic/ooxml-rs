"""``openpyxl.styles.alignment.Alignment`` (ADR-0039 §4)."""

from __future__ import annotations

from ..exceptions import unsupported
from ._base import Style, choice

HORIZONTAL = ("general", "left", "center", "right", "fill", "justify", "centerContinuous", "distributed")
VERTICAL = ("top", "center", "bottom", "justify", "distributed")


def _int(name, v, lo, hi, extra=(), trunc=False):
    n = int(v) if trunc else float(v)  # upstream: textRotation is int(), the others are float descriptors
    if not (lo <= n <= hi or n in extra):
        raise ValueError(f"{name} must be between {lo} and {hi}")
    return n if n % 1 else int(n)  # a non-integral float is kept so _native_fields can refuse it


class Alignment(Style):
    __slots__ = ("horizontal", "vertical", "textRotation", "wrapText", "shrinkToFit", "indent", "relativeIndent",
                 "justifyLastLine", "readingOrder")

    def __init__(self, horizontal=None, vertical=None, textRotation=0, wrapText=None, shrinkToFit=None, indent=0,
                 relativeIndent=0, justifyLastLine=None, readingOrder=0, text_rotation=None, wrap_text=None,
                 shrink_to_fit=None, mergeCell=None):
        textRotation = text_rotation if text_rotation is not None else textRotation
        wrapText = wrap_text if wrap_text is not None else wrapText
        shrinkToFit = shrink_to_fit if shrink_to_fit is not None else shrinkToFit
        self._init(horizontal=choice(horizontal, HORIZONTAL), vertical=choice(vertical, VERTICAL),
                   textRotation=None if textRotation is None else _int("textRotation", textRotation, 0, 180, (255,), trunc=True),
                   wrapText=wrapText, shrinkToFit=shrinkToFit, indent=_int("indent", indent, 0, 255),
                   relativeIndent=_int("relativeIndent", relativeIndent, -255, 255), justifyLastLine=justifyLastLine,
                   readingOrder=_int("readingOrder", readingOrder, 0, 2**31))

    text_rotation = property(lambda s: s.textRotation)
    wrap_text = property(lambda s: s.wrapText)
    shrink_to_fit = property(lambda s: s.shrinkToFit)

    def _native_fields(self):
        for k in ("indent", "relativeIndent", "readingOrder"):  # upstream writes the float; the native takes an integer
            if isinstance(getattr(self, k), float):
                raise unsupported(f"Alignment.{k} of a non-integer value")
        for k in ("relativeIndent", "readingOrder"):
            if getattr(self, k):
                raise unsupported(f"Alignment.{k}")
        if self.justifyLastLine is not None:
            raise unsupported("Alignment.justifyLastLine")
        # upstream omits a False/0 value, so None, False and 0 are the same file
        return dict(horizontal=self.horizontal, vertical=self.vertical, wrap_text=bool(self.wrapText),
                    shrink_to_fit=bool(self.shrinkToFit), indent=self.indent or None, text_rotation=self.textRotation or None)
