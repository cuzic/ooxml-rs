//! The public window onto the Journal (ADR-0023 U8a, §11.1, §11.2).
//!
//! [`Journal`] wraps the crate-internal journal and only calls its
//! `pub(crate)` methods: no state or rule of the Journal lives here. Every
//! method returns [`crate::Result`]: the one conversion from the internal
//! error is [`lift`].

use std::path::Path;
use std::sync::Arc;

use super::ids::{Axis, StepKind};
use super::op::{
    Api, BarrierCall, CellCall, CfMode, ColCall, DeleteMode, NameCall, NameEdit, OpInput, OpKind, RowCall, SheetCall, TableCall,
};
use super::range_writes::write_value;
use super::{Journal as Inner, JournalError};
use crate::error::{Error, Result, TruncateRefusal};
use crate::{
    Alignment, Border, CellIndex, Protection, CellRange, CellWrite, DefinedName, ExcelDateTime, Fill, Font, RangeRead, ReadOptions,
    ResolvedName, SheetRef, UsedRange,
    Workbook,
};

/// The value of [`Journal::write_date`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DateWrite {
    /// A date, time or date-time, as a serial in the workbook's date system.
    DateTime(ExcelDateTime),
    /// An elapsed time in days (finite, nonnegative).
    Elapsed(f64),
}

/// An editing session over one workbook: ops are validated on a shadow
/// workbook, logged, and applied to the original bytes only by
/// [`Journal::to_bytes`] (the commit). The log can be cut back with
/// [`Journal::truncate`], which is the undo of a transaction (ADR-0023
/// §11.2).
///
/// Every method returns an owned value. A method that returns `Err` has
/// changed nothing: [`Journal::to_bytes`] and [`Journal::current_seq`] are
/// what they were before the call, except for [`Error::JournalInternal`]
/// (the call was undone by replay, so the Journal is as it was),
/// [`Error::JournalBroken`] (see its doc) and a failure of
/// [`Journal::save`] to write the file (the commit has happened).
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
        self.run(Inner::save)
    }

    /// Commits as [`Journal::to_bytes`] and writes exactly those bytes to
    /// `path` atomically (a temporary file next to it, synced, then renamed;
    /// the writer `Package::save` uses). The bytes are not parsed or zipped
    /// again, so the file is `to_bytes()`'s output. A failure to write leaves
    /// no partial file; the commit itself has happened.
    pub fn save(&mut self, path: impl AsRef<Path>) -> Result<()> {
        let bytes = self.to_bytes()?;
        ooxml_core::write_atomic(path, &bytes)?;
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
    /// Journal, and also if the replay failed (the Journal is then broken at
    /// the commit mark; only `truncate(commit_mark)` is accepted).
    pub fn truncate(&mut self, seq: u64) -> Result<()> {
        self.run(|j| j.truncate(seq))
    }

    /// Sets the DEFLATE level (0–9; 6 until called) of the parts the next
    /// commits write afresh, whether or not they are chunked (ADR-0030 D4).
    /// Parts a commit copies unchanged keep their compressed bytes. Lower is
    /// faster and larger: on a 100,000-row sheet, level 1 or 3 compresses
    /// several times faster than 6. The level is not part of the log, so
    /// [`Journal::truncate`] keeps it. At 6 the output is what it would be
    /// without the call.
    ///
    /// # Errors
    /// [`Error::InvalidArgument`] for a level above 9; nothing changed.
    pub fn set_deflate_level(&mut self, level: u8) -> Result<()> {
        if level > 9 {
            return Err(Error::invalid_argument(None, format!("DEFLATE level {level} is not in 0..=9")));
        }
        self.inner.deflate_level = level;
        Ok(())
    }

    /// Marks the ops taken from now on as coming from the Python binding.
    ///
    /// This includes the two range writes ([`Journal::write_changed_cells`],
    /// [`Journal::clear_range`]).
    #[doc(hidden)]
    pub fn set_api_python(&mut self) {
        self.api = Api::Python;
    }

    /// Test hook (not API): arms a fault before an apply `step` of the next
    /// edit (`panic` panics instead of failing). Only with the
    /// `fault-injection` feature; the Python binding's fault-injection test
    /// build drives it. Returns whether a fault was already armed.
    #[cfg(feature = "fault-injection")]
    #[doc(hidden)]
    pub fn inject_fault(&mut self, step: crate::ApplyStep, panic: bool) -> bool {
        let shadow = &mut self.inner.shadow;
        let was = shadow.fault.is_some();
        shadow.fault = Some((step, panic));
        was
    }

    // ---- reads ----

    /// The sheet names in workbook order (every kind of sheet). A call that
    /// panicked is undone first, so the names are those of the logged ops;
    /// `Err` only for a broken Journal ([`Error::JournalBroken`]).
    pub fn sheet_names(&mut self) -> Result<Vec<String>> {
        self.enter()?;
        Ok(self.inner.shadow().sheet_names().map(str::to_owned).collect())
    }

    /// Whether the workbook uses the 1904 date system.
    pub fn date1904(&mut self) -> Result<bool> {
        self.enter()?;
        self.inner.shadow.date1904()
    }

    /// As [`Workbook::used_range`].
    pub fn used_range(&mut self, sheet: SheetRef<'_>, mode: UsedRange) -> Result<Option<CellRange>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.used_range(sheet, mode))
    }

    /// As [`Workbook::first_free_row`].
    pub fn first_free_row(
        &mut self, sheet: SheetRef<'_>, column: Option<u32>, mode: UsedRange,
    ) -> Result<Option<u32>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.first_free_row(sheet, column, mode))
    }

    /// As [`Workbook::read_range`], on the state the logged ops give.
    pub fn read_range(&mut self, sheet: SheetRef<'_>, range: CellRange, options: &ReadOptions) -> Result<RangeRead> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.read_range(sheet, range, options))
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

    /// As [`Workbook::edit_refusal`], after a call that panicked is undone;
    /// a broken Journal reports [`Error::JournalBroken`].
    pub fn edit_refusal(&mut self) -> Option<Error> {
        if let Err(e) = self.enter() {
            return Some(e);
        }
        self.inner.shadow().edit_refusal()
    }

    // ADR-0039 G-R2
    /// The sheet's merged ranges, as of the logged ops.
    pub fn merged_ranges(&mut self, sheet: SheetRef<'_>) -> Result<Vec<CellRange>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| Ok(w.merged_ranges())))
    }

    // ADR-0039 G-R3
    /// One entry per stored `<col>` element, as written (not expanded); 0-based.
    pub fn column_ranges(&mut self, sheet: SheetRef<'_>) -> Result<Vec<crate::ColumnRange>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.column_ranges()))
    }

    // ADR-0039 G-R3
    /// The rows that carry a height or `hidden` (0-based).
    pub fn row_dimensions(&mut self, sheet: SheetRef<'_>) -> Result<Vec<crate::RowDimension>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.row_dimensions()))
    }

    // ADR-0039 G-R4
    /// The pane of the first `sheetView`, if any.
    pub fn pane(&mut self, sheet: SheetRef<'_>) -> Result<Option<crate::Pane>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.pane()))
    }

    // ADR-0039 C3
    /// The `workbookViewId` of every `sheetView`, in file order (`None`: missing or invalid).
    pub fn sheet_view_ids(&mut self, sheet: SheetRef<'_>) -> Result<Vec<Option<u32>>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.sheet_view_ids()))
    }

    // ADR-0039 G-R6
    /// 0-based `activeTab` of the first `workbookView`, 0 when absent; as stored (not clamped).
    pub fn active_sheet(&mut self) -> Result<usize> {
        self.enter()?;
        self.inner.shadow.active_sheet()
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
        let api = self.api;
        self.run(|j| j.write_changed_cells(api, sheet, writes))
    }

    /// As [`Workbook::clear_range`]: returns how many cells it cleared.
    pub fn clear_range(&mut self, sheet: SheetRef<'_>, range: CellRange) -> Result<usize> {
        let sheet = self.resolve(sheet)?;
        let api = self.api;
        self.run(|j| j.clear_range(api, sheet, range))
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

    /// As `Workbook::copy_sheet`: the copy reads the source as the logged ops
    /// left it (ADR-0031 §6.2). The report of the sequential call is not
    /// returned. Refusals are the sequential call's, in its order.
    ///
    /// ```
    /// # use ooxml_xlsx::{Journal, SheetRef};
    /// let mut j = Journal::new()?;
    /// j.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 1)?;
    /// assert_eq!(j.sheet_names()?, ["Sheet1", "Copy"]);
    /// # Ok::<(), ooxml_xlsx::Error>(())
    /// ```
    pub fn copy_sheet(&mut self, source: SheetRef<'_>, new_name: &str, position: usize) -> Result<()> {
        // a name that names no sheet goes to the call as a position past the end, so the
        // call's guards before its source lookup refuse first, as sequentially
        let (source, missing) = match source {
            SheetRef::Name(name) => {
                self.enter()?;
                match self.inner.shadow().sheet_index(name) {
                    Ok(i) => (i, None),
                    Err(e) => (usize::MAX, Some(e)),
                }
            }
            SheetRef::Index(i) => (i, None),
        };
        let copy = SheetCall::Copy { source, new_name: new_name.into(), position };
        match (self.append(0, OpKind::Sheet(copy)), missing) {
            (Err(Error::NoSuchSheet(s)), Some(e)) if position != usize::MAX && s == format!("#{}", usize::MAX) => Err(e),
            (r, _) => r,
        }
    }

    /// As `Workbook::set_global_defined_name`: sets a workbook-wide name, or
    /// removes it when `formula` is empty.
    ///
    /// ```
    /// # use ooxml_xlsx::Journal;
    /// let mut j = Journal::new()?;
    /// j.set_global_defined_name("Total", "Sheet1!$A$1")?;
    /// assert_eq!(j.defined_names()?[0].formula, "Sheet1!$A$1");
    /// # Ok::<(), ooxml_xlsx::Error>(())
    /// ```
    pub fn set_global_defined_name(&mut self, name: &str, formula: &str) -> Result<()> {
        self.set_defined_name(name, formula, None, None)
    }

    /// As `Workbook::set_defined_name` (`sheet`: the 0-based scope, `None`
    /// for the workbook).
    pub fn set_defined_name(&mut self, name: &str, formula: &str, sheet: Option<u32>, comment: Option<&str>) -> Result<()> {
        self.set_defined_names([(name, formula, sheet, comment)])
    }

    /// As `Workbook::set_global_defined_names`.
    pub fn set_global_defined_names<'a>(&mut self, edits: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<()> {
        self.set_defined_names(edits.into_iter().map(|(name, formula)| (name, formula, None, None)))
    }

    /// As `Workbook::set_defined_names`: one atomic batch, one op. A batch
    /// that changes nothing is not logged ([`Journal::current_seq`] stays).
    pub fn set_defined_names<'a>(
        &mut self, edits: impl IntoIterator<Item = (&'a str, &'a str, Option<u32>, Option<&'a str>)>,
    ) -> Result<()> {
        let edits = edits
            .into_iter()
            .map(|(name, formula, scope, comment)| NameEdit {
                name: name.into(),
                formula: formula.into(),
                // a scope past `usize` is past every sheet: the setter refuses it
                scope: scope.map(|s| usize::try_from(s).unwrap_or(usize::MAX)),
                comment: comment.map(Into::into),
                hidden: None,
                clear_comment: false,
            })
            .collect();
        self.append(0, OpKind::Names(NameCall::Set { edits }))
    }

    /// As `Worksheet::set_print_references` on `sheet` (`titles`: the print
    /// titles, else the print area). A list the sheet already has is not
    /// logged.
    ///
    /// ```
    /// # use ooxml_xlsx::{Journal, SheetRef};
    /// let mut j = Journal::new()?;
    /// j.set_print_references(SheetRef::Index(0), false, &["Sheet1!$A$1:$C$9".to_owned()])?;
    /// # Ok::<(), ooxml_xlsx::Error>(())
    /// ```
    pub fn set_print_references(&mut self, sheet: SheetRef<'_>, titles: bool, formulas: &[String]) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Names(NameCall::PrintRefs { titles, formulas: formulas.to_vec() }))
    }

    /// As `Workbook::set_tab_color`: `Some(0xRRGGBB)` sets, `None` removes.
    ///
    /// ```
    /// # use ooxml_xlsx::Journal;
    /// let mut j = Journal::new()?;
    /// j.set_tab_color("Sheet1", Some(0x00FF00))?;
    /// # Ok::<(), ooxml_xlsx::Error>(())
    /// ```
    pub fn set_tab_color(&mut self, sheet: &str, rgb: Option<u32>) -> Result<()> {
        self.set_tab_color_attributes(sheet, &crate::sheet_ops::tab_color_rgb(rgb))
    }

    /// As `Workbook::set_tab_color_attributes`. A call that would set the
    /// colour the tab has is not logged.
    pub fn set_tab_color_attributes(&mut self, sheet: &str, attributes: &[(&str, String)]) -> Result<()> {
        self.enter()?;
        // the call's own checks in its order (keys, guard, sheet, kind): its refusal
        self.inner.shadow.tab_color_is(sheet, attributes)?;
        let index = self.inner.shadow().sheet_index(sheet)?;
        let call = BarrierCall::SetTabColor(attributes.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect());
        self.append(index, OpKind::Barrier { range: None, call })
    }

    /// As `Workbook::rename_table`. The rewritten locations of the
    /// sequential call are not returned.
    pub fn rename_table(&mut self, old: &str, new: &str) -> Result<()> {
        self.append(0, OpKind::Table(TableCall::Rename { old: old.into(), new: new.into() }))
    }

    /// As `Workbook::rename_table_column` (its header cell too). The
    /// rewritten locations of the sequential call are not returned.
    pub fn rename_table_column(&mut self, table: &str, old: &str, new: &str) -> Result<()> {
        self.append(0, OpKind::Table(TableCall::RenameColumn { table: table.into(), old: old.into(), new: new.into() }))
    }

    // ADR-0039 G-W1: style patches over a cell list; all cells or none.

    /// As `CellMut::set_font` on every cell of `cells`: a refusal leaves nothing applied.
    pub fn set_font(&mut self, sheet: SheetRef<'_>, cells: &[CellIndex], font: &Font) -> Result<()> {
        self.style_cells(sheet, cells, CellCall::Font(font.clone()))
    }

    /// As `CellMut::set_fill` on every cell of `cells`: a refusal leaves nothing applied.
    pub fn set_fill(&mut self, sheet: SheetRef<'_>, cells: &[CellIndex], fill: &Fill) -> Result<()> {
        self.style_cells(sheet, cells, CellCall::Fill(fill.clone()))
    }

    /// As `CellMut::set_border` on every cell of `cells`: a refusal leaves nothing applied.
    pub fn set_border(&mut self, sheet: SheetRef<'_>, cells: &[CellIndex], border: &Border) -> Result<()> {
        self.style_cells(sheet, cells, CellCall::Border(border.clone()))
    }

    /// As `CellMut::set_num_format` on every cell of `cells`: a refusal leaves nothing applied.
    pub fn set_num_format(&mut self, sheet: SheetRef<'_>, cells: &[CellIndex], code: &str) -> Result<()> {
        self.style_cells(sheet, cells, CellCall::NumFormat(code.to_owned()))
    }

    // ADR-0039 G-W5: a font with declared fields only.

    /// As `CellMut::set_declared_font` on every cell of `cells`: a refusal leaves nothing applied.
    pub fn set_declared_font(&mut self, sheet: SheetRef<'_>, cells: &[CellIndex], font: &crate::DeclaredFont) -> Result<()> {
        self.style_cells(sheet, cells, CellCall::DeclaredFont(font.clone()))
    }

    // ADR-0039 M3 RT: a rich string over declared run fonts.

    /// Writes `cell` as a rich string whose runs declare only the font fields they set
    /// (`None`: no `rPr`). One content op with the rules of `CellMut::set_rich_string`; a refusal
    /// leaves the workbook as it was.
    pub fn set_rich_string_declared(&mut self, sheet: SheetRef<'_>, cell: CellIndex, runs: &[(Option<crate::DeclaredFont>, String)]) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Cell { at: cell, call: CellCall::RichStringDeclared(runs.to_vec()) })
    }

    /// The rich-text runs of the cells of `range` that have any, in document order, with fonts as
    /// written ([`crate::DeclaredFont`]); a plain string has none and is left out.
    pub fn declared_rich_text(&mut self, sheet: SheetRef<'_>, range: CellRange) -> Result<Vec<(CellIndex, DeclaredRuns)>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| {
            j.with_sheet(sheet, |w| {
                let mut out = Vec::new();
                for cell in w.cells_in_range(range) {
                    let cell = cell?;
                    let runs = cell.declared_rich_text()?;
                    if !runs.is_empty() {
                        out.push((cell.index(), runs));
                    }
                }
                Ok(out)
            })
        })
    }

    // ADR-0039 G-W2: merges.

    /// As `Worksheet::merge_clearing` (`clearing`) or `Worksheet::merge`.
    pub fn merge(&mut self, sheet: SheetRef<'_>, range: CellRange, clearing: bool) -> Result<()> {
        let call = if clearing { BarrierCall::MergeClearing } else { BarrierCall::Merge };
        self.barrier_range(sheet, range, call)
    }

    /// As `Worksheet::unmerge`.
    pub fn unmerge(&mut self, sheet: SheetRef<'_>, range: CellRange) -> Result<()> {
        self.barrier_range(sheet, range, BarrierCall::Unmerge)
    }

    // ADR-0039 G-W3: dimensions (0-based; columns `first..=last`).

    /// As `Worksheet::set_column_width` (0-255 characters). The Journal has no clearing call, so no `None`.
    pub fn set_column_width(&mut self, sheet: SheetRef<'_>, first: u32, last: u32, width: f64) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Cols { first, last, call: ColCall::Width(width) })
    }

    /// As `Worksheet::set_column_hidden`.
    pub fn set_column_hidden(&mut self, sheet: SheetRef<'_>, first: u32, last: u32, hidden: bool) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Cols { first, last, call: ColCall::Hidden(hidden) })
    }

    /// As `Worksheet::set_row_height` (points, 0-409).
    pub fn set_row_height(&mut self, sheet: SheetRef<'_>, row: u32, height: f64) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Row { row, call: RowCall::Height(height) })
    }

    /// As `Worksheet::set_row_hidden`.
    pub fn set_row_hidden(&mut self, sheet: SheetRef<'_>, row: u32, hidden: bool) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Row { row, call: RowCall::Hidden(hidden) })
    }

    // ADR-0039 G-W4: panes.

    /// As `Worksheet::freeze_panes`.
    pub fn freeze_panes(&mut self, sheet: SheetRef<'_>, rows: u32, cols: u32) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Barrier { range: None, call: BarrierCall::FreezePanes(rows, cols) })
    }

    /// As `Worksheet::unfreeze` (no pane is a no-op).
    pub fn unfreeze(&mut self, sheet: SheetRef<'_>) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Barrier { range: None, call: BarrierCall::Unfreeze })
    }

    // ADR-0039 G-W7
    /// As `Workbook::set_active_sheet`: a hidden sheet is refused.
    pub fn set_active_sheet(&mut self, sheet: SheetRef<'_>) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Barrier { range: None, call: BarrierCall::SetActiveSheet })
    }

    fn barrier_range(&mut self, sheet: SheetRef<'_>, range: CellRange, call: BarrierCall) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Barrier { range: Some(range.to_string()), call })
    }

    /// One op per cell, as one call: a refusal cuts the log back to where it was, and `truncate`
    /// inside the batch is refused (ADR-0024 §10.3).
    fn style_cells(&mut self, sheet: SheetRef<'_>, cells: &[CellIndex], call: CellCall) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.multi_op_call(|j| {
            for &at in cells {
                j.append(sheet, OpKind::Cell { at, call: call.clone() })?;
            }
            Ok(())
        })
    }

    /// Runs `f` (several `append`s) as one call: all of its ops or none stay, and the call's
    /// extent is recorded so that `truncate` cannot cut inside it. For batch helpers.
    pub(crate) fn multi_op_call(&mut self, f: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let entry = self.inner.begin_call();
        if let Err(e) = f(self) {
            if self.current_seq() != entry {
                // the refusal is what the caller needs; a failed undo shows on the next call
                let _ = self.truncate(entry);
            }
            self.inner.cancel_call();
            return Err(e);
        }
        self.inner.end_call(entry);
        Ok(())
    }

    // ADR-0039 G-W1b, G-W6
    /// Sets only the alignment of each cell, keeping its value and every
    /// other style group (as `CellMut::set_alignment`). All or nothing, as one call (`truncate`
    /// inside it is refused).
    pub fn set_alignment(&mut self, sheet: SheetRef<'_>, cells: &[CellIndex], alignment: &Alignment) -> Result<()> {
        self.style_cells(sheet, cells, CellCall::Alignment(alignment.clone()))
    }

    /// Sets only the protection of each cell, keeping its value and every other style group
    /// (as `CellMut::set_protection`). All or nothing, as `set_alignment`. ADR-0039 P.
    pub fn set_protection(&mut self, sheet: SheetRef<'_>, cells: &[CellIndex], protection: Protection) -> Result<()> {
        self.style_cells(sheet, cells, CellCall::Protection(protection))
    }

    /// Writes a date, time or elapsed time with `format_code` as its number
    /// format and no other style change (`StyleRequest::NumFormatOnly`; unlike
    /// `CellWrite::DateTime` it does not pick a default format).
    pub fn write_date(&mut self, sheet: SheetRef<'_>, cell: CellIndex, value: DateWrite, format_code: &str) -> Result<()> {
        let call = match value {
            DateWrite::DateTime(d) => CellCall::DateTimeNumFormat(d, format_code.to_owned()),
            DateWrite::Elapsed(days) => CellCall::DurationNumFormat(days, format_code.to_owned()),
        };
        self.style_cells(sheet, &[cell], call)
    }

    // ---- private ----

    fn structural(&mut self, sheet: SheetRef<'_>, axis: Axis, kind: StepKind, at: u32, count: u32) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Structural { axis, kind, at, count })
    }

    fn append(&mut self, sheet: usize, kind: OpKind) -> Result<()> {
        let api = self.api;
        self.run(|j| j.append(api, OpInput { sheet, kind }).map(drop))
    }

    /// A broken Journal refuses; a stale shadow is settled first.
    fn enter(&mut self) -> Result<()> {
        if self.inner.broken {
            return Err(Error::JournalBroken { at: self.inner.commit_mark });
        }
        self.run(Inner::settle)
    }

    /// Runs an internal call and lifts its error. A replay that failed leaves
    /// the Journal broken: that is [`Error::JournalBroken`], not the
    /// `JournalInternal` of a call that was undone.
    fn run<T>(&mut self, f: impl FnOnce(&mut Inner) -> std::result::Result<T, JournalError>) -> Result<T> {
        f(&mut self.inner).map_err(|e| match e {
            JournalError::Internal { .. } if self.inner.broken => Error::JournalBroken { at: self.inner.commit_mark },
            e => lift(e),
        })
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

// ADR-0039 G-R1
impl Journal {
    /// Each cell's style per group, row-major over `range` (normalized): the
    /// number format code, the font as written, and fill, border and alignment
    /// each as a value or not expressible. `None` for a missing cell. `xfId`
    /// is ignored (groups as written in `cellXfs`); no `xf` index is exposed.
    pub fn cell_styles(&mut self, sheet: SheetRef<'_>, range: CellRange) -> Result<Vec<Option<crate::CellStyleRead>>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.cell_styles(sheet, range))
    }
}

// ADR-0039 M2 L
impl Journal {
    /// As `Worksheet::page_setup`.
    pub fn page_setup(&mut self, sheet: SheetRef<'_>) -> Result<crate::PageSetup> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.page_setup()))
    }

    /// As `Worksheet::set_page_setup`: only the `Some` fields are written (`scale` outside 10-400 is refused).
    pub fn set_page_setup(&mut self, sheet: SheetRef<'_>, setup: &crate::PageSetup) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Barrier { range: None, call: BarrierCall::PageSetup(setup.clone()) })
    }
}

// ADR-0039 A-write
impl Journal {
    /// As `CellMut::set_array_formula(text, range, false)` at `at`, which must be the first
    /// cell of `range`: logged on the anchor with the range's extent relative to it (ADR-0024,
    /// "Three ops for ADR-0039 M2" (c)). A refusal leaves the bytes and the log as they were.
    pub fn set_array_formula(&mut self, sheet: SheetRef<'_>, at: CellIndex, range: CellRange, text: &str) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        if range.first != at || !range.contains(at) {
            // the extent below is relative to the anchor: refuse here with the sequential call's
            // own error and order (editable, references, then the anchor check)
            self.enter()?;
            self.run(|j| j.with_workbook(|w| w.plan_array_formula(sheet, at, text, range, None).map(drop)))?;
            return Err(Error::invalid_argument(Some(at.to_string()), "array formula must start at its anchor".into()));
        }
        let call = CellCall::ArrayFormula {
            text: text.to_owned(),
            rows: range.last.row - at.row,
            cols: range.last.col - at.col,
        };
        self.append(sheet, OpKind::Cell { at, call })
    }
}

// ADR-0039 N
impl Journal {
    /// As `Workbook::add_named_style`, logged as a workbook-scoped barrier op. A refusal leaves
    /// the Journal and the saved bytes unchanged.
    pub fn add_named_style(&mut self, spec: &crate::NamedStyleSpec) -> Result<()> {
        self.enter()?;
        self.append(0, OpKind::Barrier { range: None, call: BarrierCall::AddNamedStyle(spec.clone()) })
    }

    /// As `CellMut::set_named_style` on every cell of `cells`: a refusal leaves nothing applied.
    pub fn set_named_style(&mut self, sheet: SheetRef<'_>, cells: &[CellIndex], name: &str) -> Result<()> {
        self.style_cells(sheet, cells, CellCall::NamedStyle(name.to_owned()))
    }

    /// The name of the cell style the cell is under (`None` when no `cellStyle` names its `xfId`).
    /// No `xf` index is exposed.
    pub fn cell_style_name(&mut self, sheet: SheetRef<'_>, at: CellIndex) -> Result<Option<String>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.cell_style_name(at.row, at.col)))
    }

    /// The names in `cellStyles`, in table order.
    pub fn named_style_names(&mut self) -> Result<Vec<String>> {
        self.enter()?;
        self.run(|j| j.with_workbook(|w| w.named_style_names()))
    }
}

// ADR-0039 M2 S-R
impl Journal {
    /// The style of `cellXfs[0]` per group, as `cell_styles` reads a cell: what a
    /// cell with no stored element reads as.
    pub fn default_cell_style(&mut self, sheet: SheetRef<'_>) -> Result<crate::CellStyleRead> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.default_cell_style(sheet))
    }
}

// ADR-0039 D
impl Journal {
    /// As `Worksheet::set_row_style` (`row` 0-based). A refusal changes nothing.
    pub fn set_row_style(&mut self, sheet: SheetRef<'_>, row: u32, style: &crate::LineStyle) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Row { row, call: RowCall::Style(Box::new(style.clone())) })
    }

    /// As `Worksheet::set_column_style` (columns `first..=last`, 0-based).
    pub fn set_column_style(&mut self, sheet: SheetRef<'_>, first: u32, last: u32, style: &crate::LineStyle) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Cols { first, last, call: ColCall::Style(Box::new(style.clone())) })
    }

    /// The row's default format per group, as `cell_styles` reads a cell; `None` when the row has
    /// no `customFormat` style. Never the index.
    pub fn row_style(&mut self, sheet: SheetRef<'_>, row: u32) -> Result<Option<crate::CellStyleRead>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.row_style(sheet, row))
    }

    /// The column's default format per group; `None` when the column has no `style`.
    pub fn column_style(&mut self, sheet: SheetRef<'_>, col: u32) -> Result<Option<crate::CellStyleRead>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.column_style(sheet, col))
    }
}

// ADR-0039 M3 H
impl Journal {
    /// Sets the hyperlink of one cell, replacing a link whose `ref` is exactly that cell, as one
    /// call. A link whose `ref` covers more cells is [`Error::HyperlinkOverlap`]; a non-anchor
    /// cell of a merge is [`Error::MergedCell`]. An empty cell gets the link's target or location
    /// as its text in the same call (as openpyxl): `fill`, else the link's own text; a cell with a
    /// formula is not empty. A refusal changes nothing.
    pub fn set_hyperlink(
        &mut self, sheet: SheetRef<'_>, cell: CellIndex, link: &crate::Link, display: Option<&str>, tooltip: Option<&str>,
        fill: Option<&str>,
    ) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        let empty = self.run(|j| {
            j.with_sheet(sheet, |w| {
                use ooxml_core::ElementSpec as _;
                // a cell with any `<f>` (shared, array anchor, data table) is not empty
                match w.cell(cell.row, cell.col)? {
                    None => Ok(true),
                    Some(c) => Ok(matches!(c.value()?, crate::CellValue::Empty)
                        && !c.raw().elements().any(|e| e.is(ooxml_schema::sml::CellFormula::QNAME))),
                }
            })
        })?;
        let text = empty.then(|| {
            fill.map_or_else(|| match link {
                crate::Link::Url(t) | crate::Link::File(t) | crate::Link::Location(t) => t.clone(),
            }, str::to_owned)
        });
        let had = self.exact_link(sheet, cell)?;
        let opts = crate::LinkOptions { display: display.map(str::to_owned), tooltip: tooltip.map(str::to_owned), text };
        let range = Some(cell.to_string());
        self.multi_op_call(|j| {
            if had {
                j.append(sheet, OpKind::Barrier { range: range.clone(), call: BarrierCall::RemoveHyperlink })?;
            }
            j.append(sheet, OpKind::Barrier { range, call: BarrierCall::SetHyperlink(link.clone(), opts) })
        })
    }

    /// Removes the link whose `ref` is exactly `cell`; a no-op without one. A multi-cell link that
    /// contains the cell is [`Error::HyperlinkOverlap`] (nothing changes).
    pub fn remove_hyperlink(&mut self, sheet: SheetRef<'_>, cell: CellIndex) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        let links = self.run(|j| j.with_sheet(sheet, |w| w.hyperlinks()))?;
        for l in &links {
            if let Ok(r) = CellRange::parse(&l.range)
                && r.first != r.last
                && (r.first.row..=r.last.row).contains(&cell.row)
                && (r.first.col..=r.last.col).contains(&cell.col)
            {
                return Err(Error::HyperlinkOverlap { range: cell.to_string(), existing: l.range.clone() });
            }
        }
        if self.exact_link(sheet, cell)? {
            self.append(sheet, OpKind::Barrier { range: Some(cell.to_string()), call: BarrierCall::RemoveHyperlink })?;
        }
        Ok(())
    }

    /// The sheet's hyperlinks, as of the logged ops.
    pub fn hyperlinks(&mut self, sheet: SheetRef<'_>) -> Result<Vec<crate::HyperlinkInfo>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.hyperlinks()))
    }

    fn exact_link(&mut self, sheet: usize, cell: CellIndex) -> Result<bool> {
        let links = self.run(|j| j.with_sheet(sheet, |w| w.hyperlinks()))?;
        Ok(links.iter().any(|l| CellRange::parse(&l.range).is_ok_and(|r| r.first == cell && r.last == cell)))
    }
}

#[cfg(test)]
mod m3_h_tests {
    use super::*;
    use crate::{CellValue, Link};

    fn at(a: &str) -> CellIndex {
        CellIndex::parse(a).unwrap()
    }
    fn jn() -> Journal {
        Journal::new().unwrap()
    }
    fn url(u: &str) -> Link {
        Link::Url(u.into())
    }

    #[test]
    fn set_replaces_and_fills_empty_cell_in_one_call() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        j.set_hyperlink(s, at("A1"), &url("https://a.example/"), None, Some("tip"), None).unwrap();
        j.set_hyperlink(s, at("A1"), &url("https://b.example/"), Some("shown"), None, None).unwrap();
        let links = j.hyperlinks(s).unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target.as_deref(), Some("https://b.example/"));
        assert_eq!((links[0].display.as_deref(), links[0].tooltip.as_deref()), (Some("shown"), None));
        // the value was set by the first call only (the cell was empty then)
        let r = j.read_range(s, CellRange::parse("A1").unwrap(), &ReadOptions::default()).unwrap();
        assert!(format!("{r:?}").contains("https://a.example/"));
    }

    #[test]
    fn remove_is_noop_without_link_and_exact_only() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        let before = j.to_bytes().unwrap();
        j.remove_hyperlink(s, at("A1")).unwrap();
        assert_eq!(j.to_bytes().unwrap(), before);
        j.set_hyperlink(s, at("B2"), &Link::Location("Sheet1!A1".into()), None, None, None).unwrap();
        j.remove_hyperlink(s, at("B2")).unwrap();
        assert!(j.hyperlinks(s).unwrap().is_empty());
    }

    #[test]
    fn refusals_are_byte_identical() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        j.merge(s, CellRange::parse("C1:D2").unwrap(), false).unwrap();
        j.set_hyperlink(s, at("A1"), &url("https://a.example/"), None, None, None).unwrap();
        let before = j.to_bytes().unwrap();
        // non-anchor merged cell, bad URL (after the old link was removed in the same call)
        assert!(matches!(j.set_hyperlink(s, at("D2"), &url("https://x.example/"), None, None, None), Err(Error::MergedCell { .. })));
        assert!(j.set_hyperlink(s, at("A1"), &url("no scheme"), None, None, None).is_err());
        assert_eq!(j.to_bytes().unwrap(), before);
        assert_eq!(j.hyperlinks(s).unwrap().len(), 1);
        let _ = CellValue::Empty;
    }

    #[test]
    fn formula_cell_keeps_its_formula_and_empty_cell_is_filled() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        j.write_cells(s, &[(at("B1"), CellWrite::Formula("A1*2"))]).unwrap();
        j.set_hyperlink(s, at("B1"), &url("https://a.example/"), None, None, None).unwrap();
        j.set_hyperlink(s, at("B2"), &url("https://a.example/"), None, None, Some("custom")).unwrap();
        let r = format!("{:?}", j.read_range(s, CellRange::parse("B1:B2").unwrap(), &ReadOptions::default()).unwrap());
        assert!(!r.contains("https://a.example/"), "{r}");
        assert!(r.contains("custom"), "{r}");
    }

    // B1-r2: shared master and member and an array anchor (no cached values) keep their formulas
    #[test]
    fn shared_and_array_formula_cells_are_not_filled() {
        let s1 = r#"<dimension ref="A1:D3"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B3" si="0">A1*2</f></c><c r="D1"><f t="array" ref="D1:D2">A1+1</f></c></row><row r="2"><c r="B2"><f t="shared" si="0"/></c></row><row r="3"><c r="B3"><f t="shared" si="0"/></c></row></sheetData>"#;
        let base = crate::journal::tests::fixtures::package(&[("Sheet1", s1.to_owned())], &[], None, &crate::journal::tests::fixtures::custom_styles(false));
        let mut j = Journal::from_bytes(base).unwrap();
        let s = SheetRef::Index(0);
        for a in ["B1", "B2", "D1"] {
            j.set_hyperlink(s, at(a), &url("https://a.example/"), None, None, None).unwrap();
        }
        assert_eq!(j.hyperlinks(s).unwrap().len(), 3);
        let r = format!("{:?}", j.read_range(s, CellRange::parse("B1:D3").unwrap(), &ReadOptions::default()).unwrap());
        assert!(!r.contains("https://a.example/"), "{r}");
        let saved = j.to_bytes().unwrap();
        let z = zip_sheet(&saved);
        assert!(z.contains(r#"t="shared" ref="B1:B3" si="0""#) && z.contains(r#"t="array" ref="D1:D2""#), "{z}");
    }

    // m1-r3: an empty array result cell is refused by the fill's value write, and nothing changes
    #[test]
    fn link_on_empty_array_result_cell_is_refused_untouched() {
        let s1 = r#"<dimension ref="A1:D2"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="D1"><f t="array" ref="D1:D2">A1+1</f></c></row><row r="2"><c r="D2"/></row></sheetData>"#;
        let base = crate::journal::tests::fixtures::package(&[("Sheet1", s1.to_owned())], &[], None, &crate::journal::tests::fixtures::custom_styles(false));
        let mut j = Journal::from_bytes(base).unwrap();
        let before = j.to_bytes().unwrap();
        let r = j.set_hyperlink(SheetRef::Index(0), at("D2"), &url("https://a.example/"), None, None, None);
        assert!(matches!(r, Err(Error::ArrayResultCell { .. })), "{r:?}");
        assert_eq!(j.to_bytes().unwrap(), before);
        assert!(j.hyperlinks(SheetRef::Index(0)).unwrap().is_empty());
    }

    fn zip_sheet(bytes: &[u8]) -> String {
        use std::io::Read;
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        a.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn remove_inside_multi_cell_link_is_refused_untouched() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        j.append(0, OpKind::Barrier {
            range: Some("A1:A3".into()),
            call: BarrierCall::SetHyperlink(url("https://r.example/"), crate::LinkOptions::default()),
        }).unwrap();
        let before = j.to_bytes().unwrap();
        assert!(matches!(j.remove_hyperlink(s, at("A2")), Err(Error::HyperlinkOverlap { .. })));
        assert_eq!(j.to_bytes().unwrap(), before);
    }

    #[test]
    fn multi_cell_link_refuses_inner_cell() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        // a range link (as a file would hold it) is made through the ops of the native call
        j.append(0, OpKind::Barrier {
            range: Some("A1:A3".into()),
            call: BarrierCall::SetHyperlink(url("https://r.example/"), crate::LinkOptions::default()),
        }).unwrap();
        let before = j.to_bytes().unwrap();
        assert!(matches!(j.set_hyperlink(s, at("A2"), &url("https://x.example/"), None, None, None), Err(Error::HyperlinkOverlap { .. })));
        assert_eq!(j.to_bytes().unwrap(), before);
    }
}

// ADR-0039 M3 RT
/// The runs of one rich-text cell, each with its font as written.
type DeclaredRuns = Vec<(String, Option<crate::DeclaredFont>)>;
// ADR-0039 M3 CM
/// `(author, text, box size in px)` of a note.
type StoredComment = (String, String, Option<(u32, u32)>);

impl Journal {
    /// Sets the legacy note of `at` to `text` by `author`, replacing any note there (upstream's
    /// `cell.comment = Comment(...)`), with a box of `width` by `height` pixels. One call: the
    /// removal and the addition stay together or neither does. Refused, with the Journal and the
    /// bytes unchanged: a non-anchor cell of a merged range ([`Error::MergedCell`]), a cell with a
    /// threaded comment ([`Error::ThreadedComment`]), a size outside 1..=100000.
    pub fn set_comment(
        &mut self, sheet: SheetRef<'_>, at: CellIndex, text: &str, author: &str, width: u32, height: u32,
    ) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        let (merge, had) = self.run(|j| {
            j.with_sheet(sheet, |w| {
                let merge = w.merged_ranges().into_iter().find(|m| m.contains(at) && m.first != at);
                Ok((merge, w.stored_note(at)?.is_some()))
            })
        })?;
        if let Some(m) = merge {
            return Err(Error::MergedCell { cell: at.to_string(), range: m.to_string() });
        }
        let note = crate::Note::new(text).author(author).size(width, height);
        let range = Some(at.to_string());
        self.multi_op_call(|j| {
            if had {
                j.append(sheet, OpKind::Barrier { range: range.clone(), call: BarrierCall::RemoveNote })?;
            }
            j.append(sheet, OpKind::Barrier { range, call: BarrierCall::AddNote(note) })
        })
    }

    /// Removes the legacy note of `at`; a no-op without one (upstream's `cell.comment = None`).
    /// A threaded comment ([`Error::ThreadedComment`]) and a note on a non-anchor cell of a merged
    /// range ([`Error::MergedCell`]) are refused.
    pub fn remove_comment(&mut self, sheet: SheetRef<'_>, at: CellIndex) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        let (merge, had) = self.run(|j| {
            j.with_sheet(sheet, |w| {
                let merge = w.merged_ranges().into_iter().find(|m| m.contains(at) && m.first != at);
                Ok((merge, w.stored_note(at)?.is_some()))
            })
        })?;
        if had {
            // a note on a non-anchor cell (it came from a file) is refused like every write there
            if let Some(m) = merge {
                return Err(Error::MergedCell { cell: at.to_string(), range: m.to_string() });
            }
            self.append(sheet, OpKind::Barrier { range: Some(at.to_string()), call: BarrierCall::RemoveNote })?;
        }
        Ok(())
    }

    /// The note of `at` as `(author, text, size)`, a threaded comment's fallback note included
    /// (upstream loads it as a comment); `size` is the box in pixels its VML shape declares.
    pub fn comment(&mut self, sheet: SheetRef<'_>, at: CellIndex) -> Result<Option<StoredComment>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| {
            j.with_sheet(sheet, |w| {
                let Some((author, text)) = w.stored_note(at)? else { return Ok(None) };
                Ok(Some((author, text, w.note_size(at)?)))
            })
        })
    }
}

// ADR-0039 M3 DN
impl Journal {
    /// Removes the name `name` of the scope `sheet` (0-based sheet, `None`: workbook-wide), in one op.
    /// A name that is not there is not an error and logs nothing. A name that formulas use is
    /// removed as `set_defined_names` with an empty formula does (the formulas that need it are
    /// stripped, ADR-0031 §3).
    pub fn remove_defined_name(&mut self, name: &str, sheet: Option<u32>) -> Result<()> {
        self.set_defined_names([(name, "", sheet, None)])
    }

    /// Makes the name `name` of the scope `sheet` exactly `formula` with `comment` and `hidden`
    /// (`false` writes no `hidden` attribute), as one op, in place: the comment and `hidden` it had
    /// are replaced (removed when not given), attributes and position the native cannot express stay. An equal name logs nothing.
    /// A name that differs from an existing one of the same scope only in case, and an empty
    /// `formula`, are refused (nothing changes).
    pub fn replace_defined_name(
        &mut self, name: &str, formula: &str, sheet: Option<u32>, comment: Option<&str>, hidden: bool,
    ) -> Result<()> {
        if formula.is_empty() {
            return Err(Error::invalid_argument(None, "a defined name needs a formula".into()));
        }
        let old = self.defined_names()?.into_iter().find(|d| {
            d.name.eq_ignore_ascii_case(name)
                && match &d.scope {
                    crate::NameScope::Workbook => sheet.is_none(),
                    crate::NameScope::Sheet(i) => sheet == Some(*i),
                    crate::NameScope::Invalid(t) => sheet == t.trim().parse().ok(),
                }
        });
        if let Some(old) = &old {
            if old.name != name {
                return Err(Error::invalid_argument(None, "defined name differs from an existing one only in case".into()));
            }
            if old.formula == formula && old.comment.as_deref() == comment && old.hidden == hidden {
                return Ok(());
            }
        }
        // always in place: attributes and position the native cannot express survive (M1 of PR #881)
        let edit = NameEdit {
            name: name.into(),
            formula: formula.into(),
            scope: sheet.map(|s| usize::try_from(s).unwrap_or(usize::MAX)),
            comment: comment.map(Into::into),
            hidden: old.is_some().then_some(hidden).or(hidden.then_some(true)),
            clear_comment: comment.is_none(),
        };
        let edits = vec![edit];
        self.append(0, OpKind::Names(NameCall::Set { edits }))
    }
}

// ADR-0039 M3 IM
impl Journal {
    /// Reads the format and pixel size of a picture's header (no workbook needed): `(format, width,
    /// height)`, the pixels as declared whatever the picture's DPI. `None` for the size of a
    /// format that has none (BMP, EMF, WMF, SVG); an unreadable header is an error.
    pub fn image_pixel_size(bytes: &[u8]) -> Result<(&'static str, Option<(u32, u32)>)> {
        let image = crate::Image::from_bytes(bytes)?;
        Ok((image.format_name(), image.pixel_size()))
    }

    /// Inserts the picture `bytes` (stored as given) at `at` as a one-cell anchor of `width` by
    /// `height` EMU; a caller with pixel sizes passes `px * 9525` (upstream's `ws.add_image`
    /// conversion). Refused with the Journal and the bytes unchanged: an unreadable picture, a size
    /// of 0 or past the EMU limit.
    pub fn insert_image(
        &mut self, sheet: SheetRef<'_>, at: CellIndex, bytes: &[u8], width: u64, height: u64,
    ) -> Result<()> {
        let image = crate::Image::from_bytes(bytes)?;
        let size = crate::Size::Emu { width, height };
        let anchor = crate::Anchor::one_cell(crate::Marker::from(at), size);
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Barrier { range: None, call: BarrierCall::InsertImage(anchor, image) })
    }
}

// ADR-0039 M3 DV
impl Journal {
    /// Replaces the validation whose `sqref` is exactly `old_sqref` (a validation that is not there,
    /// or `None`, is skipped) by `validation` on `new_sqref`, as one call; an empty `new_sqref`
    /// only removes. The new rule goes to the end of the sheet's list. Refused, with the Journal
    /// and the bytes unchanged, whatever `Worksheet::add_validation` refuses (overlap with another
    /// validation, a list over 255 characters, a formula on another sheet, ...); the removal is
    /// then undone too. Upstream writes overlapping validations; this does not.
    pub fn replace_validation(
        &mut self, sheet: SheetRef<'_>, old_sqref: Option<&str>, new_sqref: &str, validation: &crate::Validation,
    ) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        let parse = |text: &str| text.split_ascii_whitespace().map(CellRange::parse).collect::<Result<Vec<_>>>();
        let stored = match old_sqref {
            None => None,
            Some(old) => {
                let want = parse(old)?;
                self.run(|j| {
                    j.with_sheet(sheet, |w| {
                        Ok(w.validation_rules()?.into_iter().find(|r| parse(&r.reference).is_ok_and(|have| have == want)).map(|r| r.reference))
                    })
                })?
            }
        };
        let add = !new_sqref.trim().is_empty();
        if stored.is_none() && !add {
            return Ok(());
        }
        self.multi_op_call(|j| {
            if let Some(reference) = stored {
                j.append(sheet, OpKind::Barrier { range: Some(reference), call: BarrierCall::RemoveValidation })?;
            }
            if add {
                j.append(sheet, OpKind::Barrier { range: Some(new_sqref.into()), call: BarrierCall::AddValidation(validation.clone()) })?;
            }
            Ok(())
        })
    }

    /// The sheet's validations as typed values, file order (see [`crate::ValidationRead`]).
    pub fn validations(&mut self, sheet: SheetRef<'_>) -> Result<Vec<crate::ValidationRead>> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.validations()))
    }
}

// ADR-0039 M3 CF
impl Journal {
    /// Adds the rule `rule` on `range` (A1 refs separated by spaces) with the lowest priority the rule
    /// carries (`Rule::with_priority`), formatted by `dxf` when given. One call: the differential format
    /// (`dxfs` only ever grows, so an equal one is reused and its index is the saved one) and the rule
    /// stay together or neither does. No `dxfs` index is exposed. Refused with the Journal and the bytes
    /// unchanged: what `Worksheet::add_conditional_format` refuses (a formula that does not lex, another
    /// sheet in a formula, a taken priority, a pivot block) and what `add_differential_format` refuses.
    pub fn add_conditional_format(
        &mut self, sheet: SheetRef<'_>, range: &str, rule: &crate::Rule, dxf: Option<crate::DxfFormat>,
    ) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        let index = match &dxf {
            Some(d) => Some(self.run(|j| j.with_workbook(|w| w.planned_dxf_index(d)))?),
            None => None,
        };
        let rule = match index {
            Some(i) => rule.clone().with_dxf(i),
            None => rule.clone(),
        };
        self.multi_op_call(|j| {
            if let Some(d) = dxf {
                j.append(sheet, OpKind::Barrier { range: None, call: BarrierCall::AddDxf(d) })?;
            }
            j.append(sheet, OpKind::Barrier { range: Some(range.to_owned()), call: BarrierCall::AddConditionalFormat(rule, CfMode::Add) })
        })
    }

    /// The sheet's standard conditional formats, typed (see [`crate::CfRead`]).
    pub fn conditional_formats(&mut self, sheet: SheetRef<'_>) -> Result<crate::CfRead> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.conditional_formats()))
    }

    /// The priorities in use (x14 included) and the number of standard rules of the sheet, read without
    /// resolving any rule or format (what an `add` needs to number its rule).
    pub fn conditional_format_priorities(&mut self, sheet: SheetRef<'_>) -> Result<(Vec<u32>, usize)> {
        let sheet = self.resolve(sheet)?;
        self.run(|j| j.with_sheet(sheet, |w| w.conditional_format_priorities()))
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

    /// Round 1 M3: the two range writes record the Journal's api.
    #[test]
    fn api_python_marks_range_writes() {
        use crate::journal::op::Origin;
        let mut j = Journal::new().unwrap();
        j.set_api_python();
        let at = |row, col| CellIndex { row, col };
        j.write_changed_cells(SheetRef::Index(0), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
        let r = CellRange { first: at(0, 0), last: at(1, 1) };
        assert_eq!(j.clear_range(SheetRef::Index(0), r).unwrap(), 1);
        let apis: Vec<Api> = j
            .inner
            .log()
            .iter()
            .map(|o| {
                let Origin::Session { api, .. } = o.origin;
                api
            })
            .collect();
        assert_eq!(apis, [Api::Python, Api::Python]);
    }

    #[cfg(feature = "fault-injection")]
    fn panicked() -> Journal {
        use crate::workbook::ApplyStep;
        use std::panic::{AssertUnwindSafe, catch_unwind};
        let mut j = Journal::new().unwrap();
        j.add_sheet("Extra", 1).unwrap();
        j.inner.shadow_mut().inject_apply_panic(ApplyStep::Target);
        let at = CellIndex { row: 0, col: 0 };
        let r = catch_unwind(AssertUnwindSafe(|| j.write_cells(SheetRef::Index(0), &[(at, CellWrite::Number(1.0))])));
        assert!(r.is_err(), "the injected panic got out");
        assert!(j.inner.stale.is_some(), "the panicked call left its mark");
        j
    }

    /// PR #746 m1: a panic in the middle of a multi-op call undoes the whole call, not only
    /// the op that panicked.
    #[test]
    #[cfg(feature = "fault-injection")]
    fn a_panic_in_a_multi_op_call_undoes_the_whole_call() {
        use crate::workbook::ApplyStep;
        use std::panic::{AssertUnwindSafe, catch_unwind};
        let at = |row, col| CellIndex { row, col };
        // one Base for both: `Workbook::new` stamps docProps/core.xml with the wall clock (#822)
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let mut j = Journal::from_bytes(base.clone()).unwrap();
        j.write_cells(SheetRef::Index(0), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
        let seq = j.current_seq();
        let mut twin = Journal::from_bytes(base).unwrap();
        twin.write_cells(SheetRef::Index(0), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
        let before = twin.to_bytes().unwrap();
        let r = catch_unwind(AssertUnwindSafe(|| {
            j.multi_op_call(|j| {
                for k in 0..3 {
                    if k == 2 {
                        j.inner.shadow_mut().inject_apply_panic(ApplyStep::Target);
                    }
                    j.append(0, OpKind::Cell { at: at(k, 1), call: CellCall::NumFormat("0.0".into()) })?;
                }
                Ok(())
            })
        }));
        assert!(r.is_err(), "the injected panic got out");
        // `to_bytes` settles the interrupted call first
        assert_eq!(j.to_bytes().unwrap(), before, "the saved output is the one before the batch");
        assert_eq!(j.current_seq(), seq, "none of the batch remains");
        assert!(j.inner.calls.is_empty() && j.inner.open_call.is_none());
    }

    /// Round 1 M4: `sheet_names` settles first and reports the state after
    /// the panicked call is undone.
    #[test]
    #[cfg(feature = "fault-injection")]
    fn sheet_names_settles_a_panicked_call() {
        let mut j = panicked();
        assert_eq!(j.sheet_names().unwrap(), ["Sheet1", "Extra"]);
        assert!(j.inner.stale.is_none(), "settled");
        assert_eq!(j.current_seq(), 1, "the panicked write took no seq");
    }

    /// Round 1 M4: `edit_refusal` does not report the poisoned shadow of a
    /// call the next call would undo.
    #[test]
    #[cfg(feature = "fault-injection")]
    fn edit_refusal_settles_a_panicked_call() {
        let mut j = panicked();
        assert!(j.inner.shadow().edit_refusal().is_some(), "the shadow is poisoned before the settle");
        assert!(j.edit_refusal().is_none());
        assert!(j.inner.stale.is_none());
    }

    /// A Journal whose replay failed (m1): the failing call reports it as
    /// broken.
    #[cfg(feature = "fault-injection")]
    fn broken() -> (Journal, Error) {
        use crate::workbook::ApplyStep;
        let mut j = Journal::new().unwrap();
        let at = |row, col| CellIndex { row, col };
        j.write_cells(SheetRef::Index(0), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
        j.write_cells(SheetRef::Index(0), &[(at(1, 0), CellWrite::Number(2.0))]).unwrap();
        j.inner.replay_fault = Some((ApplyStep::Target, false));
        j.inner.shadow_mut().inject_apply_failure(ApplyStep::Target);
        let e = j.write_cells(SheetRef::Index(0), &[(at(2, 0), CellWrite::Number(3.0))]).unwrap_err();
        (j, e)
    }

    /// U8b-2: the public fault hook arms the shadow: the next edit fails
    /// undone (`Err` leaves the commit bytes as they were), a second arm
    /// reports the first, and an unarmed Journal is unaffected.
    #[test]
    #[cfg(feature = "fault-injection")]
    fn inject_fault_fails_the_next_edit_and_undoes_it() {
        use crate::workbook::ApplyStep;
        let mut j = Journal::new().unwrap();
        let before = j.to_bytes().unwrap();
        let at = CellIndex { row: 0, col: 0 };
        assert!(!j.inject_fault(ApplyStep::Registries, false));
        assert!(j.inject_fault(ApplyStep::Target, false), "the first arm is reported");
        let e = j.write_cells(SheetRef::Index(0), &[(at, CellWrite::Number(1.0))]).unwrap_err();
        assert!(matches!(e, Error::JournalInternal { .. }), "{e:?}");
        assert_eq!(j.to_bytes().unwrap(), before);
        // the fault was consumed: the same edit now goes through
        j.write_cells(SheetRef::Index(0), &[(at, CellWrite::Number(1.0))]).unwrap();
        assert_ne!(j.to_bytes().unwrap(), before);
    }

    /// Round 1 m1: a failed replay is `JournalBroken`, not `JournalInternal`.
    #[test]
    #[cfg(feature = "fault-injection")]
    fn a_failed_replay_is_reported_as_broken() {
        let (j, e) = broken();
        assert!(matches!(e, Error::JournalBroken { at: 0 }), "{e:?}");
        assert!(j.inner.broken);
    }

    /// Round 1 m3: every public method of a broken Journal refuses with
    /// `JournalBroken`; only `truncate` to the commit mark gets through.
    #[test]
    #[cfg(feature = "fault-injection")]
    fn a_broken_journal_refuses_every_method() {
        let (mut j, _) = broken();
        let at = |row, col| CellIndex { row, col };
        let r = CellRange { first: at(0, 0), last: at(1, 1) };
        let s = SheetRef::Index(0);
        let w = [(at(5, 5), CellWrite::Number(1.0))];
        let ro = ReadOptions::default();
        let is_broken = |e: &Error| matches!(e, Error::JournalBroken { .. });
        assert!(is_broken(&j.sheet_names().unwrap_err()));
        assert!(is_broken(&j.date1904().unwrap_err()));
        assert!(is_broken(&j.used_range(s, UsedRange::Values).unwrap_err()));
        assert!(is_broken(&j.first_free_row(s, None, UsedRange::Values).unwrap_err()));
        assert!(is_broken(&j.read_range(s, r, &ro).unwrap_err()));
        assert!(is_broken(&j.defined_names().unwrap_err()));
        assert!(is_broken(&j.resolve_defined_name("n", None).unwrap_err()));
        assert!(j.edit_refusal().is_some_and(|e| is_broken(&e)));
        assert!(is_broken(&j.write_cells(s, &w).unwrap_err()));
        assert!(is_broken(&j.write_changed_cells(s, &w).unwrap_err()));
        assert!(is_broken(&j.clear_range(s, r).unwrap_err()));
        assert!(is_broken(&j.add_sheet("B", 0).unwrap_err()));
        assert!(is_broken(&j.rename_sheet("Sheet1", "C").unwrap_err()));
        assert!(is_broken(&j.delete_sheet("Sheet1").unwrap_err()));
        assert!(is_broken(&j.move_sheet(0, 0).unwrap_err()));
        assert!(is_broken(&j.insert_rows(s, 0, 1).unwrap_err()));
        assert!(is_broken(&j.delete_rows(s, 0, 1).unwrap_err()));
        assert!(is_broken(&j.insert_cols(s, 0, 1).unwrap_err()));
        assert!(is_broken(&j.delete_cols(s, 0, 1).unwrap_err()));
        assert!(is_broken(&j.to_bytes().unwrap_err()));
        let path = std::env::temp_dir().join(format!("ooxml-u8a-broken-{}.xlsx", std::process::id()));
        assert!(is_broken(&j.save(&path).unwrap_err()));
        assert!(!path.exists(), "a refused save writes nothing");
        j.truncate(0).unwrap();
        assert_eq!(j.sheet_names().unwrap(), ["Sheet1"]);
        assert_eq!(j.current_seq(), 0);
    }

    // ADR-0039 G-R2..G-R4
    fn sheet_read_journal() -> Journal {
        use crate::journal::op::{BarrierCall, ColCall, OpInput, OpKind, RowCall};
        let mut j = Journal::from_bytes(crate::journal::tests::fixtures::oracle_workbook("A1:C5")).unwrap();
        let ops = [
            OpKind::Row { row: 1, call: RowCall::Height(30.0) },
            OpKind::Cols { first: 3, last: 3, call: ColCall::Width(20.0) },
            OpKind::Barrier { range: Some("F1:G2".into()), call: BarrierCall::Merge },
            OpKind::Barrier { range: None, call: BarrierCall::FreezePanes(1, 2) },
        ];
        for kind in ops {
            j.inner.append(Api::Native, OpInput { sheet: 0, kind }).unwrap();
        }
        j
    }

    #[test]
    fn sheet_reads_see_the_session_and_change_nothing() {
        let mut j = sheet_read_journal();
        let before = j.to_bytes().unwrap();
        let s = SheetRef::Index(0);
        let r = |a| CellRange::parse(a).unwrap();
        assert_eq!(j.merged_ranges(s).unwrap(), [r("B4:C4"), r("F1:G2")]);
        let cols = j.column_ranges(s).unwrap();
        assert_eq!(cols.len(), 2);
        assert_eq!((cols[0].first, cols[0].last, cols[0].width, cols[0].custom_width), (1, 1, Some(10.0), true));
        assert_eq!((cols[1].first, cols[1].width, cols[1].hidden), (3, Some(20.0), false));
        let rows = j.row_dimensions(s).unwrap();
        assert_eq!(rows, [crate::RowDimension { row: 1, height: Some(30.0), hidden: false }]);
        let pane = j.pane(s).unwrap().unwrap();
        assert_eq!((pane.frozen_rows, pane.frozen_cols, pane.state), (1, 2, crate::PaneState::Frozen));
        assert_eq!(pane.top_left_cell, Some(CellIndex { row: 1, col: 2 }));
        assert_eq!(j.pane(SheetRef::Index(1)).unwrap(), None);
        assert_eq!(j.to_bytes().unwrap(), before, "reads change nothing");
    }

    #[test]
    fn sheet_reads_refuse_an_unknown_sheet_unchanged() {
        let mut j = sheet_read_journal();
        let before = j.to_bytes().unwrap();
        let bad = SheetRef::Name("Nope");
        assert!(j.merged_ranges(bad).is_err());
        assert!(j.column_ranges(bad).is_err());
        assert!(j.row_dimensions(SheetRef::Index(9)).is_err());
        assert!(j.pane(bad).is_err());
        assert_eq!(j.to_bytes().unwrap(), before);
    }

    /// Round 1 m1, n1: a pane without `state` is `Split`, `frozenSplit` is read, and the
    /// first `sheetView` is the one read whatever its `workbookViewId`.
    #[test]
    fn pane_states_are_read_from_the_first_view() {
        use crate::journal::tests::fixtures::{custom_styles, package};
        let read = |view: &str| {
            let sheet = format!(r#"<sheetViews><sheetView workbookViewId="3">{view}</sheetView></sheetViews><sheetData/>"#);
            let bytes = package(&[("Sheet1", sheet)], &[], None, &custom_styles(false));
            Journal::from_bytes(bytes).unwrap().pane(SheetRef::Index(0)).unwrap().unwrap()
        };
        let c5 = Some(CellIndex { row: 4, col: 2 });
        let split = read(r#"<pane xSplit="2400" ySplit="1200" topLeftCell="C5"/>"#);
        assert_eq!((split.state, split.frozen_rows, split.frozen_cols, split.top_left_cell), (crate::PaneState::Split, 0, 0, c5));
        let explicit = read(r#"<pane xSplit="2400" topLeftCell="C5" state="split"/>"#);
        assert_eq!(explicit.state, crate::PaneState::Split);
        let fs = read(r#"<pane xSplit="2" ySplit="4" topLeftCell="C5" state="frozenSplit"/>"#);
        assert_eq!((fs.state, fs.frozen_rows, fs.frozen_cols, fs.top_left_cell), (crate::PaneState::FrozenSplit, 4, 2, c5));
    }

    // ADR-0039 C3
    #[test]
    fn sheet_view_ids_are_listed_in_file_order() {
        use crate::journal::tests::fixtures::{custom_styles, package};
        let ids = |views: &str| {
            let sheet = format!("{views}<sheetData/>");
            let bytes = package(&[("Sheet1", sheet)], &[], None, &custom_styles(false));
            Journal::from_bytes(bytes).unwrap().sheet_view_ids(SheetRef::Index(0)).unwrap()
        };
        assert!(ids("").is_empty());
        assert_eq!(ids(r#"<sheetViews><sheetView workbookViewId="3"/><sheetView workbookViewId="0"/><sheetView/></sheetViews>"#), [Some(3), Some(0), None]);
    }

    // ADR-0039 G-R6 / G-W7
    fn three_sheets() -> Journal {
        let mut j = Journal::new().unwrap();
        j.add_sheet("B", 1).unwrap();
        j.add_sheet("C", 2).unwrap();
        j
    }

    #[test]
    fn active_sheet_reads_and_writes_activetab_and_tabselected() {
        let mut j = three_sheets();
        assert_eq!(j.active_sheet().unwrap(), 0);
        j.set_active_sheet(SheetRef::Name("C")).unwrap();
        assert_eq!(j.active_sheet().unwrap(), 2);
        j.set_active_sheet(SheetRef::Index(1)).unwrap();
        assert_eq!(j.active_sheet().unwrap(), 1);
        let bytes = j.to_bytes().unwrap();
        let mut again = Journal::from_bytes(bytes.clone()).unwrap();
        assert_eq!(again.active_sheet().unwrap(), 1, "a file whose activeTab is not the first sheet");
        let selected: Vec<bool> = (1..=3)
            .map(|i| String::from_utf8(crate::journal::tests::allowed::part(&bytes, &format!("xl/worksheets/sheet{i}.xml"))).unwrap().contains("tabSelected=\"1\""))
            .collect();
        assert_eq!(selected, [false, true, false], "only the active sheet is tabSelected");
        // undo (before any save) returns to the first sheet
        let mut u = three_sheets();
        u.set_active_sheet(SheetRef::Name("C")).unwrap();
        u.set_active_sheet(SheetRef::Index(1)).unwrap();
        u.truncate(u.current_seq() - 1).unwrap();
        assert_eq!(u.active_sheet().unwrap(), 2);
    }

    #[test]
    fn active_sheet_follows_sheet_ops_of_the_session() {
        let mut j = three_sheets();
        j.set_active_sheet(SheetRef::Name("C")).unwrap();
        j.delete_sheet("Sheet1").unwrap();
        assert_eq!(j.active_sheet().unwrap(), 1, "C is now at 1");
        j.move_sheet(1, 0).unwrap();
        assert_eq!(j.active_sheet().unwrap(), 0, "C moved to 0");
        j.add_sheet("D", 0).unwrap();
        assert_eq!(j.active_sheet().unwrap(), 1, "C is still the active sheet");
    }

    #[test]
    fn set_active_sheet_refusals_change_nothing() {
        let mut j = three_sheets();
        let before = j.to_bytes().unwrap();
        assert!(j.set_active_sheet(SheetRef::Name("Nope")).is_err());
        assert!(j.set_active_sheet(SheetRef::Index(9)).is_err());
        assert_eq!(j.to_bytes().unwrap(), before);
        let hide = OpInput { sheet: 1, kind: OpKind::Barrier { range: None, call: BarrierCall::SetSheetState(crate::SheetState::Hidden) } };
        j.inner.append(Api::Native, hide).unwrap();
        let before = j.to_bytes().unwrap();
        assert!(matches!(j.set_active_sheet(SheetRef::Name("B")), Err(Error::InvalidSetting { .. })));
        assert_eq!(j.to_bytes().unwrap(), before);
    }

    /// A workbook of `three_sheets` saved with `workbook.xml`'s `<bookViews>` replaced by `views`.
    fn with_book_views(views: &str) -> Vec<u8> {
        use std::io::Write;
        use crate::journal::tests::allowed::entries;
        let bytes = three_sheets().to_bytes().unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, body) in entries(&bytes) {
            let body = if n == "xl/workbook.xml" {
                let t = String::from_utf8(body).unwrap();
                let (a, b) = (t.find("<bookViews>").unwrap(), t.find("</bookViews>").unwrap() + "</bookViews>".len());
                format!("{}{views}{}", &t[..a], &t[b..]).into_bytes()
            } else {
                body
            };
            out.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(&body).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    /// Round 1 M1: view 0 is the one read and written, whatever a later view says.
    #[test]
    fn active_sheet_reads_and_writes_the_first_view() {
        let bytes = with_book_views(r#"<bookViews><workbookView/><workbookView activeTab="2"/></bookViews>"#);
        let mut j = Journal::from_bytes(bytes).unwrap();
        assert_eq!(j.active_sheet().unwrap(), 0, "view 0 has no activeTab");
        j.set_active_sheet(SheetRef::Index(2)).unwrap();
        assert_eq!(j.active_sheet().unwrap(), 2);
        let out = j.to_bytes().unwrap();
        let wb = String::from_utf8(crate::journal::tests::allowed::part(&out, "xl/workbook.xml")).unwrap();
        assert!(wb.contains(r#"<workbookView activeTab="2"/><workbookView activeTab="2"/>"#), "{wb}");
        // a first view with activeTab="1" wins over a later "2"
        let bytes = with_book_views(r#"<bookViews><workbookView activeTab="1"/><workbookView activeTab="2"/></bookViews>"#);
        assert_eq!(Journal::from_bytes(bytes).unwrap().active_sheet().unwrap(), 1);
    }

    /// Round 1 m2: `mc:AlternateContent` in `bookViews` is refused, nothing changes.
    #[test]
    fn set_active_sheet_refuses_alternate_content_in_book_views() {
        let ac = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="x15"><workbookView/></mc:Choice></mc:AlternateContent>"#;
        let bytes = with_book_views(&format!("<bookViews>{ac}</bookViews>"));
        let mut j = Journal::from_bytes(bytes).unwrap();
        let before = j.to_bytes().unwrap();
        assert!(j.set_active_sheet(SheetRef::Index(2)).is_err());
        assert_eq!(j.to_bytes().unwrap(), before);
        assert_eq!(j.current_seq(), 0, "nothing logged");
    }

    // ADR-0039 M2 L
    #[test]
    fn page_setup_reads_and_writes_through_the_journal() {
        use crate::{Orientation, PageSetup};
        let mut j = three_sheets();
        assert_eq!(j.page_setup(SheetRef::Index(0)).unwrap().orientation, None);
        let setup = PageSetup { orientation: Some(Orientation::Landscape), paper_size: Some(3), fit_to_width: Some(1), fit_to_height: Some(0), ..Default::default() };
        j.set_page_setup(SheetRef::Name("B"), &setup).unwrap();
        // a second write keeps what the first set
        j.set_page_setup(SheetRef::Name("B"), &PageSetup { scale: Some(50), ..Default::default() }).unwrap();
        let got = j.page_setup(SheetRef::Index(1)).unwrap();
        assert_eq!((got.orientation, got.paper_size, got.fit_to_width, got.fit_to_height, got.scale), (Some(Orientation::Landscape), Some(3), Some(1), Some(0), Some(50)));
        assert_eq!(j.page_setup(SheetRef::Index(0)).unwrap().paper_size, None, "other sheets are untouched");
        let mut again = Journal::from_bytes(j.to_bytes().unwrap()).unwrap();
        assert_eq!(again.page_setup(SheetRef::Index(1)).unwrap().paper_size, Some(3));
    }

    /// A refusal (scale outside 10-400) leaves the bytes and the log as they were.
    #[test]
    fn page_setup_refusal_is_byte_identical() {
        let mut j = three_sheets();
        let (before, seq) = (j.to_bytes().unwrap(), j.current_seq());
        let bad = crate::PageSetup { scale: Some(5), ..Default::default() };
        assert!(matches!(j.set_page_setup(SheetRef::Index(0), &bad), Err(Error::InvalidSetting { .. })));
        assert_eq!(j.to_bytes().unwrap(), before);
        assert_eq!(j.current_seq(), seq, "nothing logged");
    }

    // ADR-0039 A-write
    fn array_base() -> Vec<u8> {
        let s1 = r#"<dimension ref="A1:C2"/><sheetData><row r="1"><c r="A1"><f>X1+1</f><v>1</v></c><c r="C1"><f>A2*2</f><v>10</v></c></row><row r="2"><c r="A2"><v>5</v></c></row></sheetData>"#;
        crate::journal::tests::fixtures::package(&[("Sheet1", s1.to_owned())], &[], None, &crate::journal::tests::fixtures::custom_styles(false))
    }

    fn rng(a: &str, z: &str) -> CellRange {
        CellRange { first: CellIndex::parse(a).unwrap(), last: CellIndex::parse(z).unwrap() }
    }

    /// The anchor must be the range's first cell: refused, bytes and log untouched.
    #[test]
    fn array_formula_refusals_are_byte_identical() {
        let mut j = Journal::from_bytes(array_base()).unwrap();
        let (before, seq) = (j.to_bytes().unwrap(), j.current_seq());
        let at = |a: &str| CellIndex::parse(a).unwrap();
        assert!(j.set_array_formula(SheetRef::Index(0), at("B2"), rng("A1", "A2"), "1+1").is_err());
        assert!(j.set_array_formula(SheetRef::Index(0), at("A5"), rng("A5", "A1"), "1+1").is_err());
        assert!(j.set_array_formula(SheetRef::Index(0), at("A1"), rng("A1", "A2"), "1+").is_err());
        assert_eq!(j.to_bytes().unwrap(), before);
        assert_eq!(j.current_seq(), seq);
    }

    /// A truncate replays the logged array: the result equals a Journal that never wrote the cut op.
    #[test]
    fn array_formula_survives_truncate_replay() {
        let at = |a: &str| CellIndex::parse(a).unwrap();
        let mut j = Journal::from_bytes(array_base()).unwrap();
        j.set_array_formula(SheetRef::Index(0), at("E1"), rng("E1", "E3"), "X1:X3+1").unwrap();
        let seq = j.current_seq();
        j.write_cells(SheetRef::Index(0), &[(at("A2"), CellWrite::Number(6.0))]).unwrap();
        j.truncate(seq).unwrap();
        let mut direct = Journal::from_bytes(array_base()).unwrap();
        direct.set_array_formula(SheetRef::Index(0), at("E1"), rng("E1", "E3"), "X1:X3+1").unwrap();
        assert_eq!(j.to_bytes().unwrap(), direct.to_bytes().unwrap());
        // a write into a result cell is refused
        assert!(matches!(
            j.write_cells(SheetRef::Index(0), &[(at("E2"), CellWrite::Number(1.0))]),
            Err(Error::ArrayResultCell { .. })
        ));
    }

    /// m3: a truncate across the array op leaves its result cells writable again, and the bytes are a
    /// fresh run's. Flipping `one_cell_call` to true for the array op (so `truncate` may take the fast
    /// path) is an equivalent mutant: `truncate_fast`'s restore rebuilds the census, so this passes
    /// either way; the `Fast.eligible = false` branch stays because the ADR-0024 note requires it.
    #[test]
    fn truncate_across_the_array_op_frees_the_result_cells() {
        let at = |a: &str| CellIndex::parse(a).unwrap();
        let mut j = Journal::from_bytes(array_base()).unwrap();
        let cut = j.current_seq();
        j.write_cells(SheetRef::Index(0), &[(at("A2"), CellWrite::Number(6.0))]).unwrap();
        j.set_array_formula(SheetRef::Index(0), at("E1"), rng("E1", "E3"), "X1:X3+1").unwrap();
        j.truncate(cut).unwrap();
        j.write_cells(SheetRef::Index(0), &[(at("E2"), CellWrite::Number(1.0))]).unwrap();
        let mut fresh = Journal::from_bytes(array_base()).unwrap();
        fresh.write_cells(SheetRef::Index(0), &[(at("E2"), CellWrite::Number(1.0))]).unwrap();
        assert_eq!(j.to_bytes().unwrap(), fresh.to_bytes().unwrap());
    }

    // ADR-0039 M3 IM
    fn png_size(w: u32, h: u32, phys: Option<u32>) -> Vec<u8> {
        let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
        if let Some(ppm) = phys {
            b.extend_from_slice(&[0, 0, 0, 9]);
            b.extend_from_slice(b"pHYs");
            b.extend_from_slice(&ppm.to_be_bytes());
            b.extend_from_slice(&ppm.to_be_bytes());
            b.extend_from_slice(&[1, 0, 0, 0, 0, 0]);
        }
        b.extend_from_slice(&[0, 0, 0, 0]);
        b.extend_from_slice(b"IEND");
        b.extend_from_slice(&[0, 0, 0, 0]);
        b
    }

    /// The pixel size ignores the DPI the natural EMU size follows (72 dpi = 2835 px/m).
    #[test]
    fn image_pixel_size_ignores_dpi() {
        let png = png_size(40, 30, Some(2835));
        assert_eq!(Journal::image_pixel_size(&png).unwrap(), ("png", Some((40, 30))));
        let gif = b"GIF89a\x02\x00\x03\x00".to_vec();
        assert_eq!(Journal::image_pixel_size(&gif).unwrap(), ("gif", Some((2, 3))));
        let mut bmp = [0u8; 54];
        bmp[..2].copy_from_slice(b"BM");
        bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&2_i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&3_i32.to_le_bytes());
        assert_eq!(Journal::image_pixel_size(&bmp).unwrap(), ("bmp", None));
        assert!(Journal::image_pixel_size(b"not a picture").is_err());

        // JPEG: width and height are not swapped, and a 72-dpi JFIF does not change them.
        let mut jpeg = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x01\x00\x48\x00\x48\x00\x00\xff\xc0\x00\x0b\x08".to_vec();
        jpeg.extend_from_slice(&[0, 20, 0, 30]);
        jpeg.extend_from_slice(b"\x01\x01\x11\x00\xff\xda\x00\x08\x01\x01\x00\x00\x3f\x00\x00\xff\xd9");
        assert_eq!(Journal::image_pixel_size(&jpeg).unwrap(), ("jpeg", Some((30, 20))));
    }

    /// An extent past the EMU limit is refused with nothing logged and the bytes unchanged.
    #[test]
    fn insert_image_over_the_emu_limit_is_refused_byte_identical() {
        let mut j = Journal::from_bytes(array_base()).unwrap();
        let (before, seq) = (j.to_bytes().unwrap(), j.current_seq());
        let at = CellIndex::parse("B2").unwrap();
        let over = crate::images::MAX_EMU + 1;
        for (w, h) in [(over, 9525), (9525, over)] {
            assert!(j.insert_image(SheetRef::Index(0), at, &png_size(4, 3, None), w, h).is_err());
            assert_eq!(j.to_bytes().unwrap(), before);
            assert_eq!(j.current_seq(), seq);
        }
    }

    /// The anchor is one cell sized width x 9525 by height x 9525 EMU; a refusal changes nothing.
    #[test]
    fn insert_image_sizes_in_pixels_and_refusals_are_byte_identical() {
        let mut j = Journal::from_bytes(array_base()).unwrap();
        let (before, seq) = (j.to_bytes().unwrap(), j.current_seq());
        let at = CellIndex::parse("B2").unwrap();
        for (bytes, w, h) in [(png_size(4, 3, None), 0, 5), (png_size(4, 3, None), 5, 0), (b"junk".to_vec(), 1, 1)] {
            assert!(j.insert_image(SheetRef::Index(0), at, &bytes, w * 9525, h * 9525).is_err());
            assert_eq!(j.to_bytes().unwrap(), before);
            assert_eq!(j.current_seq(), seq, "nothing logged");
        }
        j.insert_image(SheetRef::Index(0), at, &png_size(4, 3, Some(2835)), 40 * 9525, 30 * 9525).unwrap();
        let z = zip::ZipArchive::new(std::io::Cursor::new(j.to_bytes().unwrap())).unwrap();
        let drawing = (0..z.len()).map(|i| z.name_for_index(i).unwrap().unwrap().into_owned()).find(|n| n.contains("drawings/drawing")).unwrap();
        let mut z = z;
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut z.by_name(&drawing).unwrap(), &mut xml).unwrap();
        assert!(xml.contains(r#"cx="381000" cy="285750""#), "{xml}");
    }
}
