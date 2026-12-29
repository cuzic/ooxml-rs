"""ADR-0039 M2 units C (theme/indexed/auto colour writes, Excel-made font fields) and V (mutable style values), #824."""

from __future__ import annotations

import io
import zipfile
from copy import copy, deepcopy
from pathlib import Path

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import Border, Font, PatternFill, Side
from ooxml_rs.openpyxl.styles._base import Color

FIX = Path(__file__).resolve().parents[3] / "reference" / "fixtures" / "xlsx"


def test_theme_indexed_auto_colours_are_written_and_read_back():
    ws = Workbook().active
    ws["A1"].font = Font(name="Arial", size=10, color=Color(theme=1, tint=0.4))
    ws["A2"].font = Font(name="Arial", size=10, color=Color(indexed=10))
    ws["A3"].font = Font(name="Arial", size=10, color=Color(auto=True))
    ws["B1"].fill = PatternFill("solid", fgColor=Color(theme=6, tint=-0.25), bgColor=Color(indexed=22))
    ws["C1"].border = Border(left=Side("thin", Color(theme=2)), right=Side("thin", Color(indexed=9)), top=Side("dashed", Color(auto=True)))
    assert ws["A1"].font.color == Color(theme=1, tint=0.4)
    assert ws["A2"].font.color == Color(indexed=10) and ws["A3"].font.color == Color(auto=True)
    assert ws["B1"].fill.fgColor == Color(theme=6, tint=-0.25) and ws["B1"].fill.bgColor == Color(indexed=22)
    b = ws["C1"].border
    assert (b.left.color, b.right.color) == (Color(theme=2), Color(indexed=9)) and b.top.style == "dashed"


def test_bad_colour_values_are_refused_before_any_write():
    ws = Workbook().active
    before = ws.parent._native.to_bytes()
    with pytest.raises(ValueError):
        Color(theme=1, tint=2)
    with pytest.raises(ValueError):
        ws["A1"].font = Font(name="Arial", size=10, color=Color(indexed=300))
    assert ws.parent._native.to_bytes() == before


def test_a_font_of_an_excel_file_is_copied_to_another_cell():
    wb = load_workbook(FIX / "poi" / "57523.xlsx")
    ws = wb["Attribute Master"]
    src = ws["B1"].font
    assert src.scheme is not None and src.family is not None and src.color.type == "theme"
    ws["A9"].font = src
    ws["B9"].fill = ws["B1"].fill
    ws["C9"].border = ws["B1"].border
    got = ws["A9"].font
    assert (got.name, got.sz, got.b, got.scheme, got.family, got.charset, got.color) == (
        src.name, src.sz, src.b, src.scheme, src.family, src.charset, src.color)
    assert ws["B9"].fill.fgColor == ws["B1"].fill.fgColor and ws["C9"].border.left == ws["B1"].border.left


def test_font_fields_of_excel_round_trip_through_a_save():
    ws = Workbook().active
    f = Font(name="Arial", size=10, family=2, scheme="minor", charset=128, vertAlign="superscript", condense=True, extend=True)
    ws["A1"].font = f
    got = ws["A1"].font
    assert (got.family, got.scheme, got.charset, got.vertAlign, got.condense, got.extend) == (2.0, "minor", 128, "superscript", True, True)


@pytest.mark.parametrize("kw", [dict(outline=True), dict(shadow=True), dict(condense=False), dict(b=False), dict(family=2.5), dict(charset=300)])
def test_remaining_font_refusals_leave_the_workbook_byte_identical(kw):
    ws = Workbook().active
    before = ws.parent._native.to_bytes()
    with pytest.raises(UnsupportedFeatureError):
        ws["A1"].font = Font(name="Arial", size=10, **kw)
    assert ws.parent._native.to_bytes() == before


def test_unattached_style_values_are_mutable_and_cell_reads_are_not():
    ft1 = Font(name="Arial", size=14)
    ft2 = copy(ft1)
    ft2.name = "Tahoma"
    ft2.bold = True
    assert (ft1.name, ft2.name, ft2.size, ft2.b, ft1.b) == ("Arial", "Tahoma", 14.0, True, False)
    ft1.size = 9
    assert ft1.sz == 9.0
    with pytest.raises(ValueError):
        ft1.underline = "wavy"
    ws = Workbook().active
    ws["A1"].font = ft2
    ft2.name = "Courier New"  # a snapshot: the cell does not follow
    assert ws["A1"].font.name == "Tahoma"
    read = ws["A1"].font
    with pytest.raises(AttributeError, match="Style objects are immutable and cannot be changed. Reassign the style with a copy"):
        read.name = "x"
    again = copy(read)
    again.name = "Courier New"
    assert again.name == "Courier New" and read.name == "Tahoma" and deepcopy(read).name == "Tahoma"


def test_nested_values_of_a_cell_read_are_frozen_and_built_ones_are_mutable():
    ws = Workbook().active
    ws["A1"].border = Border(left=Side("thin", "FF0000"))
    with pytest.raises(AttributeError, match="immutable"):
        ws["A1"].border.left.style = "thick"
    b = Border(left=Side("thin"))
    b.left.style = "thick"
    b.top = Side("hair")
    assert (b.left.style, b.top.style) == ("thick", "hair")
    p = PatternFill("solid", fgColor="FF0000")
    p.fill_type = "gray125"
    assert p.patternType == "gray125"


def _view_one(data: bytes) -> bytes:
    src = zipfile.ZipFile(io.BytesIO(data))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        for i in src.infolist():
            body = src.read(i.filename)
            if i.filename == "xl/worksheets/sheet1.xml":
                assert b'workbookViewId="0"' in body
                body = body.replace(b'workbookViewId="0"', b'workbookViewId="1"')
            z.writestr(i, body)
    return out.getvalue()


def test_unfreeze_without_a_pane_keeps_the_view_and_a_pane_still_unfreezes():
    wb = load_workbook(io.BytesIO(_view_one(Workbook()._native.to_bytes())))
    ws = wb.active
    before = wb._native.to_bytes()
    ws.freeze_panes = None
    assert wb._native.to_bytes() == before
    ws2 = Workbook().active
    ws2.freeze_panes = "B2"
    ws2.freeze_panes = None
    assert ws2.freeze_panes is None
