"""ADR-0039 unit C3: merges, column widths, row heights, freeze panes, and the Alignment float fix (C2 n1)."""

from __future__ import annotations

import io
import zipfile

import pytest

from ooxml_rs import RefusedError
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import Alignment


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def _reload(wb):
    return load_workbook(io.BytesIO(_bytes(wb)))


def _with_first_view(wb, view_id):
    """The workbook with its first sheetView on workbookViewId `view_id` (upstream writes the first view)."""
    src = zipfile.ZipFile(io.BytesIO(_bytes(wb)))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        for i in src.infolist():
            data = src.read(i.filename)
            if i.filename == "xl/worksheets/sheet1.xml":
                text = data.decode()
                assert 'workbookViewId="0"' in text
                data = text.replace('workbookViewId="0"', f'workbookViewId="{view_id}"').encode()
            z.writestr(i, data)
    out.seek(0)
    return load_workbook(out)


# ---- merges
def test_merge_clears_covered_values_and_lists_ranges():
    wb = Workbook()
    ws = wb.active
    ws["A1"], ws["B1"], ws["C1"] = "keep", "gone", "gone"
    ws.merge_cells("A1:C1")
    assert ws["A1"].value == "keep" and ws["B1"].value is None
    (r,) = ws.merged_cells.ranges
    assert (r.coord, r.bounds, str(r)) == ("A1:C1", (1, 1, 3, 1), "A1:C1")
    assert str(ws.merged_cells) == "A1:C1" and len(ws.merged_cells) == 1
    assert _reload(wb).active.merged_cells.ranges == {r}


def test_merge_numeric_arguments_and_max_row():
    wb = Workbook()
    ws = wb.active
    ws.merge_cells(start_row=3, start_column=2, end_row=5, end_column=4)
    assert [str(r) for r in ws.merged_cells.ranges] == ["B3:D5"]
    assert ws.max_row == 5 and ws.max_column == 4


def test_merge_records_top_left_as_touched():
    wb = Workbook()
    ws = wb.active
    ws.merge_cells("B2:C3")
    ws.unmerge_cells("B2:C3")
    assert (ws.max_row, ws.max_column) == (2, 2)  # the top-left stays held, as upstream's


def test_unmerge_and_not_merged():
    wb = Workbook()
    ws = wb.active
    ws.merge_cells("A1:B2")
    before = _bytes(wb)
    with pytest.raises(ValueError, match="A1:C2 is not merged"):
        ws.unmerge_cells("A1:C2")
    assert _bytes(wb) == before
    ws.unmerge_cells(start_row=1, start_column=1, end_row=2, end_column=2)
    assert not ws.merged_cells.ranges


def test_overlapping_merge_refused_unchanged():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    ws["B1"] = 2
    ws.merge_cells("A1:A3")
    before = _bytes(wb)
    with pytest.raises(RefusedError):
        ws.merge_cells("A2:B2")
    assert _bytes(wb) == before
    assert ws["B1"].value == 2


def test_merged_cells_snapshot_is_not_mutable():
    wb = Workbook()
    ws = wb.active
    ws.merge_cells("A1:B1")
    before = _bytes(wb)
    for bad in (lambda: ws.merged_cells.add("C1:D1"), lambda: ws.merged_cells.remove("A1:B1"),
                lambda: setattr(next(iter(ws.merged_cells.ranges)), "min_col", 2)):
        with pytest.raises(UnsupportedFeatureError):
            bad()
    assert _bytes(wb) == before


def test_merged_cells_contains():  # pr821 m1: upstream's idiom `coordinate in ws.merged_cells`
    ws = Workbook().active
    ws.merge_cells("B2:C3")
    assert "B2" in ws.merged_cells and "C3" in ws.merged_cells and "B2:C3" in ws.merged_cells
    assert "A1" not in ws.merged_cells and "D3" not in ws.merged_cells and "B2:D3" not in ws.merged_cells


def test_merge_read_only_and_prefetch():
    wb = Workbook()
    ws = wb.active
    ws["A1"], ws["B1"] = 1, 2
    assert ws["B1"].value == 2  # prefetched
    ws.merge_cells("A1:B1")
    assert ws["B1"].value is None  # the merge dropped the prefetch


# ---- dimensions
def test_column_width_hidden_roundtrip():
    wb = Workbook()
    ws = wb.active
    cd = ws.column_dimensions
    assert cd["A"].width == 13 and cd["A"].hidden is False and "A" not in cd  # a default entry, nothing stored
    cd["A"].width = 20
    cd["B"].hidden = True
    cd["C"].width = "7.5"
    assert (cd["A"].width, cd["B"].hidden, cd["C"].width) == (20.0, True, 7.5)
    assert sorted(cd) == ["A", "B", "C"] and "A" in cd
    ws2 = _reload(wb).active
    assert ws2.column_dimensions["A"].width == 20.0 and ws2.column_dimensions["B"].hidden is True


def test_column_range_keyed_by_first_letter():
    wb = Workbook()
    ws = wb.active
    n = wb._native
    n.set_column_width("Sheet", "C", "E", 30.0)
    cd = ws.column_dimensions
    assert list(cd) == ["C"] and (cd["C"].min, cd["C"].max, cd["C"].width) == (3, 5, 30.0)
    assert cd["D"].width == 13 and cd["D"].min is None  # inside the range: a fresh default entry
    cd["C"].width = 8  # the whole stored range
    assert n.column_dimensions("Sheet") == [{"min": 3, "max": 5, "width": 8.0, "hidden": False, "custom_width": True}]
    cd["C"].hidden = True
    assert all(d["hidden"] for d in n.column_dimensions("Sheet")) and len(n.column_dimensions("Sheet")) == 1


def test_row_height_hidden_roundtrip():
    wb = Workbook()
    ws = wb.active
    rd = ws.row_dimensions
    assert rd[3].height is None and rd[3].hidden is False and 3 not in rd
    rd[3].height = 30
    rd[4].hidden = True
    assert (rd[3].height, rd[4].hidden, sorted(rd)) == (30.0, True, [3, 4])
    ws2 = _reload(wb).active
    assert ws2.row_dimensions[3].height == 30.0 and ws2.row_dimensions[4].hidden is True
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        rd[3].height = None  # a stored height cannot be cleared
    assert _bytes(wb) == before
    rd[9].height = None  # nothing stored: nothing to do, as upstream
    assert _bytes(wb) == before


@pytest.mark.parametrize("make", [
    lambda ws: setattr(ws.column_dimensions["A"], "outline_level", 1),
    lambda ws: setattr(ws.column_dimensions["A"], "outlineLevel", 1),
    lambda ws: ws.column_dimensions["A"].outline_level,
    lambda ws: ws.column_dimensions["A"].bestFit,
    lambda ws: setattr(ws.column_dimensions["A"], "collapsed", True),
    lambda ws: ws.column_dimensions.group("A", "C"),
    lambda ws: ws.column_dimensions.__setitem__("A", None),
    lambda ws: setattr(ws.row_dimensions[1], "outline_level", 1),
    lambda ws: ws.row_dimensions[1].outlineLevel,
    lambda ws: setattr(ws.row_dimensions[1], "collapsed", True),
    lambda ws: ws.row_dimensions.group(1, 3),
])
def test_dimension_other_fields_refused_unchanged(make):
    wb = Workbook()
    ws = wb.active
    ws.column_dimensions["A"].width = 9
    ws.row_dimensions[1].height = 9
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        make(ws)
    assert _bytes(wb) == before


def test_dimension_bad_values_unchanged():
    wb = Workbook()
    ws = wb.active
    before = _bytes(wb)
    with pytest.raises(TypeError):
        ws.column_dimensions["A"].width = "wide"
    with pytest.raises(TypeError):
        ws.column_dimensions["A"].width = None
    with pytest.raises(Exception):
        ws.column_dimensions["A"].width = 300  # beyond 255
    with pytest.raises(Exception):
        ws.row_dimensions[1].height = 500  # beyond 409
    with pytest.raises(TypeError):
        ws.row_dimensions[0]
    with pytest.raises(ValueError):
        ws.column_dimensions["!"]
    assert _bytes(wb) == before


# ---- freeze panes
def test_freeze_panes_roundtrip():
    wb = Workbook()
    ws = wb.active
    assert ws.freeze_panes is None
    ws.freeze_panes = "B2"
    assert ws.freeze_panes == "B2" and wb._native.pane("Sheet")["state"] == "frozen"
    assert _reload(wb).active.freeze_panes == "B2"
    ws.freeze_panes = ws["C1"]
    assert ws.freeze_panes == "C1" and wb._native.pane("Sheet")["frozen_rows"] == 0
    ws.freeze_panes = "A3"
    assert ws.freeze_panes == "A3"
    ws.freeze_panes = "A1"
    assert ws.freeze_panes is None and wb._native.pane("Sheet") is None
    ws.freeze_panes = "B2"
    ws.freeze_panes = None
    assert ws.freeze_panes is None


def test_freeze_panes_bad_value_unchanged():
    wb = Workbook()
    ws = wb.active
    ws.freeze_panes = "B2"
    before = _bytes(wb)
    with pytest.raises(ValueError):
        ws.freeze_panes = "not a cell"
    assert _bytes(wb) == before and ws.freeze_panes == "B2"


@pytest.mark.parametrize("view_id", [1, 3])
def test_freeze_first_view_not_zero_refused_unchanged(view_id):
    ws = _with_first_view(Workbook(), view_id).active
    wb = ws._wb
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError, match="first sheetView"):
        ws.freeze_panes = "B2"
    assert _bytes(wb) == before
    for value in (None, "A1"):  # #824: no pane, nothing to unfreeze, nothing written
        ws.freeze_panes = value
        assert _bytes(wb) == before


def test_freeze_first_view_zero_is_written():
    wb = _with_first_view(Workbook(), 0)
    wb.active.freeze_panes = "B2"
    assert wb.active.freeze_panes == "B2"


def test_read_only_refused():
    wb = Workbook()
    ro = load_workbook(io.BytesIO(_bytes(wb)), read_only=True)
    before = _bytes(ro)
    ws = ro.worksheets[0]
    for bad in (lambda: ws.merge_cells("A1:B1"), lambda: setattr(ws, "freeze_panes", "B2"),
                lambda: setattr(ws.column_dimensions["A"], "width", 5), lambda: setattr(ws.row_dimensions[1], "height", 5)):
        with pytest.raises(AttributeError):
            bad()
    assert _bytes(ro) == before


# ---- C2 n1: Alignment floats
def test_alignment_float_fields():
    assert Alignment(indent=2.0).indent == 2 and Alignment(text_rotation=45.9).textRotation == 45  # upstream int()s the rotation
    for kw in ({"indent": 1.5}, {"relativeIndent": 0.5}, {"readingOrder": 0.5}):
        a = Alignment(**kw)  # upstream accepts them; the native cannot write them
        wb = Workbook()
        wb.active["A1"] = "x"
        before = _bytes(wb)
        with pytest.raises(UnsupportedFeatureError, match="non-integer"):
            wb.active["A1"].alignment = a
        assert _bytes(wb) == before
    with pytest.raises(ValueError):
        Alignment(indent=256.5)
