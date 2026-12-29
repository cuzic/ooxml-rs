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

    def __repr__(self):
        return type(self).__name__ + "(" + ", ".join(f"{k}={getattr(self, k)!r}" for k in self.__slots__ if getattr(self, k) is not None) + ")"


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
    if not isinstance(color, str):
        raise unsupported("a Color object (use an RGB string)")
    if not _RGB.match(color):
        raise ValueError("Colors must be aRGB hex values")
    return color if len(color) == 8 else "00" + color
