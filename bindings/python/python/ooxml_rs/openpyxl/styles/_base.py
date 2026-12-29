"""Shared pieces of the immutable style values (ADR-0039 §4)."""

from __future__ import annotations

import re

from ..exceptions import unsupported

_RGB = re.compile(r"^([A-Fa-f0-9]{8}|[A-Fa-f0-9]{6})$")


class Style:
    """Immutable value: fields set once in ``__init__`` through ``_init``."""

    __slots__ = ()

    def _init(self, **fields):
        for k, v in fields.items():
            object.__setattr__(self, k, v)

    def __setattr__(self, name, value):
        raise AttributeError("Style objects are immutable and cannot be changed. Reassign the style with a copy")

    def __repr__(self):  # a slot `_x` is shown by its public property `x`
        pub = [k.lstrip("_") for k in self.__slots__]
        return type(self).__name__ + "(" + ", ".join(f"{k}={getattr(self, k)!r}" for k in pub if getattr(self, k) is not None) + ")"


class Color:
    """What a colour READ gives (ADR-0039 §4): the ARGB string as ``rgb``. Read-only; theme/indexed/auto are not supported."""

    __slots__ = ("rgb",)
    type = "rgb"
    tint = 0.0

    def __init__(self, rgb):
        object.__setattr__(self, "rgb", rgb)

    @staticmethod
    def of(rgb):
        """The stored string (6 or 8 digits; 6 get alpha 00 as upstream) as a Color, or None."""
        return None if rgb is None else Color(rgb if len(rgb) == 8 else "00" + rgb)

    def __setattr__(self, name, value):
        raise AttributeError("Color values read from a style are immutable")

    def __getattr__(self, name):  # only reached for names that are not slots
        if name.startswith("_"):
            raise AttributeError(name)
        raise unsupported(f"Color.{name} (only rgb colours are read)")

    def __eq__(self, other):
        return isinstance(other, Color) and self.rgb == other.rgb

    def __hash__(self):
        return hash(self.rgb)

    def __repr__(self):
        return f"Color(rgb={self.rgb!r})"


def choice(value, allowed):
    """A NoneSet descriptor: ``"none"`` is ``None``; anything outside ``allowed`` is a ValueError."""
    if value == "none":
        value = None
    if value is not None and value not in allowed:
        raise ValueError(f"Value must be one of {set(allowed)}")
    return value


def argb(color):
    """A colour string as the native takes it (8 digits; upstream gives 6 digits alpha 00), or None.

    A ``Color`` object is refused: the native writes rgb colours only.
    """
    if color is None:
        return None
    if isinstance(color, Color):  # a colour read from a style (pr829 M1): copying it is upstream's idiom
        color = color.rgb
    if not isinstance(color, str):
        raise unsupported("a Color object (use an RGB string)")
    if not _RGB.match(color):
        raise ValueError("Colors must be aRGB hex values")
    return color if len(color) == 8 else "00" + color
