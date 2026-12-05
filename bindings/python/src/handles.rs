//! Handles: `Mutex<Slot<T>>` + `Condvar`, GIL released while blocked (§11.1).
//!
//! Every method converts arguments with the GIL, releases it (`detach`),
//! locks, runs the Rust call, unlocks, and converts the owned result back
//! with the GIL. Never holding the GIL while blocked rules out the
//! GIL/mutex deadlock. A poisoned mutex (a panic crossed it) dead-ends the
//! handle with `("binding", "HandlePoisoned")` (§11.2), except when the panic
//! happened inside a transaction on its owner thread: that thread rolls back,
//! clears the poison and re-raises the panic (§11.2).
//!
//! Transactions (§11.2): `Slot::owner` is the thread whose transaction is
//! open. While it is set, every call from another thread waits on the condvar
//! (GIL released) inside [`run`], so every method obeys it. `save`/`to_bytes`
//! use [`run_commit`], which refuses while a transaction is open.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread::{self, ThreadId};

use pyo3::exceptions::PyRuntimeError;
use pyo3::panic::PanicException;
use pyo3::prelude::*;

use crate::errors::{CrateError, convert, convert_binding};

/// The locked state of a handle.
pub struct Slot<T> {
    /// The Rust value.
    pub value: T,
    /// The thread whose transaction is open, if any.
    pub owner: Option<ThreadId>,
    /// The journal seq at the transaction's entry (valid while `owner` is set).
    pub entry: u64,
    /// The thread whose transaction a panic ended (rolled back by [`recover`])
    /// before its `with` block exited: that exit is then a no-op.
    pub recovered: Option<ThreadId>,
}

/// What a handle needs to run transactions on its value (only the xlsx
/// `Journal` has them).
pub struct TxnOps<T> {
    /// The seq to cut back to on rollback.
    pub seq: fn(&T) -> u64,
    /// Cuts the value back to `entry`.
    pub rollback: fn(&mut T, u64) -> Result<(), ooxml_xlsx::Error>,
}

/// A `#[pyclass(frozen)]` handle body.
pub struct Handle<T> {
    /// The value. Only ever locked with the GIL released.
    pub mutex: Mutex<Slot<T>>,
    /// Waiters for the end of a transaction.
    pub condvar: Condvar,
    /// `Some` for handles that support `transaction()`.
    txn: Option<TxnOps<T>>,
    /// Test hook: the next rollback fails (1) or panics (2) instead of running.
    #[cfg(feature = "fault-injection")]
    rollback_fault: std::sync::atomic::AtomicU8,
}

impl<T> Handle<T> {
    /// A handle around an owned value, without transactions.
    pub fn new(value: T) -> Self {
        Self { mutex: Mutex::new(Slot { value, owner: None, entry: 0, recovered: None }), condvar: Condvar::new(),
            txn: None,
            #[cfg(feature = "fault-injection")]
            rollback_fault: std::sync::atomic::AtomicU8::new(0),
        }
    }

    /// A handle that supports `transaction()`.
    pub fn with_transactions(value: T, ops: TxnOps<T>) -> Self {
        Self { txn: Some(ops), ..Self::new(value) }
    }

    /// Arms a failure of the next rollback (`panic`: a panic, else an `Err`).
    #[cfg(feature = "fault-injection")]
    pub fn inject_rollback_fault(&self, panic: bool) {
        self.rollback_fault.store(if panic { 2 } else { 1 }, std::sync::atomic::Ordering::SeqCst);
    }

    /// Cuts `value` back to `entry` (through the armed fault, if any).
    fn roll_back(&self, ops: &TxnOps<T>, value: &mut T, entry: u64) -> Result<(), ooxml_xlsx::Error> {
        #[cfg(feature = "fault-injection")]
        match self.rollback_fault.swap(0, std::sync::atomic::Ordering::SeqCst) {
            1 => return Err(ooxml_xlsx::Error::InvalidStructuralBand { at: 0, count: 0 }),
            2 => panic!("injected rollback panic"),
            _ => {}
        }
        (ops.rollback)(value, entry)
    }
}

/// How a lock attempt ended.
enum Acquired<'a, T> {
    /// The lock, with no foreign transaction open.
    Ready(MutexGuard<'a, Slot<T>>),
    /// Poisoned outside a transaction: the handle is dead.
    Dead,
    /// A panic inside this thread's transaction: rolled back, owner cleared,
    /// poison cleared. Carries the rollback failure, if any.
    Recovered(Option<String>),
}

/// Rolls the owner's transaction back after a panic poisoned the mutex and
/// makes the handle usable again. The guard is already recovered.
fn recover<T>(handle: &Handle<T>, guard: &mut MutexGuard<'_, Slot<T>>) -> Option<String> {
    let entry = guard.entry;
    let failure = match &handle.txn {
        // The panic left the value mid-call: a second panic here must not
        // keep the owner set (other threads would wait forever).
        Some(ops) => match catch_unwind(AssertUnwindSafe(|| handle.roll_back(ops, &mut guard.value, entry))) {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error.to_string()),
            Err(_) => Some("the rollback panicked too".to_owned()),
        },
        None => None,
    };
    guard.recovered = guard.owner.take();
    if failure.is_none() {
        handle.mutex.clear_poison();
    }
    handle.condvar.notify_all();
    failure
}

/// Locks, waiting while another thread's transaction is open. Runs with the
/// GIL released. A poisoned mutex is recovered by the transaction's owner and
/// is `Dead` for everyone else.
fn acquire<T>(handle: &Handle<T>) -> Acquired<'_, T> {
    let me = thread::current().id();
    let mut guard = handle.mutex.lock().unwrap_or_else(|poison| poison.into_inner());
    loop {
        match guard.owner {
            Some(owner) if owner == me => {
                if handle.mutex.is_poisoned() {
                    return Acquired::Recovered(recover(handle, &mut guard));
                }
                return Acquired::Ready(guard);
            }
            // Another thread's transaction (a poisoned one too: its owner
            // recovers it and notifies).
            Some(_) => guard = handle.condvar.wait(guard).unwrap_or_else(|poison| poison.into_inner()),
            None if handle.mutex.is_poisoned() => return Acquired::Dead,
            None => return Acquired::Ready(guard),
        }
    }
}

fn poisoned_error(py: Python<'_>) -> PyErr {
    convert_binding(py, "HandlePoisoned", true, "the handle is poisoned by a panic; reopen it".into())
}

/// The error of a transaction that a panic ended (rolled back).
fn panic_error(failure: Option<String>) -> PyErr {
    match failure {
        None => PanicException::new_err("a panic inside the transaction was rolled back; the handle is usable"),
        Some(why) => PanicException::new_err(format!("a panic inside the transaction; the rollback failed: {why}")),
    }
}

/// Runs `f` on the locked value with the GIL released, then converts.
/// `sheet`/`filename` annotate the error (§11.3).
pub fn run<T, R, E, F>(
    py: Python<'_>,
    handle: &Handle<T>,
    sheet: Option<&str>,
    filename: Option<&str>,
    f: F,
) -> PyResult<R>
where
    T: Send,
    F: FnOnce(&mut T) -> Result<R, E> + Send,
    R: Send,
    E: CrateError + Send,
{
    run_labeled(py, handle, |_| sheet.map(str::to_owned), filename, f)
}

/// Like [`run`], but the sheet name that annotates an error is resolved under
/// the lock (so a sheet given by position still gets its name, §11.3).
/// `resolve` runs before `f`; `None` leaves the annotation off.
pub fn run_labeled<T, R, E, F>(
    py: Python<'_>,
    handle: &Handle<T>,
    resolve: impl FnOnce(&mut T) -> Option<String> + Send,
    filename: Option<&str>,
    f: F,
) -> PyResult<R>
where
    T: Send,
    F: FnOnce(&mut T) -> Result<R, E> + Send,
    R: Send,
    E: CrateError + Send,
{
    run_with(py, handle, false, resolve, filename, f)
}

/// [`run`] for `save`/`to_bytes`: refused with `("binding",
/// "TransactionOpen")` while a transaction is open (§11.2 Q5 (A)). A call
/// from another thread waits for the transaction first, like any call.
pub fn run_commit<T, R, E, F>(py: Python<'_>, handle: &Handle<T>, filename: Option<&str>, f: F) -> PyResult<R>
where
    T: Send,
    F: FnOnce(&mut T) -> Result<R, E> + Send,
    R: Send,
    E: CrateError + Send,
{
    run_with(py, handle, true, |_| None, filename, f)
}

fn run_with<T, R, E, F>(
    py: Python<'_>,
    handle: &Handle<T>,
    refuse_in_transaction: bool,
    resolve: impl FnOnce(&mut T) -> Option<String> + Send,
    filename: Option<&str>,
    f: F,
) -> PyResult<R>
where
    T: Send,
    F: FnOnce(&mut T) -> Result<R, E> + Send,
    R: Send,
    E: CrateError + Send,
{
    enum Outcome<R, E> {
        Ok(R),
        Err(E, Option<String>),
        Poisoned,
        TransactionOpen,
        Recovered(Option<String>),
    }
    // `Send`: only `&Handle` (Sync) and owned values cross into `detach`.
    let outcome = py.detach(|| match acquire(handle) {
        Acquired::Ready(mut guard) => {
            if refuse_in_transaction && guard.owner.is_some() {
                return Outcome::TransactionOpen;
            }
            let label = resolve(&mut guard.value);
            match f(&mut guard.value) {
                Ok(value) => Outcome::Ok(value),
                Err(error) => Outcome::Err(error, label),
            }
        }
        Acquired::Dead => Outcome::Poisoned,
        Acquired::Recovered(failure) => Outcome::Recovered(failure),
    });
    match outcome {
        Outcome::Ok(value) => Ok(value),
        Outcome::Err(error, label) => Err(convert(py, error, label.as_deref(), filename)),
        Outcome::Poisoned => Err(poisoned_error(py)),
        Outcome::TransactionOpen => Err(convert_binding(
            py,
            "TransactionOpen",
            false,
            "save and to_bytes are refused inside a transaction; leave the `with` block first".into(),
        )),
        Outcome::Recovered(failure) => Err(panic_error(failure)),
    }
}

/// Opens a transaction on the calling thread: waits (GIL released) while
/// another thread's is open, then records the owner and the entry seq.
/// `RuntimeError` when this thread already has one open.
pub fn begin<T: Send>(py: Python<'_>, handle: &Handle<T>) -> PyResult<()> {
    let Some(ops) = &handle.txn else {
        return Err(PyRuntimeError::new_err("this handle has no transactions"));
    };
    enum Outcome {
        Begun,
        Nested,
        Poisoned,
        Recovered(Option<String>),
    }
    let outcome = py.detach(|| match acquire(handle) {
        Acquired::Ready(mut guard) => {
            if guard.owner.is_some() {
                return Outcome::Nested;
            }
            guard.entry = (ops.seq)(&guard.value);
            guard.recovered = None;
            guard.owner = Some(thread::current().id());
            Outcome::Begun
        }
        Acquired::Dead => Outcome::Poisoned,
        Acquired::Recovered(failure) => Outcome::Recovered(failure),
    });
    match outcome {
        Outcome::Begun => Ok(()),
        Outcome::Nested => Err(PyRuntimeError::new_err("transactions do not nest: this thread already has one open")),
        Outcome::Poisoned => Err(poisoned_error(py)),
        Outcome::Recovered(failure) => Err(panic_error(failure)),
    }
}

/// Closes the calling thread's transaction. `failed`: the `with` block raised,
/// so the journal is first cut back to the entry seq. The owner is cleared
/// either way; a rollback that fails is the `Err`. A panic that poisoned the
/// mutex inside the transaction is rolled back and the poison cleared here
/// too: with `failed` the block's own exception (the panic) propagates, else
/// the panic is raised from here.
pub fn end<T: Send>(py: Python<'_>, handle: &Handle<T>, failed: bool) -> PyResult<()> {
    enum Outcome {
        Done,
        NotOwner,
        RollbackFailed(ooxml_xlsx::Error),
        Recovered(Option<String>),
    }
    let outcome = py.detach(|| {
        let me = thread::current().id();
        // Never waits: only the owner can end its own transaction.
        let mut guard = handle.mutex.lock().unwrap_or_else(|poison| poison.into_inner());
        if guard.owner != Some(me) {
            // A panic already rolled this transaction back and ended it.
            if guard.recovered == Some(me) {
                guard.recovered = None;
                return Outcome::Done;
            }
            return Outcome::NotOwner;
        }
        if handle.mutex.is_poisoned() {
            return Outcome::Recovered(recover(handle, &mut guard));
        }
        let entry = guard.entry;
        let rolled = catch_unwind(AssertUnwindSafe(|| match (&handle.txn, failed) {
            (Some(ops), true) => handle.roll_back(ops, &mut guard.value, entry),
            _ => Ok(()),
        }));
        // Every exit releases the owner, even when the rollback panicked
        // (other threads would wait forever otherwise).
        guard.owner = None;
        handle.condvar.notify_all();
        match rolled {
            Ok(Ok(())) => Outcome::Done,
            Ok(Err(error)) => Outcome::RollbackFailed(error),
            // The rollback did not finish: re-raise with the guard held, which
            // poisons the mutex, so every later call fails with `HandlePoisoned`.
            Err(payload) => std::panic::resume_unwind(payload),
        }
    });
    match outcome {
        Outcome::Done => Ok(()),
        Outcome::NotOwner => Err(PyRuntimeError::new_err(
            "the transaction is not open on this thread; enter and exit it on one thread",
        )),
        Outcome::RollbackFailed(error) => Err(convert(py, error, None, None)),
        // The block already raised (the panic itself, or an error after it
        // was caught): that exception propagates, the rollback is done.
        Outcome::Recovered(None) if failed => Ok(()),
        Outcome::Recovered(failure) => Err(panic_error(failure)),
    }
}
