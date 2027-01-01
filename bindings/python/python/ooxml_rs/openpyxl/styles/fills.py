"""``openpyxl.styles.fills.PatternFill`` and ``GradientFill`` (ADR-0039 §4, M2 G)."""

from __future__ import annotations

from ..exceptions import unsupported
from ._base import Color, Style, choice, to_color

FILLS = ("solid", "darkDown", "darkGray", "darkGrid", "darkHorizontal", "darkTrellis", "darkUp", "darkVertical", "gray0625",
         "gray125", "lightDown", "lightGray", "lightGrid", "lightHorizontal", "lightTrellis", "lightUp", "lightVertical", "mediumGray")
_SYSTEM_BG = Color(indexed=64)  # what the native writes (and Excel does) for a solid fill without a bgColor
_DEFAULT = Color()  # upstream's default colour: written as no element


class Fill(Style):
    """Upstream's base class of PatternFill and GradientFill."""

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
        colors = {k: None if getattr(self, k) == _DEFAULT else getattr(self, k).native()
                  for k in ("_fgColor", "_bgColor") if k != "_bgColor" or self._bgColor != _SYSTEM_BG}
        colors.setdefault("_bgColor", None)  # the native writes the system background itself (what a read gives back)
        if self.patternType is None:
            # upstream writes colour elements without a patternType; so does the native for pattern "none" with colours
            return dict(pattern="none", fg=colors["_fgColor"], bg=None if self._bgColor == _DEFAULT else self._bgColor.native())
        return dict(pattern=self.patternType, fg=colors["_fgColor"], bg=colors["_bgColor"])


# ADR-0039 G
class Stop(Style):
    __slots__ = ("position", "_color")

    def __init__(self, color, position):
        if not isinstance(position, (int, float)) or isinstance(position, bool) or not 0 <= position <= 1:
            raise ValueError("Value must be between 0 and 1")
        self._init(position=position, _color=to_color(color))

    color = property(lambda s: s._color)


def _assign_position(values):  # upstream's rules: bare colours get equal spacing; no mixing; no duplicate position
    values = tuple(values)
    n_stops = sum(isinstance(v, Stop) for v in values)
    if n_stops == 0:
        interval = 1 / (len(values) - 1) if len(values) > 2 else 1
        values = tuple(Stop(v, i * interval) for i, v in enumerate(values))
    elif n_stops < len(values):
        raise ValueError("Cannot interpret mix of Stops and Colors in GradientFill")
    if len({v.position for v in values}) != len(values):
        raise ValueError("Duplicate position")
    return values


class GradientFill(Fill):
    __slots__ = ("type", "degree", "left", "right", "top", "bottom", "_stop")

    def __init__(self, type="linear", degree=0, left=0, right=0, top=0, bottom=0, stop=()):
        if type not in ("linear", "path"):
            raise ValueError("Value must be one of {'linear', 'path'}")
        try:  # upstream's Float descriptor
            nums = [float(v) for v in (degree, left, right, top, bottom)]
        except (TypeError, ValueError):
            raise TypeError("expected <class 'float'>") from None
        self._init(type=type, degree=nums[0], left=nums[1], right=nums[2], top=nums[3], bottom=nums[4], _stop=_assign_position(stop))

    stop = property(lambda s: list(s._stop))
    fill_type = property(lambda s: s.type)

    def _freeze(self):
        for st in self._stop:
            st._freeze()
        return super()._freeze()

    def _native_fields(self):
        stops = [(st.position, None if st.color is None else st.color.native()) for st in self._stop]
        if any(c is None for _, c in stops):
            raise unsupported("a GradientFill stop without a colour")
        if self.type == "linear":
            if self.degree != int(self.degree) or not 0 <= self.degree < 360 or any((self.left, self.right, self.top, self.bottom)):
                raise unsupported("a linear GradientFill with a fractional or out-of-range degree, or with path offsets")
            geometry = dict(degree=int(self.degree))
        else:
            if self.degree or not all(0 <= v <= 1 for v in (self.left, self.top, self.right, self.bottom)):
                raise unsupported("a path GradientFill with a degree or an offset outside 0..1")
            geometry = dict(path=(self.left, self.top, self.right, self.bottom))
        return dict(gradient=dict(geometry, stops=stops))
