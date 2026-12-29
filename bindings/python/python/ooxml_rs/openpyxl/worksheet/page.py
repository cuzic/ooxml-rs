"""``openpyxl.worksheet.page``: the print page setup (ADR-0039 M2 L).

``PrintPageSetup`` is the live view of one sheet's ``pageSetup`` (and ``sheetPr/pageSetUpPr/@fitToPage``) that
``ws.page_setup`` returns. The native has no way to remove an attribute and models only the fields below, so
setting one to ``None`` or touching any other upstream field raises ``UnsupportedFeatureError`` at the access.
"""

from __future__ import annotations

from ..exceptions import unsupported

_ORIENTATIONS = ("default", "portrait", "landscape")


def _int(value):
    if value is None:
        raise unsupported("PrintPageSetup attribute = None (removing an attribute)")
    return int(value)  # upstream's Integer descriptor


def _orientation(value):
    if value is not None and value not in _ORIENTATIONS:
        raise ValueError(f"Value must be one of {_ORIENTATIONS}")  # upstream's NoneSet message shape
    if value in (None, "default"):
        raise unsupported(f"PrintPageSetup.orientation = {value!r} (the native writes portrait or landscape)")
    return value


def _bool(value):
    if value is None:
        raise unsupported("PrintPageSetup.fitToPage = None (removing an attribute)")
    if value not in (0, 1):
        raise ValueError("expected <class 'bool'>")
    return bool(value)


# upstream name -> (native key, coercion)
_FIELDS = {
    "orientation": ("orientation", _orientation),
    "paperSize": ("paper_size", _int),
    "scale": ("scale", _int),
    "fitToHeight": ("fit_to_height", _int),
    "fitToWidth": ("fit_to_width", _int),
    "fitToPage": ("fit_to_page", _bool),
}


class PrintPageSetup:
    __slots__ = ("_ws",)

    def __init__(self, worksheet=None, **kwargs):
        if worksheet is None:
            raise unsupported("PrintPageSetup() detached from a worksheet")
        object.__setattr__(self, "_ws", worksheet)

    def _get(self, name):
        ws = self._ws
        with ws._wb._state_lock:
            ws._check()
            return ws._wb._native.page_setup(ws._name)[_FIELDS[name][0]]

    def _set(self, name, value):
        key, coerce = _FIELDS[name]
        value = coerce(value)  # before any state change, as upstream's descriptor runs first
        ws = self._ws
        with ws._wb._state_lock:
            ws._check()
            ws._writable()
            ws._wb._native.set_page_setup(ws._name, **{key: value})

    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        raise unsupported(f"PrintPageSetup.{name}")

    def __setattr__(self, name, value):
        if name not in _FIELDS:
            raise unsupported(f"PrintPageSetup.{name} (assignment)")
        self._set(name, value)

    def __repr__(self):
        return f"<PrintPageSetup of {self._ws!r}>"


for _name in _FIELDS:
    setattr(PrintPageSetup, _name, property(lambda self, n=_name: self._get(n)))  # writes go through __setattr__
del _name
