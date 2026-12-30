"""Coordinate helpers with the results of openpyxl 3.1.5 ``openpyxl.utils.cell`` (MIT, Copyright (c) 2010-2024 openpyxl)."""

import re
from functools import lru_cache
from string import ascii_uppercase

from .exceptions import CellCoordinatesException

COORD_RE = re.compile(r"^[$]?([A-Za-z]{1,3})[$]?(\d+)$")
RANGE_EXPR = r"""
[$]?(?P<min_col>[A-Za-z]{1,3})?
[$]?(?P<min_row>\d+)?
(:[$]?(?P<max_col>[A-Za-z]{1,3})?
[$]?(?P<max_row>\d+)?)?
"""
ABSOLUTE_RE = re.compile("^" + RANGE_EXPR + "$", re.VERBOSE)
SHEET_TITLE = r"""
(('(?P<quoted>([^']|'')*)')|(?P<notquoted>[^'^ ^!]*))!"""  # ADR-0039 M3 DN (DefinedName.destinations)
SHEETRANGE_RE = re.compile("""{0}(?P<cells>{1})(?=,?)""".format(SHEET_TITLE, RANGE_EXPR), re.VERBOSE)


def coordinate_from_string(coord_string):
    """Convert a coordinate string like 'B12' to a tuple ('B', 12)"""
    match = COORD_RE.match(coord_string)
    if not match:
        raise CellCoordinatesException(f"Invalid cell coordinates ({coord_string})")
    column, row = match.groups()
    row = int(row)
    if not row:
        raise CellCoordinatesException(f"There is no row 0 ({coord_string})")
    return column, row


__decimal_to_alpha = [""] + list(ascii_uppercase)


@lru_cache(maxsize=None)
def get_column_letter(col_idx):
    """Convert decimal column position to its ASCII (base 26) form."""
    if not 1 <= col_idx <= 18278:
        raise ValueError("Invalid column index {0}".format(col_idx))
    result = []
    if col_idx < 26:
        return __decimal_to_alpha[col_idx]
    while col_idx:
        col_idx, remainder = divmod(col_idx, 26)
        result.insert(0, __decimal_to_alpha[remainder])
        if not remainder:
            col_idx -= 1
            result.insert(0, "Z")
    return "".join(result)


__alpha_to_decimal = {letter: pos for pos, letter in enumerate(ascii_uppercase, 1)}
__powers = (1, 26, 676)


@lru_cache(maxsize=None)
def column_index_from_string(col):
    """Convert ASCII column name (base 26) to decimal with 1-based index"""
    error_msg = f"'{col}' is not a valid column name. Column names are from A to ZZZ"
    if len(col) > 3:
        raise ValueError(error_msg)
    idx = 0
    for letter, power in zip(reversed(col.upper()), __powers):
        try:
            pos = __alpha_to_decimal[letter]
        except KeyError:
            raise ValueError(error_msg) from None
        idx += pos * power
    if not 0 < idx < 18279:
        raise ValueError(error_msg)
    return idx


def range_boundaries(range_string):
    """(min_col, min_row, max_col, max_row); a cell becomes a one-cell range."""
    msg = "{0} is not a valid coordinate or range".format(range_string)
    m = ABSOLUTE_RE.match(range_string)
    if not m:
        raise ValueError(msg)
    min_col, min_row, sep, max_col, max_row = m.groups()
    if sep:
        cols = min_col, max_col
        rows = min_row, max_row
        if not (all(cols + rows) or all(cols) and not any(rows) or all(rows) and not any(cols)):
            raise ValueError(msg)
    if min_col is not None:
        min_col = column_index_from_string(min_col)
    if min_row is not None:
        min_row = int(min_row)
    max_col = column_index_from_string(max_col) if max_col is not None else min_col
    max_row = int(max_row) if max_row is not None else min_row
    return min_col, min_row, max_col, max_row


def coordinate_to_tuple(coordinate):
    """Convert an Excel style coordinate to (row, column) tuple"""
    for idx, c in enumerate(coordinate):
        if c in "0123456789":
            break
    column = coordinate[:idx]
    row = coordinate[idx:]
    return int(row), column_index_from_string(column)

from .._stub import module_getattr as _module_getattr

__getattr__ = _module_getattr(__name__)


def absolute_coordinate(coord_string):  # ADR-0039 M3 DN: openpyxl 3.1.5 utils/cell.py
    """Convert a coordinate to an absolute coordinate string (B12 -> $B$12)"""
    m = ABSOLUTE_RE.match(coord_string)
    if not m:
        raise ValueError(f"{coord_string} is not a valid coordinate range")

    d = m.groupdict("")
    for k, v in d.items():
        if v:
            d[k] = f"${v}"

    if d["max_col"] or d["max_row"]:
        fmt = "{min_col}{min_row}:{max_col}{max_row}"
    else:
        fmt = "{min_col}{min_row}"
    return fmt.format(**d)


def quote_sheetname(sheetname):  # ADR-0039 M3 DN: openpyxl 3.1.5 utils/cell.py
    """Add quotes around sheetnames if they contain spaces."""
    if "'" in sheetname:
        sheetname = sheetname.replace("'", "''")

    sheetname = "'{0}'".format(sheetname)
    return sheetname
