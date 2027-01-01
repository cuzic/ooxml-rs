"""#1001: Border vertical/horizontal, diagonal_direction and a colour-only Side are written and read back as openpyxl 3.1.5 does."""

from __future__ import annotations

import io
import re
import zipfile

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.styles import Border, Side


def _borders(wb) -> list[str]:
    s = zipfile.ZipFile(io.BytesIO(wb._native.to_bytes())).read("xl/styles.xml").decode()
    return re.findall(r"<border[ >].*?</border>", s)


def _write(border):
    wb = Workbook()
    wb.active["A1"] = 1
    wb.active["A1"].border = border
    return wb, _borders(wb)[-1]


def _back(wb):
    return load_workbook(io.BytesIO(wb._native.to_bytes())).active["A1"].border


@pytest.mark.parametrize("kw, tags", [
    (dict(vertical=Side("thin")), ['<vertical style="thin"']),
    (dict(horizontal=Side("dotted", color="FF0000")), ['<horizontal style="dotted"', 'rgb="00FF0000"']),
    (dict(left=Side("thin"), diagonal=Side("thin"), vertical=Side("dashed"), horizontal=Side("hair")),
     ["<left", "<diagonal", '<vertical style="dashed"', '<horizontal style="hair"']),
])
def test_vertical_horizontal_bytes_and_read_back(kw, tags):
    wb, xml = _write(Border(**kw))
    pos = [xml.index(t) for t in tags]
    assert pos == sorted(pos), xml  # schema order: ... diagonal, vertical, horizontal
    back = _back(wb)
    for k in ("vertical", "horizontal"):
        want = kw.get(k)
        got = getattr(back, k)
        if want is None:
            assert got is None
        else:
            assert got.style == want.style and (want.color is None or got.color == want.color)  # a colourless side reads back auto


def test_colour_only_side_bytes_and_read_back():
    wb, xml = _write(Border(left=Side(color="FF0000"), vertical=Side(color="0000FF")))
    assert '<left><color rgb="00FF0000"' in xml and '<vertical><color rgb="000000FF"' in xml, xml
    assert "style=" not in xml and 'auto="1"' not in xml, xml
    back = _back(wb)
    assert back.left.style is None and back.left.color == Side(color="FF0000").color
    assert back.vertical.style is None and back.vertical.color == Side(color="0000FF").color


def test_u11_default_border_forms():
    col = lambda: Side(border_style=None, color="FF000000")
    wb, xml = _write(Border(left=col(), right=col(), top=col(), bottom=col(), diagonal=col(), diagonal_direction=0,
                            outline=col(), vertical=col(), horizontal=col()))
    for t in ("left", "right", "top", "bottom", "diagonal", "vertical", "horizontal"):
        assert f'<{t}><color rgb="FF000000"' in xml, xml


def test_diagonal_direction_is_accepted_and_writes_nothing():
    # upstream 3.1.5 ignores the keyword: no diagonalUp/Down attribute, nothing stored on read
    for d in (0, 1, 2, 3):
        wb, xml = _write(Border(left=Side("thin"), diagonal_direction=d))
        assert "diagonalUp" not in xml and "diagonalDown" not in xml, xml
        assert _back(wb).diagonal_direction is None


def test_still_refused_unchanged():
    wb = Workbook()
    wb.active["A1"] = 1
    before = wb._native.to_bytes()
    for b in (Border(start=Side("thin")), Border(outline=False)):
        with pytest.raises(Exception):
            wb.active["A1"].border = b
    assert wb._native.to_bytes() == before
