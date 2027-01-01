"""#992: a PatternFill with colours and no patternType is written as openpyxl 3.1.5 writes it (colour elements only)."""

from __future__ import annotations

import io
import re
import zipfile

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.styles import PatternFill


def _fills(wb) -> list[str]:
    s = zipfile.ZipFile(io.BytesIO(wb._native.to_bytes())).read("xl/styles.xml").decode()
    return re.findall(r"<fill>(.*?)</fill>", s)


@pytest.mark.parametrize("kw, inner", [
    (dict(fgColor="FF0000", bgColor="0000FF"), ['fgColor rgb="00FF0000"', 'bgColor rgb="000000FF"']),
    (dict(fgColor="FF0000"), ['fgColor rgb="00FF0000"']),
    (dict(bgColor="0000FF"), ['bgColor rgb="000000FF"']),
    (dict(start_color="FFFFFFFF", end_color="FF000000"), ['fgColor rgb="FFFFFFFF"', 'bgColor rgb="FF000000"']),
])
def test_colour_only_fill_bytes_and_read_back(kw, inner):
    wb = Workbook()
    wb.active["A1"] = 1
    wb.active["A1"].fill = PatternFill(**kw)
    fill = _fills(wb)[-1]
    assert "patternType" not in fill and all(i in fill for i in inner), fill
    assert ("bgColor" in fill) == any("bgColor" in i for i in inner)  # no default bgColor
    back = load_workbook(io.BytesIO(wb._native.to_bytes())).active["A1"].fill
    assert back.patternType is None and back.fgColor == PatternFill(**kw).fgColor and back.bgColor == PatternFill(**kw).bgColor


def test_colourless_and_explicit_none_write_no_new_fill():
    wb = Workbook()
    wb.active["A1"] = 1
    wb.active["A1"].fill = PatternFill()
    wb.active["A2"] = 1
    wb.active["A2"].fill = PatternFill("none")
    assert len(_fills(wb)) == 2
