//! Range writes through the Journal (ADR-0023 U4b-2): the twins of the
//! sequential `write_changed_cells` and `clear_range`.
//!
//! The pre-drop reads the settled shadow with the pending cache strips
//! applied (§6.2 m1), then the remainder is **one** `WriteCells` op with
//! `groups` set, so the shadow, the replay and the sequential reference all
//! apply it with the same clearing set.

use super::op::{Api, OpInput, OpKind, WriteValue, cell_write};
use super::{Journal, JournalError};
use crate::read_range::PendingCacheMask;
use crate::worksheet::StripMask;
use crate::{CellIndex, CellRange, CellWrite, Workbook};

type Res<T> = std::result::Result<T, JournalError>;

/// The Journal's [`WriteValue`] of a `write_cells` item. `FormulaWithResult`
/// supplies a cache, which the Journal does not take (J1a (a)).
pub(crate) fn write_value(w: &CellWrite<'_>) -> Res<WriteValue> {
    Ok(match w {
        CellWrite::Number(v) => WriteValue::Number(*v),
        CellWrite::String(s) => WriteValue::String((*s).into()),
        CellWrite::IsoDate(s) => WriteValue::IsoDate((*s).into()),
        CellWrite::DateTime(d, kind) => WriteValue::DateTime(*d, *kind),
        CellWrite::Duration(days) => WriteValue::Duration(*days),
        CellWrite::Error(e) => WriteValue::Error((*e).into()),
        CellWrite::Bool(b) => WriteValue::Bool(*b),
        CellWrite::Clear => WriteValue::Clear,
        CellWrite::Formula(t) => WriteValue::Formula((*t).into()),
        CellWrite::RemoveFormula => WriteValue::RemoveFormula,
        CellWrite::ClearValue => WriteValue::ClearValue,
        CellWrite::FormulaWithResult(..) => {
            return Err(JournalError::Unsupported {
                op: "with_result",
                reason: super::op::unsupported_reason("with_result"),
            });
        }
    })
}

impl Journal {
    /// Writes only the cells whose value differs from what the sheet reads
    /// now (as the View reads it), as one op; returns how many it wrote.
    /// Nothing is appended (no `seq`, no generation) when all are dropped.
    ///
    /// A `CellWrite::FormulaWithResult` item is `Unsupported` (J1a (a): the
    /// Journal has no call that supplies a cache), refused before anything is
    /// read: the Journal is unchanged.
    pub(crate) fn write_changed_cells(&mut self, api: Api, sheet: usize, writes: &[(CellIndex, CellWrite<'_>)]) -> Res<usize> {
        let writes = writes.iter().map(|(at, w)| Ok((*at, write_value(w)?))).collect::<Res<Vec<_>>>()?;
        let writes = writes.as_slice();
        self.enter_range_write()?;
        let was_active = self.shadow.registries.strings.is_some();
        let planned = self.plan_changed_in_view(sheet, writes);
        self.shadow.forget_activation_on_error(was_active, &planned);
        let kept = planned.map_err(JournalError::Op)?;
        // the append plans afresh: a registry activated by the pre-drop plan
        // is forgotten (as the sequential call does for a call that wrote
        // nothing), so a skipped or refused op leaves none
        if !was_active && self.shadow.check_poisoned().is_ok() {
            self.shadow.registries.strings = None;
        }
        if kept.is_empty() {
            return Ok(0);
        }
        let cells: Vec<(CellIndex, WriteValue)> = kept.iter().map(|&i| writes[i].clone()).collect();
        let written = cells.len();
        self.append(api, OpInput { sheet, kind: OpKind::WriteCells { cells, groups: true } })?;
        Ok(written)
    }

    /// Clears the content of every stored cell with content in `range`, as
    /// one op; returns how many. Nothing is appended when there are none.
    pub(crate) fn clear_range(&mut self, api: Api, sheet: usize, range: CellRange) -> Res<usize> {
        self.enter_range_write()?;
        let targets = self.clear_targets_in_view(sheet, range).map_err(JournalError::Op)?;
        if targets.is_empty() {
            return Ok(0);
        }
        let written = targets.len();
        let cells = targets.into_iter().map(|at| (at, WriteValue::ClearValue)).collect();
        self.append(api, OpInput { sheet, kind: OpKind::WriteCells { cells, groups: true } })?;
        Ok(written)
    }

    /// The reads' entry: refuses a broken Journal, settles a stale shadow and
    /// has the pending-strip inputs current.
    fn enter_range_write(&mut self) -> Res<()> {
        if self.broken {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        self.settle()?;
        self.refresh_inputs().map_err(JournalError::Op)
    }

    /// The cells `clear_range` clears, with the pending strips applied: a
    /// formula whose cache is to be stripped has content whatever its stale
    /// `<v>` says (round 1 M2).
    fn clear_targets_in_view(&mut self, sheet: usize, range: CellRange) -> crate::error::Result<Vec<CellIndex>> {
        let mut ws = self.shadow.worksheet_by_index(sheet)?;
        let inputs = self.calc_cache.as_ref().expect("refreshed").inputs.as_edit();
        let mut mask_plan = None;
        let mut mask = |wb: &mut Workbook, at: CellIndex| {
            mask_plan.get_or_insert_with(|| PendingCacheMask::new(wb, inputs)).strips(wb, sheet, at)
        };
        let mask: Option<&mut StripMask<'_>> = PendingCacheMask::has_pending(&inputs).then_some(&mut mask);
        ws.clear_targets(range, mask)
    }

    /// The positions in `writes` that change their target, after the
    /// validation of all of them (the sequential order).
    fn plan_changed_in_view(&mut self, sheet: usize, writes: &[(CellIndex, WriteValue)]) -> crate::error::Result<Vec<usize>> {
        let mut ws = self.shadow.worksheet_by_index(sheet)?;
        let writes: Vec<(CellIndex, CellWrite<'_>)> = writes.iter().map(|(at, v)| (*at, cell_write(v))).collect();
        let inputs = self.calc_cache.as_ref().expect("refreshed").inputs.as_edit();
        let mut mask_plan = None;
        let mut mask = |wb: &mut Workbook, at: CellIndex| {
            mask_plan.get_or_insert_with(|| PendingCacheMask::new(wb, inputs)).strips(wb, sheet, at)
        };
        let mask: Option<&mut StripMask<'_>> = PendingCacheMask::has_pending(&inputs).then_some(&mut mask);
        Ok(ws.plan_changed(&writes, mask)?.into_iter().map(|(i, _)| i).collect())
    }
}
