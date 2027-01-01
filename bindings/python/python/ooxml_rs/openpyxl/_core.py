"""Proxies of ooxml_rs.openpyxl (ADR-0039 §2, §2.1, §3, §5, §6).

``Workbook``, ``Worksheet`` and ``Cell`` hold the native handle, a sheet name and a coordinate; they hold no
Rust object. Every access takes the workbook's ``_state_lock`` (an RLock) from the state check to the native
return. Prefetched values are dropped per written cell; anything else that can change values (structural
edits, renames, sheet operations) clears every prefetch.
"""

from __future__ import annotations

import copy
import datetime as _dt
import os
import re
import threading
from decimal import Decimal
from inspect import isgenerator

import ooxml_rs
from ooxml_rs import CLEAR, CellError, Formula, OoxmlError, RefusedError

from copy import copy as _copy

from .comments.comments import Comment  # ADR-0039 M3 CM
from .exceptions import unsupported
from ._rich import CellRichText, InlineFont, TextBlock  # ADR-0039 M3 RT
from .worksheet.formula import ArrayFormula
from .styles import Alignment, Border, Fill, Font, PatternFill, Protection
from .styles._base import Color
from .styles._read import build as _read_style
from .styles.named_styles import NamedStyle, builtin as _builtin_style  # ADR-0039 N
from .utils.cell import column_index_from_string, coordinate_to_tuple, get_column_letter, range_boundaries
from .worksheet.cell_range import CellRange, MultiCellRange
from .worksheet.dimensions import ColumnDimensions, RowDimensions
from .worksheet.hyperlink import Hyperlink
from .worksheet.page import PrintPageSetup
from .utils.exceptions import IllegalCharacterError, ReadOnlyWorkbookException

_ILLEGAL = re.compile(r"[\000-\010]|[\013-\014]|[\016-\037]")  # cell/cell.py L45
ERROR_CODES = ("#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A")  # cell/cell.py L46
_TIME_TYPES = (_dt.datetime, _dt.date, _dt.time, _dt.timedelta)
_TIME_FORMATS = (  # styles/numbers.py; datetime before date (subclass)
    (_dt.datetime, "yyyy-mm-dd h:mm:ss"),
    (_dt.date, "yyyy-mm-dd"),
    (_dt.time, "h:mm:ss"),
    (_dt.timedelta, "[hh]:mm:ss"),
)
_STRIP_RE = re.compile(r'".*?"|\[(?!hh?\]|mm?\]|ss?\])[^\]]*\]')
_TITLE_BAD = re.compile(r"[\\*?:/\[\]]")
_PREFETCH_CHUNK = 500  # rows read per native call by iter_rows
_STRIP = 16  # cells read per native call on a Cell.value miss
_PREFETCH_MAX = 500_000  # shortcut: the prefetch is dropped wholesale past this size, no LRU


def is_date_format(fmt):  # styles/numbers.py L104
    if fmt is None:
        return False
    fmt = _STRIP_RE.sub("", fmt.split(";")[0])
    return re.search(r"(?<![_\\])[dmhysDMHYS]", fmt) is not None


def _bind(value):
    """Upstream ``_bind_value`` mapped to a native value; dates are returned as they are (see ``_write``)."""
    if value is None:
        return CLEAR
    if isinstance(value, ArrayFormula):  # a single-cell write only (`Cell._set`); not in append
        raise unsupported("writing an ArrayFormula outside a cell assignment")
    if isinstance(value, CellRichText):  # ADR-0039 M3 RT: `append` writes it by its own native call
        return value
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
            raise IllegalCharacterError(f"{value} cannot be used in worksheets.")
        if len(value) > 1 and value.startswith("="):
            return Formula(value)  # the native Formula strips exactly one '=' (post-acceptance note)
        if value in ERROR_CODES:
            return CellError(value)
        return value
    if isinstance(value, _TIME_TYPES):
        return value
    raise ValueError(f"Cannot convert {value!r} to Excel")


# ADR-0039 M3 RT
def _rich_runs(value):
    """The native runs ``(text, fields | None)`` of a CellRichText; refuses before anything is written."""
    runs = []
    for el in value:
        if isinstance(el, str):
            runs.append((el, None))
        elif isinstance(el, TextBlock):
            runs.append((el.text, el.font._native_fields()))
        else:  # upstream accepts a number in the list but cannot write it
            raise unsupported("a number inside a CellRichText")
    return runs


def _rich_value(runs):
    """What upstream's ``rich_text=True`` loader returns for a cell with runs (``reader/strings.py``)."""
    out = []
    for text, f in runs:
        if f is None:
            out.append(text)
            continue
        out.append(TextBlock(InlineFont(
            rFont=f["name"], charset=f["charset"], family=None if f["family"] is None else float(f["family"]),
            b=f["bold"], i=f["italic"], strike=f["strike"], outline=f["outline"], shadow=f["shadow"],
            condense=f["condense"], extend=f["extend"], color=Color._read(f["color"]), sz=f["size"], u=f["underline"],
            vertAlign=f["vert_align"], scheme=f["scheme"]), text))
    if len(out) == 1 and isinstance(out[0], str):
        return out[0]
    return CellRichText(out)


class _DataTable:  # ADR-0039 A-read: a data-table anchor; reading it as a value is unsupported
    pass


def _unwrap(v):
    if isinstance(v, _DataTable):
        raise unsupported("reading a DataTableFormula (Cell.value)")
    if isinstance(v, Formula):
        return "=" + v.text
    return v.code if isinstance(v, CellError) else v


def _avoid_duplicate_name(names, value):  # workbook/child.py L11-L33
    if any(n.lower() == value.lower() for n in names):
        rx = re.compile(f"(?P<title>{re.escape(value)})(?P<count>\\d*),?", re.I)
        counts = [int(i) for (_t, i) in rx.findall(",".join(names)) if i.isdigit()]
        value = f"{value}{(max(counts) if counts else 0) + 1}"
    return value


def _check_title(title):
    if not title:
        raise ValueError("Title must have at least one character")
    m = _TITLE_BAD.search(title)
    if m:
        raise ValueError(f"Invalid character {m.group(0)} found in sheet title")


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


def _guarded(cls):
    """``__slots__`` classes whose unknown attributes fail at the access (§6) instead of being created."""

    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        raise unsupported(f"{cls.__name__}.{name}")

    cls.__getattr__ = __getattr__
    return cls


_SCHEME = re.compile(r"^([A-Za-z][A-Za-z0-9+.-]*):")
_STYLE_GROUPS = {"font": (Font, "set_declared_font"), "fill": (Fill, "set_fill"), "border": (Border, "set_border"),
                 "alignment": (Alignment, "set_alignment"),
                 "protection": (Protection, "set_protection")}  # ADR-0039 P


@_guarded
class Cell:
    __slots__ = ("_ws", "_row", "_col", "_gen")

    def __init__(self, ws, row, col, gen=None):
        object.__setattr__(self, "_ws", ws)
        object.__setattr__(self, "_row", row)
        object.__setattr__(self, "_col", col)
        object.__setattr__(self, "_gen", ws._sgen if gen is None else gen)

    def __setattr__(self, name, value):
        if name == "value":
            with self._ws._wb._state_lock:
                self._set(value)
        elif name == "number_format":
            with self._ws._wb._state_lock:
                self._set_number_format(value)
        elif name in _STYLE_GROUPS:
            with self._ws._wb._state_lock:
                self._set_style(name, value)
        elif name == "style":  # ADR-0039 N
            with self._ws._wb._state_lock:
                self._set_named_style(value)
        elif name == "hyperlink":  # ADR-0039 M3 H
            with self._ws._wb._state_lock:
                self._set_hyperlink(value)
        elif name == "comment":  # ADR-0039 M3 CM
            with self._ws._wb._state_lock:
                self._set_comment(value)
        else:
            raise unsupported(f"Cell.{name} (assignment)")

    def __repr__(self):
        return f"<Cell {self._ws._name!r}.{self.coordinate}>"

    row = property(lambda s: s._row)
    column = property(lambda s: s._col)
    col_idx = property(lambda s: s._col)
    parent = property(lambda s: s._ws)
    coordinate = property(lambda s: f"{get_column_letter(s._col)}{s._row}")
    column_letter = property(lambda s: get_column_letter(s._col))

    def _guard(self, write=False):
        ws = self._ws
        ws._check()
        if self._gen != ws._sgen:
            raise RefusedError("cell proxy predates a structural edit", crate="binding", kind="StaleCell", sheet=ws._name)
        if write and ws._wb._read_only:
            raise AttributeError("Cell is read only")

    def _set(self, value):  # the caller holds the lock
        self._guard(write=True)
        ws, wb, r, c = self._ws, self._ws._wb, self._row, self._col
        if isinstance(value, ArrayFormula):  # ADR-0039 A-write: the native call checks the anchor
            if wb._data_only:  # §10, as `_check_formula`
                raise unsupported("writing a formula to a data_only workbook")
            if not isinstance(value.ref, str) or not isinstance(value.text, str):
                raise unsupported("an ArrayFormula without a ref and a text")
            try:
                wb._native.set_array_formula(ws._name, (r, c), value.ref, value.text)
            finally:
                ws._cache.clear()  # the result cells change too
            ws._rich.clear()  # only after the write succeeded: a refusal keeps what the script assigned
            return
        if isinstance(value, CellRichText):  # ADR-0039 M3 RT
            runs = _rich_runs(value)  # refuses before any write
            try:
                wb._native.set_rich_text(ws._name, (r, c), runs)
            finally:
                ws._cache.pop((r, c), None)
            ws._rich[(r, c)] = value  # upstream keeps the assigned object; a later write drops it
            return
        v = _bind(value)
        wb._check_formula(v)
        try:
            wb._write(ws._name, r, c, v)
        finally:
            ws._cache.pop((r, c), None)  # per written cell (post-acceptance note of ADR-0039 §2)
            ws._rich.pop((r, c), None)

    def _set_number_format(self, code):
        self._guard(write=True)
        ws = self._ws
        try:
            ws._wb._native.set_number_format(ws._name, [(self._row, self._col)], code)
        finally:
            ws._cache.pop((self._row, self._col), None)  # a style write drops the cell's prefetch

    def _set_style(self, group, value):
        self._guard(write=True)
        cls, method = _STYLE_GROUPS[group]
        if not isinstance(value, cls):
            raise unsupported(f"Cell.{group} of a value that is not styles.{cls.__name__}")
        kw = value._native_fields()  # refuses before any write
        ws = self._ws
        try:
            getattr(ws._wb._native, method)(ws._name, [(self._row, self._col)], **kw)
        finally:
            ws._cache.pop((self._row, self._col), None)

    # ADR-0039 N
    def _set_named_style(self, value):  # the caller holds the lock
        self._guard(write=True)
        ws = self._ws
        wb = ws._wb
        if isinstance(value, NamedStyle):
            have = wb._named_objs.get(value.name)  # upstream's `style not in coll` compares name, builtinId and hidden
            if have is None or (have.builtinId, have.hidden) != (value.builtinId, value.hidden):
                wb.add_named_style(value)  # a same name with other values raises, as upstream's append does
            name = value.name
        else:
            name = value
            if not isinstance(name, str) or name not in wb._native.named_style_names():
                style = _builtin_style(name) if isinstance(name, str) else None
                if style is None:
                    raise ValueError(f"{name} is not a known style")
                wb.add_named_style(style)
        try:
            wb._native.set_named_style(ws._name, [(self._row, self._col)], name)
        finally:
            ws._cache.pop((self._row, self._col), None)

    @property
    def style(self):
        with self._ws._wb._state_lock:
            self._guard()
            name = self._ws._wb._native.cell_style_name(self._ws._name, self._row, self._col)
            if name is None:
                raise unsupported("Cell.style of a cell whose cell format names no cell style")
            return name

    @property
    def value(self):
        with self._ws._wb._state_lock:
            self._guard()
            return _unwrap(self._ws._read(self._row, self._col))

    @property
    def number_format(self):
        with self._ws._wb._state_lock:
            self._guard()
            return self._ws._wb._number_format(self._ws._name, self._row, self._col)

    def _style(self, group):
        with self._ws._wb._state_lock:
            self._guard()
            native, name = self._ws._wb._native, self._ws._name
            (row,) = native.cell_styles(name, ((self._row, self._col), (self._row, self._col)))
            # a cell with no stored element reads as upstream's default xf, cellXfs[0]
            return _read_style(group, row[0] or native.default_cell_style(name))

    font = property(lambda s: s._style("font"))
    fill = property(lambda s: s._style("fill"))
    border = property(lambda s: s._style("border"))
    alignment = property(lambda s: s._style("alignment"))
    protection = property(lambda s: s._style("protection"))  # ADR-0039 P

    # ADR-0039 M3 H
    def _set_hyperlink(self, value):  # the caller holds the lock
        self._guard(write=True)
        ws = self._ws
        native, r, c = ws._wb._native, self._row, self._col
        try:
            if value is None:
                try:
                    native.remove_hyperlink(ws._name, r, c)
                except OoxmlError as e:
                    if e.kind == "HyperlinkOverlap":
                        raise unsupported("Cell.hyperlink = None inside a multi-cell link range") from e
                    raise
                return
            if not isinstance(value, Hyperlink):
                value = Hyperlink(ref="", target=value)
            if value.id is not None or (value.target is None and value.location is None):
                raise unsupported("Cell.hyperlink with an id, or with neither target nor location")
            for f in (value.target, value.location, value.display, value.tooltip):
                if f is not None and not isinstance(f, str):
                    raise TypeError("expected <class 'str'>")
            fill = value.target if value.target is not None else value.location  # upstream: `val.target or val.location`
            target, location = value.target, value.location
            if target is not None and target.startswith("#") and location is None:
                target, location = None, target[1:]  # an in-workbook jump, as Excel opens it (§ 10)
            if target is None:
                kind, text = "location", location
            else:
                m = _SCHEME.match(target)
                kind = "url" if m and len(m.group(1)) > 1 else "file"  # a drive letter is not a scheme
                text = target
                if location is not None:
                    if kind != "url":
                        raise unsupported("Cell.hyperlink with a file target and a location")
                    text = f"{target}#{location}"  # the native splits the fragment off again
            value.ref = self.coordinate  # upstream sets the ref at the assignment
            try:
                native.set_hyperlink(ws._name, r, c, kind, text, value.display, value.tooltip, fill)
            except OoxmlError as e:
                if e.kind == "HyperlinkOverlap":
                    raise unsupported("Cell.hyperlink inside a multi-cell link range") from e
                raise
        finally:
            ws._cache.pop((r, c), None)  # an empty cell's value becomes the target

    @property
    def hyperlink(self):
        with self._ws._wb._state_lock:
            self._guard()
            r, c = self._row, self._col
            for d in self._ws._wb._native.hyperlinks(self._ws._name):
                try:
                    c1, r1, c2, r2 = range_boundaries(d["ref"])
                except (ValueError, TypeError):  # a malformed ref elsewhere in the file
                    continue
                if r1 <= r <= r2 and c1 <= c <= c2:
                    return Hyperlink(ref=d["ref"], location=d["location"], tooltip=d["tooltip"], display=d["display"], target=d["target"])
            return None
    # ADR-0039 M3 CM
    def _set_comment(self, value):  # the caller holds the lock
        self._guard(write=True)
        ws, native = self._ws, self._ws._wb._native
        if value is None:  # upstream unbinds the old one; nothing is kept here
            native.remove_comment(ws._name, self._row, self._col)
            return
        if not isinstance(value, Comment):
            raise unsupported("Cell.comment of a value that is not comments.Comment")
        if value.parent:
            value = _copy(value)  # cell/cell.py L291-294
        text, author, w, h = value.content, value.author, value.width, value.height
        if not (isinstance(text, str) and isinstance(author, str)):
            raise unsupported("a Comment whose text or author is not a str")
        if not all(isinstance(v, int) and not isinstance(v, bool) and v >= 0 for v in (w, h)):
            raise unsupported("a Comment whose width or height is not a non-negative int")
        native.set_comment(ws._name, self._row, self._col, text, author, w, h)
        value.bind(self)  # after the write: a refusal leaves the Comment unbound

    @property
    def comment(self):
        with self._ws._wb._state_lock:
            self._guard()
            found = self._ws._wb._native.comment(self._ws._name, self._row, self._col)
        if found is None:
            return None
        author, text, w, h = found
        c = Comment(text, author, 79 if h is None else h, 144 if w is None else w)
        c.bind(self)  # a snapshot (§ 10): changing it does not change the file
        return c

    @property
    def data_type(self):
        with self._ws._wb._state_lock:
            self._guard()
            v = self._ws._read(self._row, self._col)
            if isinstance(v, _DataTable):  # ADR-0039 A-read
                _unwrap(v)  # raises
        if isinstance(v, bool):
            return "b"
        if isinstance(v, (int, float)):
            return "n"
        if isinstance(v, (str, CellRichText)):
            return "s"
        if isinstance(v, (Formula, ArrayFormula)):
            return "f"
        if isinstance(v, CellError):
            return "e"
        return "n" if v is None else "d"

    @property
    def is_date(self):  # cell/cell.py L250
        with self._ws._wb._state_lock:
            dt = self.data_type
            return dt == "d" or (dt == "n" and is_date_format(self.number_format))


def _rect_minus(t, d):
    """The rectangle `t` without `d`: up to four pieces (above, below, left, right)."""
    (a1, b1, a2, b2), (r1, c1, r2, c2) = t, d
    if a2 < r1 or a1 > r2 or b2 < c1 or b1 > c2:
        return [t]
    out = []
    if a1 < r1:
        out.append((a1, b1, r1 - 1, b2))
    if a2 > r2:
        out.append((r2 + 1, b1, a2, b2))
    lo, hi = max(a1, r1), min(a2, r2)
    if b1 < c1:
        out.append((lo, b1, hi, c1 - 1))
    if b2 > c2:
        out.append((lo, c2 + 1, hi, b2))
    return out


def _new_cells_last_row(touched, r1, c1, r2, c2):
    """The last row of r1..r2 with a column of c1..c2 that no touched rectangle covers (0 when none)."""
    near = sorted((t for t in touched if t[0] <= r2 and t[2] >= r1 and t[1] <= c2 and t[3] >= c1), key=lambda t: -t[2])
    cuts = sorted({r1, r2 + 1} | {x for t in near for x in (t[0], t[2] + 1) if r1 < x <= r2})
    active, nxt = [], 0
    for lo, hi in zip(reversed(cuts[:-1]), reversed(cuts[1:])):  # the segments [lo, hi) from the bottom
        while nxt < len(near) and near[nxt][2] >= hi - 1:
            active.append(near[nxt])
            nxt += 1
        active = [t for t in active if t[0] <= lo]
        reach = c1
        for b1, b2 in sorted((t[1], t[3]) for t in active):
            if b1 > reach:
                break
            reach = max(reach, b2 + 1)
        if reach <= c2:
            return hi - 1
    return 0


@_guarded
class Worksheet:
    __slots__ = (
        "_wb", "_name", "_dead", "_sgen", "_touched", "_tx", "_high", "_current_row", "_cache", "_rich", "__weakref__",
    )

    def __init__(self, wb, name):
        s = object.__setattr__
        s(self, "_wb", wb)
        s(self, "_name", name)
        s(self, "_dead", False)
        s(self, "_sgen", 0)  # structure generation (StaleCell)
        s(self, "_touched", [])  # (r1, c1, r2, c2) rectangles handed out as Cells (upstream creates them)
        s(self, "_tx", None)  # their bounding extent, kept incrementally
        s(self, "_high", [])  # the rectangles of _touched below _current_row (all that a touch must scan; may hold stale ones)
        s(self, "_cache", {})
        s(self, "_rich", {})  # ADR-0039 M3 RT: (row, col) -> the CellRichText the script assigned
        # upstream's loader sets _current_row to the last stored row
        rng = wb._native.used_range(name, "stored")
        s(self, "_current_row", range_boundaries(rng)[3] if rng else 0)

    def __setattr__(self, name, value):
        if name == "title":
            return self._set_title(value)
        if name == "freeze_panes":
            return self._set_freeze_panes(value)
        raise unsupported(f"Worksheet.{name} (assignment)")

    def __repr__(self):
        return f'<Worksheet "{self._name}">'

    # -- state helpers; callers hold the lock
    def _check(self):
        if self._dead:
            raise RefusedError("worksheet was removed", crate="binding", kind="SheetGone", sheet=self._name)

    def _touch(self, r1, c1, r2, c2):
        t, x = self._touched, self._tx
        if t and t[-1] == (r1, c1, r2, c2):
            return
        s = object.__setattr__
        cr, hi = self._current_row, self._high
        if hi:
            hi[:] = [h for h in hi if h[2] > cr]
        if r2 > cr:
            # a cell a move put below the current row exists already: touching it creates nothing (as upstream)
            top = _new_cells_last_row(hi, max(r1, cr + 1), c1, r2, c2) if x and x[2] > cr else r2
            s(self, "_current_row", max(cr, top))
        t.append((r1, c1, r2, c2))
        if r2 > self._current_row:
            hi.append((r1, c1, r2, c2))
        s(self, "_tx", (r1, c1, r2, c2) if x is None else (min(x[0], r1), min(x[1], c1), max(x[2], r2), max(x[3], c2)))

    def _extent(self):
        """(min_row, min_col, max_row, max_col) of the cells upstream would hold: stored, touched, merged."""
        native = self._wb._native
        rs = [self._tx] if self._tx else []
        rng = native.used_range(self._name, "stored")
        if rng:
            c1, r1, c2, r2 = range_boundaries(rng)
            rs.append((r1, c1, r2, c2))
        for m in native.merged_ranges(self._name):
            c1, r1, c2, r2 = range_boundaries(m)
            rs.append((r1, c1, r2, c2))
        if not rs:
            return None
        return (min(r[0] for r in rs), min(r[1] for r in rs), max(r[2] for r in rs), max(r[3] for r in rs))

    def _read(self, r, c):
        if (r, c) in self._rich:  # ADR-0039 M3 RT: what the script assigned, whatever the load flag
            return self._rich[(r, c)]
        cache = self._cache
        if (r, c) not in cache:
            try:  # a miss reads the rest of the row strip too: a script walking cells costs one native call per strip
                self._prefetch(r, c, r, min(c + _STRIP - 1, 16384))
            except Exception:  # a neighbour the script did not ask for must not raise: read only this cell
                cache[(r, c)] = self._read_native(((r, c), (r, c)))[0][0]
        return cache[(r, c)]

    def _read_native(self, ref):
        wb = self._wb
        try:
            rows = wb._native.read_range(self._name, ref, formulas="value" if wb._data_only else "formula_array")
            for row in rows:  # ADR-0039 A-read: the native marks array / data-table anchors as tuples
                for j, v in enumerate(row):
                    if type(v) is tuple:
                        row[j] = ArrayFormula(v[1], "=" + v[2]) if v[0] == "array" else _DataTable()
            if wb._rich_text:  # ADR-0039 M3 RT: the cells with runs read as CellRichText
                (r1, c1), (r2, c2) = ref
                try:
                    found = wb._native.rich_text(self._name, ((r1, c1), (r2, c2)))
                except OoxmlError:  # a run font the native cannot read: only that cell falls back to its plain text
                    found = {}
                    for r in range(r1, r2 + 1):
                        for c in range(c1, c2 + 1):
                            if isinstance(rows[r - r1][c - c1], str):
                                try:
                                    found.update(wb._native.rich_text(self._name, ((r, c), (r, c))))
                                except OoxmlError:
                                    pass
                for (r, c), runs in found.items():
                    rows[r - r1][c - c1] = _rich_value(runs)
            return rows
        except OoxmlError as e:
            if e.kind == "FormulaUnavailable":  # §3: never return the cached value in place of the formula
                raise unsupported("reading a formula whose text is unavailable (Cell.value)") from e
            raise

    def _prefetch(self, r1, c1, r2, c2):
        rows = self._read_native(((r1, c1), (r2, c2)))
        if len(self._cache) > _PREFETCH_MAX:
            self._cache.clear()
        for i, row in enumerate(rows):
            for j, v in enumerate(row):
                self._cache[(r1 + i, c1 + j)] = v

    def _clear_all(self):
        self._cache.clear()

    def _writable(self):
        if self._wb._read_only:
            raise AttributeError("Worksheet is read only")

    # -- public API
    @property
    def title(self):
        with self._wb._state_lock:
            return self._name

    def _set_title(self, value):
        wb = self._wb
        _check_title(value)
        with wb._state_lock:
            self._check()
            if value != self._name:
                value = _avoid_duplicate_name(wb._native.sheet_names(), value)
                wb._native.rename_sheet(self._name, value)
                wb._proxies.pop(self._name)
                object.__setattr__(self, "_name", value)
                wb._proxies[value] = self
                wb._clear_all()

    @property
    def parent(self):
        return self._wb

    def cell(self, row, column, value=None):
        if row < 1 or column < 1:
            raise ValueError("Row or column values must be at least 1")
        if not 0 < row < 1048577:
            raise ValueError(f"Row numbers must be between 1 and 1048576. Row number supplied was {row}")
        with self._wb._state_lock:
            self._check()
            self._touch(row, column, row, column)
            c = Cell(self, row, column)
            if value is not None:
                c._set(value)
            return c

    def __getitem__(self, key):  # worksheet.py L275
        if isinstance(key, slice):
            if not all([key.start, key.stop]):
                raise IndexError(f"{key} is not a valid coordinate or range")
            key = f"{key.start}:{key.stop}"
        if isinstance(key, int):
            key = str(key)
        min_col, min_row, max_col, max_row = range_boundaries(key)
        if not any([min_col, min_row, max_col, max_row]):
            raise IndexError(f"{key} is not a valid coordinate or range")
        if min_row is None:
            cols = tuple(self.iter_cols(min_col, max_col))
            return cols[0] if min_col == max_col else cols
        if min_col is None:
            rows = tuple(self.iter_rows(min_col=min_col, min_row=min_row, max_col=self.max_column, max_row=max_row))
            return rows[0] if min_row == max_row else rows
        if ":" not in key:
            return self.cell(min_row, min_col)
        return tuple(self.iter_rows(min_row=min_row, min_col=min_col, max_row=max_row, max_col=max_col))

    def __setitem__(self, key, value):
        self[key].value = value

    def __iter__(self):
        return self.iter_rows()

    def append(self, iterable):
        wb = self._wb
        with wb._state_lock:
            self._check()
            self._writable()
            row = self._current_row + 1
            if isinstance(iterable, dict):
                items = [(column_index_from_string(k) if isinstance(k, str) else k, v) for k, v in iterable.items()]
            elif isinstance(iterable, (list, tuple, range)) or isgenerator(iterable):
                items = list(enumerate(iterable, 1))
            else:
                raise TypeError(f"Value must be a list, tuple, range or generator, or a dict. Supplied value is {type(iterable)}")
            bound = [(c, _bind(v)) for c, v in items]  # refuse before any write
            for _, v in bound:
                wb._check_formula(v)
            rich = {c: _rich_runs(v) for c, v in bound if isinstance(v, CellRichText)}  # refuses before any write
            try:
                with wb._native.transaction():  # all-or-nothing: a refused date rolls the whole row back
                    plain = [((row, c), v) for c, v in bound if not isinstance(v, (*_TIME_TYPES, CellRichText))]
                    if plain:
                        wb._native.write_cells(self._name, plain)
                    for c, v in bound:
                        if isinstance(v, _TIME_TYPES):
                            wb._write(self._name, row, c, v)
                    for c, runs in rich.items():
                        wb._native.set_rich_text(self._name, (row, c), runs)
            finally:
                for c, _ in bound:
                    self._cache.pop((row, c), None)
                    self._rich.pop((row, c), None)
            for c, v in bound:  # after success only: the record of what the script assigned
                if c in rich:
                    self._rich[(row, c)] = v
            if bound:  # after success only, so a refusal moves neither max_row nor _current_row
                self._touch(row, min(c for c, _ in bound), row, max(c for c, _ in bound))
            object.__setattr__(self, "_current_row", row)

    def iter_rows(self, min_row=None, max_row=None, min_col=None, max_col=None, values_only=False):
        with self._wb._state_lock:
            self._check()
            if self._current_row == 0 and not any([min_col, min_row, max_col, max_row]):
                return iter(())
            ext = self._extent()
            min_col = min_col or 1
            min_row = min_row or 1
            max_col = max_col or (ext[3] if ext else 1)
            max_row = max_row or (ext[2] if ext else 1)
            gen = self._sgen
        return self._rows_gen(min_row, max_row, min_col, max_col, values_only, gen)

    def _rows_gen(self, r1, r2, c1, c2, values_only, gen):
        wb = self._wb
        for r in range(r1, r2 + 1):
            with wb._state_lock:
                self._check()
                if (r - r1) % _PREFETCH_CHUNK == 0 and c2 >= c1:
                    self._prefetch(r, c1, min(r2, r + _PREFETCH_CHUNK - 1), c2)
                self._touch(r, c1, r, c2)
                if values_only:
                    row = tuple(_unwrap(self._read(r, c)) for c in range(c1, c2 + 1))
            yield row if values_only else tuple(Cell(self, r, c, gen) for c in range(c1, c2 + 1))

    def iter_cols(self, min_col=None, max_col=None, min_row=None, max_row=None, values_only=False):
        # shortcut: reads the whole rectangle by rows, then transposes; fine for M1 sizes
        rows = list(self.iter_rows(min_row, max_row, min_col, max_col, values_only))
        return iter(tuple(col) for col in zip(*rows))

    @property
    def rows(self):
        return self.iter_rows()

    @property
    def columns(self):
        return self.iter_cols()

    @property
    def values(self):
        yield from self.iter_rows(values_only=True)

    def _dim(self, i):
        with self._wb._state_lock:
            self._check()
            ext = self._extent()
            return ext[i] if ext else 1

    min_row = property(lambda s: s._dim(0))
    min_column = property(lambda s: s._dim(1))
    max_row = property(lambda s: s._dim(2))
    max_column = property(lambda s: s._dim(3))

    @property
    def dimensions(self):
        with self._wb._state_lock:
            self._check()
            ext = self._extent()
        if not ext:
            return "A1:A1"
        return f"{get_column_letter(ext[1])}{ext[0]}:{get_column_letter(ext[3])}{ext[2]}"

    # -- ADR-0039 C3: merges, dimensions, freeze panes
    @staticmethod
    def _range(range_string, start_row, start_column, end_row, end_column):
        if range_string is not None:  # as upstream: the numeric arguments are ignored when a string is given
            return CellRange(range_string)
        return CellRange(None, start_column, start_row, end_column, end_row)

    def merge_cells(self, range_string=None, start_row=None, start_column=None, end_row=None, end_column=None):
        cr = self._range(range_string, start_row, start_column, end_row, end_column)
        wb = self._wb
        with wb._state_lock:
            self._check()
            self._writable()
            try:
                wb._native.merge_cells(self._name, cr.coord, True)  # Q1: the covered values are cleared, as upstream
            finally:
                wb._clear_all()  # merges drop every prefetch (post-acceptance note, § 2)
            for k in [k for k in self._rich if cr.min_row <= k[0] <= cr.max_row and cr.min_col <= k[1] <= cr.max_col]:
                if k != (cr.min_row, cr.min_col):
                    del self._rich[k]  # ADR-0039 M3 RT: the covered cells' values are cleared; the anchor keeps its
            self._touch(cr.min_row, cr.min_col, cr.min_row, cr.min_col)

    def unmerge_cells(self, range_string=None, start_row=None, start_column=None, end_row=None, end_column=None):
        cr = self._range(range_string, start_row, start_column, end_row, end_column)
        wb = self._wb
        with wb._state_lock:
            self._check()
            self._writable()
            if cr.coord not in wb._native.merged_ranges(self._name):
                raise ValueError(f"Cell range {cr.coord} is not merged")
            wb._native.unmerge_cells(self._name, cr.coord)

    @property
    def merged_cells(self):
        with self._wb._state_lock:
            self._check()
            return MultiCellRange(CellRange(m) for m in self._wb._native.merged_ranges(self._name))

    @property
    def column_dimensions(self):
        return ColumnDimensions(self)

    @property
    def row_dimensions(self):
        return RowDimensions(self)

    @property
    def freeze_panes(self):
        with self._wb._state_lock:
            self._check()
            p = self._wb._native.pane(self._name)
            return p["top_left_cell"] if p else None

    def _set_freeze_panes(self, value):
        if isinstance(value, Cell):
            value = value.coordinate
        if value == "A1":
            value = None
        rc = coordinate_to_tuple(value) if value else None  # before any state change, as upstream parses first
        wb = self._wb
        with wb._state_lock:
            self._check()
            self._writable()
            if rc is None and wb._native.pane(self._name) is None:
                return  # nothing to unfreeze: upstream changes nothing either
            ids = wb._native.sheet_view_ids(self._name)
            if ids and ids[0] != 0:  # the native writes workbookViewId 0, upstream the first sheetView
                raise unsupported("freeze_panes on a sheet whose first sheetView is not workbookViewId 0")
            if rc is None:
                wb._native.unfreeze_panes(self._name)
            else:
                wb._native.freeze_panes(self._name, rc[0] - 1, rc[1] - 1)

    def _structural(self, op, at, n, axis):
        wb = self._wb
        with wb._state_lock:
            self._check()
            self._writable()
            s = object.__setattr__
            s(self, "_sgen", self._sgen + 1)  # advanced even if the call refuses: a refusal changes nothing
            ext0 = self._extent()  # before the shift: upstream's max_row/max_column (1 when empty)
            try:
                getattr(wb._native, op)(self._name, at, n)
            finally:
                wb._clear_all()
            self._rich.clear()  # ADR-0039 M3 RT: the coordinates moved (a refusal changes nothing, keeps the record)
            if axis == 1 and isinstance(at, str):
                at = column_index_from_string(at)
            ins = op.startswith("insert")
            f = _axis_insert if ins else _axis_delete
            # upstream's _move_cells first iterates (creates) every cell from the first moved row/column to the extent
            lo, mr, mc = (at if ins else at + n), (ext0[2] if ext0 else 1), (ext0[3] if ext0 else 1)
            if lo <= (mr if axis == 0 else mc):
                self._touch(*((lo, 1, mr, mc) if axis == 0 else (1, lo, mr, mc)))
            new = []
            for (r1, c1, r2, c2) in self._touched:
                if axis == 0:
                    new += [(a, c1, b, c2) for a, b in f(r1, r2, at, n)]
                else:
                    new += [(r1, a, r2, b) for a, b in f(c1, c2, at, n)]
            self._touched[:] = new
            s(self, "_tx", (min(t[0] for t in new), min(t[1] for t in new), max(t[2] for t in new), max(t[3] for t in new)) if new else None)
            if axis == 0:  # upstream: _current_row = max_row (1 when empty) after insert; 0 after delete of all cells
                ext = self._extent()
                s(self, "_current_row", ext[2] if ext else (1 if ins else 0))
            s(self, "_high", [t for t in self._touched if t[2] > self._current_row])

    def insert_rows(self, idx, amount=1):
        self._structural("insert_rows", idx, amount, 0)

    def delete_rows(self, idx, amount=1):
        self._structural("delete_rows", idx, amount, 0)

    def insert_cols(self, idx, amount=1):
        self._structural("insert_cols", idx, amount, 1)

    def delete_cols(self, idx, amount=1):
        self._structural("delete_cols", idx, amount, 1)

    # ADR-0041 D4
    def move_range(self, cell_range, rows=0, cols=0, translate=False):
        if isinstance(cell_range, str):
            cell_range = CellRange(cell_range)
        if not isinstance(cell_range, CellRange):
            raise ValueError("Only CellRange objects can be moved")
        if not rows and not cols:
            return
        wb = self._wb
        with wb._state_lock:
            self._check()
            self._writable()
            s = object.__setattr__
            s(self, "_sgen", self._sgen + 1)  # as _structural: advanced even if the call refuses
            try:
                wb._native.move_range(self._name, cell_range.coord, rows, cols, bool(translate))
            except RefusedError as e:
                if e.crate == "move" and e.kind == "OffSheet" and rows <= 0 and cols <= 0:  # upstream: above or left
                    from .formula.translate import TranslatorError

                    raise TranslatorError("Formula out of range") from e
                raise
            finally:
                wb._clear_all()
            self._rich.clear()
            r1, c1, r2, c2 = cell_range.min_row, cell_range.min_col, cell_range.max_row, cell_range.max_col
            # upstream creates the cells of S that do not exist yet (raising _current_row) and puts every one on D:
            # touched := (touched - S) + D
            s(self, "_current_row", max(self._current_row, _new_cells_last_row(self._touched, r1, c1, r2, c2)))
            new = []
            for t in self._touched:
                new += _rect_minus(t, (r1, c1, r2, c2))
            new.append((r1 + rows, c1 + cols, r2 + rows, c2 + cols))
            self._touched[:] = new
            s(self, "_tx", (min(t[0] for t in new), min(t[1] for t in new), max(t[2] for t in new), max(t[3] for t in new)))
            s(self, "_high", [t for t in new if t[2] > self._current_row])

    # ADR-0039 M2 L: page setup (upstream's constants, as strings)
    PAPERSIZE_LETTER = '1'
    PAPERSIZE_LETTER_SMALL = '2'
    PAPERSIZE_TABLOID = '3'
    PAPERSIZE_LEDGER = '4'
    PAPERSIZE_LEGAL = '5'
    PAPERSIZE_STATEMENT = '6'
    PAPERSIZE_EXECUTIVE = '7'
    PAPERSIZE_A3 = '8'
    PAPERSIZE_A4 = '9'
    PAPERSIZE_A4_SMALL = '10'
    PAPERSIZE_A5 = '11'
    ORIENTATION_PORTRAIT = 'portrait'
    ORIENTATION_LANDSCAPE = 'landscape'

    @property
    def page_setup(self):
        self._check()
        return PrintPageSetup(self)

    # ADR-0039 M3 DN
    @property
    def defined_names(self):
        from .workbook.defined_name import _NameMap

        self._check()
        return _NameMap(self._wb, self)

    # ADR-0039 M3 IM
    def add_image(self, img, anchor=None):
        from .drawing.image import Image

        if not isinstance(img, Image):
            raise unsupported(f"Worksheet.add_image({type(img).__name__})")
        if anchor is not None:
            img.anchor = anchor
        if not isinstance(img.anchor, str):
            raise unsupported("an image anchor that is not a cell reference")
        row, col = coordinate_to_tuple(img.anchor)
        emu = []
        for v in (img.width, img.height):  # as they are now; upstream's pixels_to_EMU is int(v * 9525)
            if isinstance(v, bool) or not isinstance(v, (int, float)) or not 0 <= v < 1e12:
                raise unsupported("an image width or height that is not a non-negative number")
            emu.append(int(v * 9525))
        with self._wb._state_lock:
            self._check()
            self._writable()
            self._wb._native.insert_image(self._name, row, col, img._data(), *emu)

    # ADR-0039 M3 DV
    @property
    def data_validations(self):
        from .worksheet.datavalidation import _read

        return _read(self)

    def add_data_validation(self, data_validation):
        from .worksheet.datavalidation import _register

        _register(self, data_validation)

    # ADR-0039 M3 CF
    @property
    def conditional_formatting(self):
        from .formatting.formatting import ConditionalFormattingList

        self._check()
        return ConditionalFormattingList(self)


@_guarded
class Workbook:
    __slots__ = ("_native", "_data_only", "_read_only", "_state_lock", "_proxies", "_new", "_idx", "_named_objs", "_rich_text")

    def __init__(self, write_only=False, *, _native=None, _data_only=False, _read_only=False, _rich_text=False):
        if write_only:
            raise unsupported("Workbook(write_only=True)")
        s = object.__setattr__
        s(self, "_state_lock", threading.RLock())
        s(self, "_native", _native or ooxml_rs.Workbook.new())
        s(self, "_data_only", _data_only)
        s(self, "_read_only", _read_only)
        s(self, "_rich_text", _rich_text)  # ADR-0039 M3 RT: load_workbook(rich_text=True)
        s(self, "_proxies", {})
        s(self, "_named_objs", {})  # ADR-0039 N: the NamedStyle objects this workbook object added, by name
        s(self, "_idx", None)  # upstream's _active_sheet_index; None while the native build cannot read it
        s(self, "_new", _native is None)  # the active sheet of a new workbook is its first sheet
        if _native is None:
            names = self._native.sheet_names()
            if names != ["Sheet"]:
                self._native.rename_sheet(names[0], "Sheet")
        if hasattr(self._native, "active_sheet"):  # G-R6: read once, as upstream's loader does
            a = self._native.active_sheet()
            s(self, "_idx", self._native.sheet_names().index(a) if isinstance(a, str) else a)

    # ADR-0039 N
    def add_named_style(self, style):
        with self._state_lock:
            if not isinstance(style, NamedStyle):
                raise TypeError("Only NamedStyle instances can be added")
            if style.name in self._native.named_style_names():
                raise ValueError(f"Style {style.name} exists already")
            self._native.add_named_style(**style._native_fields())  # refuses before any write
            object.__setattr__(style, "_bound", True)
            self._named_objs[style.name] = style

    named_styles = property(lambda s: s._native.named_style_names())
    style_names = named_styles

    def _check_formula(self, v):
        if self._data_only and isinstance(v, Formula):  # §10: the native read of it would give no value
            raise unsupported("writing a formula to a data_only workbook")

    def _write_active(self, idx):
        """G-W7 refuses a hidden sheet (nothing changed); upstream accepts the index, so the write-back is skipped."""
        try:
            self._native.set_active_sheet(idx)
        except OoxmlError as e:
            if e.kind != "InvalidSetting":
                raise

    def _restore_active(self):
        """Native sheet ops move activeTab with the sheet; upstream never changes the index (caller holds the lock)."""
        if self._idx is not None and 0 <= self._idx < len(self._native.sheet_names()):
            self._write_active(self._idx)

    def __setattr__(self, name, value):
        if name == "active":
            with self._state_lock:
                if not hasattr(self._native, "set_active_sheet"):  # G-W7 not in this build
                    raise unsupported("Workbook.active (assignment)")
                if isinstance(value, int):
                    value = self._native.sheet_names()[value]
                elif isinstance(value, Worksheet):
                    self._own(value)
                    value = value._name
                else:
                    raise TypeError("Value must be either a worksheet or an integer")
                value = self._native.sheet_names().index(value)
                self._write_active(value)
                object.__setattr__(self, "_idx", value)
        else:
            raise unsupported(f"Workbook.{name} (assignment)")

    def _clear_all(self):
        for ws in self._proxies.values():
            ws._clear_all()

    def _proxy(self, name):
        ws = self._proxies.get(name)
        if ws is None:
            ws = self._proxies[name] = Worksheet(self, name)
        return ws

    def _number_format(self, sheet, r, c):
        (row,) = self._native.cell_styles(sheet, ((r, c), (r, c)))
        st = row[0]
        if st is None:
            return "General"
        if st["number_format"] == "not_expressible":
            raise unsupported("Cell.number_format of a format without a code")
        return st["number_format"]

    def _write(self, sheet, r, c, v):
        """One native write; dates take upstream's number format rule (§3, G-W6). The caller holds the lock."""
        if isinstance(v, _TIME_TYPES):
            code = self._number_format(sheet, r, c)
            if not is_date_format(code):
                code = next(f for t, f in _TIME_FORMATS if isinstance(v, t))
            self._native.write_date(sheet, r, c, v, code)
        else:
            self._native.write_cells(sheet, [((r, c), v)])

    @property
    def read_only(self):
        return self._read_only

    @property
    def data_only(self):
        return self._data_only

    @property
    def sheetnames(self):
        with self._state_lock:
            return self._native.sheet_names()

    @property
    def worksheets(self):
        with self._state_lock:
            return [self._proxy(n) for n in self._native.sheet_names()]

    @property
    def active(self):
        with self._state_lock:
            names = self._native.sheet_names()
            if self._idx is not None:
                idx = self._idx
            elif self._new:
                idx = 0
            else:  # a loaded workbook's activeTab cannot be read yet: fail closed
                raise unsupported("Workbook.active of a loaded workbook")
            return self._proxy(names[idx]) if 0 <= idx < len(names) else None

    def __getitem__(self, key):
        with self._state_lock:
            if key not in self._native.sheet_names():
                raise KeyError(f"Worksheet {key} does not exist.")
            return self._proxy(key)

    def __contains__(self, key):
        return key in self.sheetnames

    def __iter__(self):
        return iter(self.worksheets)

    def __delitem__(self, key):
        self.remove(self[key])

    def _own(self, worksheet, message=None):
        """Upstream raises ValueError for a worksheet of another workbook; never act on a same-named sheet."""
        if not isinstance(worksheet, Worksheet) or worksheet._wb is not self:
            raise ValueError(message or f"{worksheet!r} is not in list")
        worksheet._check()

    def index(self, worksheet):
        with self._state_lock:
            self._own(worksheet)
            return self._native.sheet_names().index(worksheet._name)

    def create_sheet(self, title=None, index=None):
        with self._state_lock:
            if self._read_only:
                raise ReadOnlyWorkbookException("Cannot create new sheet in a read-only workbook")
            title = title or "Sheet"
            _check_title(title)
            names = self._native.sheet_names()
            title = _avoid_duplicate_name(names, title)
            if index is not None and index < 0:  # upstream: list.insert, a negative index counts from the end
                index = max(index + len(names), 0)
            self._native.add_sheet(title, index)
            self._restore_active()
            self._clear_all()
            return self._proxy(title)

    def remove(self, worksheet):
        with self._state_lock:
            self._own(worksheet)
            self._native.delete_sheet(worksheet._name)
            self._restore_active()
            object.__setattr__(worksheet, "_dead", True)
            self._proxies.pop(worksheet._name, None)
            self._clear_all()

    def copy_worksheet(self, from_worksheet):
        with self._state_lock:
            if self._read_only:
                raise ValueError("Cannot copy worksheets in read-only or write-only mode")
            self._own(from_worksheet, "Cannot copy between worksheets from different workbooks")
            new = _avoid_duplicate_name(self._native.sheet_names(), f"{from_worksheet._name} Copy")
            self._native.copy_sheet(from_worksheet._name, new)
            self._restore_active()
            self._clear_all()
            ws = self._proxy(new)
            object.__setattr__(ws, "_rich", {k: copy.deepcopy(v) for k, v in from_worksheet._rich.items()})  # ADR-0039 M3 RT
            return ws

    def move_sheet(self, sheet, offset=0):
        with self._state_lock:
            if not isinstance(sheet, Worksheet):
                sheet = self[sheet]
            self._own(sheet)
            names = self._native.sheet_names()
            # upstream: del, then list.insert(idx + offset) on the n-1 remaining sheets (clamped, negatives from the end)
            m, p = len(names) - 1, names.index(sheet._name) + offset
            self._native.move_sheet(sheet._name, max(0, p + m) if p < 0 else min(p, m))
            self._restore_active()
            self._clear_all()

    def save(self, filename):
        if self._read_only:
            raise TypeError("Workbook is read-only")
        if self._data_only:  # upstream turns formulas into values on save; ooxml-rs keeps them (ADR-0001)
            raise unsupported("saving a data_only workbook (formulas -> values)")
        with self._state_lock:
            if hasattr(filename, "write"):
                filename.write(self._native.to_bytes())
            else:
                self._native.save(os.fspath(filename))

    def close(self):
        pass

    # ADR-0039 M3 DN
    @property
    def defined_names(self):
        from .workbook.defined_name import _NameMap

        return _NameMap(self)


def load_workbook(filename, read_only=False, keep_vba=False, data_only=False, keep_links=True, rich_text=False):
    # keep_vba, keep_links: ooxml-rs keeps everything, so both are accepted and ignored (§6)
    if hasattr(filename, "read"):
        native = ooxml_rs.Workbook.from_bytes(filename.read())
    else:
        native = ooxml_rs.Workbook.open(os.fspath(filename))
    return Workbook(_native=native, _data_only=data_only, _read_only=read_only, _rich_text=bool(rich_text))
