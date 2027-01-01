"""``openpyxl.styles.borders.Side`` and ``Border`` (ADR-0039 §4)."""

from __future__ import annotations

from ..exceptions import unsupported
from ._base import Style, choice, to_color

STYLES = ("dashDot", "dashDotDot", "dashed", "dotted", "double", "hair", "medium", "mediumDashDot", "mediumDashDotDot",
          "mediumDashed", "slantDashDot", "thick", "thin")


class Side(Style):
    __slots__ = ("style", "_color")

    def __init__(self, style=None, color=None, border_style=None):
        style = border_style if border_style is not None else style
        self._init(style=choice(style, STYLES), _color=to_color(color))

    border_style = property(lambda s: s.style)
    color = property(lambda s: s._color)

    def _native(self):
        if self.style is None:
            # a colour without a style is written as `<left><color/></left>` (style "" in the native), as upstream does
            return None if self._color is None else ("", None if self._color.type == "auto" else self._color.native())
        c = self._color
        # the native writes `<color auto="1"/>` for a side given no colour, and reads it back: that is "no colour" again
        return (self.style, None if c is None or c.type == "auto" else c.native())


class Border(Style):
    __slots__ = ("left", "right", "top", "bottom", "diagonal", "vertical", "horizontal", "diagonal_direction",
                 "diagonalUp", "diagonalDown", "outline", "start", "end")

    def __init__(self, left=None, right=None, top=None, bottom=None, diagonal=None, diagonal_direction=None, vertical=None,
                 horizontal=None, diagonalUp=False, diagonalDown=False, outline=True, start=None, end=None):
        for k, v in dict(left=left, right=right, top=top, bottom=bottom, diagonal=diagonal, vertical=vertical,
                         horizontal=horizontal, start=start, end=end).items():
            if v is not None and not isinstance(v, Side):
                raise TypeError(f"expected {k} to be a Side, got {type(v).__name__}")
        self._init(left=left, right=right, top=top, bottom=bottom, diagonal=diagonal, vertical=vertical, horizontal=horizontal,
                   diagonal_direction=diagonal_direction, diagonalUp=bool(diagonalUp), diagonalDown=bool(diagonalDown),
                   outline=bool(outline), start=start, end=end)

    def _native_fields(self):
        for k in ("start", "end"):
            if getattr(self, k) is not None:
                raise unsupported(f"Border.{k}")
        if not self.outline:
            raise unsupported("Border.outline=False")
        kw = {k: getattr(self, k) and getattr(self, k)._native() for k in ("left", "right", "top", "bottom", "diagonal", "vertical", "horizontal")}
        return dict(kw, diagonal_up=self.diagonalUp, diagonal_down=self.diagonalDown)
