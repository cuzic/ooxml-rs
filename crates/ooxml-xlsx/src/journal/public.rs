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
pub fn lift(e: JournalError) -> Error {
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
        range.ensure_ordered("range")?;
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
    pub fn multi_op_call(&mut self, f: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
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

    // ADR-0041 D3

    /// As `Worksheet::move_range` (0-based `range`): epoch-closing. The sequential call's report is not
    /// returned. `rows == cols == 0` is validated and leaves no trace.
    pub fn move_range(&mut self, sheet: SheetRef<'_>, range: CellRange, rows: i32, cols: i32, translate: bool) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::MoveRange { range, rows, cols, translate })
    }

    // ---- private ----

    fn structural(&mut self, sheet: SheetRef<'_>, axis: Axis, kind: StepKind, at: u32, count: u32) -> Result<()> {
        let sheet = self.resolve(sheet)?;
        self.append(sheet, OpKind::Structural { axis, kind, at, count })
    }

    pub fn append(&mut self, sheet: usize, kind: OpKind) -> Result<()> {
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
    /// Each cell's style per group, row-major over `range` (empty when inverted): the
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
        range.ensure_ordered("set_array_formula")?;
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


// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Journal {
    #[doc(hidden)]
    pub fn ts_inner(&self) -> &Inner {
        &self.inner
    }
    #[doc(hidden)]
    pub fn ts_inner_mut(&mut self) -> &mut Inner {
        &mut self.inner
    }
}
