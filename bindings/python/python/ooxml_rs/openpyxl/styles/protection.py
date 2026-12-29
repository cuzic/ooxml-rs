"""``openpyxl.styles.protection.Protection`` (ADR-0039 §4, M2 P)."""

from __future__ import annotations

from ._base import Style


class Protection(Style):
    __slots__ = ("locked", "hidden")

    def __init__(self, locked=True, hidden=False):
        self._init(locked=_bool(locked), hidden=_bool(hidden))

    def _native_fields(self):
        return dict(locked=self.locked, hidden=self.hidden)


def _bool(v):  # upstream's Bool descriptor: "false"/"f"/"0" are False, anything else by truth (None is False)
    return False if isinstance(v, str) and v in ("false", "f", "0") else bool(v)
