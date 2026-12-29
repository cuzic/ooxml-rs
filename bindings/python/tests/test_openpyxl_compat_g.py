"""ADR-0039 M2 unit G: GradientFill write and read; Err => byte-identical."""

from __future__ import annotations

import io
import zipfile
from copy import copy

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import GradientFill, PatternFill, Stop
from ooxml_rs.openpyxl.styles._base import Color


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def _reload(wb):
    return load_workbook(io.BytesIO(_bytes(wb)))


def _styles(wb) -> str:
    return zipfile.ZipFile(io.BytesIO(_bytes(wb))).read("xl/styles.xml").decode()


def test_linear_roundtrip_and_equality():
    wb = Workbook()
    g = GradientFill(degree=90, stop=("FF0000", "00FF00", "0000FF"))
    wb.active["A1"].fill = g
    back = _reload(wb).active["A1"].fill
    assert back == g and [s.position for s in back.stop] == [0, 0.5, 1]
    assert back.type == "linear" and back.degree == 90.0
    assert 'degree="90"' in _styles(wb)


def test_path_roundtrip():
    wb = Workbook()
    g = GradientFill(type="path", left=0.25, top=0.5, right=0.25, bottom=0.5, stop=("FFFF00", "00FFFF"))
    wb.active["A1"].fill = g
    assert _reload(wb).active["A1"].fill == g and 'type="path"' in _styles(wb)


def test_theme_indexed_stop_colours():
    wb = Workbook()
    g = GradientFill(degree=45, stop=[Stop(Color(theme=4, tint=0.4), 0), Stop(Color(indexed=10), 0.3), Stop("80112233", 1)])
    wb.active["A1"].fill = g
    back = _reload(wb).active["A1"].fill
    assert [s.color.type for s in back.stop] == ["theme", "indexed", "rgb"] and back == g


def test_session_read_and_pattern_replaces():
    wb = Workbook()
    ws = wb.active
    ws["A1"].fill = GradientFill(stop=("000000", "FFFFFF"))
    assert isinstance(ws["A1"].fill, GradientFill)
    with pytest.raises(AttributeError):
        ws["A1"].fill.degree = 5  # a read is frozen
    ws["A1"].fill = PatternFill("solid", fgColor="FFFF00")
    assert isinstance(ws["A1"].fill, PatternFill)


def test_read_value_goes_back_in_and_copies():
    wb = Workbook()
    ws = wb.active
    ws["A1"].fill = GradientFill(degree=30, stop=("000000", "FFFFFF"))
    ws["A2"].fill = ws["A1"].fill
    ws["A3"].fill = copy(ws["A1"].fill)
    assert ws["A2"].fill == ws["A1"].fill == ws["A3"].fill


def test_upstream_constructor_rules():
    a, b = GradientFill(stop=("000000", "FFFFFF")), GradientFill(type="linear", degree=0, stop=("000000", "FFFFFF"))
    assert a == b and hash(a) == hash(b)
    assert [s.position for s in GradientFill(stop=("000000",) * 4).stop] == [0, 1 / 3, 2 / 3, 1]
    with pytest.raises(ValueError):
        GradientFill(type="radial")
    with pytest.raises(ValueError):
        GradientFill(stop=(Stop("000000", 0), "FFFFFF"))
    with pytest.raises(ValueError):
        GradientFill(stop=(Stop("000000", 0), Stop("FFFFFF", 0)))
    with pytest.raises(ValueError):
        Stop("000000", 2)


@pytest.mark.parametrize("g", [
    GradientFill(stop=("000000",)),  # one stop (the native needs two)
    GradientFill(stop=(Stop("000000", 0.2), Stop("FFFFFF", 1))),  # first stop not at 0
    GradientFill(stop=(Stop("000000", 0), Stop("FFFFFF", 0.8))),  # last stop not at 1
    GradientFill(degree=45.5, stop=("000000", "FFFFFF")),
    GradientFill(degree=360, stop=("000000", "FFFFFF")),
    GradientFill(left=0.5, stop=("000000", "FFFFFF")),  # path offsets on a linear fill
    GradientFill(type="path", degree=10, stop=("000000", "FFFFFF")),
    GradientFill(stop=()),
])
def test_refused_gradients_change_nothing(g):
    wb = Workbook()
    wb.active["A1"].fill = PatternFill("solid", fgColor="FFFF00")
    before = _bytes(wb)
    with pytest.raises(Exception) as e:
        wb.active["A1"].fill = g
    assert isinstance(e.value, (UnsupportedFeatureError, ValueError)) or type(e.value).__name__ == "RefusedError", e.value
    assert _bytes(wb) == before
