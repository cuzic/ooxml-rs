"""Fault-injection build: the hook arms, and reads never trip it (U7 level,
restored by U8b-2 on the public `Journal::inject_fault`).

Runs against the fault-injection wheel only. Tests that make an armed fault
fire (rollback after an injected failure or panic) are in
`test_transactions.py`.
"""

import pytest

import ooxml_rs as R


@pytest.mark.fault_injection
def test_inject_fault_arms_and_reads_ignore_it():
    wb = R.Workbook.new()
    inject = getattr(wb, "__inject_fault")
    assert inject("Registries", False) is False
    assert inject("Target", False) is True
    assert wb.sheet_names() == ["Sheet1"]
    assert wb.read_range(0, "A1:B2") == [[None, None], [None, None]]
    assert R.Workbook.from_bytes(wb.to_bytes()).sheet_names() == ["Sheet1"]


@pytest.mark.fault_injection
def test_inject_fault_rejects_unknown_steps():
    wb = R.Workbook.new()
    with pytest.raises(ValueError, match="unknown apply step"):
        getattr(wb, "__inject_fault")("Nope", False)


@pytest.mark.fault_injection
def test_an_armed_fault_fires_on_the_next_edit_and_is_undone():
    wb = R.Workbook.new()
    before = wb.to_bytes()
    getattr(wb, "__inject_fault")("Target", False)
    with pytest.raises(R.RefusedError) as caught:
        wb.write_cells(0, [("A1", 1)])
    assert (caught.value.crate, caught.value.kind) == ("xlsx", "JournalInternal")
    assert wb.to_bytes() == before
