"""ADR-0039 G-R2..G-R4: merged ranges, column/row dimensions and the pane, read from fixtures."""

from __future__ import annotations

import re
import zipfile
from pathlib import Path

import pytest

import ooxml_rs as R

POI = Path(__file__).resolve().parent.parent.parent.parent / "reference" / "fixtures" / "xlsx" / "poi"


def _sheet1(name: str) -> str:
    with zipfile.ZipFile(POI / name) as z:
        return z.read("xl/worksheets/sheet1.xml").decode()


def _open(name: str) -> R.Workbook:
    return R.Workbook.open(POI / name)


def test_merged_ranges_match_the_stored_cells() -> None:
    wb = _open("52348.xlsx")
    assert wb.merged_ranges(0) == re.findall(r'<mergeCell ref="([^"]+)"', _sheet1("52348.xlsx"))
    assert wb.merged_ranges(0)  # the fixture does merge


def test_pane_and_dimensions() -> None:
    wb = _open("57523.xlsx")
    assert wb.pane(0) == {"frozen_rows": 1, "frozen_cols": 0, "top_left_cell": "A2", "state": "frozen"}
    xml = _sheet1("57523.xlsx")
    stored = re.findall(r"<col [^>]*>", xml)
    cols = wb.column_dimensions(0)
    assert len(cols) == len(stored) > 0  # one entry per <col>, not expanded
    for d, tag in zip(cols, stored):
        assert d["min"] == int(re.search(r'min="(\d+)"', tag).group(1))  # 1-based in Python
        assert d["max"] == int(re.search(r'max="(\d+)"', tag).group(1))
    heights = {int(r): float(h) for r, h in re.findall(r'<row r="(\d+)"[^>]*? ht="([\d.]+)"', xml)}
    got = {d["row"]: d["height"] for d in wb.row_dimensions(0) if d["height"] is not None}
    assert got == heights and got


def test_reads_change_nothing_and_unknown_sheet_raises() -> None:
    wb = _open("57523.xlsx")
    before = wb.to_bytes()
    wb.merged_ranges(0), wb.column_dimensions(0), wb.row_dimensions(0), wb.pane(0)
    assert wb.to_bytes() == before
    with pytest.raises(R.NotFoundError):
        wb.pane("No such sheet")
    assert wb.to_bytes() == before


def test_no_pane_is_none() -> None:
    assert _open("52348.xlsx").pane(0) is None
