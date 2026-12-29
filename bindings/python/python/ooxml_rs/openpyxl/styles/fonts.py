"""``openpyxl.styles.fonts.Font`` (ADR-0039 §4): an immutable value with upstream's keywords and aliases."""

from __future__ import annotations

from ..exceptions import unsupported
from ._base import Style, to_color

_UNDERLINE = (None, "single", "double", "singleAccounting", "doubleAccounting")
# Fields the native declared-font write cannot express: any value but None is refused (never dropped).
_NO_NATIVE = ("charset", "family", "scheme", "vertAlign", "outline", "shadow", "condense", "extend")


class Font(Style):
    __slots__ = ("name", "sz", "_b", "_i", "u", "strike", "_color", "charset", "family", "scheme", "vertAlign",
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
        color = to_color(color)
        s = object.__setattr__
        for k, v in dict(name=name, sz=sz, _b=b, _i=i, u=u, strike=strike, _color=color, charset=charset,
                         family=family, scheme=scheme, vertAlign=vertAlign, outline=outline, shadow=shadow,
                         condense=condense, extend=extend).items():
            s(self, k, v)

    def __setattr__(self, name, value):
        raise AttributeError("Style objects are immutable and cannot be changed. Reassign the style with a copy")

    color = property(lambda s: s._color)

    # upstream's b and i default to False; the slot keeps None for "not given" so an explicit False can still be refused on write
    b = property(lambda s: bool(s._b))
    i = property(lambda s: bool(s._i))
    size = property(lambda s: s.sz)
    bold = property(lambda s: s.b)
    italic = property(lambda s: s.i)
    underline = property(lambda s: s.u)
    strikethrough = property(lambda s: s.strike)

    def __repr__(self):
        return "Font(" + ", ".join(f"{k.lstrip('_')}={getattr(self, k)!r}" for k in self.__slots__ if getattr(self, k) is not None) + ")"

    def _native_fields(self):
        """Keywords of the native ``set_declared_font``; raises for a field it cannot write."""
        for k in _NO_NATIVE:
            if getattr(self, k) is not None:
                raise unsupported(f"Font.{k}")
        # an explicit False would be written upstream as <b val="0"/>; the native writes no element for it
        for k in ("_b", "_i", "strike"):
            if getattr(self, k) is False:
                raise unsupported(f"Font.{k}=False")
        color = self._color and self._color.native_rgb("Font.color")
        return dict(name=self.name, size=self.sz, bold=bool(self._b), italic=bool(self._i), strike=bool(self.strike),
                    underline=self.u, color=color)
