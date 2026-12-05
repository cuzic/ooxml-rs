//! The public window onto the Journal (ADR-0023 U8a, §11.1, §11.2).
//!
//! [`Journal`] wraps the crate-internal journal and only calls its
//! `pub(crate)` methods: no state or rule of the Journal lives here. Every
//! method returns [`crate::Result`]: the one conversion from the internal
//! error is [`lift`].

use std::path::Path;
use std::sync::Arc;

use ooxml_core::Package;

use super::ids::{Axis, StepKind};
use super::op::{Api, DeleteMode, OpInput, OpKind, SheetCall};
use super::range_writes::write_value;
use super::{Journal as Inner, JournalError};
use crate::error::{Error, Result, TruncateRefusal};
use crate::{
    CellIndex, CellRange, CellWrite, DefinedName, RangeRead, ReadOptions, ResolvedName, SheetRef, UsedRange,
    Workbook,
};

/// An editing session over one workbook: ops are validated on a shadow
/// workbook, logged, and applied to the original bytes only by
/// [`Journal::to_bytes`] (the commit). The log can be cut back with
/// [`Journal::truncate`], which is the undo of a transaction (ADR-0023
/// §11.2).
///
/// Every method returns an owned value. A method that returns `Err` has
/// changed nothing: [`Journal::to_bytes`] and [`Journal::current_seq`] are
/// what they were before the call, except for [`Error::JournalInternal`]
/// (the call was undone by replay, so the Journal is as it was) and
/// [`Error::JournalBroken`] (see its doc).
///
/// `Journal` is `Send`, not `Sync`.
pub struct Journal {
    inner: Inner,
    api: Api,
}

impl std::fmt::Debug for Journal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Journal").field("current_seq", &self.current_seq()).finish_non_exhaustive()
    }
}

const _: () = {
    fn assert_send<T: Send>() {}
    let _ = assert_send::<Journal>;
};

/// The one conversion of the internal error to the public one.
fn lift(e: JournalError) -> Error {
    match e {
        JournalError::Op(e) => e,
        JournalError::Unsupported { op, reason } => Error::JournalUnsupported { op, reason },
        JournalError::Internal { seq, source } => Error::JournalInternal { seq, source: Box::new(source) },
        JournalError::StaleHandle { .. } => Error::StaleHandle,
        JournalError::Broken { at } => Error::JournalBroken { at },
        JournalError::TruncateBeforeCommit { seq, committed } => {
            Error::TruncateRefused { seq, reason: TruncateRefusal::BeforeCommit { committed } }
        }
        JournalError::TruncateInsideCall { seq, call_end } => {
            Error::TruncateRefused { seq, reason: TruncateRefusal::InsideCall { call_end } }
        }
        JournalError::TruncatePastEnd { seq, last } => {
            Error::TruncateRefused { seq, reason: TruncateRefusal::PastEnd { last } }
        }
    }
}

impl Journal {
    fn wrap(inner: Inner) -> Journal {
        Journal { inner, api: Api::Native }
    }

    /// Opens the workbook at `path` as the Base of a new Journal.
    ///
    /// # Errors
    /// Any error of [`Workbook::open`] (I/O, a package or workbook that does
    /// not load).
    pub fn open(path: impl AsRef<Path>) -> Result<Journal> {
        let bytes = std::fs::read(path).map_err(ooxml_core::Error::from)?;
        Journal::from_bytes(bytes)
    }

    /// Opens the workbook in `bytes` as the Base of a new Journal.
    ///
    /// # Errors
    /// Any error of [`Workbook::from_bytes`].
    pub fn from_bytes(bytes: impl Into<Arc<[u8]>>) -> Result<Journal> {
        Inner::open(bytes).map(Journal::wrap)
    }

    /// A Journal over the template of [`Workbook::new`] (one empty sheet
    /// `Sheet1`).
    pub fn new() -> Result<Journal> {
        Journal::from_bytes(Workbook::new()?.to_bytes()?)
    }

    /// Commits: the workbook with every logged op applied. The output
    /// becomes the new Base and the log is empty afterwards, so ops before
    /// this call can no longer be truncated ([`TruncateRefusal::BeforeCommit`]).
    /// With no op since the last commit it is the Base bytes.
    pub fn to_bytes(&mut self) -> Result<Vec<u8>> {
        self.inner.save().map_err(lift)
    }

    /// Commits as [`Journal::to_bytes`] and writes the result to `path`
    /// atomically (a temporary file next to it, synced, then renamed; the
    /// same writer as `Workbook::save`). A failure to write leaves no partial
    /// file; the commit itself has happened.
    pub fn save(&mut self, path: impl AsRef<Path>) -> Result<()> {
        let bytes = self.to_bytes()?;
        Package::from_bytes(bytes)?.save(path)?;
        Ok(())
    }

    /// The `seq` of the last op taken, or the commit mark if none is live
    /// since (0 for a Journal that took none and never committed). It is
    /// the largest value [`Journal::truncate`] accepts, and the next op's
    /// `seq` is greater. So `let e = j.current_seq();` at the entry of a
    /// transaction and `j.truncate(e)` on failure put the Journal back to the
    /// entry state, unless [`Journal::to_bytes`] committed in between.
    ///
    /// A sheet call the sequential API takes as a no-op (`move_sheet(i, i)`,
    /// a rename to the same name) is not logged and leaves this unchanged.
    pub fn current_seq(&self) -> u64 {
        self.inner.current_seq()
    }

    /// Cuts the log to the ops with `seq' <= seq` and puts the workbook back.
    ///
    /// # Errors
    /// [`Error::TruncateRefused`] (nothing changed) for a `seq` below the
    /// commit mark, past the last op, or inside a call of several ops;
    /// [`Error::JournalBroken`] for `seq` above the commit mark of a broken
    /// Journal; [`Error::JournalInternal`] if the replay failed (the Journal
    /// is then broken at the commit mark).
    pub fn truncate(&mut self, seq: u64) -> Result<()> {
        self.inner.truncate(seq).map_err(lift)
    }

    /// Marks the ops taken from now on as coming from the Python binding.
    ///
    /// The two range writes ([`Journal::write_changed_cells`],
    /// [`Journal::clear_range`]) still mark theirs native: their internal
    /// call fixes the origin.
    #[doc(hidden)]
    pub fn set_api_python(&mut self) {
        self.api = Api::Python;
    }

    // ---- reads ----

    /// The sheet names in workbook order (every kind of sheet), as of the
    /// last settled call. After a call that panicked, the next call undoes it
    /// first; this method does not.
    pub fn sheet_names(&self) -> Vec<String> {
        self.inner.shadow().sheet_names().map(str::to_owned).collect()
    }

    /// Whether the workbook uses the 1904 date system.
    pub fn date1904(&mut self) -> Result<bool> {
        self.enter()?;
        self.inner.shadow.date1904()
    }

    /// As [`Workbook::used_range`].
    pub fn used_range(&mut self, sheet: SheetRef<'_>, mode: UsedRange) -> Result<Option<CellRange>> {
        let sheet = self.resolve(sheet)?;
        self.inner.used_range(sheet, mode).map_err(lift)
    }

    /// As [`Workbook::first_free_row`].
    pub fn first_free_row(
        &mut self, sheet: SheetRef<'_>, column: Option<u32>, mode: UsedRange,
    ) -> Result<Option<u32>> {
        let sheet = self.resolve(sheet)?;
        self.inner.first_free_row(sheet, column, mode).map_err(lift)
    }

    /// As [`Workbook::read_range`], on the state the logged ops give.
    pub fn read_range(&mut self, sheet: SheetRef<'_>, range: CellRange, options: &ReadOptions) -> Result<RangeRead> {
        let sheet = self.resolve(sheet)?;
        self.inner.read_range(sheet, range, options).map_err(lift)
    }

    /// As [`Workbook::defined_names`].
    pub fn defined_names(&mut self) -> Result<Vec<DefinedName>> {
        self.enter()?;
        self.inner.shadow.defined_names()
    }

    /// As [`Workbook::resolve_defined_name`].
    pub fn resolve_defined_name(&mut self, name: &str, scope: Option<SheetRef<'_>>) -> Result<ResolvedName> {
        self.enter()?;
        self.inner.shadow.resolve_defined_name(name, scope)
    }

    /// As [`Workbook::edit_refusal`]; a broken Journal reports
    /// [`Error::JournalBroken`].
    pub fn edit_refusal(&self) -> Option<Error> {
        if self.inner.broken {
            return Some(Error::JournalBroken { at: self.inner.commit_mark });
        }
        self.inner.shadow().edit_refusal()
    }

    // ---- writes ----

    /// As [`Workbook::write_cells`]: one atomic batch, one op. A
    /// [`CellWrite::FormulaWithResult`] item is [`Error::JournalUnsupported`].
    pub fn write_cells(&mut self, sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)]) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        let cells = writes
            .iter()
            .map(|(at, w)| Ok((*at, write_value(w)?)))
            .collect::<std::result::Result<Vec<_>, JournalError>>()
            .map_err(lift)?;
        self.append(sheet, OpKind::WriteCells { cells, groups: false })
    }

    /// As [`Workbook::write_changed_cells`]: returns how many cells it wrote.
    pub fn write_changed_cells(&mut self, sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)]) -> Result<usize> {
        let sheet = self.resolve(sheet)?;
        self.inner.write_changed_cells(sheet, writes).map_err(lift)
    }

    /// As [`Workbook::clear_range`]: returns how many cells it cleared.
    pub fn clear_range(&mut self, sheet: SheetRef<'_>, range: CellRange) -> Result<usize> {
        let sheet = self.resolve(sheet)?;
        self.inner.clear_range(sheet, range).map_err(lift)
    }

    /// As `Workbook::add_sheet`. The rewrite report of the sequential call
    /// is not returned.
    pub fn add_sheet(&mut self, name: &str, position: usize) -> Result<()> {
        self.append(0, OpKind::Sheet(SheetCall::Add { name: name.into(), position, id: None }))
    }

    /// As `Workbook::rename_sheet`.
    pub fn rename_sheet(&mut self, sheet: &str, new_name: &str) -> Result<()> {
        self.append(0, OpKind::Sheet(SheetCall::Rename { name: sheet.into(), new_name: new_name.into() }))
    }

    /// As `Workbook::delete_sheet`.
    pub fn delete_sheet(&mut self, sheet: &str) -> Result<()> {
        self.append(0, OpKind::Sheet(SheetCall::Delete { name: sheet.into(), mode: DeleteMode::Lenient }))
    }

    /// As `Workbook::move_sheet`.
    pub fn move_sheet(&mut self, from: usize, to: usize) -> Result<()> {
        self.append(from, OpKind::Sheet(SheetCall::Move { to }))
    }

    /// As `Worksheet::insert_rows` (0-based `at`).
    pub fn insert_rows(&mut self, sheet: SheetRef<'_>, at: u32, count: u32) -> Result<()> {
        self.structural(sheet, Axis::Row, StepKind::Insert, at, count)
    }

    /// As `Worksheet::delete_rows` (0-based `at`).
    pub fn delete_rows(&mut self, sheet: SheetRef<'_>, at: u32, count: u32) -> Result<()> {
        self.structural(sheet, Axis::Row, StepKind::Delete, at, count)
    }

    /// As `Worksheet::insert_cols` (0-based `at`).
    pub fn insert_cols(&mut self, sheet: SheetRef<'_>, at: u32, count: u32) -> Result<()> {
        self.structural(sheet, Axis::Col, StepKind::Insert, at, count)
    }

    /// As `Worksheet::delete_cols` (0-based `at`).
    pub fn delete_cols(&mut self, sheet: SheetRef<'_>, at: u32, count: u32) -> Result<()> {
        self.structural(sheet, Axis::Col, StepKind::Delete, at, count)
    }

    // ---- private ----

    fn structural(&mut self, sheet: SheetRef<'_>, axis: Axis, kind: StepKind, at: u32, count: u32) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Structural { axis, kind, at, count })
    }

    fn append(&mut self, sheet: usize, kind: OpKind) -> Result<()> {
        self.inner.append(self.api, OpInput { sheet, kind }).map(drop).map_err(lift)
    }

    /// A broken Journal refuses; a stale shadow is settled first.
    fn enter(&mut self) -> Result<()> {
        if self.inner.broken {
            return Err(Error::JournalBroken { at: self.inner.commit_mark });
        }
        self.inner.settle().map_err(lift)
    }

    /// A sheet reference as an index of the settled shadow.
    fn resolve(&mut self, sheet: SheetRef<'_>) -> Result<usize> {
        self.enter()?;
        match sheet {
            SheetRef::Name(name) => self.inner.shadow().sheet_index(name),
            SheetRef::Index(i) if i < self.inner.shadow().sheet_names().count() => Ok(i),
            SheetRef::Index(i) => Err(Error::NoSuchSheet(format!("#{i}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::ids::{HandleId, SheetId};

    #[test]
    fn lift_maps_every_journal_error() {
        let k = |e: JournalError| lift(e).kind();
        assert_eq!(k(JournalError::Op(Error::NoStylesPart)), "NoStylesPart");
        assert_eq!(k(JournalError::Unsupported { op: "o", reason: "r" }), "JournalUnsupported");
        assert_eq!(k(JournalError::Internal { seq: 3, source: Error::NoStylesPart }), "JournalInternal");
        assert_eq!(k(JournalError::StaleHandle { id: HandleId::Sheet(SheetId::Base(1)) }), "StaleHandle");
        assert_eq!(k(JournalError::Broken { at: 2 }), "JournalBroken");
        for e in [
            JournalError::TruncateBeforeCommit { seq: 1, committed: 2 },
            JournalError::TruncateInsideCall { seq: 1, call_end: 2 },
            JournalError::TruncatePastEnd { seq: 3, last: 2 },
        ] {
            assert_eq!(k(e), "TruncateRefused");
        }
        let Error::JournalInternal { seq, source } = lift(JournalError::Internal { seq: 3, source: Error::NoStylesPart })
        else {
            panic!("Internal")
        };
        assert_eq!((seq, source.kind()), (3, "NoStylesPart"));
        assert!(matches!(
            lift(JournalError::TruncatePastEnd { seq: 3, last: 2 }),
            Error::TruncateRefused { seq: 3, reason: TruncateRefusal::PastEnd { last: 2 } }
        ));
        assert!(matches!(lift(JournalError::Broken { at: 2 }), Error::JournalBroken { at: 2 }));
    }

    #[test]
    fn api_python_marks_later_ops() {
        use crate::journal::op::Origin;
        let mut j = Journal::new().unwrap();
        j.write_cells(SheetRef::Index(0), &[(CellIndex { row: 0, col: 0 }, CellWrite::Number(1.0))]).unwrap();
        j.set_api_python();
        j.write_cells(SheetRef::Index(0), &[(CellIndex { row: 1, col: 0 }, CellWrite::Number(2.0))]).unwrap();
        let apis: Vec<Api> = j
            .inner
            .log()
            .iter()
            .map(|o| {
                let Origin::Session { api, .. } = o.origin;
                api
            })
            .collect();
        assert_eq!(apis, [Api::Native, Api::Python]);
    }
}
