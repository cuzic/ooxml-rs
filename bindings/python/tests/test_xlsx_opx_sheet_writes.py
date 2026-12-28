"""ADR-0039 G-W1..G-W4: style, merge, dimension and pane writes."""

from __future__ import annotations

import io
import zipfile

import pytest

import ooxml_rs as R


def _part(blob: bytes, name: str) -> str:
    with zipfile.ZipFile(io.BytesIO(blob)) as z:
        return z.read(name).decode()


def _sheet(wb) -> str:
    return _part(wb.to_bytes(), "xl/worksheets/sheet1.xml")


def test_styles_reach_the_xml():
    wb = R.Workbook.new()
    wb.set_font("Sheet1", "A1:B2", name="Arial", size=12, bold=True, color="FF0000")
    wb.set_fill("Sheet1", [(1, 1), "B2"], pattern="solid", fg="00FF00")
    wb.set_border("Sheet1", "A1", left="thin", bottom=("medium", "0000FF"))
    wb.set_number_format("Sheet1", "A1:A2", "0.000")
    styles = _part(wb.to_bytes(), "xl/styles.xml")
    for needle in ("Arial", "FFFF0000", "FF00FF00", 'style="thin"', 'style="medium"', "0.000"):
        assert needle in styles, needle
    assert '<c r="B2" s="' in _sheet(wb)


def test_merge_and_freeze():
    wb = R.Workbook.new()
    wb.write_cells("Sheet1", [("A1", 1), ("B1", 2)])
    wb.merge_cells("Sheet1", "A1:C1")
    xml = _sheet(wb)
    assert '<mergeCell ref="A1:C1"' in xml and "<v>2</v>" not in xml
    with pytest.raises(Exception):
        wb.merge_cells("Sheet1", "B1:D1")
    wb.unmerge_cells("Sheet1", "A1:C1")
    assert "<mergeCell " not in _sheet(wb)
    wb.freeze_panes("Sheet1", 2, 1)
    xml = _sheet(wb)
    assert 'state="frozen"' in xml and 'topLeftCell="B3"' in xml
    wb.unfreeze_panes("Sheet1")
    assert "<pane " not in _sheet(wb)


def test_dimensions():
    wb = R.Workbook.new()
    wb.set_column_width("Sheet1", "B", 3, 20)
    wb.set_column_hidden(0, "E", "E", True)
    wb.set_row_height("Sheet1", 3, 30)
    wb.set_row_hidden("Sheet1", 4, True)
    xml = _sheet(wb)
    assert 'min="2" max="3" width="20"' in xml
    assert 'min="5" max="5"' in xml and 'hidden="1"' in xml
    assert 'ht="30"' in xml and '<row r="4" hidden="1"' in xml


def test_refusals_leave_the_bytes_alone():
    wb = R.Workbook.new()
    wb.merge_cells("Sheet1", "A2:C3")
    before = wb.to_bytes()
    calls = [
        lambda: wb.set_column_width("Sheet1", "A", "A", 300),
        lambda: wb.set_row_height("Sheet1", 1, 500),
        lambda: wb.set_row_hidden("Sheet1", 2_000_000, True),
        lambda: wb.merge_cells("Sheet1", "B2:D4"),
        lambda: wb.unmerge_cells("Sheet1", "H1:I1"),
        lambda: wb.freeze_panes("Sheet1", 0, 0),
        lambda: wb.set_column_width("Nope", "A", "A", 5),
        lambda: wb.set_font("Sheet1", [(1, 1), (2_000_000, 1)], name="Arial", size=11),
        lambda: wb.set_number_format("Sheet1", [(1, 1), (2_000_000, 1)], "0.0"),
    ]
    for call in calls:
        with pytest.raises(Exception):
            call()
        assert wb.to_bytes() == before


def test_argument_errors():
    wb = R.Workbook.new()
    with pytest.raises(TypeError):
        wb.set_font("Sheet1", "A1", size=11)  # name is required
    with pytest.raises(TypeError):
        wb.set_fill("Sheet1", "A1", bogus=1)
    with pytest.raises(ValueError):
        wb.set_fill("Sheet1", "A1", fg="red")


def test_refusal_inside_rust_after_uncommitted_ops():
    def prep(wb):
        wb.write_cells("Sheet1", [("A1", 1)])
        wb.insert_rows("Sheet1", 6)
        wb.merge_cells("Sheet1", "C1:D1")

    wb, clean = R.Workbook.new(), R.Workbook.new()
    prep(wb)
    prep(clean)
    with pytest.raises(Exception):
        wb.set_border("Sheet1", "A1:B2", left="bogus")  # the style is refused by the Journal
    assert wb.to_bytes() == clean.to_bytes()


def test_a_huge_range_is_refused_before_allocation():
    wb = R.Workbook.new()
    before = wb.to_bytes()
    with pytest.raises(Exception, match="exceeding the limit"):
        wb.set_number_format("Sheet1", "A1:XFD1048576", "0.0")
    assert wb.to_bytes() == before
