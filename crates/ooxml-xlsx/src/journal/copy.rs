//! `copy_sheet` in the Journal (ADR-0031 §6, unit C1).
//!
//! The shadow's own `copy_sheet` validates and applies the copy; the Journal
//! gives the copy one `New` sheet id and one `New` run per axis (as an add),
//! logs the GUIDs the call drew (§6.3) and makes the copy take the source's
//! pending Commit work with it (§6.2): the source's changed set becomes carried
//! marks on the copy, and the source's recorded strips (`Journal::calcs` and the
//! row and column ops' records, logged before the copy) are mapped to the copy
//! and kept in the copy op's own record, with the copy's own strips.

use std::collections::{BTreeMap, BTreeSet};

use super::commit::CalcInputs;
use super::state::{p_content, state_of};
use super::{Carry, Journal};
use crate::error::Result;
use crate::reference::CellIndex;
#[cfg(any(test, feature = "test-support"))]
use super::sheets::SheetMutant;

/// What a copy takes from its source, read before the call (positions on the source, which
/// are the copy's).
#[derive(Default)]
pub(super) struct CopyInputs {
    /// The source's changed set (§6.2), present cells only: `(content mark, style mark, the
    /// source cell's base formula-ness)`; the last is the copy cell's `base_formula` (#783).
    pub(super) marks: BTreeMap<CellIndex, (bool, bool, bool)>,
    /// A content-marked source cell whose formula-ness at the copy is not its base one: the copy's
    /// formula set differs from the Base's there, a sticky change as a dead cell's is (#783 round 3 M1).
    pub(super) fx_changed: bool,
    /// The source's recorded strips (round 1 B1), every position (round 2 M1).
    pub(super) pending: BTreeSet<CellIndex>,
    /// The marked source cells that are an array this session wrote (or a copy's inherited one).
    pub(super) arrays: BTreeSet<CellIndex>,
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Accepted copies in this thread: `(any, with the source's recorded strips, with inherited
    /// marks)` (the generator's coverage floors).
    pub static COPIES: std::cell::Cell<(u32, u32, u32)> = const { std::cell::Cell::new((0, 0, 0)) };
}

/// A mutant switch of unit C1: the variant under test, `()` otherwise (where `on` is `false`).
#[cfg(any(test, feature = "test-support"))]
macro_rules! mutant {
    ($v:ident) => {
        SheetMutant::$v
    };
}
#[cfg(not(any(test, feature = "test-support")))]
macro_rules! mutant {
    ($v:ident) => {
        ()
    };
}

impl Journal {
    /// Whether a C1 mutant is on.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn copy_on(&self, m: SheetMutant) -> bool {
        self.sheet_mutant() == Some(m)
    }

    #[cfg(not(any(test, feature = "test-support")))]
    pub(super) fn copy_on(&self, (): ()) -> bool {
        false
    }

    /// Reads what the copy of sheet `source` (op `seq`) inherits, before the call: the shadow
    /// is unchanged, so an error here leaves nothing to undo.
    pub(super) fn copy_inputs(&mut self, source: usize, seq: u64) -> Result<CopyInputs> {
        let mut out = CopyInputs::default();
        let Some(&sid) = self.sheets.get(source) else {
            return Ok(out);
        };
        let (no_inherit, future, skip_results, drop_pending) = (
            self.copy_on(mutant!(CopyNoInheritance)),
            self.copy_on(mutant!(CopyMapsFutureStrips)),
            self.copy_on(mutant!(CopySkipsResultCells)),
            self.copy_on(mutant!(CopyDropsPendingRecords)),
        );
        // the changed set (a current difference or a carried mark), with the seeds R3 would
        // take from each cell (m6: a style-only change gives no content mark)
        let keys: BTreeSet<super::CellKey> =
            self.tracked.keys().chain(self.carried.keys()).filter(|k| k.sheet == sid).copied().collect();
        // the anchors of the array writes logged before the copy, once (m3 of PR #967 round 2)
        let array_writes: BTreeSet<super::CellKey> = self
            .log
            .iter()
            .filter(|l| l.seq < seq)
            .filter_map(|l| match &l.op {
                super::op::Op::Cell { sheet, row, col, call: super::op::CellCall::ArrayFormula { .. } } => {
                    Some(super::CellKey { sheet: *sheet, row: *row, col: *col })
                }
                _ => None,
            })
            .collect();
        for k in keys {
            let (t, c) = (self.tracked.get(&k), self.carried.get(&k).copied());
            if !(t.is_some_and(|t| t.differs) || c.is_some()) || no_inherit {
                continue;
            }
            let Some((_, at)) = self.cell_index(&k) else { continue };
            let content = t.and_then(|t| t.content_seq).or(c.and_then(|c| c.content_seq)).is_some();
            // (as `close_epoch` carries a mark: a live style seq, or the carried one)
            let style = t.and_then(|t| t.style_seqs.last().copied()).or(c.and_then(|c| c.style_seq)).is_some();
            // a source cell the session removed has no copy cell
            if self.shadow.snapshot_cell(source, at)?.node().is_some() {
                // the copy's net base is the source cell's base (R3 judges the session net):
                // as `formula_changed_among` reads it, a carried mark's first (#783 round 2 M1)
                let base_formula = c.map_or_else(|| t.is_some_and(|t| t.base_p.is_formula()), |c| c.base_formula);
                if content && !out.fx_changed {
                    let snap = self.shadow.snapshot_cell(source, at)?;
                    let cur = state_of(&mut self.shadow, source, at, snap.node())?;
                    out.fx_changed = p_content(&self.shadow, source, at, &cur).is_formula() != base_formula;
                }
                out.marks.insert(at, (content, style, base_formula));
                let written = array_writes.contains(&k);
                if content && (written || self.copy_arrays.contains(&k)) {
                    out.arrays.insert(at);
                }
            }
        }
        // the records logged before the copy (round 2 m1), read without any cell state
        // (round 3 m1)
        let mut inputs = CalcInputs::default();
        self.structural_inputs(&mut inputs, (!future).then_some(seq));
        if !drop_pending {
            out.pending = inputs
                .structural
                .iter()
                .filter(|&&(s, at, _)| s == source && (!skip_results || self.shadow.census.at(s, at).is_some()))
                .map(|&(_, at, _)| at)
                .collect();
        }
        Ok(out)
    }

    /// After the call and the copy's vectors: the inherited marks on the copy at `position`
    /// (§6.2, m6's `Carry` fields; `base_formula` is the source cell's base one, #783).
    pub(super) fn copy_marks(&mut self, position: usize, marks: &BTreeMap<CellIndex, (bool, bool, bool)>, arrays: &BTreeSet<CellIndex>, seq: u64) {
        #[cfg(any(test, feature = "test-support"))]
        COPIES.with(|c| {
            let (n, p, m) = c.get();
            c.set((n + 1, p, m + u32::from(!marks.is_empty())));
        });
        for (&at, &(content, style, base_formula)) in marks {
            let key = self.cell_key(position, at);
            if arrays.contains(&at) {
                self.copy_arrays.insert(key);
            }
            self.carried.insert(
                key,
                Carry { content_seq: content.then_some(seq), base_formula, style_seq: style.then_some(seq), base_s: None },
            );
        }
    }
}
