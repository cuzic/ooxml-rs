"""``openpyxl.styles.named_styles.NamedStyle`` and the built-in named styles (ADR-0039 §4, M2 N)."""

from __future__ import annotations

from ..exceptions import unsupported
from ._base import Color
from .alignment import Alignment
from .borders import Border, Side
from .fills import Fill, PatternFill
from .fonts import Font
from .protection import Protection

_TYPES = {"font": Font, "fill": Fill, "border": Border, "alignment": Alignment, "protection": Protection}
_FIELDS = ("name", "font", "fill", "border", "alignment", "number_format", "protection", "builtinId", "hidden")


class NamedStyle:
    """A named style value. Adding it to a workbook (``wb.add_named_style`` or ``cell.style = style``) writes it at
    once, so it is a snapshot: a later change to the object is refused (upstream would rewrite the style at the save)."""

    __slots__ = _FIELDS + ("_bound",)

    def __init__(self, name="Normal", font=None, fill=None, border=None, alignment=None, number_format=None, protection=None,
                 builtinId=None, hidden=False):
        object.__setattr__(self, "_bound", False)
        for k, v in dict(name=name, font=font or Font(), fill=fill or PatternFill(), border=border or Border(),
                         alignment=alignment or Alignment(), number_format=number_format, protection=protection or Protection(),
                         builtinId=builtinId, hidden=hidden).items():
            setattr(self, k, v)

    def __setattr__(self, name, value):
        if name not in _FIELDS:
            raise unsupported(f"NamedStyle.{name} (assignment)")
        if self._bound:
            raise unsupported("NamedStyle.%s (assignment) after the style was added to a workbook" % name)
        if name in _TYPES and not isinstance(value, _TYPES[name]):
            raise TypeError(f"expected {name} to be a {_TYPES[name].__name__}")
        if name == "name" and not isinstance(value, str):
            raise TypeError("expected name to be a str")
        if name == "number_format" and value is None:  # upstream's NumberFormatDescriptor
            value = "General"
        if name == "builtinId" and value is not None:
            value = int(value)
        if name == "hidden" and value is not None:
            value = bool(value)
        object.__setattr__(self, name, value)

    def _kw(self):
        return {k: getattr(self, k) for k in _FIELDS}

    def __eq__(self, other):
        return isinstance(other, NamedStyle) and self._kw() == other._kw()

    def __hash__(self):
        return hash(tuple(self._kw().values()))

    def __repr__(self):
        return f"NamedStyle(name={self.name!r})"

    def _native_fields(self):
        """Keywords of the native ``add_named_style``; raises for a field it cannot write, before any write."""
        if not self.name:
            raise ValueError("a named style needs a name")
        return dict(name=self.name, builtin_id=self.builtinId, hidden=bool(self.hidden), number_format=self.number_format,
                    font=self.font._native_fields(), fill=self.fill._native_fields(), border=self.border._native_fields(),
                    alignment=self.alignment._native_fields(), protection=self.protection._native_fields())


def _color(d):
    return Color(**d)


def builtin(name):
    """The built-in named style ``name`` of upstream's ``styles.builtins``, or None."""
    from ._builtin_data import BUILTIN_STYLES

    d = BUILTIN_STYLES.get(name)
    if d is None:
        return None
    font = {k: (_color(v) if k == "color" else v) for k, v in d["font"].items()}
    fill = {k: (_color(v) if k.endswith("Color") else v) for k, v in d.get("fill", {}).items()}
    border = {k: Side(v["style"], _color(v["color"]) if "color" in v else None) for k, v in d.get("border", {}).items()}
    locked, hidden = d.get("protection", (True, False))
    return NamedStyle(name=name, font=Font(**font), fill=PatternFill(**fill), border=Border(**border),
                      alignment=Alignment(**d.get("alignment", {})), number_format=d.get("number_format"),
                      protection=Protection(locked=locked, hidden=hidden), builtinId=d["builtinId"], hidden=d.get("hidden", False))
