"""Fault-injection build: the wheel built with `fault-injection` still runs
journal sessions (U8b-1).

Runs against the fault-injection wheel only. The Journal has no public fault
hook yet (transaction rollback tests that arm one are U8b-2), so this pins
that the feature build edits, saves and reopens like the release wheel.
"""

import pytest

import ooxml_rs as R


@pytest.mark.fault_injection
def test_fault_injection_wheel_edits_and_saves():
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", 1), ("B1", "x")])
    again = R.Workbook.from_bytes(wb.to_bytes())
    assert again.read_range(0, "A1:B1") == [[1, "x"]]
    assert not hasattr(again, "__inject_fault")
