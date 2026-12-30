"""ADR-0039 M2 unit N: NamedStyle, wb.add_named_style, cell.style (by object and by name), built-in names."""

from __future__ import annotations

import io
import zipfile
from pathlib import Path

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import Alignment, Border, Font, NamedStyle, PatternFill, Protection, Side

FIX = Path(__file__).resolve().parents[3] / "reference" / "fixtures" / "xlsx" / "poi" / "57523.xlsx"


def _styles(wb) -> str:
    return zipfile.ZipFile(io.BytesIO(wb._native.to_bytes())).read("xl/styles.xml").decode()


def _full():
    side = Side(style="thin", color="FF336699")
    return NamedStyle(name="report", font=Font(bold=True, size=14), fill=PatternFill("solid", fgColor="FFEEEEEE"),
                      border=Border(left=side, right=side, top=side, bottom=side),
                      alignment=Alignment(horizontal="center"), number_format="0.00", protection=Protection(locked=False))


def test_add_apply_by_object_and_by_name_and_read_back():
    wb = Workbook()
    ws = wb.active
    assert wb.named_styles == ["Normal"]
    ns = _full()
    wb.add_named_style(ns)
    assert wb.named_styles == ["Normal", "report"]
    ws["A1"].style = ns
    ws["B1"].style = "report"
    assert (ws["A1"].style, ws["B1"].style, ws["C1"].style) == ("report", "report", "Normal")
    assert ws["A1"].font.b and ws["A1"].number_format == "0.00" and ws["A1"].protection.locked is False
    wb2 = load_workbook(io.BytesIO(wb._native.to_bytes()))
    assert wb2.named_styles == ["Normal", "report"] and wb2.active["B1"].style == "report"


def test_a_style_assigned_by_object_is_added_on_the_way():
    wb = Workbook()
    ws = wb.active
    ws["A1"].style = _full()
    assert wb.named_styles == ["Normal", "report"] and ws["A1"].style == "report"


def test_builtin_names_are_added_on_first_use():
    wb = Workbook()
    ws = wb.active
    for ref, name in (("A1", "Good"), ("A2", "Percent"), ("A3", "Title")):
        ws[ref].style = name
        assert ws[ref].style == name
    ws["A4"].style = "Good"  # already there: not added twice
    assert wb.named_styles == ["Normal", "Good", "Percent", "Title"]
    assert ws["A2"].number_format == "0%"
    assert 'builtinId="26"' in _styles(wb)


def test_refusals_change_nothing():
    wb = Workbook()
    ws = wb.active
    wb.add_named_style(NamedStyle(name="x"))
    before = wb._native.to_bytes()
    with pytest.raises(ValueError, match="Style x exists already"):
        wb.add_named_style(NamedStyle(name="x"))
    with pytest.raises(ValueError, match="exists already"):
        wb.add_named_style(NamedStyle(name="X"))  # the native folds case
    with pytest.raises(ValueError, match="no such style is not a known style"):
        ws["A1"].style = "no such style"
    with pytest.raises(TypeError):
        wb.add_named_style("x")
    assert wb._native.to_bytes() == before


def test_a_bound_style_is_a_snapshot():
    wb = Workbook()
    ns = NamedStyle(name="x")
    ns.font = Font(bold=True)  # fine before the add
    wb.add_named_style(ns)
    with pytest.raises(UnsupportedFeatureError):
        ns.font = Font(italic=True)


def test_reading_a_file_with_named_styles():
    wb = load_workbook(FIX)
    assert "Normal" in wb.named_styles
    ws = wb["Node Master"]
    assert isinstance(ws["A1"].style, str)
    ws["A3"].style = ws["A1"].style
    assert ws["A3"].style == ws["A1"].style


def test_an_equal_style_object_assigned_twice_is_applied_by_name():
    wb = Workbook()
    ws = wb.active
    for a1 in ("A1", "A2"):  # upstream compares by value, so a fresh equal object is not added again
        ws[a1].style = NamedStyle(name="h", font=Font(bold=True))
    assert wb.named_styles == ["Normal", "h"] and ws["A2"].style == "h"
    with pytest.raises(ValueError, match="exists already"):
        ws["A3"].style = NamedStyle(name="h", hidden=True)
