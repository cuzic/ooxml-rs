"""``openpyxl.worksheet.cell_range`` (ADR-0039 §5): the values ``ws.merged_cells`` hands out.

Snapshots: unlike upstream's, changing them changes nothing in the sheet (``add``/``remove`` and the like are
refused; use ``merge_cells``/``unmerge_cells``).
"""

from __future__ import annotations

from .._stub import module_getattr as _module_getattr
from ..exceptions import unsupported
from ..utils.cell import get_column_letter, range_boundaries

__getattr__ = _module_getattr(__name__)


class CellRange:
    __slots__ = ("min_col", "min_row", "max_col", "max_row")

    def __init__(self, range_string=None, min_col=None, min_row=None, max_col=None, max_row=None, title=None):
        if title is not None:
            raise unsupported("CellRange(title=)")
        if range_string is not None:
            if "!" in range_string:
                raise unsupported("a range with a sheet title")
            min_col, min_row, max_col, max_row = range_boundaries(range_string)
        if not all(isinstance(v, int) and v >= 1 for v in (min_col, min_row, max_col, max_row)):
            raise ValueError("CellRange needs a range string or positive min/max rows and columns")
        if min_col > max_col or min_row > max_row:
            raise ValueError(f"{get_column_letter(max_col)}{max_row} is not smaller than {get_column_letter(min_col)}{min_row}")
        s = object.__setattr__
        s(self, "min_col", min_col), s(self, "min_row", min_row), s(self, "max_col", max_col), s(self, "max_row", max_row)

    def __setattr__(self, name, value):
        raise unsupported("changing a CellRange")

    @property
    def bounds(self):
        return self.min_col, self.min_row, self.max_col, self.max_row

    @property
    def coord(self):
        a = f"{get_column_letter(self.min_col)}{self.min_row}"
        if self.bounds[:2] == self.bounds[2:]:
            return a
        return f"{a}:{get_column_letter(self.max_col)}{self.max_row}"

    __str__ = coord.fget

    def __repr__(self):
        return f"<CellRange {self.coord}>"

    def __eq__(self, other):
        return isinstance(other, CellRange) and self.bounds == other.bounds

    def __hash__(self):
        return hash((self.min_row, self.min_col, self.max_row, self.max_col))


class MultiCellRange:
    __slots__ = ("ranges",)

    def __init__(self, ranges=()):
        object.__setattr__(self, "ranges", set(ranges))

    def __setattr__(self, name, value):
        raise unsupported("changing ws.merged_cells")

    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        raise unsupported(f"MultiCellRange.{name}")

    def sorted(self):
        return sorted(self.ranges, key=lambda r: (r.min_col, r.min_row, r.max_col, r.max_row))

    def __iter__(self):
        return iter(self.ranges)

    def __len__(self):
        return len(self.ranges)

    def __contains__(self, coord):  # as upstream: a coordinate or range inside one of the ranges
        c = CellRange(coord) if isinstance(coord, str) else coord
        return any(r.min_col <= c.min_col and c.max_col <= r.max_col and r.min_row <= c.min_row and c.max_row <= r.max_row
                   for r in self.ranges)

    def __str__(self):
        return " ".join(str(r) for r in self.sorted())

    def __repr__(self):
        return f"<MultiCellRange [{self}]>"
