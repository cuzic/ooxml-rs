//! Tab colour in the Journal (ADR-0031 §4, unit T).
//!
//! `set_tab_color_attributes` is a barrier op ([`BarrierCall::SetTabColor`]) on the op's sheet,
//! logged by sheet id like every barrier op: ordered, no epoch, no snapshot, no record
//! (`sheetPr/tabColor` is read by no formula, census entry, context or index). The call has no
//! "same value" branch, so the Journal decides the no-op itself: a call that would set exactly the
//! attributes the shadow's tab colour holds runs the call's checks and leaves no trace (§2.5).

use super::op::{BarrierCall, OpInput, OpKind, tab_color_args};
use super::{Journal, JournalError};
#[cfg(any(test, feature = "test-support"))]
use super::{op::Op, sheets::SheetMutant};

impl Journal {
    /// `Ok(true)`: `input` is a tab colour call that would set the attributes its sheet's tab
    /// colour holds on the shadow; the call's checks ran and nothing changed. `Err(Op)`: the
    /// call's refusal (the sequential one), nothing changed.
    pub(super) fn tab_color_noop(&mut self, input: &OpInput) -> std::result::Result<bool, JournalError> {
        let OpKind::Barrier { call: BarrierCall::SetTabColor(attributes), .. } = &input.kind else {
            return Ok(false);
        };
        #[cfg(any(test, feature = "test-support"))]
        if self.sheet_mutant() == Some(SheetMutant::TabColorNoOpLogged) {
            return Ok(false);
        }
        let r = self
            .shadow
            .worksheet_by_index(input.sheet)
            .map(|ws| ws.name().to_owned())
            .and_then(|name| self.shadow.tab_color_is(&name, &tab_color_args(attributes)));
        match r {
            Ok(same) => Ok(same),
            Err(e) if self.shadow.check_poisoned().is_err() => Err(JournalError::Internal { seq: self.next_seq, source: e }),
            Err(e) => Err(JournalError::Op(e)),
        }
    }

    /// Mutant `TabColorByIndex`: the sheet of a tab colour op logged as the id of the sheet at its
    /// position in the Base's sheet order, not by its own id (ADR-0031 §2.3).
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn tab_color_mutant(&self, input: &OpInput, op: Op) -> Op {
        match op {
            Op::Barrier { sheet: Some(_), range, call: call @ BarrierCall::SetTabColor(_) }
                if self.sheet_mutant() == Some(SheetMutant::TabColorByIndex) =>
            {
                let ids = super::sheet_ids(&mut crate::Workbook::from_bytes(self.base.0.to_vec()).expect("the Base opens")).expect("Base ids");
                Op::Barrier { sheet: Some(ids[input.sheet]), range, call }
            }
            op => op,
        }
    }
}
