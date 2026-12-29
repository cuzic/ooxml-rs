"""ADR-0039 M2 unit D: column_dimensions[c] / row_dimensions[r] .font .fill .border .alignment .protection .number_format."""

from __future__ import annotations

import io
import re
import zipfile

import pytest

from ooxml_rs import RefusedError
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import Alignment, Border, Font, PatternFill, Protection, Side


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def _sheet_xml(wb) -> str:
    return zipfile.ZipFile(io.BytesIO(_bytes(wb))).read("xl/worksheets/sheet1.xml").decode()


def test_column_style_written_and_read():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "x"
    ws.column_dimensions["A"].font = Font(bold=True)
    ws.column_dimensions["A"].fill = PatternFill("solid", fgColor="FFFF00")
    assert ws.column_dimensions["A"].font.b is True
    assert ws.column_dimensions["A"].fill.fgColor.rgb == "00FFFF00"
    assert re.search(r'<col [^>]*style="\d+"', _sheet_xml(wb))
    assert ws["A1"].font.b is not True  # existing cells are not restyled
    ws2 = load_workbook(io.BytesIO(_bytes(wb))).active
    assert ws2.column_dimensions["A"].font.b is True


def test_row_style_written_and_read():
    wb = Workbook()
    ws = wb.active
    ws.row_dimensions[2].number_format = "0.00"
    ws.row_dimensions[2].protection = Protection(locked=False)
    ws.row_dimensions[2].alignment = Alignment(horizontal="center")
    ws.row_dimensions[2].border = Border(bottom=Side(style="thin"))
    d = ws.row_dimensions[2]
    assert d.number_format == "0.00" and d.protection.locked is False
    assert d.alignment.horizontal == "center" and d.border.bottom.style == "thin"
    assert re.search(r'<row [^>]*customFormat="1"', _sheet_xml(wb))
    assert ws.row_dimensions[5].number_format == "General"  # unstyled reads as cellXfs[0]
    assert ws.row_dimensions[5].font.b is not True


def test_later_group_patches_the_current_format():
    wb = Workbook()
    ws = wb.active
    ws.column_dimensions["B"].font = Font(bold=True)
    ws.column_dimensions["B"].number_format = "0.0"
    d = ws.column_dimensions["B"]
    assert d.font.b is True and d.number_format == "0.0"


def test_refusals_change_nothing():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        ws.column_dimensions["A"].font = "bold"
    with pytest.raises(TypeError):
        ws.column_dimensions["A"].number_format = 5
    with pytest.raises((RefusedError, Exception)):
        ws.row_dimensions[1_048_577].font = Font(bold=True)
    assert _bytes(wb) == before


def test_unsupported_fields_still_refused():
    wb = Workbook()
    ws = wb.active
    with pytest.raises(UnsupportedFeatureError):
        ws.column_dimensions["A"].style = "Normal"
    with pytest.raises(UnsupportedFeatureError):
        ws.row_dimensions[1].outline_level = 1
