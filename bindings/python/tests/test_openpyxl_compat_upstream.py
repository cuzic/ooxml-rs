"""ADR-0039 section 9: fixes found by the vendored upstream corpus (corpus/upstream/)."""

from __future__ import annotations

import pytest

from ooxml_rs.openpyxl import Workbook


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
