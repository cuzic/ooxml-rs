"""Transactions and threads (ADR-0023 §11.1, §11.2, oracle 12; U8b-2).

Tests that make a thread wait on an open transaction run in a subprocess with
a timeout: a handle that waited with the GIL held would freeze the whole
interpreter (the test thread included), which only a separate process can
report as a failure instead of a hung CI job.
"""

import subprocess
import sys
import textwrap
import threading

import pytest

import ooxml_rs as R

JOIN = 30.0


def scenario(body: str, timeout: float = 60.0) -> None:
    """Runs `body` in a fresh interpreter; a deadlock fails by timeout."""
    code = "import threading, time\nimport ooxml_rs as R\n" + textwrap.dedent(body)
    try:
        done = subprocess.run(
            [sys.executable, "-I", "-c", code], capture_output=True, text=True, timeout=timeout
        )
    except subprocess.TimeoutExpired as expired:
        pytest.fail(f"deadlock: the scenario did not finish in {timeout}s\n{expired.stdout}{expired.stderr}")
    assert done.returncode == 0, done.stdout + done.stderr


def seeded() -> tuple[R.Workbook, bytes]:
    """A committed workbook with some data, and its bytes."""
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", 1), ("B1", "x"), ("A2", 2)])
    return wb, wb.to_bytes()


def kind(error) -> tuple[str, str]:
    return (error.crate, error.kind)


# --- threads without a transaction -----------------------------------------


def test_two_readers_and_a_writer_are_serialised_without_deadlock():
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", 0)])
    errors: list[BaseException] = []
    reads = [0, 0]

    def reader(i: int):
        try:
            for _ in range(150):
                assert wb.read_cell(0, "A1") is not None
                reads[i] += 1
        except BaseException as error:  # noqa: BLE001 - collected, then asserted
            errors.append(error)

    def writer():
        try:
            for n in range(1, 151):
                wb.write_cells(0, [("A1", n), (f"B{n}", n)])
        except BaseException as error:  # noqa: BLE001
            errors.append(error)

    threads = [threading.Thread(target=reader, args=(i,), daemon=True) for i in (0, 1)]
    threads.append(threading.Thread(target=writer, daemon=True))
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(JOIN)
    assert not any(thread.is_alive() for thread in threads), "deadlock"
    assert not errors, errors
    assert reads == [150, 150]
    assert wb.read_cell(0, "A1") == 150
    assert wb.read_cell(0, "B150") == 150


def test_a_handle_in_a_transaction_does_not_block_another_handle():
    a, _ = seeded()
    b = R.Workbook.new()
    seen: list[list[str]] = []
    other = threading.Thread(target=lambda: seen.append(b.sheet_names()), daemon=True)
    with a.transaction():
        a.write_cells(0, [("C1", 3)])
        other.start()
        other.join(JOIN)
        assert not other.is_alive(), "another handle waited on this transaction"
    assert seen == [["Sheet1"]]


def test_save_on_one_handle_runs_while_another_handle_reads(tmp_path):
    a = R.Workbook.new()
    a.write_cells(0, [(f"A{n}", n) for n in range(1, 400)])
    b = R.Workbook.new()
    b.write_cells(0, [("A1", "b")])
    stop = threading.Event()
    reads = [0]
    errors: list[BaseException] = []

    def reader():
        try:
            while not stop.is_set():
                assert b.read_cell(0, "A1") == "b"
                reads[0] += 1
        except BaseException as error:  # noqa: BLE001
            errors.append(error)

    thread = threading.Thread(target=reader, daemon=True)
    thread.start()
    try:
        for n in range(10):
            a.write_cells(0, [("B1", n)])
            a.save(tmp_path / f"a{n}.xlsx")
    finally:
        stop.set()
        thread.join(JOIN)
    assert not thread.is_alive() and not errors, errors
    assert reads[0] > 0
    assert R.Workbook.open(tmp_path / "a9.xlsx").read_cell(0, "B1") == 9


# --- transaction semantics ---------------------------------------------------


def test_exit_without_exception_keeps_the_edits():
    wb, _ = seeded()
    with wb.transaction():
        wb.write_cells(0, [("C1", 3)])
    assert wb.read_cell(0, "C1") == 3
    with wb.transaction():
        pass
    assert R.Workbook.from_bytes(wb.to_bytes()).read_cell(0, "C1") == 3


def test_rollback_after_a_refusal_restores_the_entry_bytes():
    wb, before = seeded()
    with pytest.raises(R.InvalidInputError):
        with wb.transaction():
            wb.write_cells(0, [("A1", 100), ("D4", "new")])
            wb.write_cells(0, [("A2", 200)])
            wb.rename_sheet(0, "bad/name")  # refused: not a legal sheet name
    assert wb.read_cell(0, "A1") == 1
    assert wb.read_cell(0, "D4") is None
    assert wb.to_bytes() == before


def test_rollback_with_structural_operations():
    wb, before = seeded()
    with pytest.raises(KeyError):
        with wb.transaction():
            wb.write_cells(0, [("A1", 100)])
            wb.insert_rows(0, 1, 2)
            wb.add_sheet("Extra")
            wb.write_cells("Extra", [("A1", "e")])
            wb.delete_rows(0, 1, 1)
            wb.insert_cols(0, "A")
            assert wb.sheet_names() == ["Sheet1", "Extra"]
            raise KeyError("boom")
    assert wb.sheet_names() == ["Sheet1"]
    assert wb.to_bytes() == before


def test_rollback_goes_back_to_the_entry_not_to_the_last_commit():
    wb, _ = seeded()
    wb.write_cells(0, [("C1", "kept")])  # logged before the transaction
    wb.write_cells(0, [("C2", "also kept")])
    with pytest.raises(KeyError):
        with wb.transaction():
            wb.write_cells(0, [("C3", "undone"), ("A1", 9)])
            raise KeyError
    assert wb.read_cell(0, "C2") == "also kept"
    assert wb.read_cell(0, "C3") is None
    assert wb.read_cell(0, "A1") == 1


def test_a_handle_is_usable_after_a_rollback_and_a_new_transaction_works():
    wb, before = seeded()
    with pytest.raises(KeyError):
        with wb.transaction():
            wb.write_cells(0, [("A1", 5)])
            raise KeyError
    with wb.transaction():
        wb.write_cells(0, [("A1", 6)])
    assert wb.to_bytes() != before
    assert wb.read_cell(0, "A1") == 6


def test_nested_transaction_on_the_owner_thread_is_a_runtime_error():
    wb, _ = seeded()
    with wb.transaction():
        wb.write_cells(0, [("C1", 1)])
        with pytest.raises(RuntimeError, match="nest"):
            with wb.transaction():
                pytest.fail("the nested block must not run")  # pragma: no cover
        # the outer transaction is untouched and still owns the handle
        wb.write_cells(0, [("C2", 2)])
    assert (wb.read_cell(0, "C1"), wb.read_cell(0, "C2")) == (1, 2)


def test_a_rolled_back_nested_attempt_still_rolls_the_outer_back():
    wb, before = seeded()
    with pytest.raises(KeyError):
        with wb.transaction():
            wb.write_cells(0, [("C1", 1)])
            with pytest.raises(RuntimeError):
                wb.transaction().__enter__()
            raise KeyError
    assert wb.to_bytes() == before


def test_exit_from_another_thread_is_a_runtime_error_and_changes_nothing():
    wb, _ = seeded()
    tx = wb.transaction()
    entered, leave = threading.Event(), threading.Event()
    failures: list[BaseException] = []

    def owner():
        try:
            with tx:
                entered.set()
                assert leave.wait(JOIN)
        except BaseException as error:  # noqa: BLE001
            failures.append(error)

    thread = threading.Thread(target=owner, daemon=True)
    thread.start()
    assert entered.wait(JOIN)
    with pytest.raises(RuntimeError, match="one thread"):
        tx.__exit__(None, None, None)
    leave.set()
    thread.join(JOIN)
    assert not thread.is_alive() and not failures, failures
    wb.write_cells(0, [("C1", 1)])  # the owner's exit released the handle


def test_other_thread_write_waits_for_the_transaction_and_survives_the_rollback():
    scenario(
        """
        wb = R.Workbook.new()
        wb.write_cells(0, [("A1", 1)])
        wb.to_bytes()
        done = threading.Event()
        def b():
            wb.write_cells(0, [("C3", "B")])
            done.set()
        t = threading.Thread(target=b, daemon=True)
        try:
            with wb.transaction():
                wb.write_cells(0, [("A2", 2)])
                t.start()
                assert not done.wait(0.5), "B finished inside A's transaction"
                assert wb.read_cell(0, "A2") == 2
                raise KeyError("boom")
        except KeyError:
            pass
        assert done.wait(20), "B never ran after A's rollback"
        t.join(20)
        assert wb.read_cell(0, "A2") is None, "A's edit survived the rollback"
        assert wb.read_cell(0, "C3") == "B", "B's write was lost"
        assert wb.read_cell(0, "A1") == 1
        """
    )


def test_other_thread_write_waits_for_the_transaction_and_follows_a_commit():
    scenario(
        """
        wb = R.Workbook.new()
        done = threading.Event()
        def b():
            wb.write_cells(0, [("B1", "B")])
            done.set()
        t = threading.Thread(target=b, daemon=True)
        with wb.transaction():
            wb.write_cells(0, [("A1", "A")])
            t.start()
            assert not done.wait(0.5)
        assert done.wait(20)
        t.join(20)
        assert (wb.read_cell(0, "A1"), wb.read_cell(0, "B1")) == ("A", "B")
        """
    )


def test_other_thread_reads_wait_too():
    scenario(
        """
        wb = R.Workbook.new()
        wb.write_cells(0, [("A1", 1)])
        seen = []
        done = threading.Event()
        def b():
            seen.append(wb.read_cell(0, "A1"))
            seen.append(wb.sheet_names())
            done.set()
        t = threading.Thread(target=b, daemon=True)
        with wb.transaction():
            wb.write_cells(0, [("A1", 2)])
            t.start()
            assert not done.wait(0.5), "a read ran inside another thread's transaction"
        assert done.wait(20)
        t.join(20)
        assert seen == [2, ["Sheet1"]], seen
        """
    )


def test_a_transaction_on_another_thread_waits_instead_of_raising():
    scenario(
        """
        wb = R.Workbook.new()
        entered = threading.Event()
        order = []
        def b():
            with wb.transaction():
                order.append("B in")
                entered.set()
                wb.write_cells(0, [("B1", "B")])
        t = threading.Thread(target=b, daemon=True)
        with wb.transaction():
            t.start()
            assert not entered.wait(0.5), "B entered while A's transaction was open"
            order.append("A in")
        assert entered.wait(20)
        t.join(20)
        assert order == ["A in", "B in"], order
        assert wb.read_cell(0, "B1") == "B"
        """
    )


# --- save inside a transaction -------------------------------------------------


def test_save_and_to_bytes_are_refused_inside_a_transaction(tmp_path):
    wb, before = seeded()
    target = tmp_path / "out.xlsx"
    with wb.transaction():
        wb.write_cells(0, [("C1", 3)])
        with pytest.raises(R.RefusedError) as caught:
            wb.to_bytes()
        assert kind(caught.value) == ("binding", "TransactionOpen")
        with pytest.raises(R.RefusedError) as caught:
            wb.save(target)
        assert kind(caught.value) == ("binding", "TransactionOpen")
        assert not target.exists()
        assert wb.read_cell(0, "C1") == 3  # the refusals changed nothing
    assert wb.to_bytes() != before  # the commit is allowed after the block
    wb.save(target)
    assert target.exists()


def test_refused_save_leaves_the_rollback_intact():
    wb, before = seeded()
    with pytest.raises(KeyError):
        with wb.transaction():
            wb.write_cells(0, [("C1", 3)])
            with pytest.raises(R.RefusedError):
                wb.to_bytes()
            raise KeyError
    assert wb.to_bytes() == before


def test_save_from_another_thread_waits_instead_of_being_refused():
    scenario(
        """
        wb = R.Workbook.new()
        out = []
        done = threading.Event()
        def b():
            out.append(wb.to_bytes())
            done.set()
        t = threading.Thread(target=b, daemon=True)
        with wb.transaction():
            wb.write_cells(0, [("A1", "A")])
            t.start()
            assert not done.wait(0.5)
        assert done.wait(20)
        t.join(20)
        assert R.Workbook.from_bytes(out[0]).read_cell(0, "A1") == "A"
        """
    )


# --- fault injection (the fault-injection wheel only) ---------------------------


def inject(wb, step: str, panic: bool = False) -> bool:
    return getattr(wb, "__inject_fault")(step, panic)


@pytest.mark.fault_injection
def test_rollback_after_an_injected_apply_failure_restores_the_entry_bytes():
    wb, before = seeded()
    with pytest.raises(R.RefusedError) as caught:
        with wb.transaction():
            wb.write_cells(0, [("A1", 100)])
            inject(wb, "Target")
            wb.write_cells(0, [("D4", 4)])  # fails at the injected step
    assert kind(caught.value) == ("xlsx", "JournalInternal")
    assert wb.read_cell(0, "A1") == 1
    assert wb.to_bytes() == before


@pytest.mark.fault_injection
def test_rollback_after_an_injected_failure_in_a_structural_operation():
    wb, before = seeded()
    with pytest.raises(R.RefusedError):
        with wb.transaction():
            wb.add_sheet("Extra")
            wb.insert_rows(0, 1, 1)
            inject(wb, "StructuralRebuild")
            wb.insert_rows(0, 1, 1)
    assert wb.sheet_names() == ["Sheet1"]
    assert wb.to_bytes() == before


@pytest.mark.fault_injection
def test_an_injected_failure_outside_a_transaction_leaves_the_handle_usable():
    wb, before = seeded()
    assert inject(wb, "Target") is False
    assert inject(wb, "Registries") is True
    with pytest.raises(R.RefusedError):
        wb.write_cells(0, [("D4", 4)])
    assert wb.to_bytes() == before


@pytest.mark.fault_injection
def test_an_unknown_step_is_rejected():
    wb = R.Workbook.new()
    with pytest.raises(ValueError, match="unknown apply step"):
        inject(wb, "Nope")


@pytest.mark.fault_injection
def test_a_panic_inside_a_transaction_rolls_back_and_the_handle_stays_usable():
    wb, before = seeded()
    with pytest.raises(BaseException) as caught:
        with wb.transaction():
            wb.write_cells(0, [("A1", 100)])
            inject(wb, "Target", True)
            wb.write_cells(0, [("D4", 4)])  # panics
    assert type(caught.value).__name__ == "PanicException"
    assert wb.read_cell(0, "A1") == 1
    assert wb.to_bytes() == before
    wb.write_cells(0, [("A1", 7)])  # not poisoned
    assert wb.read_cell(0, "A1") == 7
    with wb.transaction():  # and transactions work again
        wb.write_cells(0, [("A2", 8)])
    assert wb.read_cell(0, "A2") == 8


@pytest.mark.fault_injection
def test_a_caught_panic_ends_the_transaction_at_the_next_call():
    wb, before = seeded()
    with wb.transaction():
        wb.write_cells(0, [("A1", 100)])
        inject(wb, "Target", True)
        with pytest.raises(BaseException) as first:
            wb.write_cells(0, [("D4", 4)])
        assert type(first.value).__name__ == "PanicException"
        # The owner's next call finds the poisoned mutex: rolls back, releases
        # the handle and re-raises the panic.
        with pytest.raises(BaseException) as second:
            wb.read_cell(0, "A1")
        assert type(second.value).__name__ == "PanicException"
        # No transaction is open any more: the handle works, and so does save.
        assert wb.read_cell(0, "A1") == 1
    assert wb.to_bytes() == before


@pytest.mark.fault_injection
def test_waiting_threads_resume_after_the_owner_panics_and_recovers():
    scenario(
        """
        wb = R.Workbook.new()
        wb.write_cells(0, [("A1", 1)])
        before = wb.to_bytes()
        done = threading.Event()
        errors = []
        def b():
            try:
                wb.write_cells(0, [("C3", "B")])
            except BaseException as e:
                errors.append(e)
            done.set()
        t = threading.Thread(target=b, daemon=True)
        try:
            with wb.transaction():
                wb.write_cells(0, [("A2", 2)])
                getattr(wb, "__inject_fault")("Target", True)
                t.start()
                assert not done.wait(0.5)
                wb.write_cells(0, [("D4", 4)])
        except BaseException as e:
            assert type(e).__name__ == "PanicException", e
        assert done.wait(20), "the waiting thread never resumed"
        t.join(20)
        assert not errors, errors
        assert wb.read_cell(0, "A2") is None
        assert wb.read_cell(0, "C3") == "B"
        """
    )


@pytest.mark.fault_injection
def test_a_panic_outside_a_transaction_poisons_the_handle():
    wb, _ = seeded()
    inject(wb, "Target", True)
    with pytest.raises(BaseException) as caught:
        wb.write_cells(0, [("D4", 4)])
    assert type(caught.value).__name__ == "PanicException"
    for call in (
        lambda: wb.write_cells(0, [("A1", 1)]),
        lambda: wb.to_bytes(),
        lambda: wb.sheet_names(),
        lambda: wb.transaction().__enter__(),
    ):
        with pytest.raises(R.PoisonedError) as dead:
            call()
        assert kind(dead.value) == ("binding", "HandlePoisoned")


@pytest.mark.fault_injection
def test_a_poisoned_handle_fails_a_waiting_thread_with_poisoned_error():
    wb, _ = seeded()
    inject(wb, "Target", True)
    with pytest.raises(BaseException):
        wb.write_cells(0, [("D4", 4)])
    failure: list[BaseException] = []

    def other():
        try:
            wb.write_cells(0, [("A1", 1)])
        except BaseException as error:  # noqa: BLE001
            failure.append(error)

    thread = threading.Thread(target=other, daemon=True)
    thread.start()
    thread.join(JOIN)
    assert not thread.is_alive()
    assert isinstance(failure[0], R.PoisonedError)


# --- a failing rollback in __exit__ (M1, m1; fault-injection wheel only) --------


@pytest.mark.fault_injection
def test_a_panicking_rollback_in_exit_releases_the_owner_and_poisons_the_handle():
    scenario(
        """
        wb = R.Workbook.new()
        wb.write_cells(0, [("A1", 1)])
        seen = []
        waiting = threading.Event()
        def waiter():
            waiting.set()
            try:
                wb.read_cell(0, "A1")
                seen.append(("waiter", "returned"))
            except BaseException as e:
                seen.append(("waiter", type(e).__name__))
        w = threading.Thread(target=waiter, daemon=True)
        def worker():
            try:
                with wb.transaction():
                    wb.write_cells(0, [("A2", 2)])
                    getattr(wb, "__inject_rollback_fault")(True)
                    w.start()
                    assert waiting.wait(10)
                    time.sleep(0.5)  # the waiter is parked on the open transaction
                    assert not seen, seen
                    raise KeyError("boom")
            except BaseException as e:
                seen.append(("worker", type(e).__name__))
        t = threading.Thread(target=worker, daemon=True)
        t.start(); t.join(20)
        assert ("worker", "PanicException") in seen, seen
        w.join(20)
        assert not w.is_alive(), "the waiting thread was never woken"
        assert ("waiter", "PoisonedError") in seen, seen
        def other():
            try:
                wb.read_cell(0, "A1")
            except BaseException as e:
                seen.append(("other", type(e).__name__))
        o = threading.Thread(target=other, daemon=True)
        o.start(); o.join(20)
        assert not o.is_alive(), "another thread waits forever"
        assert ("other", "PoisonedError") in seen, seen
        try:
            wb.read_cell(0, "A1")
        except R.PoisonedError:
            pass
        else:
            raise AssertionError("the main thread's call succeeded on a poisoned handle")
        """,
        timeout=40.0,
    )


@pytest.mark.fault_injection
def test_a_failing_rollback_in_exit_chains_the_original_error_and_frees_the_handle():
    wb, _ = seeded()
    resumed = threading.Event()
    others: list = []

    def other():
        others.append(wb.read_cell(0, "A1"))
        resumed.set()

    with pytest.raises(BaseException) as caught:
        with wb.transaction():
            wb.write_cells(0, [("A2", 2)])
            getattr(wb, "__inject_rollback_fault")(False)
            t = threading.Thread(target=other, daemon=True)
            t.start()
            assert not resumed.wait(0.3)
            raise KeyError("boom")
    assert not isinstance(caught.value, KeyError)
    assert isinstance(caught.value.__cause__, KeyError)
    assert resumed.wait(JOIN)
    t.join(JOIN)
    assert others == [1]
    wb.write_cells(0, [("A3", 3)])  # usable, and no transaction is open
    with wb.transaction():
        pass
