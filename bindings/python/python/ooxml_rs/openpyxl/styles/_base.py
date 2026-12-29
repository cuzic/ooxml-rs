"""Shared pieces of the immutable style values (ADR-0039 §4)."""

from __future__ import annotations

import re
import warnings

from ..exceptions import unsupported

_RGB = re.compile(r"^([A-Fa-f0-9]{8}|[A-Fa-f0-9]{6})$")


class Style:
    """A style value. One built by a script is mutable (upstream's plain style objects are); one a cell read returns is
    frozen (upstream's ``StyleProxy``). Assigning a value to a cell writes it at once, so it is a snapshot."""

    __slots__ = ("_ro",)

    def _init(self, **fields):
        for k, v in fields.items():
            object.__setattr__(self, k, v)

    def _freeze(self):
        """Frozen, with the style values it holds."""
        object.__setattr__(self, "_ro", True)
        for k in self.__slots__:
            v = getattr(self, k)
            if isinstance(v, Style):
                v._freeze()
        return self

    def __setattr__(self, name, value):
        if getattr(self, "_ro", False):
            raise AttributeError("Style objects are immutable and cannot be changed. Reassign the style with a copy")
        try:  # rebuilt through the constructor, so aliases and validation are upstream's
            new = type(self)(**{**self._kw(), name: value})
        except TypeError:
            raise unsupported(f"{type(self).__name__}.{name} (assignment)") from None
        for k in self.__slots__:
            object.__setattr__(self, k, getattr(new, k))

    def _kw(self):
        return {k.lstrip("_"): getattr(self, k) for k in self.__slots__}

    def __eq__(self, other):  # upstream's Serialisable compares and hashes by fields
        return type(other) is type(self) and self._kw() == other._kw()

    def __hash__(self):
        return hash(tuple(self._kw().values()))

    def __copy__(self):
        return type(self)(**self._kw())

    def __deepcopy__(self, memo):
        return self.__copy__()  # members are immutable values

    def copy(self, **kw):
        """Upstream's deprecated proxy ``copy(**kw)``: a copy with the given constructor fields replaced."""
        warnings.warn("Use copy(obj) or cell.obj = cell.obj + other", DeprecationWarning, stacklevel=2)
        return type(self)(**{**self._kw(), **kw})

    def __repr__(self):  # a slot `_x` is shown by its public property `x`
        pub = [k.lstrip("_") for k in self.__slots__]
        return type(self).__name__ + "(" + ", ".join(f"{k}={getattr(self, k)!r}" for k in pub if getattr(self, k) is not None) + ")"


class Color:
    """``openpyxl.styles.colors.Color`` as a read-only value (ADR-0039 §4).

    ``.rgb`` of a theme colour (and so on) is upstream's descriptor object (not a plain value), so it is refused
    here; check ``.type`` first.
    """

    __slots__ = ("type", "_v", "tint")

    def __init__(self, rgb="00000000", indexed=None, auto=None, theme=None, tint=0.0, index=None, type="rgb"):
        indexed = index if index is not None else indexed
        if indexed is not None:
            kind, v = "indexed", int(indexed)
        elif theme is not None:
            kind, v = "theme", int(theme)
        elif auto is not None:
            kind, v = "auto", bool(auto)
        else:
            if not isinstance(rgb, str) or not _RGB.match(rgb):
                raise ValueError("Colors must be aRGB hex values")
            kind, v = "rgb", rgb if len(rgb) == 8 else "00" + rgb
        tint = float(tint)
        if not -1 <= tint <= 1:
            raise ValueError("tint must be between -1 and 1")
        for k, x in (("type", kind), ("_v", v), ("tint", tint)):
            object.__setattr__(self, k, x)

    @staticmethod
    def of(rgb):
        """The stored string (6 or 8 digits; 6 get alpha 00 as upstream) as a Color, or None."""
        return None if rgb is None else Color(rgb)

    @staticmethod
    def _read(d):
        """A native colour dict ({rgb} | {theme, tint} | {indexed} | {auto}), or None."""
        if d is None:
            return None
        if "theme" in d:
            return Color(theme=d["theme"], tint=d["tint"])
        if "indexed" in d:
            return Color(indexed=d["indexed"])
        return Color(auto=True) if "auto" in d else Color(d["rgb"])

    def _get(self, kind):
        if self.type != kind:
            raise unsupported(f"Color.{kind} of a {self.type} colour (upstream returns a descriptor object; check .type)")
        return self._v

    rgb = property(lambda s: s._get("rgb"))
    indexed = property(lambda s: s._get("indexed"))
    auto = property(lambda s: s._get("auto"))
    theme = property(lambda s: s._get("theme"))
    value = property(lambda s: s._v)
    index = property(lambda s: s._v)

    def native(self):
        """The colour as the native takes it: an ARGB string, or a theme/indexed/auto dict (ADR-0039 M2 C)."""
        if self.type == "rgb":
            return self._v
        return {"theme": {"theme": self._v, "tint": self.tint}, "indexed": {"indexed": self._v}, "auto": {"auto": True}}[self.type]

    def __setattr__(self, name, value):
        raise AttributeError("Color values read from a style are immutable")

    def __getattr__(self, name):  # only reached for names that are not slots or properties
        if name.startswith("_"):
            raise AttributeError(name)
        raise unsupported(f"Color.{name}")

    def __eq__(self, other):
        return isinstance(other, Color) and (self.type, self._v, self.tint) == (other.type, other._v, other.tint)

    def __hash__(self):
        return hash((self.type, self._v, self.tint))

    def __copy__(self):
        return self

    def __deepcopy__(self, memo):
        return self

    def __repr__(self):
        return f"Color({self.type}={self._v!r}" + (f", tint={self.tint!r}" if self.tint else "") + ")"


def choice(value, allowed):
    """A NoneSet descriptor: ``"none"`` is ``None``; anything outside ``allowed`` is a ValueError."""
    if value == "none":
        value = None
    if value is not None and value not in allowed:
        raise ValueError(f"Value must be one of {set(allowed)}")
    return value


def to_color(color):
    """A colour argument (None, an RGB string, or a Color) as a Color, or None; upstream's ColorDescriptor."""
    if color is None or isinstance(color, Color):
        return color
    if not isinstance(color, str):
        raise unsupported("a colour that is neither an RGB string nor a Color")
    return Color(color)
