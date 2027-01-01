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


def _probe(m, steps):
    """Runs `steps` on a fresh sheet of the module `m`; returns the extent and the row an append lands on."""
    ws = m.Workbook().active
    steps(ws)
    ws.append(["x"])
    row = next(r for r in range(1, ws.max_row + 1) if ws.cell(r, 1).value == "x")
    return (ws.min_row, ws.max_row, ws.min_column, ws.max_column, ws.dimensions, row)


def _both(steps):
    import openpyxl

    import ooxml_rs.openpyxl as compat

    return _probe(compat, steps), _probe(openpyxl, steps)


def _touch(ws, ref):
    ws[ref].value  # hands the cell out (upstream creates it)


def test_touched_rectangles_after_a_move_are_taller_than_one_row():  # PR 909 M2, M3, m4
    def one(ws):
        _touch(ws, "A1")
        ws.move_range("A1:A5", rows=3)
        ws.move_range("A6", cols=1)

    def two(ws):
        ws["A1"] = 1
        ws.move_range("A1:A5", rows=3)
        ws.move_range("A6", cols=1)

    def three(ws):
        ws["A1:C10"]
        ws.move_range("A5:C10", rows=1)
        ws.move_range("A6:C6", cols=5)
        ws.insert_rows(1)

    def four(ws):  # M3: moving a cell a move put there creates nothing
        ws["A1"] = 1
        ws.move_range("A1", rows=4)
        ws.move_range("A5", cols=1)

    def five(ws):
        ws["A1:C3"]
        ws.move_range("A1:C3", rows=2, cols=2)
        ws.move_range("D4", rows=-3)

    def six(ws):  # m4: the piece right of the moved columns
        ws["A1:E1"]
        ws.move_range("B1:D1", cols=9)
        ws.move_range("E1", cols=-1)

    def seven(ws):  # a touched cell nested in a touched row: the row stays covered
        ws["A1:E1"]
        ws.move_range("A1:E1", rows=5)
        _touch(ws, "B6")
        ws.move_range("A6:E6", rows=1)

    def eight(ws):  # the destination starts below the first new row of the next source
        ws["A1:E2"]
        ws.move_range("A1:E2", rows=5)
        ws.move_range("A5:E7", cols=1)

    for steps in (one, two, three, four, five, six, seven, eight):
        ours, upstream = _both(steps)
        assert ours == upstream, steps.__name__


def test_random_moves_and_appends_match_upstream():  # PR 909 M2, M3: openpyxl 3.1.5 as the oracle (insert_rows has its own differences: n3, and is in the probes above)
    import random

    import openpyxl

    import ooxml_rs.openpyxl as compat

    rng = random.Random(909)
    for _ in range(400):
        pair = [m.Workbook().active for m in (compat, openpyxl)]
        for step in range(15):
            kind = rng.choice(["touch", "set", "slice", "append", "rw", "move", "move", "move", "setmove", "insrows", "delrows", "inscols", "delcols"])
            at, amount = rng.randint(1, 9), rng.randint(1, 4)
            r, c = rng.randint(1, 9), rng.randint(1, 6)
            r2, c2 = r + rng.randint(0, 4), c + rng.randint(0, 3)
            dr, dc = rng.randint(-r + 1, 5), rng.randint(-c + 1, 4)
            k = rng.randint(1, 15)
            reads = []  # #928: what each side read through Cell.value
            for ws in pair:
                if kind == "touch":
                    reads.append(ws.cell(r, c).value)
                elif kind == "rw":  # read a cell, write a right-hand neighbour (it sits in the prefetched strip), read it again
                    reads.append((ws.cell(r, c).value, ws.cell(r, c + k).value))
                    ws.cell(r, c + k).value = step
                    reads.append(ws.cell(r, c + k).value)
                elif kind == "set":
                    ws.cell(r, c).value = step
                elif kind == "slice":
                    ws.cell(r, c).coordinate  # a cell handed out
                    list(ws.iter_rows(min_row=r, max_row=r2, min_col=c, max_col=c2))
                elif kind == "append":
                    ws.append([step])
                elif kind == "move":
                    ws.move_range(f"{openpyxl.utils.get_column_letter(c)}{r}:{openpyxl.utils.get_column_letter(c2)}{r2}", rows=dr, cols=dc)
                elif kind == "setmove":
                    ws.cell(r, c).value = step
                    ws.move_range(f"{openpyxl.utils.get_column_letter(c)}{r}:{openpyxl.utils.get_column_letter(c2)}{r2}", rows=dr, cols=dc)
                elif kind in ("insrows", "delrows", "inscols", "delcols"):  # #915: the cells upstream moves, fills and drops
                    getattr(ws, {"insrows": "insert_rows", "delrows": "delete_rows", "inscols": "insert_cols", "delcols": "delete_cols"}[kind])(at, amount)
            ours, upstream = pair
            where = (kind, r, c, r2, c2, dr, dc, at, amount)
            half = len(reads) // 2
            assert reads[:half] == reads[half:], where
            assert (ours.min_row, ours.max_row, ours.min_column, ours.max_column, ours.dimensions) == (
                upstream.min_row, upstream.max_row, upstream.min_column, upstream.max_column, upstream.dimensions,
            ), where
            assert ours._current_row == upstream._current_row, where
            cr = ours._current_row  # #914: _high holds every touched rectangle below _current_row (and nothing else)
            assert sorted(h for h in ours._high if h[2] > cr) == sorted(h for h in ours._touched if h[2] > cr), where
            assert set(ours._high) <= set(ours._touched), where
        for ws in pair:
            ws.append(["end"])
        rows = [next(i for i, v in enumerate(w.iter_rows(min_col=1, max_col=1, values_only=True), 1) if v[0] == "end") for w in pair]
        assert rows[0] == rows[1]


def test_insert_delete_track_touched_cells_like_upstream():  # #915: each reproducer from the issue
    import openpyxl

    import ooxml_rs.openpyxl as compat

    def one(ws):
        ws["B9"] = 1
        ws.insert_rows(1, 2)

    def two(ws):
        ws["A6:C9"]
        ws.delete_rows(1, 3)

    def four(ws):
        ws.insert_rows(3, 2)
        ws.append(["x"])

    def five(ws):
        ws["B2"] = 1
        ws.insert_cols(1, 2)
        ws.move_range("A1:D4", rows=1)

    for steps in (one, two, four, five):
        got = []
        for m in (compat, openpyxl):
            ws = m.Workbook().active
            steps(ws)
            got.append((ws.min_row, ws.max_row, ws.min_column, ws.max_column, ws.dimensions, ws._current_row))
        assert got[0] == got[1], steps.__name__


def test_delete_cols_leaves_no_stale_rows():
    import openpyxl

    import ooxml_rs.openpyxl as compat

    got = []
    for m in (compat, openpyxl):
        ws = m.Workbook().active
        ws["A5"] = 1
        ws.cell(7, 5).value
        ws.append([1, 1])
        ws.delete_cols(5, 3)
        ws.delete_cols(1, 3)
        ws["B3"] = 1
        got.append(ws.dimensions)
    assert got[0] == got[1]


def test_touch_scans_only_rectangles_below_the_current_row(monkeypatch):  # #914: cost per touch is independent of the rectangles above
    from ooxml_rs.openpyxl import _core

    seen = []
    real = _core._new_cells_last_row
    monkeypatch.setattr(_core, "_new_cells_last_row", lambda touched, *a: (seen.append(len(touched)), real(touched, *a))[1])
    ws = Workbook().active
    ws["A1"] = 1
    ws.move_range("A1", rows=500)
    for r in range(1, 400):
        for c in range(1, 4):
            ws.cell(r, c).value
    assert len(ws._touched) > 1000 and seen
    assert max(seen) <= 2, max(seen)
    assert len(ws._high) <= 2


def test_high_is_rebuilt_after_a_structural_op():  # #914 m1: the reviewer's sequence
    import openpyxl

    import ooxml_rs.openpyxl as compat

    got = []
    for m in (compat, openpyxl):
        ws = m.Workbook().active
        ws.cell(2, 4).value = 1
        ws.move_range("D2:F4", rows=4, cols=-1)
        ws.insert_cols(4, 1)
        ws.delete_cols(4, 2)
        before = ws._current_row
        ws.append(["x"])
        got.append((before, ws._current_row, ws.dimensions))
    assert got[0] == got[1]
    assert got[0][0] == 5


def test_cell_reads_after_far_move_use_strips_not_single_cells(monkeypatch):  # #928: counts native reads, not time
    import ooxml_rs.openpyxl as compat
    from ooxml_rs.openpyxl import _core

    ws = compat.Workbook().active
    for r in range(1, 101):
        ws.append(list(range(10)))
    ws.move_range("A1:J100", rows=100)
    calls = []
    orig = _core.Worksheet._read_native
    monkeypatch.setattr(_core.Worksheet, "_read_native", lambda self, ref: calls.append(ref) or orig(self, ref))
    got = [[ws.cell(r, c).value for c in range(1, 11)] for r in range(101, 201)]
    assert got == [list(range(10))] * 100
    assert len(calls) <= 100  # one strip per row (10 cells), not one call per cell
