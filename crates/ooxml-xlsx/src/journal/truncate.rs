//! `truncate(seq)` (ADR-0024 §10.3): cut the log back to a call boundary and
//! rebuild the shadow by replay. This is how ADR-0023-style transactions roll
//! back (`with wb.transaction():`), without a snapshot of the parsed parts.
//!
//! What the caller (ADR-0023 U8) uses:
//!
//! - [`Journal::current_seq`]: the `seq` of the last op, to keep at the start
//!   of a transaction (0 for a Journal that has taken no op);
//! - [`Journal::truncate`]`(seq)`: back to that point.
//!
//! The replay is eager (designer decision): a replay that fails is returned
//! here, to the caller who asked for the truncation, and the Journal is then
//! broken; `truncate(at)` on the `Broken { at }` it answers recovers it.
//! `next_seq` rolls back to `seq + 1` (the cut ops' seqs are free again); the
//! id counter never does (§5.1: a handle that named a cut op's id must not
//! name a later one).

use super::{Journal, JournalError};

/// Hand mutants of `truncate` (`tests/truncate.rs`).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TruncMutant {
    /// No check against the commit mark.
    BelowMark,
    /// The ends made by cut ops stay. A synthetic switch: replay clears and
    /// rebuilds `echo_ends`, so deleting the `echo_ends.retain` below is an
    /// equivalent mutant (and so is `calcs.split_off`); this switch puts the
    /// ends back after the replay, to pin the property.
    KeepsEndsAboveT,
    /// The id counter gives back the ids of the cut ops.
    RollsBackIdCounter,
}

impl Journal {
    /// The `seq` of the last op taken, or the commit mark when none is live
    /// since: what `truncate` accepts at most. 0 for a Journal that took none.
    ///
    /// It is the seq of a **settled** Journal: a call that panicked left its
    /// mark, and the op it was taking is undone by the next call, whose op
    /// takes that seq again; the mark's `next_seq` is what the Journal will
    /// have after that settle, so the next accepted op's seq is strictly
    /// greater than the value returned here (review round 1, M1).
    pub(crate) fn current_seq(&self) -> u64 {
        self.stale.map_or(self.next_seq, |m| m.next_seq) - 1
    }

    /// Where the call that holds `seq` ends, if `seq` is one `truncate` may
    /// name (the commit mark or a live op). Every call logs one op until a
    /// flush exists (§11), so a call ends where it is.
    pub(super) fn call_end(&self, seq: u64) -> Option<u64> {
        (self.commit_mark..=self.current_seq()).contains(&seq).then_some(seq)
    }

    /// Cuts the log to the ops with `seq' <= seq`, ends no echo with a cut op,
    /// and replays. Refusals (`TruncateBeforeCommit`, `Broken { at }`,
    /// `TruncatePastEnd`, `TruncateInsideCall`) change nothing. `Err(Internal)`
    /// means the replay failed: the Journal is broken, at the commit mark.
    ///
    /// A Journal that is broken accepts only `seq <= at`; since `at` is the
    /// commit mark and nothing below it is accepted, that is `seq == at`: the
    /// log is emptied and the shadow is rebuilt from the Base.
    pub(crate) fn truncate(&mut self, seq: u64) -> Result<(), JournalError> {
        // a call that panicked left its mark: undo it first, so that
        // `next_seq` is the one of the last accepted op
        if !self.broken {
            self.settle()?;
        }
        self.check_truncate(seq)?;
        if seq == self.current_seq() && !self.broken {
            return Ok(());
        }
        #[cfg(test)]
        let ends_above: Vec<_> = self
            .echo_ends
            .iter()
            .filter(|&(_, &by)| by > seq)
            .map(|(k, &by)| (*k, by))
            .collect();
        #[cfg(test)]
        let id_back = self.trunc_mutant == Some(TruncMutant::RollsBackIdCounter)
            && self.log.iter().any(|o| o.seq > seq && is_id_op(&o.op));
        self.log.truncate(self.log.partition_point(|o| o.seq <= seq));
        drop(self.raw_input.split_off(&(seq + 1)));
        drop(self.calcs.split_off(&(seq + 1)));
        self.echo_ends.retain(|_, by| *by <= seq);
        self.next_seq = seq + 1;
        self.stale = None;
        self.generation += 1;
        // a replay clears `broken` only if it returns `Ok`
        self.broken = false;
        #[cfg(test)]
        if id_back {
            self.ids.give_back(1);
        }
        let r = self.rebuild();
        #[cfg(test)]
        {
            if self.trunc_mutant == Some(TruncMutant::KeepsEndsAboveT) {
                self.echo_ends.extend(ends_above);
            }
        }
        r
    }

    fn check_truncate(&self, seq: u64) -> Result<(), JournalError> {
        #[cfg(test)]
        let skip_mark = self.trunc_mutant == Some(TruncMutant::BelowMark);
        #[cfg(not(test))]
        let skip_mark = false;
        if seq < self.commit_mark && !skip_mark {
            return Err(JournalError::TruncateBeforeCommit {
                seq,
                committed: self.commit_mark,
            });
        }
        if self.broken && seq > self.commit_mark {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        let last = self.current_seq();
        if seq > last {
            return Err(JournalError::TruncatePastEnd { seq, last });
        }
        if !skip_mark && self.call_end(seq) != Some(seq) {
            return Err(JournalError::TruncateInsideCall {
                seq,
                call_end: self.call_end(seq).unwrap_or(last),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
fn is_id_op(op: &super::op::Op) -> bool {
    use super::op::Op;
    matches!(op, Op::Structural { .. } | Op::Sheet { .. } | Op::Splice { .. })
}
