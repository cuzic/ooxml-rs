"""ADR-0039 §2.1 and acceptance criterion 8: threads on one Workbook proxy."""

from __future__ import annotations

import threading

import ooxml_rs as R
from ooxml_rs.openpyxl import Workbook

TRIALS = 150


def _run(*targets) -> list[BaseException]:
    errors: list[BaseException] = []
    barrier = threading.Barrier(len(targets))

    def wrap(f):
        def run():
            barrier.wait()
            try:
                f()
            except BaseException as e:  # noqa: BLE001
                errors.append(e)

        return run

    threads = [threading.Thread(target=wrap(f)) for f in targets]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    return errors


def test_writer_with_renames_against_reader():
    wb = Workbook()
    ws = wb.active
    other = wb.create_sheet("Other")
    other["A1"] = "other"
    ws["A1"] = 0
    n = 200
    completed = [0]

    def writer():
        for i in range(1, n + 1):
            ws["A1"].value = i
            completed[0] = i  # published after the write returned
            if i % 20 == 0:
                ws.title = f"T{i}"

    def reader():
        while completed[0] < n:
            seen = completed[0]
            (row,) = ws.iter_rows(min_row=1, max_row=1, max_col=1, values_only=True)
            assert row[0] >= seen  # never older than a write already observed to complete
            assert ws["A1"].value >= seen
            assert len(wb.sheetnames) == 2 and ws.title.startswith(("Sheet", "T"))
            assert wb["Other"]["A1"].value == "other"  # no call reaches the wrong sheet

    assert _run(writer, reader) == []
    assert ws["A1"].value == n


def test_cell_write_against_insert_rows_never_lands_on_the_shifted_cell():
    for _ in range(TRIALS):
        wb = Workbook()
        ws = wb.active
        c = ws["A5"]
        stale = []

        def writer():
            for _ in range(50):
                try:
                    c.value = "w"
                except R.RefusedError as e:
                    stale.append(e.kind)
                    return

        def inserter():
            ws.insert_rows(1)

        assert _run(writer, inserter) == []
        assert ws["A5"].value is None  # the shifted position never got the write
        assert ws["A6"].value in ("w", None)
        assert not stale or stale == ["StaleCell"]


def test_write_against_rename_then_create_sheet_with_the_old_name():
    for _ in range(TRIALS):
        wb = Workbook()
        ws = wb.active
        c = ws["A1"]

        def writer():
            for _ in range(50):
                c.value = "w"

        def renamer():
            ws.title = "Old"
            wb.create_sheet("Sheet")

        assert _run(writer, renamer) == []
        assert wb["Sheet"]["A1"].value is None  # the new sheet with the old name never receives the write
        assert wb["Old"]["A1"].value == "w"


