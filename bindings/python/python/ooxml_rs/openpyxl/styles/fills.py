"""``openpyxl.styles.fills.PatternFill`` (ADR-0039 §4). ``GradientFill`` is not provided."""

from __future__ import annotations

from ..exceptions import unsupported
from ._base import Color, Style, choice, to_color

FILLS = ("solid", "darkDown", "darkGray", "darkGrid", "darkHorizontal", "darkTrellis", "darkUp", "darkVertical", "gray0625",
         "gray125", "lightDown", "lightGray", "lightGrid", "lightHorizontal", "lightTrellis", "lightUp", "lightVertical", "mediumGray")
_SYSTEM_BG = Color(indexed=64)  # what the native writes (and Excel does) for a solid fill without a bgColor
_DEFAULT = Color()  # upstream's default colour: written as no element


class Fill(Style):
    """Upstream's base class of PatternFill (and GradientFill, which is not provided)."""

    __slots__ = ()


class PatternFill(Fill):
    __slots__ = ("patternType", "_fgColor", "_bgColor")

    def __init__(self, patternType=None, fgColor=None, bgColor=None, fill_type=None, start_color=None, end_color=None):
        patternType = fill_type if fill_type is not None else patternType
        fgColor = start_color if start_color is not None else fgColor
        bgColor = end_color if end_color is not None else bgColor
        self._init(patternType=choice(patternType, FILLS), _fgColor=to_color(fgColor) or _DEFAULT, _bgColor=to_color(bgColor) or _DEFAULT)

    fgColor = property(lambda s: s._fgColor)
    bgColor = property(lambda s: s._bgColor)
    fill_type = property(lambda s: s.patternType)
    start_color = property(lambda s: s.fgColor)
    end_color = property(lambda s: s.bgColor)

    def _native_fields(self):
        colors = {k: None if getattr(self, k) == _DEFAULT else getattr(self, k).native_rgb("PatternFill colour")
                  for k in ("_fgColor", "_bgColor") if k != "_bgColor" or self._bgColor != _SYSTEM_BG}
        colors.setdefault("_bgColor", None)  # the native writes the system background itself (what a read gives back)
        if self.patternType is None:
            if any(colors.values()):  # upstream writes colour elements without a pattern; the native cannot
                raise unsupported("PatternFill colours without a patternType")
            return dict(pattern="none")
        return dict(pattern=self.patternType, fg=colors["_fgColor"], bg=colors["_bgColor"])
