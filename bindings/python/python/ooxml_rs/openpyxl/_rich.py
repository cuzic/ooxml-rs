"""``InlineFont``, ``TextBlock`` and ``CellRichText`` (ADR-0039 M3 RT); ``cell/text.py`` and ``cell/rich_text.py`` export them
(not defined there: ``cell/__init__`` imports ``_core``).

``InlineFont`` is the font of one rich-text run.

A value with upstream's keywords. Upstream's ``b`` and ``i`` read ``False`` when unset and are never written
when false, so those two accept ``False`` on write; a ``False`` of any other flag is ``val="0"`` upstream, which
the native does not write, so it raises (as ``Font(bold=False)``).
"""

from __future__ import annotations

from copy import copy
from decimal import Decimal

from .exceptions import unsupported
from .styles._base import Style, choice, to_color
from .styles.fonts import _byte

_FIELDS = ("rFont", "charset", "family", "b", "i", "strike", "outline", "shadow", "condense", "extend", "color",
           "sz", "u", "vertAlign", "scheme")  # upstream's __elements__ order
_UNDERLINE = ("single", "double", "singleAccounting", "doubleAccounting")


class InlineFont(Style):
    __slots__ = ("rFont", "charset", "family", "_b", "_i", "strike", "outline", "shadow", "condense", "extend",
                 "_color", "sz", "u", "vertAlign", "scheme")
    __module__ = "openpyxl.cell.text"  # so that repr() reads as upstream's

    def __init__(self, rFont=None, charset=None, family=None, b=None, i=None, strike=None, outline=None,
                 shadow=None, condense=None, extend=None, color=None, sz=None, u=None, vertAlign=None, scheme=None):
        sz = None if sz is None else float(sz)  # upstream's Float descriptors convert numeric strings
        family = None if family is None else float(family)
        rFont = None if rFont is None else str(rFont)  # upstream's NestedString converts (`InlineFont(font)` of the documentation)
        u = choice(u, _UNDERLINE)
        vertAlign = choice(vertAlign, ("baseline", "superscript", "subscript"))
        scheme = choice(scheme, ("major", "minor"))
        self._init(rFont=rFont, charset=charset, family=family, _b=b, _i=i, strike=strike, outline=outline,
                   shadow=shadow, condense=condense, extend=extend, _color=to_color(color), sz=sz, u=u,
                   vertAlign=vertAlign, scheme=scheme)

    color = property(lambda s: s._color)
    b = property(lambda s: bool(s._b))
    i = property(lambda s: bool(s._i))

    def _fields(self):
        return tuple(getattr(self, k) for k in _FIELDS)

    def __eq__(self, other):  # upstream's Serialisable: by the fields as read (b and i unset read False)
        return type(other) is type(self) and self._fields() == other._fields()

    def __hash__(self):
        return hash(self._fields())

    def __repr__(self):  # Serialisable's
        args = ", ".join(f"{k}={getattr(self, k)!r}" for k in _FIELDS)
        return f"<{type(self).__module__}.{type(self).__name__} object>\nParameters:\n{args}"

    def _native_fields(self):
        """Keywords of the native ``set_rich_text`` run; raises for what it cannot write (nothing is dropped)."""
        for k in ("outline", "shadow"):
            if getattr(self, k) is not None:
                raise unsupported(f"InlineFont.{k}")
        for k in ("strike", "condense", "extend"):
            if getattr(self, k) is False:  # upstream writes val="0"
                raise unsupported(f"InlineFont.{k}=False")
        out = dict(name=self.rFont, size=self.sz, bold=self._b is True, italic=self._i is True,
                   strike=bool(self.strike), underline=self.u, color=self._color and self._color.native(),
                   family=_byte("family", self.family), scheme=self.scheme, charset=_byte("charset", self.charset),
                   vert_align=self.vertAlign, condense=bool(self.condense), extend=bool(self.extend))
        return {k: v for k, v in out.items() if v is not None and v is not False}


_NUMERIC = (int, float, Decimal)  # openpyxl.compat.NUMERIC_TYPES


class TextBlock:
    """A text in one font."""

    def __init__(self, font, text):
        self.font = font
        self.text = text

    def __setattr__(self, name, value):
        if name == "font" and not isinstance(value, InlineFont):
            raise TypeError(f"expected {InlineFont}")
        if name == "text" and not isinstance(value, str):
            raise TypeError(f"expected {str}")
        object.__setattr__(self, name, value)

    def __eq__(self, other):
        return self.text == other.text and self.font == other.font

    __hash__ = None

    def __str__(self):
        return self.text

    def __repr__(self):
        font = self.font != InlineFont() and self.font or "default"
        return f"{type(self).__name__} text={self.text}, font={font}"


class CellRichText(list):
    def __init__(self, *args):
        if len(args) == 1:
            args = args[0]
            if isinstance(args, (list, tuple)):
                CellRichText._check_rich_text(args)
            else:
                CellRichText._check_element(args)
                args = [args]
        else:
            CellRichText._check_rich_text(args)
        super().__init__(args)

    @classmethod
    def _check_element(cls, value):
        if not isinstance(value, (str, TextBlock, *_NUMERIC)):
            raise TypeError(f"Illegal CellRichText element {value}")

    @classmethod
    def _check_rich_text(cls, rich_text):
        for t in rich_text:
            CellRichText._check_element(t)

    def _opt(self):  # merges blocks of equal font and strings, drops empty ones (upstream's pass)
        last_t = None
        merged = CellRichText(tuple())
        for t in self:
            if isinstance(t, str):
                if not t:
                    continue
            elif not t.text:
                continue
            if type(last_t) == type(t):  # noqa: E721
                if isinstance(t, str):
                    last_t += t
                    continue
                elif last_t.font == t.font:
                    last_t.text += t.text
                    continue
            if last_t:
                merged.append(last_t)
            last_t = t
        if last_t:
            merged.append(last_t)
        super().__setitem__(slice(None), merged)
        return self

    def __iadd__(self, arg):
        CellRichText._check_rich_text(arg)
        super().__iadd__([copy(e) for e in list(arg)])
        return self._opt()

    def __add__(self, arg):
        return CellRichText([copy(e) for e in list(self) + list(arg)])._opt()

    def __setitem__(self, indx, val):
        CellRichText._check_element(val)
        super().__setitem__(indx, val)
        self._opt()

    def append(self, arg):
        CellRichText._check_element(arg)
        super().append(arg)

    def extend(self, arg):
        CellRichText._check_rich_text(arg)
        super().extend(arg)

    def __repr__(self):
        return "CellRichText([{}])".format(", ".join(repr(s) for s in self))

    def __str__(self):
        return "".join(str(s) for s in self)

    def as_list(self):
        """The strings it holds, to make indexing easy."""
        return [str(s) for s in self]
