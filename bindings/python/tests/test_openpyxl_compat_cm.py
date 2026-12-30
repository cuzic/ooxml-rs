"""ADR-0039 M3 unit CM: ``cell.comment = Comment(...)``, ``= None``, reads, the note box size."""

from __future__ import annotations

import io
import zipfile
from pathlib import Path

import pytest

from ooxml_rs import RefusedError
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.comments import Comment
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.utils import units

FIX = Path(__file__).resolve().parents[3] / "reference" / "fixtures" / "xlsx" / "poi"


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def _part(wb, name: str) -> str:
    return zipfile.ZipFile(io.BytesIO(_bytes(wb))).read(name).decode()


def _vml(wb) -> str:
    z = zipfile.ZipFile(io.BytesIO(_bytes(wb)))
    return z.read(next(n for n in z.namelist() if n.endswith(".vml"))).decode()


def _reload(wb):
    return load_workbook(io.BytesIO(_bytes(wb)))


def test_assign_reads_back_and_writes_the_size_into_style_and_anchor():
    wb = Workbook()
    ws = wb.active
    ws["B2"].comment = Comment("hello", "Ann", 100, 300)
    c = ws["B2"].comment
    assert (c.text, c.author, c.width, c.height) == ("hello", "Ann", 300, 100)
    vml = _vml(wb)
    assert "width:300px;height:100px" in vml
    # B2 starts at column 2 + 15 px, row 0 + 10 px; the end is 315 px right and 110 px down
    assert "<x:Anchor>2, 15, 0, 10, 6, 59, 5, 10</x:Anchor>" in vml
    assert (_reload(wb).active["B2"].comment.text, _reload(wb).active["B2"].comment.author) == ("hello", "Ann")


def test_default_size_is_upstreams_144_by_79():
    wb = Workbook()
    wb.active["A1"].comment = Comment("x", "y")
    c = wb.active["A1"].comment
    assert (c.width, c.height) == (144, 79)
    assert "width:144px;height:79px" in _vml(wb)


def test_assignment_replaces_and_none_removes_and_none_on_empty_is_a_no_op():
    wb = Workbook()
    ws = wb.active
    before = _bytes(wb)
    ws["C3"].comment = None
    assert _bytes(wb) == before
    ws["A1"].comment = Comment("one", "Ann")
    ws["A1"].comment = Comment("two", "Bob", 90, 250)
    c = ws["A1"].comment
    assert (c.text, c.author, c.width, c.height) == ("two", "Bob", 250, 90)
    assert _vml(wb).count("<v:shape ") == 1
    ws["A1"].comment = None
    assert ws["A1"].comment is None


def test_a_bound_comment_is_copied_and_later_changes_do_not_reach_the_file():
    wb = Workbook()
    ws = wb.active
    c = Comment("orig", "Ann", 60, 120)
    ws["A1"].comment = c
    assert c.parent is not None
    ws["B1"].comment = c
    assert ws["B1"].comment is not c and ws["B1"].comment == c
    c.text = "changed later"
    assert ws["A1"].comment.text == "orig"
    assert _reload(wb).active["A1"].comment.text == "orig"
    ws["A1"].comment = c  # assigning again writes it
    assert ws["A1"].comment.text == "changed later"


def test_a_read_comment_is_a_snapshot():
    wb = Workbook()
    ws = wb.active
    ws["A1"].comment = Comment("t", "a")
    got = ws["A1"].comment
    got.text = "other"
    assert ws["A1"].comment.text == "t"


def test_merged_non_anchor_is_refused_and_nothing_changes():
    wb = Workbook()
    ws = wb.active
    ws.merge_cells("A1:B2")
    ws["A1"].comment = Comment("ok", "Ann")
    before = _bytes(wb)
    c = Comment("no", "Ann")
    with pytest.raises(RefusedError):
        ws["B2"].comment = c
    assert _bytes(wb) == before
    assert c.parent is None  # a refusal leaves the Comment unbound
    ws["A1"].comment = Comment("again", "Ann")  # the session stays usable


@pytest.mark.parametrize("make", [
    lambda: Comment("t", "a", 79, 0),
    lambda: Comment("t", "a", 100_001, 144),
])
def test_a_size_the_native_refuses_changes_nothing(make):
    wb = Workbook()
    wb.active["A1"].comment = Comment("keep", "Ann")
    before = _bytes(wb)
    with pytest.raises(Exception) as e:
        wb.active["A1"].comment = make()
    assert type(e.value).__name__ == "InvalidInputError"
    assert _bytes(wb) == before


@pytest.mark.parametrize("make", [
    lambda: Comment(5, "a"),
    lambda: Comment("t", None),
    lambda: Comment("t", "a", 79.5, 144),
    lambda: Comment("t", "a", -1, 144),
    lambda: Comment("t", "a", True, 144),
    lambda: "not a comment",
])
def test_values_the_layer_cannot_write_raise_unsupported_and_change_nothing(make):
    wb = Workbook()
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        wb.active["A1"].comment = make()
    assert _bytes(wb) == before


def test_a_threaded_comment_reads_its_fallback_note_and_refuses_writes():
    wb = load_workbook(FIX / "64759.xlsx")
    ws = wb.worksheets[0]
    c = ws["C2"].comment
    assert c.author.startswith("tc=") and "[Threaded comment]" in c.text and "testing" in c.text
    before = _bytes(wb)
    with pytest.raises(RefusedError):
        ws["C2"].comment = Comment("x", "y")
    with pytest.raises(RefusedError):
        ws["C2"].comment = None
    assert _bytes(wb) == before
    ws["B3"].comment = None  # a plain note of the same sheet goes
    assert ws["B3"].comment is None and ws["C2"].comment is not None


def test_a_loaded_note_reads_its_declared_size_and_other_parts_stay_identical():
    wb = load_workbook(FIX / "51850.xlsx")
    plain, noted = wb["comments"], wb["more comments"]  # the notes are on the second sheet
    c = noted["B1"].comment
    assert (c.text, c.author) == ("Bob's my best friend", "PSQ Facility")
    assert (c.width, c.height) == (144, 19)  # 108pt by 14.25pt
    z = zipfile.ZipFile(FIX / "51850.xlsx")
    plain["Z9"].comment = Comment("new", "Ann")
    out = zipfile.ZipFile(io.BytesIO(_bytes(wb)))
    for part in ("xl/worksheets/sheet2.xml", "xl/comments1.xml", "xl/drawings/vmlDrawing1.vml"):
        assert out.read(part) == z.read(part), part
    assert plain["Z9"].comment.text == "new" and noted["B1"].comment.text == "Bob's my best friend"


def test_units_helpers_of_the_page():
    assert units.points_to_pixels(300) == 400
    assert units.pixels_to_points(96) == 72


def test_none_on_a_merged_non_anchor_cell_with_a_loaded_note_is_refused():
    wb = load_workbook(FIX / "51850.xlsx")
    ws = wb["more comments"]
    ws.merge_cells("A1:C1")  # B1 holds a note from the file
    before = _bytes(wb)
    with pytest.raises(RefusedError):
        ws["B1"].comment = None
    assert _bytes(wb) == before
    assert ws["B1"].comment.text == "Bob's my best friend"
    ws["C1"].comment = None  # nothing there: a no-op
    assert _bytes(wb) == before
