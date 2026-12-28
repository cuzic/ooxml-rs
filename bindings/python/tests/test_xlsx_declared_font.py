"""ADR-0039 G-W5: Workbook.set_declared_font writes only the declared font fields."""

from __future__ import annotations

import io
import re
import zipfile

import pytest

import ooxml_rs as R


def _styles(wb) -> str:
    with zipfile.ZipFile(io.BytesIO(wb.to_bytes())) as z:
        return z.read("xl/styles.xml").decode()


def _last_font(wb) -> str:
    return re.findall(r"<font>.*?</font>", _styles(wb), flags=re.S)[-1]


def test_bold_alone_writes_no_name_or_size_and_reads_back_undeclared():
    wb = R.Workbook.new()
    wb.set_declared_font("Sheet1", "A1:B1", bold=True)
    assert _last_font(wb) == "<font><b/></font>"
    font = wb.cell_styles("Sheet1", "A1")[0][0]["font"]
    assert (font["name"], font["size"], font["bold"]) == (None, None, True)


def test_declared_name_and_size_round_trip():
    wb = R.Workbook.new()
    wb.set_declared_font("Sheet1", "A1", name="Arial", size=9, italic=True)
    wb.set_declared_font("Sheet1", "A2", size=9)
    reopened = R.Workbook.from_bytes(wb.to_bytes())
    a1, a2 = (reopened.cell_styles("Sheet1", ref)[0][0]["font"] for ref in ("A1", "A2"))
    assert (a1["name"], a1["size"], a1["italic"]) == ("Arial", 9.0, True)
    assert (a2["name"], a2["size"]) == (None, 9.0)
    assert "<name" not in _last_font(wb) and "<sz" in _last_font(wb)


def test_refusal_leaves_the_save_byte_identical():
    wb = R.Workbook.new()
    wb.set_declared_font("Sheet1", "A1", bold=True)
    before = wb.to_bytes()
    for call in (
        lambda: wb.set_declared_font("Nope", "A1", bold=True),
        lambda: wb.set_declared_font("Sheet1", [(1, 1), (2_000_000, 1)], bold=True),
        lambda: wb.set_declared_font("Sheet1", "A1", size=0),
    ):
        with pytest.raises(Exception):
            call()
        assert wb.to_bytes() == before
