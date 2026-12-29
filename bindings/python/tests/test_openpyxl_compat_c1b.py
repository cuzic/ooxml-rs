"""ADR-0039 unit C1b: data_only formula writes, hidden active sheet, Font assignment."""

from __future__ import annotations

import io
import zipfile
from pathlib import Path

import pytest

import ooxml_rs as R
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import Font

FIX = Path(__file__).resolve().parents[3] / "reference" / "fixtures" / "xlsx"


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


# ---- 1: a formula written to a data_only workbook
def test_formula_write_data_only_refused_and_unchanged():
    wb = load_workbook(FIX / "poi" / "70005-countifs.xlsx", data_only=True)
    ws = wb.worksheets[0]
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError, match="data_only"):
        ws["Z1"] = "=1+1"
    with pytest.raises(UnsupportedFeatureError):
        ws.append(["x", "=2+2"])
    assert _bytes(wb) == before
    ws["Z1"] = "plain"  # non-formula values are fine
    assert ws["Z1"].value == "plain"


def test_formula_write_normal_workbook_still_works():
    wb = Workbook()
    wb.active["A1"] = "=1+1"
    assert wb.active["A1"].value == "=1+1"


# ---- 7: the active index on a hidden sheet
def _hidden_first():
    wb = load_workbook(FIX / "poi" / "TwoSheetsOneHidden.xlsx")  # Sheet1 hidden, Sheet2 active
    assert wb.active.title == "Sheet2"
    return wb


def test_hidden_active_index_skips_write_back():
    wb = _hidden_first()
    wb.active = 0  # upstream accepts a hidden sheet's index
    assert wb.active.title == "Sheet1"
    wb.create_sheet("New")  # sheet operations do not raise because of it
    wb.move_sheet("New", offset=-1)
    wb.copy_worksheet(wb["Sheet2"])
    assert wb.active.title == wb.sheetnames[0]
    assert load_workbook(io.BytesIO(_bytes(wb))).sheetnames == wb.sheetnames


def test_hidden_active_index_remove_does_not_raise():
    wb = _hidden_first()
    wb.active = 0
    wb.remove(wb.create_sheet("New"))
    assert wb.sheetnames == ["Sheet1", "Sheet2"]


def test_native_still_refuses_hidden_active():
    wb = _hidden_first()
    before = _bytes(wb)
    with pytest.raises(R.OoxmlError) as e:
        wb._native.set_active_sheet(0)
    assert e.value.kind == "InvalidSetting" and _bytes(wb) == before


def test_other_active_errors_propagate():
    wb = Workbook()

    class Boom:
        def set_active_sheet(self, i):
            raise R.OoxmlError("x", crate="xlsx", kind="Other")

    object.__setattr__(wb, "_native", Boom())
    with pytest.raises(R.OoxmlError):
        wb._write_active(0)


# ---- 8: Font assignment
def _font(wb, coord="A1"):
    return wb._native.cell_styles("Sheet", ((1, 1), (1, 1)))[0][0]["font"]


def test_font_assignment_declared_fields():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "x"
    ws["A1"].font = Font(bold=True)
    f = _font(wb)
    assert f["bold"] is True and f["name"] is None and f["size"] is None
    ws["A1"].font = Font(name="Arial", sz=9, i=True, u="double", strike=True, color="FF0000")
    f = _font(wb)
    assert (f["name"], f["size"], f["italic"], f["strike"], f["underline"]) == ("Arial", 9.0, True, True, "double")
    assert f["bold"] in (None, False)  # whole group replaced
    ws["A1"].font = Font(name="Courier New")
    assert _font(wb)["italic"] in (None, False) and _font(wb)["name"] == "Courier New"


@pytest.mark.parametrize("kw", [
    {"outline": True}, {"shadow": True}, {"condense": True}, {"extend": True}, {"family": 2},
    {"scheme": "minor"}, {"charset": 1}, {"vertAlign": "superscript"}, {"bold": False}, {"color": object()},
])
def test_font_unrepresentable_refused_unchanged(kw):
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "x"
    ws["A1"].font = Font(name="Arial", sz=9)
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        ws["A1"].font = Font(name="Calibri", **kw)
    assert _bytes(wb) == before


def test_font_not_a_font_and_read_only():
    wb = Workbook()
    with pytest.raises(UnsupportedFeatureError):
        wb.active["A1"].font = "bold"
    ro = load_workbook(FIX / "poi" / "70005-countifs.xlsx", read_only=True)
    before = _bytes(ro)
    with pytest.raises(AttributeError):
        ro.worksheets[0]["A1"].font = Font(bold=True)
    assert _bytes(ro) == before


def test_font_is_immutable_and_aliased():
    f = Font(size=11, bold=True, underline="single")
    assert (f.sz, f.b, f.u) == (11, True, "single") and f.size == 11
    with pytest.raises(AttributeError):
        f.b = False
    with pytest.raises(ValueError):
        Font(u="wavy")
