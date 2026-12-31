"""ADR-0041 Delivery 4: ooxml_rs.openpyxl `Worksheet.move_range`."""

from __future__ import annotations

import io

import pytest

from ooxml_rs import RefusedError
from ooxml_rs.openpyxl import Workbook
from ooxml_rs.openpyxl.comments import Comment
from ooxml_rs.openpyxl.cell.rich_text import CellRichText, TextBlock
from ooxml_rs.openpyxl.formula.translate import TranslatorError
from ooxml_rs.openpyxl.cell.text import InlineFont
from ooxml_rs.openpyxl.worksheet.cell_range import CellRange
from ooxml_rs.openpyxl.worksheet.datavalidation import DataValidation
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def test_arguments_as_upstream_and_zero_is_no_call():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    for bad in (5, ("A1", "B2"), None):
        with pytest.raises(ValueError):
            ws.move_range(bad, rows=1)
    before = _bytes(wb)
    ws["A1"].value  # a proxy handed out before: a zero move leaves it live

    class Boom:
        def __getattr__(self, name):
            raise AssertionError("native call")

    native = wb._native
    object.__setattr__(wb, "_native", Boom())
    try:
        ws.move_range("A1", rows=0, cols=0)
    finally:
        object.__setattr__(wb, "_native", native)
    assert _bytes(wb) == before and ws["A1"].value == 1
    ws.move_range(CellRange("A1"), rows=1)
    assert ws["A2"].value == 1 and ws["A1"].value is None


def test_success_stales_proxies_and_clears_every_prefetch_and_the_rich_record():
    wb = Workbook()
    ws = wb.active
    ws.title = "Data"
    other = wb.create_sheet("Other")
    ws["B2"] = 1
    other["A1"] = "=Data!B2"
    ws["D1"] = CellRichText([TextBlock(InlineFont(b=True), "r")])
    old = ws["B2"]
    assert other["A1"].value == "=Data!B2"  # filled into the prefetch
    ws.move_range("B2", rows=2, cols=0)
    with pytest.raises(RefusedError) as e:
        old.value = 5
    assert e.value.kind == "StaleCell"
    assert other["A1"].value == "=Data!B4"  # another sheet's prefetch is not served stale
    assert not isinstance(ws["D1"].value, CellRichText)  # the record of the sheet is gone


def test_a_refusal_is_a_refused_error_of_kind_move_changes_nothing_and_detaches_the_dvs():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    ws.merge_cells("B2:C3")
    dv = DataValidation(type="list", formula1='"a"', sqref="E5")
    ws.add_data_validation(dv)
    before = _bytes(wb)
    with pytest.raises(RefusedError) as e:
        ws.move_range("A1:B2", rows=2)
    assert (e.value.crate, e.value.kind) == ("move", "Merge")
    assert _bytes(wb) == before  # Err => byte-identical
    with pytest.raises(UnsupportedFeatureError):  # detached, as after a refused insert_rows
        dv.add("F5")


def test_off_sheet_above_or_left_is_the_translators_error_below_is_a_refusal():
    wb = Workbook()
    ws = wb.active
    ws["B2"] = "=A1"
    before = _bytes(wb)
    with pytest.raises(TranslatorError):
        ws.move_range("B2", rows=-1, translate=True)
    assert _bytes(wb) == before
    ws["B3"] = "=A1048576"
    before = _bytes(wb)
    with pytest.raises(RefusedError) as e:
        ws.move_range("B3", rows=1, translate=True)
    assert (e.value.crate, e.value.kind) == ("move", "OffSheet")
    assert _bytes(wb) == before


def test_the_destination_off_the_sheet_refuses():
    wb = Workbook()
    ws = wb.active
    ws["B2"] = 1
    before = _bytes(wb)
    with pytest.raises(RefusedError) as e:
        ws.move_range("B2", rows=-5)
    assert (e.value.crate, e.value.kind) == ("move", "OutOfSheet")
    assert _bytes(wb) == before


def test_a_move_updates_the_touched_records_as_upstream_creates_the_cells():  # PR 909 M1
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    ws["A6"] = 6
    ws.move_range("A5:B9", rows=1, cols=1)
    ws.append(["x"])  # S's last row (9) raised the current row
    assert (ws.max_row, ws.max_column, ws.dimensions, ws["A10"].value) == (10, 3, "A1:C10", "x")
    one = wb.create_sheet("One")
    one["A1"] = 1
    one.move_range("A1", rows=5)  # the emptied source no longer counts
    assert (one.min_row, one.dimensions) == (6, "A6:A6")
    far = wb.create_sheet("Far")
    far["B1"] = 1
    far["A1"].value
    far.move_range("A1", rows=9)
    assert far.max_row == 10


def test_a_refusal_keeps_the_touched_records_and_the_rich_record():  # PR 909 M1, m3
    def build():
        ws = Workbook().active
        ws["A1"] = CellRichText([TextBlock(InlineFont(b=True), "r")])
        ws.merge_cells("B2:C3")
        ws["E1"] = 1
        return ws

    ws, twin = build(), build()
    with pytest.raises(RefusedError):
        ws.move_range("A1:B2", rows=20)
    assert isinstance(ws["A1"].value, CellRichText)
    ws.append(["x"])
    twin.append(["x"])
    assert [r for r in ws.iter_rows(values_only=True)] == [r for r in twin.iter_rows(values_only=True)]
    assert (ws.dimensions, ws.max_row) == (twin.dimensions, twin.max_row)


def test_a_note_added_since_the_last_save_refuses_every_move_unchanged():  # PR 909 m1
    def build():
        wb = Workbook()
        ws = wb.active
        ws["Z9"].comment = Comment("n", "me")
        ws["A1"] = 1
        return wb, ws

    (wb, ws), (twin, _) = build(), build()
    with pytest.raises(RefusedError) as e:
        ws.move_range("A1", rows=2)
    assert (e.value.crate, e.value.kind) == ("xlsx", "PartNotEditable")
    assert _bytes(wb) == _bytes(twin)
    wb.save(io.BytesIO())  # after a save the same move works
    ws.move_range("A1", rows=2)
    assert ws["A3"].value == 1


def test_off_sheet_direction_by_the_offsets_signs():  # PR 909 m2
    wb = Workbook()
    ws = wb.active
    ws["B2"] = "=A1"
    with pytest.raises(TranslatorError):
        ws.move_range("B2", cols=-1, translate=True)
    ws["C3"] = "=XFD1"
    with pytest.raises(RefusedError) as e:
        ws.move_range("C3", cols=1, translate=True)
    assert e.value.kind == "OffSheet"
    ws["D4"] = "=A1"
    with pytest.raises(RefusedError):  # known difference (c122): upstream raises TranslatorError
        ws.move_range("D4", rows=-1, cols=1, translate=True)
