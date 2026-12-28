"""Throwaway prototype of ooxml_rs.openpyxl (ADR-0039 S1).

Only what the CURRENT native API supports. Styles, merges, widths, panes and
number formats raise UnsupportedFeatureError. Not production code.
"""
from __future__ import annotations

import datetime as _dt
import io
import os
import re
import sys
import threading
import types
from decimal import Decimal

import ooxml_rs
from ooxml_rs import CLEAR, CellError, Formula, OoxmlError, RefusedError

# Invalidation variant of the prefetch cache (S1 bench): "workbook" | "sheet" | "cell".
INVALIDATION = os.environ.get("OPX_INVALIDATION", "workbook")


class UnsupportedFeatureError(OoxmlError, NotImplementedError):
    pass


def _unsupported(what):
    return UnsupportedFeatureError(
        f"{what} is not supported by ooxml_rs.openpyxl (S1 prototype)", crate="binding", kind="Unsupported"
    )


class IllegalCharacterError(Exception):
    pass


# ---------------------------------------------------------------- utils
def column_index_from_string(s):
    n = 0
    for ch in s.upper():
        if not "A" <= ch <= "Z":
            raise ValueError(f"{s} is not a valid column name")
        n = n * 26 + ord(ch) - 64
    if not 1 <= n <= 18278:
        raise ValueError(f"{s} is not a valid column name")
    return n


def get_column_letter(n):
    if not 1 <= n <= 18278:
        raise ValueError(f"Invalid column index {n}")
    out = ""
    while n:
        n, r = divmod(n - 1, 26)
        out = chr(65 + r) + out
    return out


_CELL_RE = re.compile(r"^\$?([A-Za-z]{1,3})\$?(\d+)$")


def coordinate_to_tuple(coord):
    m = _CELL_RE.match(coord)
    if not m:
        raise ValueError(f"{coord} is not a valid coordinate or range")
    return int(m.group(2)), column_index_from_string(m.group(1))


def range_boundaries(rng):
    """(min_col, min_row, max_col, max_row); subset of upstream (cells and cell ranges)."""
    a, _, b = rng.partition(":")
    r1, c1 = coordinate_to_tuple(a)
    r2, c2 = coordinate_to_tuple(b or a)
    return c1, r1, c2, r2


# ---------------------------------------------------------------- date formats (upstream rules)
_STRIP_RE = re.compile(r'".*?"|\[(?!hh?\]|mm?\]|ss?\])[^\]]*\]')


def is_date_format(fmt):  # styles/numbers.py L104; kept for G-W6 (cannot be applied yet)
    if fmt is None:
        return False
    fmt = _STRIP_RE.sub("", fmt.split(";")[0])
    return re.search(r"(?<![_\\])[dmhysDMHYS]", fmt) is not None


_ILLEGAL = re.compile(r"[\000-\010]|[\013-\014]|[\016-\037]")
_ERROR_CODES = ("#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A")


def _bind(value):
    """Upstream `_bind_value`, mapped to a native value (ADR section 3)."""
    if value is None:
        return CLEAR
    if isinstance(value, bool):
        return value
    if isinstance(value, Decimal):
        return float(value)
    if isinstance(value, (int, float)):
        return value
    if isinstance(value, bytes):
        value = value.decode("utf-8")
    if isinstance(value, str):
        value = value[:32767]
        if _ILLEGAL.search(value):
            raise IllegalCharacterError(f"{value!r} cannot be used in worksheets.")
        if len(value) > 1 and value.startswith("="):
            return Formula(value[1:])
        if value in _ERROR_CODES:
            return CellError(value)
        return value
    if isinstance(value, (_dt.datetime, _dt.date, _dt.time, _dt.timedelta)):
        # GAP G-W6: the native write picks EnsureDate's format (22/14/21/46), not upstream's
        # `yyyy-mm-dd h:mm:ss` etc., and keeps no other-kind date format. Cannot be fixed here.
        return value
    raise ValueError(f"Cannot convert {value!r} to Excel")


def _unbind(v):
    return v.code if isinstance(v, CellError) else v


def _avoid_duplicate_name(names, value):  # workbook/child.py L11-L33
    if any(n.lower() == value.lower() for n in names):
        joined = ",".join(names)
        rx = re.compile(f"(?P<title>{re.escape(value)})(?P<count>\\d*),?", re.I)
        counts = [int(i) for (_t, i) in rx.findall(joined) if i.isdigit()]
        value = f"{value}{(max(counts) if counts else 0) + 1}"
    return value


# ---------------------------------------------------------------- rectangle bookkeeping
def _axis_insert(a, b, at, n):
    out = []
    if a < at:
        out.append((a, min(b, at - 1)))
    if b >= at:
        out.append((max(a, at) + n, b + n))
    return out


def _axis_delete(a, b, at, n):
    out = []
    if a < at:
        out.append((a, min(b, at - 1)))
    if b >= at + n:
        out.append((max(a, at + n) - n, b - n))
    return out


_UNSUPPORTED_WS = {
    "merge_cells", "unmerge_cells", "merged_cells", "freeze_panes", "column_dimensions", "row_dimensions",
    "move_range", "add_chart", "add_image", "conditional_formatting", "data_validations", "auto_filter",
    "print_area", "sheet_properties", "page_setup", "protection", "sheet_view", "views", "tables",
    "sheet_state", "sheet_format", "print_title_rows", "print_title_cols", "iter_cols_values",
}


class Worksheet:
    __slots__ = ("_wb", "_name", "_dead", "_sgen", "_touched", "_current_row", "_cache", "__weakref__")

    def __init__(self, wb, name):
        object.__setattr__(self, "_wb", wb)
        object.__setattr__(self, "_name", name)
        object.__setattr__(self, "_dead", False)
        object.__setattr__(self, "_sgen", 0)
        object.__setattr__(self, "_touched", [])
        object.__setattr__(self, "_current_row", 0)
        object.__setattr__(self, "_cache", {})

    def __getattr__(self, name):
        raise _unsupported(f"Worksheet.{name}")

    def __setattr__(self, name, value):
        if name == "title":
            return self._set_title(value)
        raise _unsupported(f"Worksheet.{name} (assignment)")

    # -- state helpers; callers hold wb._lock
    def _check(self):
        if self._dead:
            raise RefusedError("worksheet was removed", crate="binding", kind="SheetGone")

    def _touch(self, r1, c1, r2, c2):
        t = self._touched
        if t and t[-1] == (r1, c1, r2, c2):
            return
        t.append((r1, c1, r2, c2))
        if r2 > self._current_row:
            object.__setattr__(self, "_current_row", r2)

    def _extent(self):
        """(min_row, min_col, max_row, max_col) of cells 'held' (stored + touched); None if empty."""
        rng = self._wb._native.used_range(self._name, "stored")
        rs = []
        if rng:
            c1, r1, c2, r2 = range_boundaries(rng)
            rs.append((r1, c1, r2, c2))
        rs += self._touched
        if not rs:
            return None
        return (min(r[0] for r in rs), min(r[1] for r in rs), max(r[2] for r in rs), max(r[3] for r in rs))

    # -- cache
    def _invalidate_write(self, coord):
        v = INVALIDATION
        if v == "cell":
            self._cache.pop(coord, None)
        elif v == "sheet":
            self._cache.clear()
        else:  # workbook generation: any mutation drops every sheet's prefetch
            for ws in self._wb._proxies.values():
                ws._cache.clear()

    def _read(self, r, c):
        cache = self._cache
        if (r, c) in cache:
            return cache[(r, c)]
        v = self._read_native(((r, c), (r, c)))[0][0]
        cache[(r, c)] = v
        return v

    def _read_native(self, ref):
        wb = self._wb
        try:
            rows = wb._native.read_range(self._name, ref, formulas="value" if wb._data_only else "formula")
        except OoxmlError as e:
            if e.kind == "FormulaUnavailable":
                raise _unsupported("reading a formula whose text is unavailable") from e
            raise
        return [[_wrap(v) for v in row] for row in rows]

    def _prefetch(self, r1, c1, r2, c2):
        rows = self._read_native(((r1, c1), (r2, c2)))
        for i, row in enumerate(rows):
            for j, v in enumerate(row):
                self._cache[(r1 + i, c1 + j)] = v
        return rows

    # -- public API
    @property
    def title(self):
        with self._wb._lock:
            return self._name

    def _set_title(self, value):
        wb = self._wb
        if not value:
            raise ValueError("Title must have at least one character")
        m = re.search(r'[\\*?:/\[\]]', value)
        if m:
            raise ValueError(f"Invalid character {m.group(0)} found in sheet title")
        with wb._lock:
            self._check()
            if value != self._name:
                value = _avoid_duplicate_name(wb._native.sheet_names(), value)
                wb._native.rename_sheet(self._name, value)
                wb._proxies.pop(self._name)
                object.__setattr__(self, "_name", value)
                wb._proxies[value] = self
                wb._bump_all()

    def cell(self, row, column, value=None):
        if row < 1 or column < 1:
            raise ValueError("Row or column values must be at least 1")
        with self._wb._lock:
            self._check()
            self._touch(row, column, row, column)
            c = Cell(self, row, column)
            if value is not None:
                c._set(value)
            return c

    def __getitem__(self, key):
        if isinstance(key, int):
            return self._row_cells(key)
        if isinstance(key, str):
            if ":" in key:
                a, b = key.split(":")
                if a.isdigit() or _CELL_RE.match(a) is None:
                    raise _unsupported("Worksheet[col/row range]")
                r1, c1 = coordinate_to_tuple(a)
                r2, c2 = coordinate_to_tuple(b)
                return tuple(tuple(row) for row in self._rect(r1, c1, r2, c2))
            if _CELL_RE.match(key):
                r, c = coordinate_to_tuple(key)
                return self.cell(r, c)
            if key.isalpha():  # whole column
                c = column_index_from_string(key)
                with self._wb._lock:
                    ext = self._extent()
                    mr = ext[2] if ext else 1
                return tuple(row[0] for row in self._rect(1, c, mr, c))
        raise _unsupported(f"Worksheet[{key!r}]")

    def __setitem__(self, key, value):
        if not isinstance(key, str) or not _CELL_RE.match(key):
            raise _unsupported(f"Worksheet[{key!r}] = ...")
        r, c = coordinate_to_tuple(key)
        self.cell(r, c).value = value

    def _row_cells(self, r):
        with self._wb._lock:
            ext = self._extent()
            mc = ext[3] if ext else 1
        return tuple(self._rect(r, 1, r, mc)[0])

    def _rect(self, r1, c1, r2, c2):
        with self._wb._lock:
            self._check()
            self._touch(r1, c1, r2, c2)
            gen = self._sgen
            return [[Cell(self, r, c, gen) for c in range(c1, c2 + 1)] for r in range(r1, r2 + 1)]

    def append(self, iterable):
        wb = self._wb
        with wb._lock:
            self._check()
            row = self._current_row + 1
            if isinstance(iterable, dict):
                items = [(column_index_from_string(k) if isinstance(k, str) else k, v) for k, v in iterable.items()]
            elif isinstance(iterable, (list, tuple, range)) or hasattr(iterable, "gi_frame"):
                items = list(enumerate(iterable, 1))
            else:
                raise TypeError(f"Value must be a list, tuple, range or generator, or a dict. Supplied value is {type(iterable)}")
            cells = [((row, c), _bind(v)) for c, v in items]
            if cells:
                self._touch(row, min(c for c, _ in items), row, max(c for c, _ in items))
                wb._native.write_cells(self._name, cells)
                for (coord, _v) in cells:
                    self._invalidate_write(coord)
                wb._vgen += 1
            object.__setattr__(self, "_current_row", row)

    def iter_rows(self, min_row=None, max_row=None, min_col=None, max_col=None, values_only=False):
        with self._wb._lock:
            self._check()
            if self._current_row == 0 and not any([min_col, min_row, max_col, max_row]) and self._extent() is None:
                return iter(())
            ext = self._extent()
            min_col = min_col or 1
            min_row = min_row or 1
            max_col = max_col or (ext[3] if ext else 1)
            max_row = max_row or (ext[2] if ext else 1)
        return self._rows_gen(min_row, max_row, min_col, max_col, values_only)

    def _rows_gen(self, r1, r2, c1, c2, values_only):
        wb = self._wb
        with wb._lock:
            self._touch(r1, c1, r2, c2)
            gen = self._sgen
            if r2 >= r1 and c2 >= c1:
                self._prefetch(r1, c1, r2, c2)
        for r in range(r1, r2 + 1):
            if values_only:
                with wb._lock:
                    yield tuple(self._read(r, c) for c in range(c1, c2 + 1))
            else:
                yield tuple(Cell(self, r, c, gen) for c in range(c1, c2 + 1))

    def iter_cols(self, min_col=None, max_col=None, min_row=None, max_row=None, values_only=False):
        rows = list(self.iter_rows(min_row, max_row, min_col, max_col, values_only))
        return iter(tuple(col) for col in zip(*rows))

    @property
    def rows(self):
        return self.iter_rows()

    @property
    def values(self):
        return self.iter_rows(values_only=True)

    def _dim(self, i):
        with self._wb._lock:
            self._check()
            ext = self._extent()
            return ext[i] if ext else 1

    min_row = property(lambda s: s._dim(0))
    min_column = property(lambda s: s._dim(1))
    max_row = property(lambda s: s._dim(2))
    max_column = property(lambda s: s._dim(3))

    @property
    def dimensions(self):
        with self._wb._lock:
            ext = self._extent()
        if not ext:
            return "A1:A1"
        return f"{get_column_letter(ext[1])}{ext[0]}:{get_column_letter(ext[3])}{ext[2]}"

    def _structural(self, op, at, n, axis):
        wb = self._wb
        with wb._lock:
            self._check()
            object.__setattr__(self, "_sgen", self._sgen + 1)  # advance even if the call refuses
            getattr(wb._native, op)(self._name, at, n)
            f = _axis_insert if op.startswith("insert") else _axis_delete
            new = []
            for (r1, c1, r2, c2) in self._touched:
                if axis == 0:
                    new += [(a, c1, b, c2) for a, b in f(r1, r2, at, n)]
                else:
                    new += [(r1, a, r2, b) for a, b in f(c1, c2, at, n)]
            self._touched[:] = new
            if axis == 0:  # upstream: _current_row = max_row after insert/delete rows
                ext = self._extent()
                object.__setattr__(self, "_current_row", ext[2] if ext else 0)
            wb._bump_all()

    def insert_rows(self, idx, amount=1):
        self._structural("insert_rows", idx, amount, 0)

    def delete_rows(self, idx, amount=1):
        self._structural("delete_rows", idx, amount, 0)

    def insert_cols(self, idx, amount=1):
        self._structural("insert_cols", idx, amount, 1)

    def delete_cols(self, idx, amount=1):
        self._structural("delete_cols", idx, amount, 1)


def _wrap(v):
    return "=" + v.text if isinstance(v, Formula) else _unbind(v)


class Cell:
    __slots__ = ("_ws", "_row", "_col", "_gen")

    def __init__(self, ws, row, col, gen=None):
        object.__setattr__(self, "_ws", ws)
        object.__setattr__(self, "_row", row)
        object.__setattr__(self, "_col", col)
        object.__setattr__(self, "_gen", ws._sgen if gen is None else gen)

    def __getattr__(self, name):
        raise _unsupported(f"Cell.{name}")

    def __setattr__(self, name, value):
        if name == "value":
            with self._ws._wb._lock:
                self._set(value)
            return
        raise _unsupported(f"Cell.{name} (assignment)")

    row = property(lambda s: s._row)
    column = property(lambda s: s._col)
    parent = property(lambda s: s._ws)
    coordinate = property(lambda s: f"{get_column_letter(s._col)}{s._row}")
    column_letter = property(lambda s: get_column_letter(s._col))

    def _guard(self):
        ws = self._ws
        ws._check()
        if self._gen != ws._sgen:
            raise RefusedError("cell proxy predates a structural edit", crate="binding", kind="StaleCell")

    def _set(self, value):  # caller holds the lock
        ws, wb = self._ws, self._ws._wb
        self._guard()
        v = _bind(value)
        wb._native.write_cells(ws._name, [((self._row, self._col), v)])
        ws._invalidate_write((self._row, self._col))
        wb._vgen += 1

    @property
    def value(self):
        with self._ws._wb._lock:
            self._guard()
            return self._ws._read(self._row, self._col)

    @property
    def data_type(self):
        v = self.value
        if isinstance(v, bool):
            return "b"
        if isinstance(v, (int, float)):
            return "n"
        if isinstance(v, str):
            if v in _ERROR_CODES:
                return "e"
            return "f" if len(v) > 1 and v.startswith("=") and not self._ws._wb._data_only else "s"
        if v is None:
            return "n"
        return "d"


class Workbook:
    def __init__(self, write_only=False, *, _native=None, _data_only=False):
        if write_only:
            raise _unsupported("Workbook(write_only=True)")
        s = object.__setattr__
        s(self, "_lock", threading.RLock())  # shortcut: ADR says Lock; compound calls re-enter
        s(self, "_native", _native or ooxml_rs.Workbook.new())
        s(self, "_data_only", _data_only)
        s(self, "_vgen", 0)
        s(self, "_proxies", {})
        s(self, "_active", 0)
        if _native is None:
            names = self._native.sheet_names()
            if names != ["Sheet"]:
                self._native.rename_sheet(names[0], "Sheet")

    def __getattr__(self, name):
        raise _unsupported(f"Workbook.{name}")

    def __setattr__(self, name, value):
        if name.startswith("_"):
            return object.__setattr__(self, name, value)
        if name == "active":
            with self._lock:
                object.__setattr__(self, "_active", self._native.sheet_names().index(value.title) if isinstance(value, Worksheet) else int(value))
            return  # GAP: the active sheet is Python-side only, not persisted (no native API)
        raise _unsupported(f"Workbook.{name} (assignment)")

    def _bump_all(self):
        self._vgen += 1
        for ws in self._proxies.values():
            ws._cache.clear()

    def _proxy(self, name):
        ws = self._proxies.get(name)
        if ws is None:
            ws = self._proxies[name] = Worksheet(self, name)
        return ws

    @property
    def sheetnames(self):
        with self._lock:
            return self._native.sheet_names()

    @property
    def worksheets(self):
        with self._lock:
            return [self._proxy(n) for n in self._native.sheet_names()]

    @property
    def active(self):
        with self._lock:
            names = self._native.sheet_names()
            return self._proxy(names[min(self._active, len(names) - 1)])

    def __getitem__(self, key):
        with self._lock:
            if key not in self._native.sheet_names():
                raise KeyError(f"Worksheet {key} does not exist.")
            return self._proxy(key)

    def __contains__(self, key):
        return key in self.sheetnames

    def __iter__(self):
        return iter(self.worksheets)

    def __delitem__(self, key):
        self.remove(self[key])

    def create_sheet(self, title=None, index=None):
        with self._lock:
            names = self._native.sheet_names()
            title = title or "Sheet"
            if re.search(r'[\\*?:/\[\]]', title):
                raise ValueError(f"Invalid character {re.search(r'[\\\\*?:/\\[\\]]', title).group(0)} found in sheet title")
            title = _avoid_duplicate_name(names, title)
            self._native.add_sheet(title, index)
            self._bump_all()
            return self._proxy(title)

    def remove(self, worksheet):
        with self._lock:
            worksheet._check()
            self._native.delete_sheet(worksheet._name)
            object.__setattr__(worksheet, "_dead", True)
            self._proxies.pop(worksheet._name, None)
            self._bump_all()

    def copy_worksheet(self, from_worksheet):
        with self._lock:
            from_worksheet._check()
            names = self._native.sheet_names()
            new = _avoid_duplicate_name(names, f"{from_worksheet._name} Copy")
            self._native.copy_sheet(from_worksheet._name, new)
            self._bump_all()
            return self._proxy(new)

    def move_sheet(self, sheet, offset=0):
        with self._lock:
            if not isinstance(sheet, Worksheet):
                sheet = self[sheet]
            names = self._native.sheet_names()
            new_pos = (names.index(sheet._name) + offset) % len(names)
            self._native.move_sheet(sheet._name, new_pos)
            self._bump_all()

    def save(self, filename):
        with self._lock:
            if hasattr(filename, "write"):
                filename.write(self._native.to_bytes())
            else:
                self._native.save(os.fspath(filename))

    def close(self):
        pass


def load_workbook(filename, read_only=False, keep_vba=False, data_only=False, keep_links=True, rich_text=False):
    if rich_text:
        raise _unsupported("load_workbook(rich_text=True)")
    if read_only:
        raise _unsupported("load_workbook(read_only=True)")
    if hasattr(filename, "read"):
        native = ooxml_rs.Workbook.from_bytes(filename.read())
    else:
        native = ooxml_rs.Workbook.open(os.fspath(filename))
    return Workbook(_native=native, _data_only=data_only)


# ---------------------------------------------------------------- sys.modules shim
class _Stub(types.ModuleType):
    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        raise _unsupported(f"{self.__name__}.{name}")


def install_shim():
    """Map `openpyxl` and submodules onto this prototype (unsupported ones raise at attribute access)."""
    me = sys.modules[__name__]

    def mod(name, **attrs):
        m = _Stub(name)
        m.__dict__.update(attrs)
        sys.modules[name] = m
        return m

    top = mod("openpyxl", load_workbook=load_workbook, Workbook=Workbook, __version__="3.1.5", __path__=[])
    utils_exc = types.ModuleType("openpyxl.utils.exceptions")
    utils_exc.IllegalCharacterError = IllegalCharacterError
    utils = mod("openpyxl.utils", get_column_letter=get_column_letter, column_index_from_string=column_index_from_string,
                coordinate_to_tuple=coordinate_to_tuple, range_boundaries=range_boundaries, exceptions=utils_exc, __path__=[])
    sys.modules["openpyxl.utils.exceptions"] = utils_exc
    exc = types.ModuleType("openpyxl.exceptions")
    exc.IllegalCharacterError = IllegalCharacterError
    sys.modules["openpyxl.exceptions"] = exc
    for sub in ("styles", "worksheet", "cell", "workbook", "chart", "drawing", "formatting", "comments", "reader", "writer", "descriptors"):
        mod(f"openpyxl.{sub}", __path__=[])
        setattr(top, sub, sys.modules[f"openpyxl.{sub}"])
    top.utils = utils
    top.exceptions = exc
    return me
