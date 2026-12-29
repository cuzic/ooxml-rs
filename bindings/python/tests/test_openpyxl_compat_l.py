"""ADR-0039 M2 unit L: ws.page_setup (orientation, paperSize, scale, fitToWidth/Height, fitToPage)."""

from __future__ import annotations

import io
import zipfile
from pathlib import Path

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.worksheet.page import PrintPageSetup

FIX = Path(__file__).resolve().parents[3] / "reference" / "fixtures" / "xlsx" / "poi" / "62272.xlsx"


def _sheet_xml(wb) -> str:
    return zipfile.ZipFile(io.BytesIO(wb._native.to_bytes())).read("xl/worksheets/sheet1.xml").decode()


def test_constants_and_defaults():
    ws = Workbook().active
    assert (ws.ORIENTATION_PORTRAIT, ws.ORIENTATION_LANDSCAPE) == ("portrait", "landscape")
    assert (ws.PAPERSIZE_LETTER, ws.PAPERSIZE_TABLOID, ws.PAPERSIZE_A4, ws.PAPERSIZE_A5) == ("1", "3", "9", "11")
    assert isinstance(ws.page_setup, PrintPageSetup)
    ps = ws.page_setup
    assert [ps.orientation, ps.paperSize, ps.scale, ps.fitToWidth, ps.fitToHeight, ps.fitToPage] == [None] * 6


def test_write_reads_back_and_reaches_the_file():
    wb = Workbook()
    ws = wb.active
    ws.page_setup.orientation = ws.ORIENTATION_LANDSCAPE
    ws.page_setup.paperSize = ws.PAPERSIZE_TABLOID  # upstream's Integer descriptor takes the string
    ws.page_setup.fitToHeight = 0
    ws.page_setup.fitToWidth = 1
    ws.page_setup.fitToPage = True
    ps = ws.page_setup
    assert (ps.orientation, ps.paperSize, ps.fitToHeight, ps.fitToWidth, ps.fitToPage) == ("landscape", 3, 0, 1, True)
    xml = _sheet_xml(wb)
    assert 'orientation="landscape"' in xml and 'paperSize="3"' in xml and 'fitToPage="1"' in xml
    again = load_workbook(io.BytesIO(wb._native.to_bytes())).active.page_setup
    assert (again.orientation, again.paperSize, again.fitToPage) == ("landscape", 3, True)


def test_fixture_keeps_other_attributes():
    wb = load_workbook(FIX)
    ws = wb.worksheets[0]
    assert (ws.page_setup.orientation, ws.page_setup.paperSize, ws.page_setup.scale) == ("portrait", 9, 100)
    ws.page_setup.orientation = "landscape"
    xml = _sheet_xml(wb)
    assert 'orientation="landscape"' in xml and 'paperSize="9"' in xml and 'horizontalDpi="300"' in xml
    assert 'pageOrder="downThenOver"' in xml and 'copies="1"' in xml


@pytest.mark.parametrize("attr, value", [
    ("orientation", None), ("orientation", "default"), ("paperSize", None), ("fitToPage", None),
    ("copies", 2), ("horizontalDpi", 300), ("pageOrder", "overThenDown"), ("autoPageBreaks", True),
])
def test_unsupported_fields_refuse_and_change_nothing(attr, value):
    wb = load_workbook(FIX)
    ps = wb.worksheets[0].page_setup
    before = wb._native.to_bytes()
    with pytest.raises(UnsupportedFeatureError):
        setattr(ps, attr, value)
    assert wb._native.to_bytes() == before  # Err => byte-identical


def test_bad_values_refuse_and_change_nothing():
    wb = load_workbook(FIX)
    ps = wb.worksheets[0].page_setup
    before = wb._native.to_bytes()
    with pytest.raises(ValueError):
        ps.orientation = "sideways"
    with pytest.raises(ValueError):
        ps.paperSize = "A4"
    with pytest.raises(Exception):  # the native refuses a scale outside 10-400
        ps.scale = 5
    assert wb._native.to_bytes() == before


def test_unsupported_read_and_detached_and_assignment():
    ws = Workbook().active
    with pytest.raises(UnsupportedFeatureError):
        ws.page_setup.copies
    with pytest.raises(UnsupportedFeatureError):
        PrintPageSetup()
    with pytest.raises(UnsupportedFeatureError):
        ws.page_setup = PrintPageSetup
