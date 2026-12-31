"""ADR-0039 M2 unit A-write: ``ws["E2"] = ArrayFormula(ref, text)`` writes a static array formula."""

from __future__ import annotations

import io
import re
import zipfile

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.worksheet.formula import ArrayFormula


def _sheet_xml(wb) -> str:
    return zipfile.ZipFile(io.BytesIO(wb._native.to_bytes())).read("xl/worksheets/sheet1.xml").decode()


def _reload(wb):
    return load_workbook(io.BytesIO(wb._native.to_bytes()))


def test_write_reads_back_and_survives_a_reload():
    wb = Workbook()
    ws = wb.active
    ws["E2"] = ArrayFormula("E2:E4", "=SUM(C2:C4*D2:D4)")
    v = ws["E2"].value
    assert (type(v), v.ref, v.text) == (ArrayFormula, "E2:E4", "=SUM(C2:C4*D2:D4)")
    xml = _sheet_xml(wb)
    assert 't="array"' in xml and 'ref="E2:E4"' in xml
    v2 = _reload(wb).active["E2"].value
    assert (v2.ref, v2.text) == ("E2:E4", "=SUM(C2:C4*D2:D4)")


def test_dimension_reaches_the_end_of_the_range():
    wb = Workbook()
    wb.active["E2"] = ArrayFormula("E2:E11", "=C2:C11*2")
    assert re.search(r'<dimension ref="[^"]*E11"', _sheet_xml(wb))


def test_constant_in_a_result_cell_stays_as_its_cached_result():
    wb = Workbook()
    ws = wb.active
    ws["A2"] = 7
    ws["A1"] = ArrayFormula("A1:A2", "=B1:B2*2")
    assert ws["A2"].value == 7
    assert _reload(wb).active["A2"].value == 7


def test_anchor_not_the_first_cell_is_refused_byte_identical():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    before = wb._native.to_bytes()
    with pytest.raises(Exception):
        ws["E3"] = ArrayFormula("E2:E11", "=SUM(C2:C11)")
    assert wb._native.to_bytes() == before


def test_write_over_a_result_cell_of_an_array_is_refused_byte_identical():
    wb = Workbook()
    ws = wb.active
    ws["E2"] = ArrayFormula("E2:E4", "=C2:C4*2")
    before = wb._native.to_bytes()
    with pytest.raises(Exception):
        ws["E3"] = 5
    assert wb._native.to_bytes() == before


def test_overlapping_array_is_refused_byte_identical():
    wb = Workbook()
    ws = wb.active
    ws["E2"] = ArrayFormula("E2:E4", "=C2:C4*2")
    before = wb._native.to_bytes()
    with pytest.raises(Exception):
        ws["E4"] = ArrayFormula("E4:E6", "=C4:C6*2")
    assert wb._native.to_bytes() == before


def test_data_only_workbook_refuses_the_write_and_changes_nothing():  # M2
    from ooxml_rs.openpyxl import UnsupportedFeatureError

    wb = Workbook()
    wb.active["A1"] = 1
    wb2 = load_workbook(io.BytesIO(wb._native.to_bytes()), data_only=True)
    before = wb2._native.to_bytes()
    with pytest.raises(UnsupportedFeatureError):
        wb2.active["E2"] = ArrayFormula("E2:E4", "=A1:A3*2")
    assert wb2._native.to_bytes() == before


def test_constant_in_a_result_cell_stays_without_input_writes():  # M1
    wb = Workbook()
    ws = wb.active
    ws["E2"] = 7
    ws["E1"] = ArrayFormula("E1:E3", "=B1:B3*2")
    assert '<v>7</v>' in _sheet_xml(wb)


def test_constant_in_a_result_cell_is_stripped_when_inputs_were_written_first():  # M1
    wb = Workbook()
    ws = wb.active
    ws["E2"] = 7
    ws["B1"] = 1
    ws["B2"] = 2
    ws["E1"] = ArrayFormula("E1:E3", "=B1:B3*2")
    assert '<v>7</v>' not in _sheet_xml(wb)
