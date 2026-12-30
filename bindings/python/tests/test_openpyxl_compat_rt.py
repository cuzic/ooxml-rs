"""ADR-0039 M3 unit RT: CellRichText / TextBlock / InlineFont, `load_workbook(rich_text=True)`."""

from __future__ import annotations

import io
import re
import zipfile

import pytest

import ooxml_rs
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.cell.rich_text import CellRichText, TextBlock
from ooxml_rs.openpyxl.cell.text import InlineFont
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.worksheet.formula import ArrayFormula
from ooxml_rs.openpyxl.styles import Font
from ooxml_rs.openpyxl.styles._base import Color


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def _part(wb, name) -> str:
    return zipfile.ZipFile(io.BytesIO(_bytes(wb))).read(name).decode()


def _reload(wb, **kw):
    return load_workbook(io.BytesIO(_bytes(wb)), **kw)


def test_write_and_read_back_with_and_without_the_flag():
    wb = Workbook()
    ws = wb.active
    rt = CellRichText([TextBlock(InlineFont(b=True), "a"), "b"])
    ws["A1"] = rt
    ws["A2"] = "plain"
    # the file holds only what was declared: a bold run with no name or size, then a run with no rPr
    assert '<r><rPr><b/></rPr><t>a</t></r><r><t>b</t></r>' in _part(wb, "xl/sharedStrings.xml")
    assert ws["A1"].value is rt and ws["A1"].data_type == "s"  # the session keeps the object, whatever the flag
    plain = _reload(wb).active
    assert plain["A1"].value == "ab" and plain["A2"].value == "plain"
    rich = _reload(wb, rich_text=True).active
    got = rich["A1"].value
    assert isinstance(got, CellRichText) and got == rt and got[0].font.b is True and got[1] == "b"
    assert rich["A2"].value == "plain" and rich["A1"].data_type == "s"
    assert [tuple(map(str, r)) for r in rich.iter_rows(values_only=True)] == [("ab",), ("plain",)]


def test_fields_round_trip():
    wb = Workbook()
    ws = wb.active
    font = InlineFont(rFont="Arial", sz=14, i=True, u="double", vertAlign="superscript", color=Color(rgb="FFFF0000"),
                      family=2, charset=1, scheme="minor", condense=True, extend=True, strike=True)
    ws["A1"] = CellRichText([TextBlock(font, "x")])
    got = _reload(wb, rich_text=True).active["A1"].value
    f = got[0].font
    assert (f.rFont, f.sz, f.i, f.b, f.u, f.vertAlign, f.family, f.charset, f.scheme) == ("Arial", 14.0, True, False, "double", "superscript", 2.0, 1, "minor")
    assert (f.condense, f.extend, f.strike, f.color.rgb) == (True, True, True, "FFFF0000")
    assert got[0].font == font


def test_flag_off_reads_plain_text_and_a_single_plain_run_is_a_string():
    wb = Workbook()
    wb.active["A1"] = CellRichText(["only plain"])
    assert _reload(wb, rich_text=True).active["A1"].value == "only plain"


def test_a_later_write_drops_the_record_a_style_write_does_not():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = CellRichText([TextBlock(InlineFont(b=True), "x")])
    ws["A1"].number_format = "0.00"
    assert isinstance(ws["A1"].value, CellRichText)
    ws["A1"] = "now plain"
    assert ws["A1"].value == "now plain"
    ws["A2"] = CellRichText(["r"])
    ws.append([CellRichText(["appended"])])  # row 3: a different cell
    ws["A2"] = None
    assert ws["A2"].value is None and isinstance(ws["A3"].value, CellRichText)


def test_a_structural_edit_drops_the_records_of_the_sheet():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = CellRichText([TextBlock(InlineFont(b=True), "x")])
    other = wb.create_sheet("Other")
    other["A1"] = CellRichText(["y"])
    ws.insert_rows(1)
    assert ws["A2"].value == "x" and not isinstance(ws["A2"].value, CellRichText)
    assert ws["A1"].value is None  # not the stale record of the cell that moved
    assert isinstance(other["A1"].value, CellRichText)  # another sheet keeps its record


def test_a_merge_drops_the_records_it_covers_only():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = CellRichText(["keep"])
    ws["C3"] = CellRichText(["covered"])
    ws["B1"] = CellRichText(["covered too"])
    ws.merge_cells("B1:C3")
    assert isinstance(ws["A1"].value, CellRichText)
    assert ws["C3"].value is None and isinstance(ws["B1"].value, CellRichText)  # the anchor keeps its value and record



def test_a_rename_keeps_the_record():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = CellRichText(["x"])
    ws.title = "Renamed"
    assert isinstance(ws["A1"].value, CellRichText)


@pytest.mark.parametrize("font", [
    dict(outline=True), dict(outline=False), dict(shadow=True), dict(strike=False), dict(condense=False), dict(extend=False),
    dict(family=1.5), dict(charset=300),
])
def test_a_field_the_native_cannot_write_raises_and_changes_nothing(font):
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "keep"
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        ws["A2"] = CellRichText([TextBlock(InlineFont(**font), "x")])
    with pytest.raises(UnsupportedFeatureError):
        ws["A1"] = CellRichText(["ok", TextBlock(InlineFont(**font), "x")])
    assert _bytes(wb) == before and ws["A1"].value == "keep"


def test_b_and_i_false_are_not_written_as_upstream():
    wb = Workbook()
    wb.active["A1"] = CellRichText([TextBlock(InlineFont(b=False, i=False), "x")])
    assert "<r><rPr/><t>x</t></r>" in _part(wb, "xl/sharedStrings.xml")


def test_numbers_inside_are_refused_empty_runs_are_refused_by_the_native():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "keep"
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        ws["A1"] = CellRichText(["a", 1])
    for bad in (CellRichText(), CellRichText(["a", ""])):
        with pytest.raises(Exception) as e:
            ws["A1"] = bad
        assert isinstance(e.value, (ooxml_rs.RefusedError, ooxml_rs.OoxmlError, ValueError)), e.value
    assert _bytes(wb) == before and ws["A1"].value == "keep"  # Err => byte-identical, the record is not set


def test_read_only_workbook_refuses():
    wb = Workbook()
    wb.active["A1"] = CellRichText(["x"])
    ro = _reload(wb, read_only=True)
    with pytest.raises(AttributeError):
        ro.active["A1"] = CellRichText(["y"])


def test_text_block_and_rich_text_follow_upstream():
    red = InlineFont(color="00FF0000")
    assert red.color.rgb == "00FF0000"
    t = CellRichText()
    t.append("xx")
    t.append(TextBlock(red, "red"))
    assert str(t) == "xxred" and t.as_list() == ["xx", "red"]
    with pytest.raises(TypeError):
        t.append(object())
    with pytest.raises(TypeError):
        TextBlock("not a font", "x")
    with pytest.raises(TypeError):
        TextBlock(red, 3)
    s = CellRichText(["a", TextBlock(red, "b")]) + ["c", TextBlock(red, "d")]
    assert [str(x) for x in s] == ["a", "b", "c", "d"]
    assert InlineFont(b=True) == InlineFont(b=True) and InlineFont() == InlineFont(b=False)
    assert InlineFont(sz="30.0").sz == 30.0
    with pytest.raises(ValueError):
        InlineFont(u="wavy")
    assert repr(InlineFont(b=True)).startswith("<openpyxl.cell.text.InlineFont object>\nParameters:\nrFont=None, charset=None, family=None, b=True, i=False,")
    assert isinstance(InlineFont(Font(name="Calibri")).rFont, str)  # the documentation's `InlineFont(font)` builds; upstream converts to str


def test_native_rich_text_reads_only_rich_cells():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = CellRichText([TextBlock(InlineFont(b=True), "a"), "b"])
    ws["B2"] = "plain"
    got = wb._native.rich_text("Sheet", "A1:C3")
    assert list(got) == [(1, 1)]
    (text0, font0), (text1, font1) = got[(1, 1)]
    assert (text0, font0["bold"], font0["name"], font0["size"]) == ("a", True, None, None) and (text1, font1) == ("b", None)


def test_rich_cell_in_a_loaded_file_with_shared_strings():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = CellRichText([TextBlock(InlineFont(b=True), "a"), "b"])
    ws["A2"] = "plain"
    again = _reload(wb)  # a loaded workbook writes the rich string through its shared-string table
    again.active["A3"] = CellRichText(["x", TextBlock(InlineFont(i=True, sz=12), "y")])
    assert re.search(r"<r><t>x</t></r><r><rPr><i/><sz val=\"12\"/></rPr><t>y</t></r>", _part(again, "xl/sharedStrings.xml"))
    back = _reload(again, rich_text=True).active
    assert [str(back[c].value) for c in ("A1", "A2", "A3")] == ["ab", "plain", "xy"]
    assert isinstance(back["A3"].value, CellRichText) and back["A3"].value[1].font.i is True and back["A3"].value[1].font.sz == 12.0


def _rich_book():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = CellRichText([TextBlock(InlineFont(b=True), "a"), "b"])
    return wb, ws


def test_a_refused_array_write_or_merge_keeps_the_record():  # m3
    wb, ws = _rich_book()
    ws["B2"] = CellRichText(["q", TextBlock(InlineFont(i=True), "r")])
    before = _bytes(wb)
    with pytest.raises(Exception):
        ws["A1"] = ArrayFormula("A1:A", "=1")
    with pytest.raises(Exception):
        ws.merge_cells("A1:A1")
    assert isinstance(ws["A1"].value, CellRichText) and isinstance(ws["B2"].value, CellRichText)
    assert _bytes(wb) == before


def test_a_refused_structural_edit_keeps_the_record():  # m3
    wb, ws = _rich_book()
    before = _bytes(wb)
    with pytest.raises(Exception):
        ws.insert_rows(1, 10**9)
    assert isinstance(ws["A1"].value, CellRichText)
    assert _bytes(wb) == before


def test_copy_worksheet_copies_the_record():  # m4
    wb, ws = _rich_book()
    cp = wb.copy_worksheet(ws)
    assert cp["A1"].value == ws["A1"].value and cp["A1"].value is not ws["A1"].value
    cp["A1"] = "z"
    assert isinstance(ws["A1"].value, CellRichText)


def test_an_unreadable_run_font_falls_back_to_that_cells_plain_text():  # m2
    wb, ws = _rich_book()
    ws["A2"] = CellRichText([TextBlock(InlineFont(b=True), "c"), "d"])
    ws["A3"] = "plain"
    src = io.BytesIO(_bytes(wb))
    out = io.BytesIO()
    with zipfile.ZipFile(src) as zi, zipfile.ZipFile(out, "w") as zo:
        for n in zi.namelist():
            d = zi.read(n)
            if n == "xl/sharedStrings.xml":
                t = d.decode()
                i = t.index("<rPr>")  # the first rich string only (A1)
                d = (t[:i] + "<rPr><bogus/>" + t[i + 5:]).encode()
            zo.writestr(n, d)
    ws2 = load_workbook(io.BytesIO(out.getvalue()), rich_text=True).active
    assert [str(c.value) for c in ws2["A"]] == ["ab", "cd", "plain"]
    assert isinstance(ws2["A2"].value, CellRichText) and ws2["A1"].value == "ab"
