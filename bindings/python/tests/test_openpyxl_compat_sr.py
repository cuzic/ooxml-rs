"""ADR-0039 M2 unit S-R: cell.font / fill / border / alignment reads (G-R1), colours with theme/indexed/auto."""

from __future__ import annotations

import io
import re
import warnings
import zipfile
from copy import copy
from pathlib import Path

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import Alignment, Border, Font, PatternFill, Side
from ooxml_rs.openpyxl.styles._base import Color

FIX = Path(__file__).resolve().parents[3] / "reference" / "fixtures" / "xlsx"


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def _styles_patched(wb, old, new):
    """The workbook with `old` replaced by `new` in xl/styles.xml (a style the layer cannot write itself)."""
    src = zipfile.ZipFile(io.BytesIO(_bytes(wb)))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        for i in src.infolist():
            data = src.read(i.filename)
            if i.filename == "xl/styles.xml":
                text = data.decode()
                assert old in text
                data = text.replace(old, new, 1).encode()
            z.writestr(i, data)
    out.seek(0)
    return load_workbook(out)


def _written():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "x"
    ws["A1"].font = Font(name="Arial", size=12, bold=True, italic=True, underline="double", color="FF0000")
    ws["A1"].fill = PatternFill("solid", fgColor="FFFF00", bgColor="0000FF")
    ws["A1"].border = Border(left=Side("thin", "00FF00"), bottom=Side("double", "FF0000"), diagonal=Side("hair"), diagonalUp=True)
    ws["A1"].alignment = Alignment(horizontal="center", vertical="top", wrap_text=True, indent=2, text_rotation=45)
    return wb


def test_reads_of_each_group():
    ws = _written().active
    f = ws["A1"].font
    assert (f.name, f.sz, f.b, f.i, f.u, f.strike, f.family, f.scheme) == ("Arial", 12.0, True, True, "double", None, None, None)
    assert f.color == Color("FF0000") and f.color.rgb == "00FF0000" and f.color.type == "rgb" and f.color.tint == 0.0
    p = ws["A1"].fill
    assert isinstance(p, PatternFill) and p.patternType == "solid" and p.fgColor.rgb == "00FFFF00" and p.bgColor.rgb == "000000FF"
    b = ws["A1"].border
    assert b.left.style == "thin" and b.left.color.rgb == "0000FF00" and b.bottom.style == "double"
    assert b.right.style is None and b.right.color is None and b.diagonalUp is True and b.diagonalDown is False
    a = ws["A1"].alignment
    assert (a.horizontal, a.vertical, a.wrapText, a.indent, a.textRotation, a.shrinkToFit) == ("center", "top", True, 2, 45, None)
    with pytest.raises(AttributeError):
        f.name = "x"


def test_default_style_of_stored_and_missing_cells():
    ws = Workbook().active
    ws["A1"] = "x"
    for ref in ("A1", "Z9"):
        f = ws[ref].font
        assert (f.name, f.sz, f.family, f.scheme, f.b, f.i) == ("Calibri", 11.0, 2.0, "minor", False, False)
        assert f.color.type == "theme" and f.color.theme == 1 and f.color.tint == 0.0
        assert ws[ref].fill.patternType is None and ws[ref].border.left.style is None and ws[ref].alignment.horizontal is None


def test_theme_colour_and_named_style_cell_from_fixture():
    wb = load_workbook(FIX / "poi" / "57523.xlsx")
    c = wb["Node Master"]["A2"]  # xfId 59: under a named cell style, read as written in cellXfs
    assert (c.font.name, c.font.sz, c.font.b, c.font.color.type, c.alignment.horizontal) == ("Calibri", 10.0, False, "theme", "center")
    c = wb["Attribute Master"]["B1"]
    assert c.fill.patternType == "solid" and c.font.b is True and c.font.color.type == "theme"
    col = c.font.color
    assert isinstance(col.theme, int) and col.tint == 0.0 and col.value == col.theme == col.index
    with pytest.raises(UnsupportedFeatureError):
        col.rgb  # upstream returns a descriptor object, not a plain value


def test_indexed_and_auto_colours():
    c = load_workbook(FIX / "poi" / "51850.xlsx")["comments"]["A1"].font.color
    assert (c.type, c.indexed) == ("indexed", 64) and c == Color(indexed=64)
    for attr in ("rgb", "theme", "auto"):
        with pytest.raises(UnsupportedFeatureError):
            getattr(c, attr)
    wb = Workbook()
    wb.active["A1"] = "x"
    c = _styles_patched(wb, '<color theme="1"/>', '<color auto="1"/>').active["A1"].font.color
    assert (c.type, c.auto) == ("auto", True)


def test_not_expressible_group_refuses_at_the_read():
    wb = load_workbook(FIX / "poi-phase2" / "47889.xlsx")  # an empty styleSheet: no cellXfs entry to read
    before = _bytes(wb)
    for group in ("font", "fill", "border", "alignment"):
        with pytest.raises(UnsupportedFeatureError):
            getattr(wb.active["A1"], group)
    assert _bytes(wb) == before


def test_gradient_fill_refused():
    wb = Workbook()
    wb.active["A1"].fill = PatternFill("solid", fgColor="FFFF00")
    wb = _styles_patched(wb, '<patternFill patternType="solid"><fgColor rgb="00FFFF00"/><bgColor indexed="64"/></patternFill>',
                         '<gradientFill degree="90"><stop position="0"><color rgb="FF000000"/></stop><stop position="1"><color rgb="FFFFFFFF"/></stop></gradientFill>')
    with pytest.raises(UnsupportedFeatureError, match="GradientFill"):
        wb.active["A1"].fill


def test_values_go_back_in_and_copy():
    wb = _written()
    ws = wb.active
    for g in ("font", "fill", "border", "alignment"):
        setattr(ws["B1"], g, getattr(ws["A1"], g))  # a read value assigned as it is
        setattr(ws["C1"], g, copy(getattr(ws["A1"], g)))
    for ref in ("B1", "C1"):
        assert repr(ws[ref].font) == repr(ws["A1"].font)
        assert repr(ws[ref].fill) == repr(ws["A1"].fill) and repr(ws[ref].border) == repr(ws["A1"].border)
        assert repr(ws[ref].alignment) == repr(ws["A1"].alignment)
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", DeprecationWarning)
        ws["D1"].font = ws["A1"].font.copy(name="Courier New", size=8)
    f = ws["D1"].font
    assert (f.name, f.sz, f.b, f.color.rgb) == ("Courier New", 8.0, True, "00FF0000")
    assert ws["A1"].font.name == "Arial"
    with pytest.warns(DeprecationWarning):
        ws["A1"].alignment.copy(horizontal="left")


def test_theme_and_indexed_colours_are_refused_on_write_before_any_change():
    wb = load_workbook(FIX / "poi" / "57523.xlsx")
    ws = wb["Attribute Master"]
    theme = ws["B1"].font.color
    ws["Z50"].font = Font(name="Arial", size=9, color="FF0000")  # a changed workbook: the refusals leave it as it is
    before = _bytes(wb)
    for group, bad in (("font", Font(name="Calibri", size=11, color=theme)),
                       ("fill", PatternFill("solid", fgColor=theme)),
                       ("border", Border(left=Side("thin", theme)))):
        with pytest.raises(UnsupportedFeatureError, match="theme colour"):
            setattr(ws["A9"], group, bad)
        assert _bytes(wb) == before
    with pytest.raises(UnsupportedFeatureError):
        ws["A9"].font = ws["B1"].font  # scheme, family and a theme colour: nothing is written
    assert _bytes(wb) == before


def test_read_values_are_consistent_after_a_write_and_in_read_only():
    wb = load_workbook(FIX / "poi" / "57523.xlsx", read_only=True)
    assert wb.worksheets[0]["A2"].font.name == "Calibri"
    ws = Workbook().active
    ws["A1"].font = Font(name="Arial", size=10)
    assert ws["A1"].font.name == "Arial"
    ws["A1"].font = Font(name="Courier New", size=10)
    assert ws["A1"].font.name == "Courier New"


def test_solid_fill_background_round_trips():
    ws = Workbook().active
    ws["A1"].fill = PatternFill("solid", fgColor="FFFF00")
    assert ws["A1"].fill.bgColor.type == "indexed"  # the native writes Excel's own bgColor indexed=64
    ws["B1"].fill = ws["A1"].fill
    assert ws["B1"].fill.fgColor.rgb == "00FFFF00"


def test_color_value():
    assert Color(theme=1, tint=0.5) != Color(theme=1) and Color("FF0000") == Color("00FF0000")
    assert Color(theme=2).value == 2 and Color(auto=True).type == "auto"
    with pytest.raises(ValueError):
        Color("zz")
    with pytest.raises(UnsupportedFeatureError):
        Color("FF0000").other
    with pytest.raises(AttributeError):
        Color("FF0000").rgb = "00"
