"""``ws.column_dimensions`` / ``ws.row_dimensions`` (ADR-0039 §5): width, height and hidden only.

A column entry is keyed by the first letter of a stored ``<col min max>``, as upstream's reader does;
any other key reads as a fresh default entry (width 13, not hidden), as upstream's. Every other field
(``outline_level``, ``collapsed``, ``bestFit``, ``style``, ``group()``, ...) is refused at the access.
"""

from __future__ import annotations

from collections.abc import Mapping

from .._stub import module_getattr as _module_getattr
from ..exceptions import unsupported
from ..utils.cell import column_index_from_string, get_column_letter

__getattr__ = _module_getattr(__name__)
DEFAULT_COLUMN_WIDTH = 13  # utils/units.py


def _float(v):  # upstream's Float descriptor converts
    try:
        return float(v)
    except (TypeError, ValueError):
        raise TypeError("expected " + str(float)) from None


# ADR-0039 D: the style groups of a dimension, written as one native style patch and read as a cell's
_STYLE_NAMES = ("font", "fill", "border", "alignment", "protection", "number_format")


def _line_style(dim, name, value):  # ADR-0039 D: the native call args of one group; refuses before any write
    from ..styles import Alignment, Border, Fill, Font, Protection

    if name == "number_format":
        if not isinstance(value, str):
            raise TypeError("expected " + str(str))
        return (name, value), {}
    cls = {"font": Font, "fill": Fill, "border": Border, "alignment": Alignment, "protection": Protection}[name]
    if not isinstance(value, cls):
        raise unsupported(f"{type(dim).__name__}.{name} of a value that is not styles.{cls.__name__}")
    return (name,), value._native_fields()


def _line_read(dim, name, st):  # ADR-0039 D: the dimension's group; an unstyled one reads as cellXfs[0], as upstream's
    from ..styles._read import build

    native = dim._ws._wb._native
    st = st or native.default_cell_style(dim._ws._name)
    if name == "number_format":
        if st["number_format"] == "not_expressible":
            raise unsupported(f"{type(dim).__name__}.number_format of a format without a code")
        return st["number_format"]
    return build(name, st)


class _Dim:
    __slots__ = ("_ws", "_key")
    _FIELDS = ()

    def __init__(self, ws, key):
        object.__setattr__(self, "_ws", ws)
        object.__setattr__(self, "_key", key)

    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        raise unsupported(f"{type(self).__name__}.{name}")

    def __setattr__(self, name, value):
        if name not in self._FIELDS and name not in _STYLE_NAMES:
            raise unsupported(f"{type(self).__name__}.{name} (assignment)")
        ws = self._ws
        with ws._wb._state_lock:
            ws._check()
            ws._writable()
            if name in _STYLE_NAMES:
                self._write_style(name, value)
            else:
                self._write(name, value)

    def __repr__(self):
        return f"<{type(self).__name__} {self._key!r} of {self._ws._name!r}>"

    def _style(self, name):  # ADR-0039 D
        with self._ws._wb._state_lock:
            self._ws._check()
            return _line_read(self, name, self._style_dict())

    font = property(lambda s: s._style("font"))
    fill = property(lambda s: s._style("fill"))
    border = property(lambda s: s._style("border"))
    alignment = property(lambda s: s._style("alignment"))
    protection = property(lambda s: s._style("protection"))
    number_format = property(lambda s: s._style("number_format"))


class ColumnDimension(_Dim):
    __slots__ = ()
    _FIELDS = ("width", "hidden")

    def _stored(self):  # the caller holds the lock
        ws = self._ws
        ws._check()
        i = column_index_from_string(self._key)
        return next((d for d in ws._wb._native.column_dimensions(ws._name) if d["min"] == i), None)

    def _get(self, field, default):
        with self._ws._wb._state_lock:
            d = self._stored()
            return default if d is None or d[field] is None else d[field]

    index = property(lambda s: s._key)
    width = property(lambda s: s._get("width", DEFAULT_COLUMN_WIDTH))
    hidden = property(lambda s: s._get("hidden", False))
    min = property(lambda s: s._get("min", None))
    max = property(lambda s: s._get("max", None))

    def _style_dict(self):  # ADR-0039 D
        return self._ws._wb._native.column_style(self._ws._name, self._key)

    def _write_style(self, name, value):  # ADR-0039 D; the caller holds the lock
        ws = self._ws
        d = self._stored()
        first = last = self._key
        if d is not None:  # as width: the whole stored range
            first, last = get_column_letter(d["min"]), get_column_letter(d["max"])
        head, kw = _line_style(self, name, value)
        ws._wb._native.set_column_style(ws._name, first, last, *head, **kw)

    def _write(self, name, value):
        ws = self._ws
        native = ws._wb._native
        d = self._stored()
        first = last = self._key
        if d is not None:  # upstream's writer sets the whole stored range
            first, last = get_column_letter(d["min"]), get_column_letter(d["max"])
        if name == "width":
            native.set_column_width(ws._name, first, last, _float(value))
        else:
            native.set_column_hidden(ws._name, first, last, bool(value))


class RowDimension(_Dim):
    __slots__ = ()
    _FIELDS = ("height", "hidden")

    def _stored(self):
        ws = self._ws
        ws._check()
        return next((d for d in ws._wb._native.row_dimensions(ws._name) if d["row"] == self._key), None)

    def _get(self, field, default):
        with self._ws._wb._state_lock:
            d = self._stored()
            return default if d is None else d[field]

    index = property(lambda s: s._key)
    height = property(lambda s: s._get("height", None))
    hidden = property(lambda s: s._get("hidden", False))

    def _style_dict(self):  # ADR-0039 D
        return self._ws._wb._native.row_style(self._ws._name, self._key)

    def _write_style(self, name, value):  # ADR-0039 D; the caller holds the lock
        ws = self._ws
        head, kw = _line_style(self, name, value)
        ws._wb._native.set_row_style(ws._name, self._key, *head, **kw)

    def _write(self, name, value):
        ws = self._ws
        native = ws._wb._native
        if name == "height":
            if value is None:
                d = self._stored()
                if d is not None and d["height"] is not None:
                    raise unsupported("RowDimension.height = None on a stored height")
                return
            native.set_row_height(ws._name, self._key, _float(value))
        else:
            native.set_row_hidden(ws._name, self._key, bool(value))


class _Holder(Mapping):
    """A snapshot-free view: keys are the stored entries; any other valid key reads as a default entry."""

    __slots__ = ("_ws",)
    _what = "Dimensions"

    def __init__(self, ws):
        object.__setattr__(self, "_ws", ws)

    def __setattr__(self, name, value):
        raise unsupported(f"{self._what}.{name} (assignment)")

    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        raise unsupported(f"{self._what}.{name}")

    def __setitem__(self, key, value):
        raise unsupported(f"{self._what}[...] (assignment)")

    def __delitem__(self, key):
        raise unsupported(f"{self._what}[...] (deletion)")

    def _keys(self):
        ws = self._ws
        with ws._wb._state_lock:
            ws._check()
            return self._stored_keys()

    def __iter__(self):
        return iter(self._keys())

    def __len__(self):
        return len(self._keys())

    def __contains__(self, key):
        return key in self._keys()

    def get(self, key, default=None):
        return self[key] if key in self else default


class ColumnDimensions(_Holder):
    __slots__ = ()
    _what = "ws.column_dimensions"

    def _stored_keys(self):
        return [get_column_letter(d["min"]) for d in self._ws._wb._native.column_dimensions(self._ws._name)]

    def __getitem__(self, key):
        if not isinstance(key, str):
            raise TypeError("column_dimensions is keyed by a column letter")
        column_index_from_string(key)
        return ColumnDimension(self._ws, key.upper())


class RowDimensions(_Holder):
    __slots__ = ()
    _what = "ws.row_dimensions"

    def _stored_keys(self):
        return [d["row"] for d in self._ws._wb._native.row_dimensions(self._ws._name)]

    def __getitem__(self, key):
        if not isinstance(key, int) or isinstance(key, bool) or key < 1:
            raise TypeError("row_dimensions is keyed by a row number")
        return RowDimension(self._ws, key)
