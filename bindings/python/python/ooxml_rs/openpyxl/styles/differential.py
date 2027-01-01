"""``openpyxl.styles.differential.DifferentialStyle`` (3.1.5), ADR-0039 M3 CF.

A plain value object as upstream's (``font``, ``fill``, ``border`` and ``numFmt`` write; ``alignment``,
``protection`` and ``extLst`` raise ``UnsupportedFeatureError`` when a rule that holds them is added).
A rule passed to ``conditional_formatting.add`` is written at the call; a later change to its
``DifferentialStyle`` does not reach the file (§ 10).
"""

from __future__ import annotations

from ..exceptions import unsupported
from ._base import Style
from .alignment import Alignment
from .borders import Border
from .fills import _DEFAULT, Fill, PatternFill
from .fonts import Font
from .numbers import NumberFormat
from .protection import Protection
from .._stub import module_getattr as _module_getattr

__getattr__ = _module_getattr(__name__)


def _fill_native(fill):
    """A dxf fill without a ``patternType`` is solid (Excel's own form, which the native writes for ``solid``)."""
    if isinstance(fill, PatternFill) and fill.patternType is None:
        colors = {k: None if getattr(fill, k) == _DEFAULT else getattr(fill, k).native() for k in ("fgColor", "bgColor")}
        if any(colors.values()):
            return _solid(colors["fgColor"], colors["bgColor"])
    d = fill._native_fields()
    return _solid(d.get("fg"), d.get("bg")) if d.get("pattern") == "solid" else d


def _solid(fg, bg):
    """The native writes a solid dxf fill without ``patternType`` and Excel then paints ``bgColor``: a foreground colour
    that differs from the background would show another colour than upstream's explicit ``solid`` does."""
    if fg is not None and fg != bg:
        raise unsupported("a solid differential fill whose fgColor is not also its bgColor (use bgColor, or both)")
    return dict(pattern="solid", fg=fg, bg=bg)


_TYPES = {"font": Font, "numFmt": NumberFormat, "fill": Fill, "alignment": Alignment, "border": Border, "protection": Protection}


class DifferentialStyle:
    tagname = "dxf"
    __elements__ = ("font", "numFmt", "fill", "alignment", "border", "protection")

    def __init__(self, font=None, numFmt=None, fill=None, alignment=None, border=None, protection=None, extLst=None):
        self.font = font
        self.numFmt = numFmt
        self.fill = fill
        self.alignment = alignment
        self.border = border
        self.protection = protection
        self.extLst = extLst

    def __setattr__(self, name, value):  # upstream's Typed descriptors
        t = _TYPES.get(name)
        if t is not None and value is not None and not isinstance(value, t):
            raise TypeError(f"expected {t}")
        object.__setattr__(self, name, value)

    def _fields(self):
        return tuple(getattr(self, k) for k in self.__elements__) + (self.extLst,)

    def __eq__(self, other):
        return isinstance(other, DifferentialStyle) and self._fields() == other._fields()

    def __hash__(self):
        return hash(self._fields())

    def __repr__(self):
        return "DifferentialStyle(" + ", ".join(f"{k}={getattr(self, k)!r}" for k in self.__elements__ if getattr(self, k) is not None) + ")"

    def _native(self):
        """The native differential format dict, or None when the style is empty (upstream writes no ``dxfId`` then)."""
        for k in ("alignment", "protection", "extLst"):
            if getattr(self, k) is not None:
                raise unsupported(f"DifferentialStyle.{k}")
        if self == DifferentialStyle():
            return None
        d = {}
        if self.font is not None:
            d["font"] = self.font._native_fields(dxf=True)
        if self.fill is not None:
            d["fill"] = _fill_native(self.fill)
        if self.border is not None:
            d["border"] = self.border._native_fields()
        if self.numFmt is not None:
            if not isinstance(self.numFmt.formatCode, str) or not self.numFmt.formatCode:
                raise unsupported("DifferentialStyle.numFmt without a formatCode")
            d["num_format"] = self.numFmt.formatCode
        return d
