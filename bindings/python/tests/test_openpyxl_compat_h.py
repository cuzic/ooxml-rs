"""ADR-0039 M3 unit H: Cell.hyperlink (write, replace, remove, read)."""

from __future__ import annotations

import io
import zipfile

import pytest

from ooxml_rs import RefusedError
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.worksheet.hyperlink import Hyperlink


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def _reload(wb):
    return load_workbook(io.BytesIO(_bytes(wb)))


def test_str_sets_target_and_fills_empty_cell():
    wb = Workbook()
    ws = wb.active
    ws["A1"].hyperlink = "https://example.com/a"
    assert ws["A1"].value == "https://example.com/a"
    h = _reload(wb).active["A1"].hyperlink
    assert (h.ref, h.target, h.location) == ("A1", "https://example.com/a", None)


def test_non_empty_cell_keeps_value_and_object_fields():
    wb = Workbook()
    ws = wb.active
    ws["B2"] = "text"
    link = Hyperlink(ref="", target="mailto:a@example.com", tooltip="tip", display="shown")
    ws["B2"].hyperlink = link
    assert link.ref == "B2"  # upstream sets the ref on the assigned object
    ws2 = _reload(wb).active
    assert ws2["B2"].value == "text"
    h = ws2["B2"].hyperlink
    assert (h.target, h.tooltip, h.display) == ("mailto:a@example.com", "tip", "shown")


def test_internal_location():
    wb = Workbook()
    ws = wb.active
    wb.create_sheet("Other")
    ws["A1"].hyperlink = Hyperlink(ref="", location="Other!B2")
    h = _reload(wb).active["A1"].hyperlink
    assert (h.target, h.location) == (None, "Other!B2")
    assert ws["A1"].value == "Other!B2"


def test_replace_and_remove_and_noop():
    wb = Workbook()
    ws = wb.active
    ws["A1"].hyperlink = "https://example.com/one"
    ws["A1"].hyperlink = "https://example.com/two"
    assert len(wb._native.hyperlinks("Sheet")) == 1
    assert ws["A1"].hyperlink.target == "https://example.com/two"
    ws["A1"].hyperlink = None
    assert ws["A1"].hyperlink is None
    before = _bytes(wb)
    ws["C3"].hyperlink = None
    assert _bytes(wb) == before


def test_replacement_is_one_native_call():
    from test_openpyxl_compat_c1 import Spy

    wb = Workbook()
    ws = wb.active
    ws["A1"].hyperlink = "https://example.com/one"
    spy = Spy(wb._native)
    object.__setattr__(wb, "_native", spy)
    ws["A1"].hyperlink = "https://example.com/two"
    writes = [c for c in spy.calls if c in ("set_hyperlink", "remove_hyperlink")]
    assert writes == ["set_hyperlink"]


def _with_range_link(ref):
    wb = Workbook()
    wb.active["A1"].hyperlink = "https://example.com/r"
    src = _bytes(wb)
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(src)) as zi, zipfile.ZipFile(out, "w") as zo:
        for n in zi.namelist():
            d = zi.read(n)
            if n == "xl/worksheets/sheet1.xml":
                d = d.replace(b'ref="A1"', f'ref="{ref}"'.encode())
            zo.writestr(n, d)
    return load_workbook(io.BytesIO(out.getvalue()))


def test_cell_inside_range_link_reads_it_and_refuses_write():
    wb = _with_range_link("A1:A3")
    ws = wb.active
    assert ws["A2"].hyperlink.ref == "A1:A3"
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        ws["A2"].hyperlink = "https://example.com/x"
    assert _bytes(wb) == before  # Err => byte-identical
    # the same cell can still be written afterwards: the session is usable
    ws["C1"].hyperlink = "https://example.com/ok"


def test_merged_non_anchor_refused_and_reads_none():
    wb = Workbook()
    ws = wb.active
    ws.merge_cells("A1:B2")
    before = _bytes(wb)
    with pytest.raises(RefusedError):
        ws["B2"].hyperlink = "https://example.com/x"
    assert _bytes(wb) == before
    assert ws["B2"].hyperlink is None
    ws["A1"].hyperlink = "https://example.com/anchor"  # the anchor works


@pytest.mark.parametrize(
    "bad",
    [Hyperlink(ref="", target="rel/file.xlsx", location="X!A1"), Hyperlink(ref=""), Hyperlink(ref="", target="https://a.example/", id="rId1")],
)
def test_unsupported_forms_change_nothing(bad):
    wb = Workbook()
    ws = wb.active
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        ws["A1"].hyperlink = bad
    assert _bytes(wb) == before


def test_bad_target_changes_nothing_and_keeps_old_link():
    wb = Workbook()
    ws = wb.active
    ws["A1"].hyperlink = "https://example.com/keep"
    before = _bytes(wb)
    with pytest.raises(Exception):
        ws["A1"].hyperlink = ""
    assert _bytes(wb) == before


def test_structural_edit_moves_the_link():  # § 10: the native keeps the link with its cell
    wb = Workbook()
    ws = wb.active
    ws["A2"].hyperlink = "https://example.com/m"
    ws.insert_rows(1)
    assert ws["A3"].hyperlink.target == "https://example.com/m"
    assert ws["A2"].hyperlink is None


def test_formula_cell_keeps_formula():  # B1: upstream fills only `_value is None`
    wb = Workbook()
    ws = wb.active
    ws["B1"] = "=A1*2"
    ws["B1"].hyperlink = "https://example.com/"
    assert ws["B1"].value == "=A1*2"
    assert ws["B1"].hyperlink.target == "https://example.com/"


def test_hash_target_is_an_internal_link():  # M1
    wb = Workbook()
    ws = wb.active
    wb.create_sheet("Sheet2")
    ws["A1"].hyperlink = "#Sheet2!A1"
    assert ws["A1"].value == "#Sheet2!A1"  # upstream's value is the target as given
    h = _reload(wb).active["A1"].hyperlink
    assert (h.target, h.location) == (None, "Sheet2!A1")


def test_none_inside_range_link_refused():  # M2
    wb = _with_range_link("A1:A3")
    ws = wb.active
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        ws["A2"].hyperlink = None
    assert _bytes(wb) == before


def test_fragment_split_and_copy_of_a_read_link():  # m2, m3
    wb = Workbook()
    ws = wb.active
    ws["A1"].hyperlink = "https://example.com/p#sec"
    h = ws["A1"].hyperlink
    assert (h.target, h.location) == ("https://example.com/p", "sec")
    ws["B1"].hyperlink = h
    h2 = ws["B1"].hyperlink
    assert (h2.target, h2.location, h2.ref) == ("https://example.com/p", "sec", "B1")


def test_malformed_ref_elsewhere_does_not_break_reads():  # n1
    wb = Workbook()
    wb.active["A1"].hyperlink = "https://example.com/a"
    src = _bytes(wb)
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(src)) as zi, zipfile.ZipFile(out, "w") as zo:
        for n in zi.namelist():
            d = zi.read(n)
            if n == "xl/worksheets/sheet1.xml":
                d = d.replace(b"</hyperlinks>", b'<hyperlink ref="ZZZ"/></hyperlinks>')
            zo.writestr(n, d)
    ws = load_workbook(io.BytesIO(out.getvalue())).active
    assert ws["A1"].hyperlink.target == "https://example.com/a"


@pytest.mark.parametrize("bad", ["#", "#Sheet 2!A1"])
def test_unparsable_hash_target_is_invalid_input_and_changes_nothing(bad):  # § 10
    from ooxml_rs import InvalidInputError

    wb = Workbook()
    ws = wb.active
    before = _bytes(wb)
    with pytest.raises(InvalidInputError):
        ws["A1"].hyperlink = bad
    assert _bytes(wb) == before
