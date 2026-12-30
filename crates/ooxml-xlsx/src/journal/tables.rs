//! Table renames in the Journal (ADR-0031 §5, unit R).
//!
//! `rename_table` and `rename_table_column` rewrite formula text across the workbook, like
//! `rename_sheet`, so they are epoch-closing: the shadow's own call validates and applies, the
//! Journal keeps the call's `StructuralCalc` by seq, ends the echoes whose formula text the call
//! rewrote, and closes every open snapshot. A column rename on a table with a header row also
//! writes the header cell: that cell is a target (snapshot before the call, R2 after it, then a
//! carried mark when the epoch closes), and its `Content` echo ends when its state changed
//! (round 1 B2). Tables are named by name: ops replay in order. A call the sequential API takes
//! as a no-op (the same name) records nothing and leaves no trace (§2.5).

use super::ids::Epoch;
use super::op::{Key, Op, OpInput, OpKind, TableCall};
use super::{Accepted, Fast, Journal, JournalError};
use crate::error::Error;
#[cfg(any(test, feature = "test-support"))]
use super::sheets::SheetMutant;

/// A mutant switch of unit R: the variant under test, `()` otherwise (where `on` is `false`).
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
    /// Runs a table rename on the shadow. `Ok(None)`: the call took it as a no-op (it recorded
    /// nothing; not logged); `Err(Op)`: its refusal, nothing changed.
    pub(super) fn accept_table(&mut self, input: &OpInput, seq: u64) -> std::result::Result<Option<Accepted>, JournalError> {
        let OpKind::Table(call) = &input.kind else {
            unreachable!("accept_table is called for table ops");
        };
        let internal = |source| JournalError::Internal { seq, source };
        #[cfg(any(test, feature = "test-support"))]
        let m = self.sheet_mutant();
        #[cfg(any(test, feature = "test-support"))]
        let on = |x: SheetMutant| m == Some(x);
        #[cfg(not(any(test, feature = "test-support")))]
        let on = |()| false;
        // the header cell the call will write, found as the call finds it (round 1 m5)
        let target = match call {
            TableCall::RenameColumn { table, old, .. } => self.shadow.table_header_target(table, old),
            _ => None,
        };
        let (sheet, cells) = target.map_or((0, Vec::new()), |(s, at)| (s, vec![at]));
        let echoed = self.echoed_states(sheet, &cells);
        // the mutant leaves the header untracked: no snapshot, no R2, no carried mark
        let targets = if on(mutant!(HeaderNotTarget)) { Vec::new() } else { cells };
        let fresh = self.target_snapshots(sheet, &targets, seq);
        let formula_before = self.formula_echo_texts().map_err(internal)?;
        // the call re-parses the sheets it rewrites: C7 keeps reading the Base tags (#665)
        let tags = self.edited_cell_tags().map_err(internal)?;
        let axis_tags = self.edited_axis_tags().map_err(internal)?;
        if let Err(e) = super::op::apply_seq(&mut self.shadow, input) {
            if self.shadow.check_poisoned().is_err() {
                return Err(internal(e));
            }
            return Err(JournalError::Op(e));
        }
        // every committed rename records (the call resets the record on entry): none is a no-op
        let Some(calc) = self.shadow.take_structural_calc() else {
            return Ok(None);
        };
        // the call read the header through the index the snapshot needed, as `accept_barrier`
        let fresh = fresh.ok_or_else(|| internal(Error::Malformed("a table rename was accepted, its header unread".into())))?;
        let calc = self.calc_by_id(calc);
        for (k, tag) in tags {
            self.rename_tags.entry(k).or_insert(tag);
        }
        for (sid, a) in axis_tags {
            for (i, tag) in a.rows {
                self.rename_row_tags.entry((sid, self.rows[&sid].id_at(i))).or_insert(tag);
            }
            for (i, tag) in a.cols {
                self.rename_col_tags.entry((sid, self.cols[&sid].id_at(i))).or_insert(tag);
            }
        }
        if !on(mutant!(TableRenameNoRecord)) {
            self.calcs.insert(seq, calc);
        }
        if !on(mutant!(EchoKeptOnTableRename)) {
            self.end_rewritten_echoes(&formula_before, seq).map_err(internal)?;
        }
        if !on(mutant!(HeaderEchoKept)) {
            self.end_changed_echoes(sheet, echoed, seq);
        }
        // R2 on the header before the epoch closes it: a changed header is carried (§5)
        self.tracked.extend(fresh);
        for &at in &targets {
            let key = self.cell_key(sheet, at);
            self.write_back(sheet, at, key, seq, (true, false, true))?;
        }
        if !on(mutant!(TableNoEpoch)) {
            self.close_epoch(self.sheets[sheet]);
            self.epoch = Epoch(self.epoch.0 + 1);
        }
        self.keys.entry(Key::Barrier(seq)).or_default().push(seq);
        Ok(Some(Accepted {
            fast: Fast::default(),
            op: Op::Table(call.clone()),
            targets: Vec::new(),
            snapshot_failed: false,
            applied: true,
            style_sensitive: false,
        }))
    }
}
