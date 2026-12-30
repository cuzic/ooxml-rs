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

use std::collections::{BTreeMap, BTreeSet};

use super::op::Key;
use super::replay::Mark;
use super::{CellKey, Journal, JournalError};
use crate::error::Error;
use crate::snapshot::RestoreStyle;

/// Hand mutants of `truncate` (`tests/truncate.rs`, `tests/fast.rs`).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TruncMutant {
    /// No check against the commit mark.
    BelowMark,
    /// The ends made by cut ops stay. A synthetic switch: it puts the ends back after the
    /// cut. The line it stands for, `echo_ends.retain` below, is deleted without effect only
    /// on the replay path (the replay rebuilds `echo_ends`); on the fast path it is the only
    /// line that removes them, and `a_cut_op_leaves_no_echo_end` kills its deletion
    /// (`calcs.split_off` is the equivalent one, see `tests/ledger_j3.rs`).
    KeepsEndsAboveT,
    /// The id counter gives back the ids of the cut ops.
    RollsBackIdCounter,
    /// `truncate_fast` leaves the cut ops' keys in the key index.
    FastKeepsKeys,
    /// `truncate_fast` leaves the ends the cut ops made.
    FastKeepsEnds,
    /// `truncate_fast` does not put one cut cell back (its node, census
    /// entry and row index entry stay as the cut op left them).
    FastSkipsOneRestore,
    /// `truncate_fast` does not re-apply the kept ops after the restore.
    FastSkipsReapply,
    /// `truncate_fast` keeps the tracked entry of a cell only a cut op touched.
    FastKeepsTracked,
    /// `truncate_fast` does not bump the generation.
    FastNoGenerationBump,
    /// `truncate_fast` takes a cut op that is not eligible for the fast path.
    FastTakesIneligible,
    /// `truncate_fast` restores the oldest snapshot first (PR #302 M1).
    FastRestoresOldestFirst,
    /// The growth mark of a call is never recorded (owner decision 2026-12-03).
    FastNoGrowthMark,
    /// A kept call reports style table growth during fast reapplication.
    ForceKeptStyleGrowth,
    /// A failure inside `truncate_fast` is returned, not replayed.
    FastNoFallback,
}

#[cfg(any(test, feature = "test-support"))]
crate::mutant_env::named_mutant!(TruncMutant, "truncate.rs", [
    BelowMark,
    KeepsEndsAboveT,
    RollsBackIdCounter,
    FastKeepsKeys,
    FastKeepsEnds,
    FastSkipsOneRestore,
    FastSkipsReapply,
    FastKeepsTracked,
    FastNoGenerationBump,
    FastTakesIneligible,
    FastRestoresOldestFirst,
    FastNoGrowthMark,
    ForceKeptStyleGrowth,
    FastNoFallback,
]);

/// The steps of `truncate_fast` a fault can be injected into
/// (`tests/fast.rs`).
#[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FastStep {
    Restore = 0,
    Reapply = 1,
    Keys = 2,
    Finish = 3,
}

/// How `truncate` went, for the coverage tests.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FastStats {
    /// Taken the fast path.
    pub(crate) fast: u32,
    /// Had to replay: a cut op or a re-applied op is not eligible.
    pub(crate) ineligible: u32,
    /// The fast path failed inside and replayed.
    pub(crate) fell_back: u32,
}

/// What the fast path will do, read before anything changes.
struct FastPlan {
    /// The cells a cut op touched, and whether only a cut op touched them
    /// (their tracked entry goes).
    cells: Vec<(CellKey, bool)>,
    /// The kept ops to apply again, in `seq` order.
    reapply: Vec<u64>,
    /// The keys the cut ops wrote.
    cut_keys: Vec<Key>,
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
    pub fn current_seq(&self) -> u64 {
        self.stale.map_or(self.next_seq, |m| m.next_seq) - 1
    }

    /// Where the call that holds `seq` ends, if `seq` is one `truncate` may
    /// name (the commit mark or a live op). A call of one op ends where it is;
    /// a multi-op call ([`Self::end_call`]) ends at its last seq.
    pub fn call_end(&self, seq: u64) -> Option<u64> {
        if !(self.commit_mark..=self.current_seq()).contains(&seq) {
            return None;
        }
        let inside = self.calls.range(..=seq).next_back().filter(|&(_, &last)| last >= seq);
        Some(inside.map_or(seq, |(_, &last)| last))
    }

    /// The seq to hand to [`Self::end_call`] once a call that may log several
    /// ops is done.
    pub fn begin_call(&mut self) -> u64 {
        self.open_call = Some(Mark { log_len: self.log.len(), next_seq: self.next_seq });
        self.current_seq()
    }

    /// Ends an open call that was rolled back (its record is never made).
    pub(crate) fn cancel_call(&mut self) {
        self.open_call = None;
    }

    /// Records the ops logged since `entry` (from [`Self::begin_call`]) as one
    /// call, if there are several. Not called for a call that was rolled back.
    pub fn end_call(&mut self, entry: u64) {
        self.open_call = None;
        let last = self.current_seq();
        if last > entry + 1 {
            self.calls.insert(entry + 1, last);
        }
    }

    /// Cuts the log to the ops with `seq' <= seq`, ends no echo with a cut op,
    /// and puts the shadow back: by `truncate_fast` (§10.3) when every cut op
    /// is one a cell restore undoes, else (or if that fails inside) by replay.
    /// Refusals (`TruncateBeforeCommit`, `Broken { at }`, `TruncatePastEnd`,
    /// `TruncateInsideCall`) change nothing. `Err(Internal)` means the replay
    /// failed: the Journal is broken, at the commit mark.
    ///
    /// A Journal that is broken accepts only `seq <= at`; since `at` is the
    /// commit mark and nothing below it is accepted, that is `seq == at`: the
    /// log is emptied and the shadow is rebuilt from the Base (never fast).
    pub fn truncate(&mut self, seq: u64) -> Result<(), JournalError> {
        // the fast path does not replay: drop GUIDs a failed replay left (PR #639 m1)
        self.replay_guids = None;
        // a call that panicked left its mark: undo it first, so that
        // `next_seq` is the one of the last accepted op
        if !self.broken {
            self.settle()?;
        }
        self.check_truncate(seq)?;
        if seq == self.current_seq() && !self.broken {
            return Ok(());
        }
        let plan = self.fast_plan(seq);
        #[cfg(any(test, feature = "test-support"))]
        if plan.is_none() && !self.broken && !self.fast_off {
            self.fast_stats.ineligible += 1;
        }
        #[cfg(any(test, feature = "test-support"))]
        let ends_above: Vec<_> = self
            .echo_ends
            .iter()
            .filter(|&(_, &by)| by > seq)
            .map(|(k, &by)| (*k, by))
            .collect();
        #[cfg(any(test, feature = "test-support"))]
        let id_back = self.trunc_mutant() == Some(TruncMutant::RollsBackIdCounter)
            && self.log.iter().any(|o| o.seq > seq && is_id_op(&o.op));
        self.log.truncate(self.log.partition_point(|o| o.seq <= seq));
        drop(self.raw_input.split_off(&(seq + 1)));
        drop(self.calcs.split_off(&(seq + 1)));
        self.echo_ends.retain(|_, by| *by <= seq);
        drop(self.calls.split_off(&(seq + 1)));
        self.next_seq = seq + 1;
        self.stale = None;
        #[cfg(any(test, feature = "test-support"))]
        let skip_bump = plan.is_some() && self.trunc_mutant() == Some(TruncMutant::FastNoGenerationBump);
        #[cfg(not(any(test, feature = "test-support")))]
        let skip_bump = false;
        if !skip_bump {
            self.generation += 1;
        }
        // a replay clears `broken` only if it returns `Ok`
        self.broken = false;
        #[cfg(any(test, feature = "test-support"))]
        if id_back {
            self.ids.give_back(1);
        }
        let mut done = false;
        if let Some(plan) = plan {
            // a panic leaves this mark: the next call replays (§3.3)
            self.stale = Some(Mark { log_len: self.log.len(), next_seq: seq + 1 });
            let r = self.fast_exec(&plan, seq);
            self.quiet_keys = false;
            self.stale = None;
            match r {
                Ok(()) => {
                    done = true;
                    self.shadow_restored = true;
                    #[cfg(any(test, feature = "test-support"))]
                    {
                        self.fast_stats.fast += 1;
                    }
                }
                Err(source) => {
                    #[cfg(any(test, feature = "test-support"))]
                    {
                        self.fast_stats.fell_back += 1;
                        if self.trunc_mutant() == Some(TruncMutant::FastNoFallback) {
                            self.broken = true;
                            return Err(JournalError::Internal { seq, source });
                        }
                    }
                    // never break the Journal for a fast path that failed:
                    // replay is the truncation (§10.3), the fast path only a
                    // shortcut to it
                    let _ = source;
                }
            }
        }
        let r = if done { Ok(()) } else { self.rebuild() };
        #[cfg(any(test, feature = "test-support"))]
        {
            if self.trunc_mutant() == Some(TruncMutant::KeepsEndsAboveT)
                || (self.trunc_mutant() == Some(TruncMutant::FastKeepsEnds) && done)
            {
                self.echo_ends.extend(ends_above);
            }
        }
        r
    }

    /// What `truncate_fast` would do for a cut at `t`, or `None` when the cut
    /// must replay (§10.3): a cut op that is not eligible (structural, sheet,
    /// splice, barrier, row or column property, several cells, a shared-group
    /// or array cell, staged work: judged at append), a cut cell without a
    /// snapshot record, or a kept op to apply again that is not eligible.
    /// Reads only.
    fn fast_plan(&self, t: u64) -> Option<FastPlan> {
        #[cfg(any(test, feature = "test-support"))]
        if self.fast_off {
            return None;
        }
        if self.broken || self.stale.is_some() {
            return None;
        }
        #[cfg(any(test, feature = "test-support"))]
        let takes_all = self.trunc_mutant() == Some(TruncMutant::FastTakesIneligible);
        #[cfg(not(any(test, feature = "test-support")))]
        let takes_all = false;
        let first_cut = self.log.partition_point(|o| o.seq <= t);
        let cut = &self.log[first_cut..];
        if cut.iter().any(|o| !o.fast.eligible && !takes_all) {
            return None;
        }
        // a cut call that appended to a style table replays (owner decision
        // 2026-12-03): the restore would leave the item
        if cut.iter().any(|o| o.fast.grew_styles) {
            return None;
        }
        let touched: BTreeSet<CellKey> = cut.iter().flat_map(|o| o.fast.cells.iter().copied()).collect();
        // from which seq a kept op of the cell is applied again
        let mut from: BTreeMap<CellKey, u64> = BTreeMap::new();
        let mut cells = Vec::with_capacity(touched.len());
        for k in touched {
            // a cell without a snapshot record in this epoch replays
            let tr = self.tracked.get(&k)?;
            let only_cut = tr.since > t;
            if !only_cut {
                from.insert(k, tr.since);
            }
            cells.push((k, only_cut));
        }
        let mut reapply = Vec::new();
        if let Some(&lo) = from.values().min() {
            let i = self.log.partition_point(|o| o.seq < lo);
            for o in &self.log[i..first_cut] {
                if o.fast.cells.iter().any(|c| from.get(c).is_some_and(|&s| o.seq >= s)) {
                    if !o.fast.eligible && !takes_all {
                        return None;
                    }
                    reapply.push(o.seq);
                }
            }
        }
        let cut_keys = cut.iter().flat_map(|o| self.keys_of(&o.op)).collect();
        Some(FastPlan { cells, reapply, cut_keys })
    }

    /// `truncate_fast`: restore each cell a cut op touched to its snapshot,
    /// apply the kept ops of those cells again from the one that took the
    /// snapshot, and take the cut ops' keys out of the index. The log, the
    /// ends and the counters are already cut. `Err` leaves a state the caller
    /// replaces by replay.
    fn fast_exec(&mut self, plan: &FastPlan, t: u64) -> Result<(), Error> {
        self.fast_fault_point(0)?;
        #[cfg(any(test, feature = "test-support"))]
        let mut skip_one = self.trunc_mutant() == Some(TruncMutant::FastSkipsOneRestore);
        // newest snapshot first: a snapshot sees the ancestors the writes
        // before it left dirty or created, so restoring the older ones last
        // lets an ancestor go clean and a session row go away (PR #302 M1, M2)
        let mut order: Vec<(CellKey, bool)> = plan.cells.clone();
        #[cfg(any(test, feature = "test-support"))]
        let oldest_first = self.trunc_mutant() == Some(TruncMutant::FastRestoresOldestFirst);
        #[cfg(not(any(test, feature = "test-support")))]
        let oldest_first = false;
        order.sort_by_key(|(k, _)| self.tracked.get(k).map_or(0, |t| t.since));
        if !oldest_first {
            order.reverse();
        }
        for &(k, only_cut) in &order {
            let (sheet, at) = self
                .cell_index(&k)
                .ok_or_else(|| Error::Malformed("a cut op's cell has no position".into()))?;
            let Some(tr) = self.tracked.get_mut(&k) else {
                return Err(Error::Malformed("a cut op's cell lost its snapshot".into()));
            };
            #[cfg(any(test, feature = "test-support"))]
            let skip = std::mem::take(&mut skip_one);
            #[cfg(not(any(test, feature = "test-support")))]
            let skip = false;
            if !skip {
                self.shadow.restore_cell(sheet, at, &tr.snap, RestoreStyle::Snapshot)?;
            }
            #[cfg(any(test, feature = "test-support"))]
            let keep = only_cut && self.trunc_mutant.or_else(crate::mutant_env::default) == Some(TruncMutant::FastKeepsTracked);
            #[cfg(not(any(test, feature = "test-support")))]
            let keep = false;
            if only_cut && !keep {
                self.tracked.remove(&k);
            } else {
                // as when the snapshot was taken
                tr.differs = false;
                tr.content_seq = None;
                tr.style_seqs.clear();
            }
        }
        self.fast_fault_point(1)?;
        #[cfg(any(test, feature = "test-support"))]
        let reapply: &[u64] = if self.trunc_mutant() == Some(TruncMutant::FastSkipsReapply) { &[] } else { &plan.reapply };
        #[cfg(not(any(test, feature = "test-support")))]
        let reapply: &[u64] = &plan.reapply;
        // the kept ops' keys are in the index already
        self.quiet_keys = true;
        let mut grew_styles = false;
        for &q in reapply {
            let i = self
                .log
                .binary_search_by_key(&q, |o| o.seq)
                .map_err(|_| Error::Malformed("a kept op is not in the log".into()))?;
            let logged = self.log[i].clone();
            let as_error = |e: JournalError| match e {
                JournalError::Op(e) | JournalError::Internal { source: e, .. } => e,
                other => Error::Malformed(format!("truncate_fast: {other:?}")),
            };
            let input = self.input_of(&logged.op).map_err(as_error)?;
            let acc = self.accept(&input, q, None).map_err(as_error)?;
            grew_styles |= acc.fast.grew_styles;
            if acc.applied != logged.applied {
                return Err(Error::Malformed("a kept op decides differently on its restored cell".into()));
            }
            // the sensitivity the call found when it was appended
            self.r2(&input, &acc.targets, acc.snapshot_failed, q, logged.fast.style_sensitive)
                .map_err(as_error)?;
        }
        self.quiet_keys = false;
        // a kept op that grows a style table when applied again would leave an
        // item a replay does not: replay instead
        if grew_styles {
            return Err(Error::Malformed("a kept op grew a style table when applied again".into()));
        }
        self.fast_fault_point(2)?;
        #[cfg(any(test, feature = "test-support"))]
        let keep_keys = self.trunc_mutant() == Some(TruncMutant::FastKeepsKeys);
        #[cfg(not(any(test, feature = "test-support")))]
        let keep_keys = false;
        if !keep_keys {
            for key in &plan.cut_keys {
                let empty = self.keys.get_mut(key).is_some_and(|list| {
                    while list.last().is_some_and(|&s| s > t) {
                        list.pop();
                    }
                    list.is_empty()
                });
                if empty {
                    self.keys.remove(key);
                }
            }
        }
        self.fast_fault_point(3)?;
        self.shadow.check_poisoned()?;
        Ok(())
    }

    /// A fault injected into step `n` of `fast_exec` (tests): an `Err`, or a
    /// panic.
    #[cfg(any(test, feature = "test-support"))]
    fn fast_fault_point(&mut self, n: u8) -> Result<(), Error> {
        #[cfg(feature = "fault-injection")]
        if let Some((step, panic)) = self.fast_fault
            && step as u8 == n
        {
            self.fast_fault = None;
            assert!(!panic, "injected panic in {step:?}");
            return Err(Error::Malformed(format!("injected failure in {step:?}")));
        }
        let _ = n;
        Ok(())
    }

    #[cfg(not(any(test, feature = "test-support")))]
    fn fast_fault_point(&mut self, _n: u8) -> Result<(), Error> {
        Ok(())
    }

    fn check_truncate(&self, seq: u64) -> Result<(), JournalError> {
        #[cfg(any(test, feature = "test-support"))]
        let skip_mark = self.trunc_mutant() == Some(TruncMutant::BelowMark);
        #[cfg(not(any(test, feature = "test-support")))]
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

#[cfg(any(test, feature = "test-support"))]
fn is_id_op(op: &super::op::Op) -> bool {
    use super::op::Op;
    matches!(op, Op::Structural { .. } | Op::Sheet { .. } | Op::Splice { .. })
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl FastStats {
    #[doc(hidden)]
    pub fn ts_fast(&self) -> u32 {
        self.fast
    }
    #[doc(hidden)]
    pub fn ts_fast_mut(&mut self) -> &mut u32 {
        &mut self.fast
    }

    #[doc(hidden)]
    pub fn ts_fell_back(&self) -> u32 {
        self.fell_back
    }
    #[doc(hidden)]
    pub fn ts_fell_back_mut(&mut self) -> &mut u32 {
        &mut self.fell_back
    }

    #[doc(hidden)]
    pub fn ts_ineligible(&self) -> u32 {
        self.ineligible
    }
    #[doc(hidden)]
    pub fn ts_ineligible_mut(&mut self) -> &mut u32 {
        &mut self.ineligible
    }
}
