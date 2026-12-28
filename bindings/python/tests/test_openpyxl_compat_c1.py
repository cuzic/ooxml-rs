"""ADR-0039 unit C1: ooxml_rs.openpyxl values, sheets, structure; acceptance criteria 1, 3, 9."""

from __future__ import annotations

import datetime as dt
import importlib
import io
import pkgutil
import subprocess
import sys

import pytest

import ooxml_rs as R
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl._submodules import SUBMODULES
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.utils.exceptions import IllegalCharacterError


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


class Spy:
    """Counts the native calls a proxy makes."""

    def __init__(self, native):
        self._n, self.calls = native, []

    def __getattr__(self, name):
        f = getattr(self._n, name)

        def call(*a, **k):
            self.calls.append(name)
            return f(*a, **k)

        return call


# ---- criterion 1: no real openpyxl involved
def test_import_does_not_load_openpyxl():
    code = "import sys, ooxml_rs.openpyxl as o; o.Workbook(); assert 'openpyxl' not in sys.modules"
    subprocess.run([sys.executable, "-I", "-c", code], check=True)


def test_errors_are_ooxml_and_not_implemented():
    assert issubclass(UnsupportedFeatureError, R.OoxmlError) and issubclass(UnsupportedFeatureError, NotImplementedError)


# ---- sheets
def test_new_workbook_sheets_and_naming():
    wb = Workbook()
    assert wb.sheetnames == ["Sheet"] and wb.active is wb["Sheet"]
    assert wb.create_sheet().title == "Sheet1" and wb.create_sheet().title == "Sheet2"
    assert wb.create_sheet("Sheet").title == "Sheet3"
    assert wb.create_sheet("First", 0).title == "First" and wb.sheetnames[0] == "First"
    cp = wb.copy_worksheet(wb["Sheet"])
    assert cp.title == "Sheet Copy" and wb.copy_worksheet(wb["Sheet"]).title == "Sheet Copy1"
    wb.move_sheet("First", offset=2)
    assert wb.sheetnames.index("First") == 2
    ws = wb["Sheet1"]
    ws.title = "Renamed"
    assert wb["Renamed"] is ws and "Sheet1" not in wb
    wb.remove(ws)
    with pytest.raises(R.RefusedError) as e:
        ws["A1"]
    assert e.value.kind == "SheetGone"
    with pytest.raises(KeyError):
        wb["Renamed"]
    with pytest.raises(ValueError):
        wb.create_sheet("a/b")


def test_active_sheet_fails_closed_until_native_support():
    wb = Workbook()
    wb.create_sheet("B")
    assert wb.active is wb["Sheet"]
    if not hasattr(wb._native, "set_active_sheet"):
        with pytest.raises(UnsupportedFeatureError):
            wb.active = wb["B"]
        with pytest.raises(UnsupportedFeatureError):
            load_workbook(io.BytesIO(_save(wb))).active


@pytest.mark.skipif(not hasattr(R.Workbook.new(), "set_active_sheet"), reason="G-R6/G-W7 not in this build")
def test_active_index_survives_sheet_ops_as_upstream():
    # the names and signatures of the native methods are a guess until that PR is on main (review m4)
    wb = Workbook()
    wb.create_sheet("S", 0)
    assert wb.active.title == "S"
    wb.move_sheet("S", 1)
    wb.copy_worksheet(wb["Sheet"])
    assert wb.active.title == "Sheet"  # upstream never changes the index
    wb.active = 1
    wb.remove(wb.worksheets[0])
    assert wb.active.title == "Sheet Copy"
    assert load_workbook(io.BytesIO(_save(wb))).active.title == "Sheet Copy"


def test_move_sheet_matches_upstream_over_many_offsets():
    openpyxl = pytest.importorskip("openpyxl")
    for target in ("Sheet", "B", "C"):
        for off in range(-6, 7):
            up, ours = openpyxl.Workbook(), Workbook()
            for w in (up, ours):
                w.create_sheet("B")
                w.create_sheet("C")
                w.move_sheet(target, off)
            assert ours.sheetnames == up.sheetnames, (target, off)


def test_foreign_worksheets_are_refused_unchanged():
    a, b = Workbook(), Workbook()
    a.active["A1"] = "from a"
    b.active["A1"] = "from b"
    before = _bytes(b)
    for call in (b.remove, b.copy_worksheet, b.index, b.move_sheet):
        with pytest.raises(ValueError):
            call(a["Sheet"])
        assert _bytes(b) == before
    assert b.sheetnames == ["Sheet"] and b["Sheet"]["A1"].value == "from b"


def test_append_is_all_or_nothing():
    for bad in (dt.date(1800, 1, 1), dt.timedelta(hours=-1)):
        wb = Workbook()
        ws = wb.active
        ws["A1"] = "keep"
        before = _bytes(wb)
        with pytest.raises(Exception):
            ws.append([1, 2, bad])
        assert _bytes(wb) == before
        assert ws.max_row == 1
        ws.append(["next"])  # _current_row did not move either
        assert ws["A2"].value == "next"


def test_data_only_save_is_refused_and_session_formulas_read_as_the_native_does():
    wb = Workbook()
    wb.active["A1"] = "=1+1"
    do = load_workbook(io.BytesIO(_save(wb)), data_only=True)
    before = _bytes(do)
    sink = io.BytesIO()
    with pytest.raises(UnsupportedFeatureError, match="data_only"):
        do.save(sink)
    assert sink.getvalue() == b"" and _bytes(do) == before


def test_formula_keeps_one_equals_stripped_and_double_equals_is_refused_unchanged():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "=1+1"
    assert wb._native.read_formula("Sheet", "A1").text == "1+1"
    before = _bytes(wb)
    with pytest.raises(R.InvalidInputError):  # formula text "=x" is not a formula (Open question in the PR)
        ws["A2"] = "==x"
    assert _bytes(wb) == before


def _save(wb) -> bytes:
    out = io.BytesIO()
    wb.save(out)
    return out.getvalue()


# ---- values
def test_value_binding_roundtrip():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    ws["A2"] = 2.5
    ws["A3"] = "text"
    ws["A4"] = True
    ws["A5"] = "=A1+A2"
    ws["A6"] = "#N/A"
    ws["A7"] = None
    ws["A8"] = "="
    wb2 = load_workbook(io.BytesIO(_save(wb)))
    ws2 = wb2["Sheet"]
    assert [ws2.cell(r, 1).value for r in range(1, 9)] == [1, 2.5, "text", True, "=A1+A2", "#N/A", None, "="]
    assert [ws2.cell(r, 1).data_type for r in (1, 2, 3, 4, 5, 6, 7)] == ["n", "n", "s", "b", "f", "e", "n"]
    assert load_workbook(io.BytesIO(_save(wb)), data_only=True)["Sheet"]["A5"].value is None
    with pytest.raises(ValueError, match="Cannot convert"):
        ws["B1"] = object()
    with pytest.raises(IllegalCharacterError):
        ws["B1"] = "a\x01b"


def test_dates_use_upstream_formats_and_keep_a_date_format():
    ws = Workbook().active
    ws["A1"] = dt.datetime(2024, 3, 5, 13, 45, 10)
    ws["A2"] = dt.date(2024, 3, 5)
    ws["A3"] = dt.time(13, 45, 10)
    ws["A4"] = dt.timedelta(hours=30)
    assert [ws.cell(r, 1).number_format for r in range(1, 5)] == [
        "yyyy-mm-dd h:mm:ss", "yyyy-mm-dd", "h:mm:ss", "[hh]:mm:ss"]
    ws["B1"].number_format = "dd/mm/yyyy"
    ws["B1"] = dt.time(1, 2, 3)
    assert ws["B1"].number_format == "dd/mm/yyyy"
    assert ws["A1"].value == dt.datetime(2024, 3, 5, 13, 45, 10) and ws["A1"].data_type == "d"
    assert ws["A1"].is_date


def test_number_format_missing_cell_is_general():
    ws = Workbook().active
    assert ws["C3"].number_format == "General"
    ws["C3"].number_format = "0.00%"
    assert ws["C3"].number_format == "0.00%"


# ---- structure
def test_iteration_dimensions_and_append():
    ws = Workbook().active
    assert (ws.max_row, ws.max_column, ws.dimensions) == (1, 1, "A1:A1") and list(ws.iter_rows()) == []
    ws.append([1, 2, 3])
    ws.append({"B": "x", 4: "y"})
    assert list(ws.values) == [(1, 2, 3, None), (None, "x", None, "y")]
    assert (ws.max_row, ws.max_column, ws.dimensions) == (2, 4, "A1:D2")
    assert [[c.coordinate for c in r] for r in ws["A1:B2"]] == [["A1", "B1"], ["A2", "B2"]]
    assert [c.value for c in ws["B"]] == [2, "x"]
    assert [tuple(c) for c in ws.iter_cols(max_col=1, values_only=True)] == [(1, None)]
    ws["C10"]  # a read creates the cell upstream, so it counts
    assert ws.max_row == 10
    ws.append([0])
    assert ws["A11"].value == 0
    ws.delete_rows(1, 5)
    assert ws.max_row == 6 and ws["A6"].value == 0
    with pytest.raises(TypeError):
        ws.append(5)


def test_structure_rewrites_references_and_loaded_append():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    ws["B1"] = "=A1"
    ws.insert_cols(1)
    assert ws["C1"].value == "=B1"
    wb2 = load_workbook(io.BytesIO(_save(wb)))
    wb2["Sheet"].append(["tail"])  # upstream: below the stored rows
    assert wb2["Sheet"]["A2"].value == "tail"


def test_read_only():
    wb = load_workbook(io.BytesIO(_save(Workbook())), read_only=True)
    ws = wb["Sheet"]
    before = _bytes(wb)
    with pytest.raises(AttributeError):
        ws["A1"].value = 1
    with pytest.raises(AttributeError):
        ws.append([1])
    with pytest.raises(TypeError, match="read-only"):
        wb.save(io.BytesIO())
    assert _bytes(wb) == before


def test_flags():
    with pytest.raises(UnsupportedFeatureError):
        Workbook(write_only=True)
    with pytest.raises(UnsupportedFeatureError):
        load_workbook(io.BytesIO(_save(Workbook())), rich_text=True)
    load_workbook(io.BytesIO(_save(Workbook())), keep_vba=True, keep_links=False)


# ---- criterion 3: unsupported attributes fail at the access, naming the upstream attribute
UNSUPPORTED = {
    "Workbook": ["defined_names", "properties", "named_styles", "add_named_style", "create_chartsheet", "calculation", "security"],
    "Worksheet": [
        "merge_cells", "unmerge_cells", "merged_cells", "freeze_panes", "column_dimensions", "row_dimensions",
        "move_range", "add_chart", "add_image", "conditional_formatting", "data_validations", "add_data_validation",
        "auto_filter", "print_area", "sheet_properties", "page_setup", "protection", "sheet_view", "add_table",
        "sheet_state", "sheet_format", "print_title_rows", "print_title_cols", "tables", "page_margins",
    ],
    "Cell": ["font", "fill", "border", "alignment", "protection", "style", "hyperlink", "comment", "offset", "has_style"],
}


def _objects():
    wb = Workbook()
    ws = wb.active
    return {"Workbook": wb, "Worksheet": ws, "Cell": ws["A1"]}


@pytest.mark.parametrize("cls", UNSUPPORTED)
def test_unsupported_attributes_raise_at_access(cls):
    obj = _objects()[cls]
    for name in UNSUPPORTED[cls]:
        with pytest.raises(UnsupportedFeatureError, match=rf"{cls}\.{name} is not supported") as e:
            getattr(obj, name)
        assert isinstance(e.value, NotImplementedError)
        with pytest.raises(UnsupportedFeatureError):
            setattr(obj, name, 1)


def test_unsupported_assignment_changes_nothing():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    before = _bytes(wb)
    for obj, name in ((ws, "freeze_panes"), (ws["A1"], "font"), (wb, "properties")):
        with pytest.raises(UnsupportedFeatureError):
            setattr(obj, name, "B2")
    assert _bytes(wb) == before


def test_unsupported_modules():
    with pytest.raises(UnsupportedFeatureError, match="openpyxl.styles.Alignment"):
        from ooxml_rs.openpyxl.styles import Alignment  # noqa: F401
    chart = importlib.import_module("ooxml_rs.openpyxl.chart")  # the import itself works
    with pytest.raises(UnsupportedFeatureError):
        chart.BarChart
    importlib.import_module("ooxml_rs.openpyxl.chart.bar_chart")
    from ooxml_rs.openpyxl.styles import numbers  # a known submodule is not an attribute error  # noqa: F401


def test_every_upstream_submodule_has_a_module_object():
    openpyxl = pytest.importorskip("openpyxl")
    assert openpyxl.__version__ == "3.1.5"
    names = sorted(
        n[len("openpyxl."):]
        for _, n, _ in pkgutil.walk_packages(openpyxl.__path__, "openpyxl.", onerror=lambda n: None)
        if not any(p.startswith("_") for p in n.split("."))
    )
    assert names == sorted(SUBMODULES)
    for n in names:
        importlib.import_module("ooxml_rs.openpyxl." + n)


def test_utils_match_upstream():
    pytest.importorskip("openpyxl")
    from openpyxl.utils import cell as up

    from ooxml_rs.openpyxl.utils import cell as ours

    for s in ["A1", "$B$2", "A1:C3", "A:C", "2:5", "AA10:AB11", "XFD1048576"]:
        assert ours.range_boundaries(s) == up.range_boundaries(s)
    for n in (1, 26, 27, 702, 703, 18278):
        assert ours.get_column_letter(n) == up.get_column_letter(n)
    assert ours.coordinate_to_tuple("AB12") == up.coordinate_to_tuple("AB12")
    with pytest.raises(ValueError):
        ours.range_boundaries("A1:2")


def test_is_date_format_matches_upstream():
    pytest.importorskip("openpyxl")
    from openpyxl.styles.numbers import is_date_format as up

    from ooxml_rs.openpyxl._core import is_date_format

    for f in ["General", "0.00", "yyyy-mm-dd", "h:mm AM/PM", "[hh]:mm", '0.0"d"', "[Red]0.00", "dd/mm/yyyy;@", "_(* #,##0_)", "0 \\d", "[$-409]mmm"]:
        assert is_date_format(f) == up(f), f


# ---- criterion 9: a stale proxy refuses and changes nothing
def _scenario(stale_line: bool) -> bytes:
    wb = Workbook()
    ws = wb.active
    ws["A5"] = "moved"
    c = ws["A5"]
    ws.insert_rows(1)
    if stale_line:
        with pytest.raises(R.RefusedError) as e:
            c.value = 1
        assert e.value.kind == "StaleCell"
        with pytest.raises(R.RefusedError):
            c.value  # a read refuses too
    return _bytes(wb)


def test_stale_cell_saved_bytes_identical_to_not_running_the_line():
    assert _scenario(True) == _scenario(False)


def test_proxies_made_after_the_edit_work():
    ws = Workbook().active
    ws["A5"] = "moved"
    ws.insert_rows(1)
    assert ws["A6"].value == "moved"
    ws["A6"].value = "new"
    assert [r[0].value for r in ws.iter_rows(min_row=5, max_row=6)] == [None, "new"]


# ---- prefetch invalidation is per written cell
def test_prefetch_is_dropped_per_written_cell():
    wb = Workbook()
    ws = wb.active
    ws.append([1, 2, 3])
    ws.append([4, 5, 6])
    spy = Spy(wb._native)
    object.__setattr__(wb, "_native", spy)
    assert list(ws.iter_rows(values_only=True)) == [(1, 2, 3), (4, 5, 6)]
    reads = spy.calls.count("read_range")
    assert reads >= 1
    ws["B2"].value = 99
    assert ws["A1"].value == 1  # served from the prefetch
    assert spy.calls.count("read_range") == reads
    assert ws["B2"].value == 99  # fresh
    assert spy.calls.count("read_range") == reads + 1
    ws.insert_rows(1)  # structural edits clear every prefetch
    assert ws["A2"].value == 1
    assert spy.calls.count("read_range") == reads + 2


# ---- Err => byte-identical for the refusals the layer adds
def test_layer_refusals_change_nothing():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "x"
    gone = wb.create_sheet("Gone")
    wb.remove(gone)
    before = _bytes(wb)
    attempts = [
        lambda: ws.__setitem__("B1", "a\x00b"),
        lambda: ws.__setitem__("B1", object()),
        lambda: ws.cell(0, 1, 1),
        lambda: ws.append(7),
        lambda: gone["A1"],
        lambda: setattr(ws, "title", "a:b"),
        lambda: wb.create_sheet("a[b"),
        lambda: ws.move_range,
        lambda: wb.__getitem__("Nope"),
    ]
    for f in attempts:
        with pytest.raises(Exception):
            f()
        assert _bytes(wb) == before
