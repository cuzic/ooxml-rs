"""``openpyxl.styles.fonts.Font`` (ADR-0039 §4): an immutable value with upstream's keywords and aliases."""

from __future__ import annotations

import re

from ..exceptions import unsupported
from ._base import Color

_RGB = re.compile(r"^([A-Fa-f0-9]{8}|[A-Fa-f0-9]{6})$")
_UNDERLINE = (None, "single", "double", "singleAccounting", "doubleAccounting")
# Fields the native declared-font write cannot express: any value but None is refused (never dropped).
_NO_NATIVE = ("charset", "family", "scheme", "vertAlign", "outline", "shadow", "condense", "extend")


class Font:
    __slots__ = ("name", "sz", "b", "i", "u", "strike", "_color", "charset", "family", "scheme", "vertAlign",
                 "outline", "shadow", "condense", "extend")

    def __init__(self, name=None, sz=None, b=None, i=None, charset=None, u=None, strike=None, color=None,
                 scheme=None, family=None, size=None, bold=None, italic=None, strikethrough=None,
                 underline=None, vertAlign=None, outline=None, shadow=None, condense=None, extend=None):
        # upstream: an alias, when given, wins over its short form
        sz = size if size is not None else sz
        b = bold if bold is not None else b
        i = italic if italic is not None else i
        u = underline if underline is not None else u
        sz = None if sz is None else float(sz)  # upstream's Float descriptor converts numeric strings
        strike = strikethrough if strikethrough is not None else strike
        if u not in _UNDERLINE:
            raise ValueError(f"Value must be one of {set(_UNDERLINE[1:])}")
        if isinstance(color, Color):  # a colour read from a style (pr829 M1)
            color = color.rgb
        if isinstance(color, str) and not _RGB.match(color):
            raise ValueError("Colors must be aRGB hex values")
        s = object.__setattr__
        for k, v in dict(name=name, sz=sz, b=b, i=i, u=u, strike=strike, _color=color, charset=charset,
                         family=family, scheme=scheme, vertAlign=vertAlign, outline=outline, shadow=shadow,
                         condense=condense, extend=extend).items():
            s(self, k, v)

    def __setattr__(self, name, value):
        raise AttributeError("Style objects are immutable and cannot be changed. Reassign the style with a copy")

    @property
    def color(self):
        return self._color if self._color is None or not isinstance(self._color, str) else Color.of(self._color)

    size = property(lambda s: s.sz)
    bold = property(lambda s: s.b)
    italic = property(lambda s: s.i)
    underline = property(lambda s: s.u)
    strikethrough = property(lambda s: s.strike)

    def __repr__(self):
        return "Font(" + ", ".join(f"{k.lstrip('_')}={getattr(self, k.lstrip('_'))!r}" for k in self.__slots__ if getattr(self, k.lstrip("_")) is not None) + ")"

    def _native_fields(self):
        """Keywords of the native ``set_declared_font``; raises for a field it cannot write."""
        for k in _NO_NATIVE:
            if getattr(self, k) is not None:
                raise unsupported(f"Font.{k}")
        # an explicit False would be written upstream as <b val="0"/>; the native writes no element for it
        for k in ("b", "i", "strike"):
            if getattr(self, k) is False:
                raise unsupported(f"Font.{k}=False")
        if self._color is not None and not isinstance(self._color, str):
            raise unsupported("Font.color of a Color object")
        color = self._color if self._color is None or len(self._color) == 8 else "00" + self._color  # upstream: 6 digits get alpha 00
        return dict(name=self.name, size=self.sz, bold=bool(self.b), italic=bool(self.i), strike=bool(self.strike),
                    underline=self.u, color=color)
