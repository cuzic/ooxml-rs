"""``openpyxl.styles.fonts.Font`` (ADR-0039 §4): an immutable value with upstream's keywords and aliases."""

from __future__ import annotations

from ..exceptions import unsupported
from ._base import Style, to_color

_UNDERLINE = (None, "single", "double", "singleAccounting", "doubleAccounting")
# Fields the native declared-font write cannot express: any value but None is refused (never dropped).
# (`outline` and `shadow` have no Rust `Font` field and no `DeclaredFont` bit that carries a value.)
_NO_NATIVE = ("outline", "shadow")


def _byte(name, v):
    """``family`` (upstream: a float) and ``charset`` as the native's 0..255 integer."""
    if v is None:
        return None
    if not (float(v) == int(v) and 0 <= v <= 255):
        raise unsupported(f"Font.{name} of {v!r} (the native takes an integer from 0 to 255)")
    return int(v)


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
        u = None if u == "none" else u  # ADR-0039 P: upstream's NoneSet
        if u not in _UNDERLINE:
            raise ValueError(f"Value must be one of {set(_UNDERLINE[1:])}")
        color = to_color(color)
        s = object.__setattr__
        for k, v in dict(name=name, sz=sz, _b=b, _i=i, u=u, strike=strike, _color=color, charset=charset,
                         family=family, scheme=scheme, vertAlign=vertAlign, outline=outline, shadow=shadow,
                         condense=condense, extend=extend).items():
            s(self, k, v)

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

    def _native_fields(self, dxf=False):
        """Keywords of the native ``set_declared_font``; raises for a field it cannot write.

        ``dxf``: a differential font cannot carry ``val="0"`` flags, so an explicit False is refused there."""
        for k in _NO_NATIVE:
            if getattr(self, k) is not None:
                raise unsupported(f"Font.{k}")
        # upstream writes nothing for b=False and i=False, and `val="0"` for an explicit False of the others
        off = tuple(k for k in ("strike", "condense", "extend") if getattr(self, k) is False)
        if off and dxf:
            raise unsupported(f"Font.{off[0]}=False")
        color = self._color and self._color.native()
        d = dict(name=self.name, size=self.sz, bold=bool(self._b), italic=bool(self._i), strike=bool(self.strike),
                 underline=self.u, color=color, family=_byte("family", self.family), scheme=self.scheme,
                 charset=_byte("charset", self.charset), vert_align=self.vertAlign, condense=bool(self.condense),
                 extend=bool(self.extend))
        return {**d, "off": off} if off else d
