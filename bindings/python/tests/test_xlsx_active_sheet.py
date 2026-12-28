"""ADR-0039 G-R6/G-W7: the active sheet, read and written."""

from __future__ import annotations

import io
import zipfile

import pytest

import ooxml_rs as R


def _three() -> R.Workbook:
    wb = R.Workbook.new()
    wb.add_sheet("B")
    wb.add_sheet("C")
    return wb


def test_default_is_first_sheet() -> None:
    assert _three().active_sheet() == 0


def test_set_by_name_and_index_and_round_trip() -> None:
    wb = _three()
    wb.set_active_sheet("C")
    assert wb.active_sheet() == 2
    wb.set_active_sheet(1)
    assert wb.active_sheet() == 1
    data = wb.to_bytes()
    assert R.Workbook.from_bytes(data).active_sheet() == 1  # a loaded file whose activeTab is not 0
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        selected = [b'tabSelected="1"' in z.read(f"xl/worksheets/sheet{i}.xml") for i in (1, 2, 3)]
    assert selected == [False, True, False]


def test_follows_sheet_ops() -> None:
    wb = _three()
    wb.set_active_sheet("C")
    wb.delete_sheet("Sheet1")
    assert wb.active_sheet() == 1


def test_refusals_leave_the_workbook_unchanged() -> None:
    wb = _three()
    before = wb.to_bytes()
    with pytest.raises(R.OoxmlError):
        wb.set_active_sheet("Nope")
    with pytest.raises(R.OoxmlError):
        wb.set_active_sheet(9)
    assert wb.to_bytes() == before


def test_openpyxl_reads_the_same_active_sheet() -> None:
    openpyxl = pytest.importorskip("openpyxl")
    wb = _three()
    wb.set_active_sheet("C")
    loaded = openpyxl.load_workbook(io.BytesIO(wb.to_bytes()))
    assert loaded.active.title == "C"


def test_hidden_sheet_is_refused_unchanged() -> None:
    src = io.BytesIO(_three().to_bytes())
    out = io.BytesIO()
    with zipfile.ZipFile(src) as zin, zipfile.ZipFile(out, "w") as zout:
        for item in zin.infolist():
            body = zin.read(item.filename)
            if item.filename == "xl/workbook.xml":
                assert b'<sheet name="B"' in body
                body = body.replace(b'<sheet name="B"', b'<sheet name="B" state="hidden"', 1)
            zout.writestr(item, body)
    wb = R.Workbook.from_bytes(out.getvalue())
    before = wb.to_bytes()
    with pytest.raises(R.OoxmlError):
        wb.set_active_sheet("B")
    with pytest.raises(R.OoxmlError):
        wb.set_active_sheet(1)
    assert wb.to_bytes() == before
    assert wb.active_sheet() == 0
