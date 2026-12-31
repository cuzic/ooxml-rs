"""ADR-0039 unit C2: fill, border, alignment assignment (number_format is covered by corpus c27/c44)."""

from __future__ import annotations

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import Alignment, Border, Font, PatternFill, Side


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def _style(wb, group):
    return wb._native.cell_styles("Sheet", ((1, 1), (1, 1)))[0][0][group]


def _wb():
    wb = Workbook()
    wb.active["A1"] = "x"
    return wb


def test_fill_assignment_and_replacement():
    wb = _wb()
    ws = wb.active
    ws["A1"].fill = PatternFill("solid", fgColor="FFFF00", end_color="0000FF")
    f = _style(wb, "fill")
    assert f["type"] == "pattern" and f["pattern"] == "solid"
    assert f["fg"] == {"rgb": "00FFFF00"} and f["bg"] == {"rgb": "000000FF"}  # upstream: 6 digits get alpha 00
    ws["A1"].fill = PatternFill()
    assert _style(wb, "fill")["type"] == "none"


def test_border_assignment_and_replacement():
    wb = _wb()
    ws = wb.active
    ws["A1"].border = Border(left=Side("thin"), bottom=Side(border_style="double", color="FF0000"), diagonalUp=True, diagonal=Side("hair"))
    b = _style(wb, "border")
    assert b["left"]["style"] == "thin" and b["bottom"] == {"style": "double", "color": {"rgb": "00FF0000"}}
    assert b["diagonal_up"] is True and b["diagonal"]["style"] == "hair"
    ws["A1"].border = Border(right=Side("medium"))
    b = _style(wb, "border")
    assert b["left"] is None and b["right"]["style"] == "medium" and not b["diagonal_up"]


def test_alignment_assignment_and_replacement():
    wb = _wb()
    ws = wb.active
    ws["A1"].alignment = Alignment(horizontal="center", wrap_text=True, indent=2, text_rotation=45)
    a = _style(wb, "alignment")
    assert (a["horizontal"], a["wrap_text"], a["indent"], a["text_rotation"]) == ("center", True, 2, 45)
    ws["A1"].alignment = Alignment(vertical="top", wrap_text=False)
    a = _style(wb, "alignment")
    assert a["vertical"] == "top" and a["horizontal"] is None and not a["wrap_text"]


@pytest.mark.parametrize("attr,value", [
    ("fill", PatternFill(fgColor="FF0000")),  # colour without a pattern
    ("border", Border(vertical=Side("thin"))),
    ("border", Border(horizontal=Side("thin"))),
    ("border", Border(start=Side("thin"))),
    ("border", Border(end=Side("thin"))),
    ("border", Border(outline=False)),
    ("border", Border(left=Side(color="FF0000"))),  # colour without a style
    ("alignment", Alignment(relativeIndent=1)),
    ("alignment", Alignment(justifyLastLine=True)),
    ("alignment", Alignment(readingOrder=1)),
])
def test_unrepresentable_refused_unchanged(attr, value):
    wb = _wb()
    ws = wb.active
    ws["A1"].fill = PatternFill("solid", fgColor="FFFF00")
    ws["A1"].border = Border(left=Side("thin"))
    ws["A1"].alignment = Alignment(horizontal="left")
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        setattr(ws["A1"], attr, value)
    assert _bytes(wb) == before


@pytest.mark.parametrize("attr", ["fill", "border", "alignment"])
def test_wrong_type_and_read_only(attr):
    wb = _wb()
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        setattr(wb.active["A1"], attr, "x")
    assert _bytes(wb) == before


def test_read_only_refused():
    from pathlib import Path
    fix = Path(__file__).resolve().parents[3] / "reference" / "fixtures" / "xlsx" / "poi" / "70005-countifs.xlsx"
    ro = load_workbook(fix, read_only=True)
    before = _bytes(ro)
    for attr, v in (("fill", PatternFill("solid")), ("border", Border()), ("alignment", Alignment())):
        with pytest.raises(AttributeError):
            setattr(ro.worksheets[0]["A1"], attr, v)
    assert _bytes(ro) == before


def test_values_validate_and_are_immutable():
    for bad in (lambda: PatternFill("wavy"), lambda: PatternFill("solid", fgColor="zz"), lambda: Side("wavy"),
                lambda: Alignment(horizontal="mid"), lambda: Alignment(vertical="mid"), lambda: Alignment(indent=256),
                lambda: Alignment(text_rotation=181)):
        with pytest.raises(ValueError):
            bad()
    with pytest.raises(TypeError):
        Border(left="thin")
    p = PatternFill(fill_type="solid", start_color="FF0000")
    assert p.patternType == "solid" and p.fgColor.rgb == "00FF0000" and p.fill_type == "solid" and PatternFill("none").patternType is None
    assert Side(border_style="thin").style == "thin"
    assert Alignment(wrap_text=True).wrapText is True and Alignment().indent == 0
    for v in (p, Side(), Border(), Alignment()):
        with pytest.raises(UnsupportedFeatureError):  # M2 V: values are mutable, but only in their own fields
            v.foo = 1


def test_color_objects_refused_at_construction():
    for make in (lambda: PatternFill("solid", fgColor=object()), lambda: Side("thin", color=object())):
        with pytest.raises(UnsupportedFeatureError):
            make()


def test_font_numeric_string_size():
    assert Font(sz="11").sz == 11.0
    with pytest.raises(ValueError):
        Font(sz="big")
