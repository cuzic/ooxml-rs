"""Small value objects shared by the binding (ADR-0023 §11.4, §12)."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Formula:
    """A formula. Reads return its text without ``=``; a write strips exactly one leading ``=``, so
    ``Formula("=x")`` and ``Formula("x")`` write ``x`` and ``Formula("==x")`` writes ``=x``."""

    text: str

    def __str__(self) -> str:
        return "=" + self.text


@dataclass(frozen=True)
class CellError:
    """A spreadsheet error value (``#DIV/0!`` and friends). A value object,
    not an exception."""

    code: str

    def __str__(self) -> str:
        return self.code


@dataclass(frozen=True)
class DefinedName:
    """A defined name as stored. ``scope`` is ``None`` for a workbook-wide
    name, else the sheet's name; ``invalid_scope`` holds a stored
    ``localSheetId`` that is not a sheet position. ``formula`` is the file
    form (no ``=``)."""

    name: str
    formula: str
    scope: str | None = None
    comment: str | None = None
    hidden: bool = False
    builtin: bool = False
    invalid_scope: str | None = None


class _Clear:
    """Sentinel: clear the value (never creates a blank cell)."""

    _instance = None

    def __new__(cls) -> "_Clear":
        if cls._instance is None:
            cls._instance = super().__new__(cls)
        return cls._instance

    def __repr__(self) -> str:
        return "CLEAR"

    def __copy__(self) -> "_Clear":
        return self

    def __deepcopy__(self, _memo: object) -> "_Clear":
        return self


CLEAR = _Clear()
