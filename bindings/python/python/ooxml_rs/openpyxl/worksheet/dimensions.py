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
        if name not in self._FIELDS:
            raise unsupported(f"{type(self).__name__}.{name} (assignment)")
        ws = self._ws
        with ws._wb._state_lock:
            ws._check()
            ws._writable()
            self._write(name, value)

    def __repr__(self):
        return f"<{type(self).__name__} {self._key!r} of {self._ws._name!r}>"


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
