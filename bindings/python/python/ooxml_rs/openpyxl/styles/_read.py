"""Native ``cell_styles`` dicts (G-R1) as the immutable style values (ADR-0039 §4)."""

from __future__ import annotations

from ..exceptions import unsupported
from ._base import Color
from .alignment import Alignment
from .borders import Border, Side
from .fills import GradientFill, PatternFill, Stop
from .fonts import Font
from .protection import Protection


def _font(d):
    # upstream stores family/charset as numbers (Float/Integer descriptors)
    return Font(name=d["name"], sz=d["size"], b=d["bold"], i=d["italic"], charset=d["charset"], u=d["underline"],
                strike=d["strike"], color=Color._read(d["color"]), scheme=d["scheme"],
                family=None if d["family"] is None else float(d["family"]), vertAlign=d["vert_align"],
                outline=d["outline"], shadow=d["shadow"], condense=d["condense"], extend=d["extend"])


def _fill(d):
    if d["type"] == "gradient":
        geometry = dict(type="linear", degree=d["degree"]) if "degree" in d else dict(
            type="path", **dict(zip(("left", "top", "right", "bottom"), d["path"])))
        return GradientFill(**geometry, stop=[Stop(Color._read(c), p) for p, c in d["stops"]])
    if d["type"] == "none":
        return PatternFill()
    return PatternFill(patternType=d["pattern"], fgColor=Color._read(d["fg"]), bgColor=Color._read(d["bg"]))


def _side(d):
    return Side() if d is None else Side(style=d["style"] or None, color=Color._read(d["color"]))


def _border(d):  # an absent side is upstream's empty Side() (what Excel's `<left/>` loads as)
    # vertical/horizontal: upstream loads an absent element as None (Excel writes them in no cell border)
    return Border(**{k: _side(d[k]) for k in ("left", "right", "top", "bottom", "diagonal")},
                  **{k: None if d[k] is None else _side(d[k]) for k in ("vertical", "horizontal")},
                  diagonalUp=d["diagonal_up"], diagonalDown=d["diagonal_down"])


def _alignment(d):
    return Alignment(horizontal=d["horizontal"], vertical=d["vertical"], textRotation=d["text_rotation"] or 0,
                     wrapText=d["wrap_text"], shrinkToFit=d["shrink_to_fit"], indent=d["indent"] or 0,
                     readingOrder=d["reading_order"] or 0)


_BUILD = {"font": _font, "fill": _fill, "border": _border, "alignment": _alignment,
          "protection": lambda d: Protection(locked=d["locked"], hidden=d["hidden"])}  # ADR-0039 P


def build(group, st):
    """The value of ``group`` in the native style dict ``st``."""
    d = st[group]
    if d == "not_expressible":
        raise unsupported(f"Cell.{group} of a style the Rust types cannot represent")
    return _BUILD[group](d)._freeze()  # a read is upstream's StyleProxy: immutable
