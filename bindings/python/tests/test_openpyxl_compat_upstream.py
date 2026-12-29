"""ADR-0039 section 9: fixes found by the vendored upstream corpus (corpus/upstream/)."""

from __future__ import annotations

import pytest

from ooxml_rs.openpyxl import Workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError


@pytest.mark.parametrize("index", [-1, -2, -3, -4, -9, 0, 1, 2])
def test_create_sheet_index_is_list_insert(index):
    # upstream: self._sheets.insert(index, ws); a negative index counts from the end (tutorial u01)
    wb = Workbook()
    wb.create_sheet("B")
    wb.create_sheet("C")
    expect = ["Sheet", "B", "C"]
    expect.insert(index, "N")
    wb.create_sheet("N", index)
    assert wb.sheetnames == expect


def test_create_sheet_rejected_name_changes_nothing():
    # Err => byte-identical: the negative-index path adds no refusal, a bad title still raises first
    wb = Workbook()
    before = wb._native.to_bytes()
    with pytest.raises(ValueError):
        wb.create_sheet("a/b", -1)
    assert wb._native.to_bytes() == before


def test_colour_reads_are_color_values():
    # upstream's Font(color="00FF00").color.rgb == "0000FF00" (styles u13); reads give a read-only Color
    from ooxml_rs.openpyxl.styles import Fill, Font, PatternFill, Side

    c = Font(color="00FF00").color
    assert c.rgb == "0000FF00" and c.type == "rgb" and c.tint == 0.0
    assert Font(color="80112233").color.rgb == "80112233" and Font().color is None
    f = PatternFill("solid", start_color="FF0000", end_color="0000FF")
    assert f.fgColor.rgb == f.start_color.rgb == "00FF0000" and f.end_color.rgb == "000000FF"
    assert PatternFill().fgColor.rgb == "00000000" and issubclass(PatternFill, Fill)
    assert Side("thin", "FF0000").color.rgb == "00FF0000" and Side().color is None
    assert c == Font(color="0000FF00").color and c != "0000FF00" and c != f.fgColor
    for name in ("theme", "indexed", "auto", "foo"):
        with pytest.raises(UnsupportedFeatureError):
            getattr(c, name)
    with pytest.raises(AttributeError):
        c.rgb = "x"


def test_read_colour_can_be_passed_on():
    # pr829 M1: before colour reads became Color values, Font(color=cell.font.color) worked; it still must
    from ooxml_rs.openpyxl.styles import Font, PatternFill, Side

    ws = Workbook().active
    ws["A1"] = 1
    ws["A1"].font = Font(color="FF0000")
    ws["A1"].fill = PatternFill("solid", fgColor="00FF00")
    ws["B1"] = 2
    ws["B1"].font = Font(color=ws["A1"].font.color)
    ws["B1"].fill = PatternFill("solid", fgColor=ws["A1"].fill.fgColor)
    assert ws["B1"].font.color.rgb == "00FF0000" and ws["B1"].fill.fgColor.rgb == "0000FF00"
    assert Side("thin", color=Side("thin", "0000FF").color).color.rgb == "000000FF"
