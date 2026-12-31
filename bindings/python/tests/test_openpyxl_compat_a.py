"""ADR-0039 unit A-read: ArrayFormula reads (writes stay refused)."""

from __future__ import annotations

import io

import pytest
from test_xlsx import ARRAY, book

from ooxml_rs.openpyxl import load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.worksheet.formula import ArrayFormula

TABLE = (
    '<row r="1"><c r="B1"><f t="dataTable" ref="B1:B2" dt2D="0" dtr="0" r1="A1"/><v>1</v></c></row>'
    '<row r="2"><c r="B2"><v>2</v></c></row>'
)


def _load(cells, **kw):
    return load_workbook(io.BytesIO(book(cells)), **kw).active


def test_array_anchor_reads_as_array_formula_and_members_as_stored():
    ws = _load(ARRAY)
    v = ws["B1"].value
    assert isinstance(v, ArrayFormula)
    assert (v.ref, v.text, ws["B1"].data_type) == ("B1:B3", "=A1:A3*2", "f")
    assert (ws["B2"].value, ws["B3"].value, ws["A1"].value) == (4, 6, 1)
    assert [type(r[1]).__name__ for r in ws.iter_rows(max_col=2, values_only=True)] == ["ArrayFormula", "int", "int"]


def test_data_only_reads_the_cached_value():
    assert _load(ARRAY, data_only=True)["B1"].value == 2


def test_data_table_anchor_is_unsupported_but_neighbours_read():
    ws = _load(TABLE)
    assert ws["B2"].value == 2
    with pytest.raises(UnsupportedFeatureError):
        ws["B1"].value


def test_assigning_array_formula_without_text_is_refused_and_changes_nothing():
    wb = load_workbook(io.BytesIO(book(ARRAY)))
    before = wb._native.to_bytes()
    with pytest.raises(UnsupportedFeatureError):
        wb.active["D1"] = ArrayFormula("D1:D2")
    assert wb._native.to_bytes() == before
