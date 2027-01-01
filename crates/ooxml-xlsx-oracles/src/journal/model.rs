//! The test-side naive vector model (ADR-0024 oracle 1, review round 7 M6).
//!
//! Oracle 1's predicates align cells **by Base id** across structural ops.
//! This model is where ids come from on the test side. It deliberately does
//! not use the Journal's vectors (`journal::ids`, step maps): each (sheet,
//! axis) is one dense `Vec<u32>` over the whole axis, position -> id, with
//! `Vec::splice` and `Vec::drain` for the ops. A test that shared the
//! Journal's vectors would agree with the Journal's own bugs.
//!
//! Id encoding: a Base line `p` (0-based) has id `p`; every other id is
//! `FRESH + n` (a line a structural op inserted, or one scrolled in at the
//! far end). An id is carried as a `CellIndex { row: row id, col: col id }`,
//! so a `(sheet, CellIndex)` [`Cell`] of a record is a cell's id.
//!
//! The axes are created lazily: an axis no structural op touched is the
//! identity, so the model costs nothing for a case without structural ops.

use std::collections::BTreeMap;

use super::predicates::Cell;
use crate::reference::CellIndex;
use crate::workbook::Workbook;

/// Ids at or above this are not Base lines (a Base row is below 2^20).
pub(crate) const FRESH: u32 = 1 << 21;

/// Sheet ids of copies start past this (no Base or appended position reaches it).
const COPY_SHEETS: usize = 1000;

/// Sheet ids of added sheets (`add_sheet`, `add_chart_sheet`) start past this, below the
/// copies' so `is_copy` stays false for them.
const ADD_SHEETS: usize = 500;

/// Is a model sheet id a copy's (ADR-0031 C1)?
pub(crate) fn is_copy(id: usize) -> bool {
    id > COPY_SHEETS
}

/// The probe's output (see [`probe_strips`]): the Base with only `ops` applied sequentially, as
/// a Doc under the probe's model; `None` when a call was refused.
pub(crate) fn probe_doc(base: &[u8], ops: &[ProbeOp]) -> Option<(super::predicates::Doc, Model)> {
    let mut wb = Workbook::from_bytes(base.to_vec()).expect("Base workbook");
    let mut model = Model::identity();
    for op in ops {
        let n_before: Vec<String> = wb.sheet_names().map(str::to_owned).collect();
        let r = match op {
            ProbeOp::Struct(op) => op.apply_seq(&mut wb),
            ProbeOp::Sheet(input) => crate::lib_journal::op::apply_seq(&mut wb, input),
        };
        r.ok()?;
        match op {
            ProbeOp::Struct(op) => model.apply(op),
            ProbeOp::Sheet(input) => model.apply_sheet(input, &n_before),
        }
    }
    Some((super::predicates::Doc::of_model(&wb.to_bytes().expect("bytes"), &model), model))
}

const MAX_ROWS: u32 = 1 << 20;
const MAX_COLS: u32 = 1 << 14;

/// Once an op has touched a row axis the model keeps its first `ROW_WINDOW`
/// positions (the harness never looks further: the fixtures and the
/// generator stay in the first rows, and the cost of 2^20 entries per op is
/// what bounded the case count in a debug build). A position past the window
/// of a touched axis panics instead of answering.
pub(crate) const ROW_WINDOW: u32 = 1 << 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    Row,
    Col,
}

/// A structural op as the harness names it (the Journal has no `OpKind` for
/// it until J2a; the sequential side runs it through `Worksheet`'s methods).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StructOp {
    pub(crate) sheet: usize,
    pub(crate) axis: Axis,
    pub(crate) insert: bool,
    /// Zero-based line of the first line inserted before / deleted.
    pub(crate) at: u32,
    pub(crate) count: u32,
}

impl StructOp {
    /// The sequential call (`Err` leaves the workbook as it was).
    pub(crate) fn apply_seq(&self, wb: &mut Workbook) -> crate::error::Result<()> {
        let mut ws = wb.worksheet_by_index(self.sheet)?;
        match (self.axis, self.insert) {
            (Axis::Row, true) => ws.insert_rows(self.at, self.count),
            (Axis::Row, false) => ws.delete_rows(self.at, self.count),
            (Axis::Col, true) => ws.insert_cols(self.at, self.count),
            (Axis::Col, false) => ws.delete_cols(self.at, self.count),
        }
        .map(drop)
    }
}

/// Position -> Base sheet id, and position -> line id on each Base sheet.
#[derive(Clone, Debug, Default)]
pub(crate) struct Model {
    /// Position -> sheet id for a prefix of the positions; unlisted positions are
    /// identity (a Base sheet's id is its Base position). Follows every accepted
    /// move, delete, add and copy: a deleted sheet's id leaves, and an added
    /// sheet or a copy takes a fresh id (`ADD_SHEETS + k`, `COPY_SHEETS + k`)
    /// at its position, so no two sheets share an id.
    sheets: Vec<usize>,
    axes: BTreeMap<(usize, bool), Vec<u32>>,
    next_fresh: u32,
    /// Copies so far: the `k`-th copy's sheet id is `COPY_SHEETS + k`.
    copies: usize,
    /// Added sheets so far: the `k`-th one's sheet id is `ADD_SHEETS + k`.
    adds: usize,
    /// id -> position per axis, built on first use after an `apply` (a lookup
    /// aid for the debug-build cost of scanning the vector per cell; the
    /// vectors above stay the model).
    inverse: std::cell::RefCell<BTreeMap<(usize, bool), std::collections::HashMap<u32, u32>>>,
}

impl Model {
    pub(crate) fn identity() -> Model {
        Model::default()
    }

    /// Every sheet and line id is at its Base position.
    pub(crate) fn is_identity(&self) -> bool {
        self.axes.is_empty() && self.sheets.iter().copied().eq(0..self.sheets.len())
    }

    pub(super) fn sheet_id(&self, position: usize) -> usize {
        self.sheets.get(position).copied().unwrap_or(position)
    }

    pub(super) fn sheet_position(&self, id: usize) -> usize {
        self.sheets.iter().position(|&sheet| sheet == id).unwrap_or(id)
    }

    /// Update the independent model after an accepted sheet operation.
    pub(super) fn apply_sheet(&mut self, input: &crate::lib_journal::op::OpInput, names_before: &[String]) {
        use crate::lib_journal::op::{OpKind, SheetCall};
        let sheets_before = names_before.len();
        // a deleted sheet's id leaves the positions, so a sheet added there later does not take
        // it (a copy's id would else stay alive and its strips be wanted, PR #657's CI)
        if let OpKind::Sheet(SheetCall::Delete { name, .. }) = &input.ts_kind()
            && let Some(position) = names_before.iter().position(|n| n == name)
        {
            self.sheets.extend(self.sheets.len()..sheets_before);
            self.sheets.remove(position);
            self.inverse.borrow_mut().clear();
            return;
        }
        // A copy (ADR-0031 §6.1) is a new sheet at `position` whose lines are the `New` runs
        // the Journal draws for it, as an add's: its id is past every Base and appended
        // position, and its axes carry the Journal's run ids (`new_line_id`), so a record or
        // a carried mark the Journal names by id meets the same cell here.
        if let OpKind::Sheet(SheetCall::Copy { position, .. }) = *input.ts_kind() {
            let c = self.next_fresh;
            self.next_fresh += 1 + MAX_ROWS + MAX_COLS;
            self.sheets.extend(self.sheets.len()..sheets_before);
            self.copies += 1;
            let id = COPY_SHEETS + self.copies;
            self.sheets.insert(position, id);
            self.axes.insert((id, false), (0..ROW_WINDOW).map(|p| FRESH + c + 1 + p).collect());
            self.axes.insert((id, true), (0..MAX_COLS).map(|p| FRESH + c + 1 + MAX_ROWS + p).collect());
            self.inverse.borrow_mut().clear();
            return;
        }
        // The Journal draws a new sheet's ids (the sheet, a `New` run per axis) from the
        // counter its structural ops draw from (`new_sheet_ids`), so the model's counter
        // moves with it; without this, a fresh line after an added sheet has a different
        // id on the two sides.
        // An added sheet takes a fresh id at its position, as a copy does, so a sheet
        // added mid-book after a delete does not share an id with the sheet there (PR #661
        // round 1 m1). Its lines keep the identity map: it has no cells to name yet.
        if let OpKind::Sheet(SheetCall::Add { position, .. } | SheetCall::AddChart { position, .. }) = *input.ts_kind() {
            self.next_fresh += 1 + MAX_ROWS + MAX_COLS;
            self.sheets.extend(self.sheets.len()..sheets_before);
            self.adds += 1;
            self.sheets.insert(position, ADD_SHEETS + self.adds);
            self.inverse.borrow_mut().clear();
            return;
        }
        if let OpKind::Sheet(SheetCall::Move { to }) = *input.ts_kind()
            && input.ts_sheet() != to
        {
            self.sheets.extend(self.sheets.len()..=input.ts_sheet().max(to));
            let id = self.sheets.remove(input.ts_sheet());
            self.sheets.insert(to, id);
            self.inverse.borrow_mut().clear();
        }
    }

    fn limit(axis: Axis) -> u32 {
        match axis {
            Axis::Row => MAX_ROWS,
            Axis::Col => MAX_COLS,
        }
    }

    fn fresh(&mut self) -> u32 {
        let id = FRESH + self.next_fresh;
        self.next_fresh += 1;
        id
    }

    /// Run `op` on the vectors. Call it only for an op the sequential API
    /// accepted (a refused op changes nothing).
    pub(crate) fn apply(&mut self, op: &StructOp) {
        let limit = match op.axis {
            Axis::Row => ROW_WINDOW,
            Axis::Col => MAX_COLS,
        } as usize;
        self.inverse.borrow_mut().clear();
        let key = (self.sheet_id(op.sheet), op.axis == Axis::Col);
        let mut v = self
            .axes
            .remove(&key)
            .unwrap_or_else(|| (0..limit as u32).collect());
        let (at, count) = (op.at as usize, op.count as usize);
        if op.insert {
            let fresh: Vec<u32> = (0..count).map(|_| self.fresh()).collect();
            v.splice(at..at, fresh);
            v.truncate(limit);
        } else {
            let end = (at + count).min(v.len());
            v.drain(at.min(end)..end);
            while v.len() < limit {
                let id = self.fresh();
                v.push(id);
            }
        }
        self.axes.insert(key, v);
    }

    /// Does the model track the rows of `sheet` only up to `ROW_WINDOW`, with `row` past it?
    pub(crate) fn past_row_window(&self, sheet: usize, row: i64) -> bool {
        self.axes.contains_key(&(self.sheet_id(sheet), false)) && row >= i64::from(ROW_WINDOW)
    }

    fn line(&self, sheet: usize, axis: Axis, pos: u32) -> u32 {
        match self.axes.get(&(sheet, axis == Axis::Col)) {
            Some(v) => *v
                .get(pos as usize)
                .unwrap_or_else(|| panic!("the model's window ends at {}: position {pos}", v.len())),
            None => pos,
        }
    }

    /// The id of the cell at `pos` now.
    pub(crate) fn id_of(&self, (sheet, pos): Cell) -> Cell {
        let sheet = self.sheet_id(sheet);
        (
            sheet,
            CellIndex {
                row: self.line(sheet, Axis::Row, pos.row),
                col: self.line(sheet, Axis::Col, pos.col),
            },
        )
    }

    /// The position of a line id now, if it is alive.
    fn position(&self, sheet: usize, axis: Axis, id: u32) -> Option<u32> {
        match self.axes.get(&(sheet, axis == Axis::Col)) {
            Some(v) => self
                .inverse
                .borrow_mut()
                .entry((sheet, axis == Axis::Col))
                .or_insert_with(|| v.iter().enumerate().map(|(p, &x)| (x, p as u32)).collect())
                .get(&id)
                .copied(),
            None => (id < Model::limit(axis)).then_some(id),
        }
    }

    /// The position of a cell id now, or `None` if one of its lines died.
    pub(crate) fn pos_of(&self, (sheet, id): Cell) -> Option<Cell> {
        Some((
            self.sheet_position(sheet),
            CellIndex {
                row: self.position(sheet, Axis::Row, id.row)?,
                col: self.position(sheet, Axis::Col, id.col)?,
            },
        ))
    }
}

/// The id of a Journal `New(n)` line in this encoding: `FRESH + n`. J2b
/// reconciles it with the model's own counter (the PR's open questions).
pub(crate) fn new_line_id(n: u64) -> u32 {
    FRESH + u32::try_from(n).expect("a test-sized id")
}

/// The probe of oracle 1 (round 9, M1): `base` with only `ops` applied, in
/// order, on a sequential workbook; the cells each strips (by id) and whether
/// a call was refused (the probe then stops, and the clause is skipped).
///
/// The strips are read by diffing the output around each op, not from C3c's
/// `Workbook::take_structural_calc()` record, so the probe is independent of
/// the Journal's own bookkeeping; J2b can cross-check the two.
pub(crate) fn probe_strips(
    base: &[u8],
    ops: &[ProbeOp],
) -> (std::collections::BTreeSet<Cell>, bool) {
    use super::predicates::{Doc, strips};
    let mut wb = Workbook::from_bytes(base.to_vec()).expect("Base workbook");
    let mut model = Model::identity();
    let mut found = std::collections::BTreeSet::new();
    for op in ops {
        let before = Doc::of_model(&wb.to_bytes().expect("bytes"), &model);
        let n_before: Vec<String> = wb.sheet_names().map(str::to_owned).collect();
        let r = match op {
            ProbeOp::Struct(op) => op.apply_seq(&mut wb),
            ProbeOp::Sheet(input) => crate::lib_journal::op::apply_seq(&mut wb, input),
        };
        if r.is_err() {
            return (found, true);
        }
        match op {
            ProbeOp::Struct(op) => model.apply(op),
            ProbeOp::Sheet(input) => model.apply_sheet(input, &n_before),
        }
        let after = Doc::of_model(&wb.to_bytes().expect("bytes"), &model);
        found.extend(strips(&before, &after));
    }
    (found, false)
}

/// One op of the probe's replay: a structural op or a sheet op.
#[derive(Clone, Debug)]
pub(crate) enum ProbeOp {
    Struct(StructOp),
    Sheet(Box<crate::lib_journal::op::OpInput>),
}
