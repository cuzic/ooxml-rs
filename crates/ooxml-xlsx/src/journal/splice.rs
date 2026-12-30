//! Splice in the Journal (ADR-0024 §8.2 Q2 (A), §4.5; J2d): `delete(at, d)`,
//! then `insert(at, i)`, then the new lines' values as one `write_cells`, all
//! under one `seq` and logged as one [`Op::Splice`] holding its sub-steps.
//!
//! The call is atomic. A refusal of the first sub-step changed nothing; a
//! refusal of a later one leaves the earlier ones applied to the shadow, the
//! vectors, the snapshots and the key index, so the whole call is undone by
//! replay from the Base (§4.5: `main` has no inverse operations). The id
//! counter is not restored: the ids the call drew are discarded unissued.

use super::ids::{Axis, Run, StepKind};
use super::op::{Op, OpInput, OpKind, SpliceStep, splice_cells};
use super::replay::Mark;
use super::{Accepted, Fast, Journal, JournalError};
use crate::error::Error;

/// Hand mutants of splice atomicity and echo ends.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpliceMutant {
    /// A part-way refusal leaves the sub-steps it applied (no undo by replay).
    PartWayKeepsSteps,
    /// An echo is not ended by its id's death.
    EchoKeptOnDeath,
    /// An echo is not ended by a structural op rewriting its session formula.
    EchoKeptOnRewrite,
    /// The rewritten-formula check runs per structural sub-step, not on the
    /// net text after the whole splice.
    PerStepRewrite,
}

#[cfg(any(test, feature = "test-support"))]
crate::mutant_env::named_mutant!(SpliceMutant, "splice.rs", [
    PartWayKeepsSteps,
    EchoKeptOnDeath,
    EchoKeptOnRewrite,
    PerStepRewrite,
]);

impl Journal {
    /// A splice: one call, one `seq`, up to three sub-steps. `fresh` is the
    /// structural sub-steps' logged ids in a replay (§3.2), in order.
    pub(super) fn accept_splice(
        &mut self,
        input: &OpInput,
        seq: u64,
        fresh: Option<&[Run]>,
    ) -> std::result::Result<Accepted, JournalError> {
        #[cfg(any(test, feature = "test-support"))]
        let per_step = self.splice_mutant() == Some(SpliceMutant::PerStepRewrite);
        #[cfg(not(any(test, feature = "test-support")))]
        let per_step = false;
        // §6.1: a splice is one op; judge the rewrite on the net text
        let before = if per_step {
            Vec::new()
        } else {
            self.formula_echo_texts().map_err(|source| JournalError::Internal { seq, source })?
        };
        self.in_splice = !per_step;
        let r = self.accept_splice_steps(input, seq, fresh);
        self.in_splice = false;
        let acc = r?;
        if !per_step && let Err(source) = self.end_rewritten_echoes(&before, seq) {
            return Err(JournalError::Internal { seq, source });
        }
        Ok(acc)
    }

    fn accept_splice_steps(
        &mut self,
        input: &OpInput,
        seq: u64,
        fresh: Option<&[Run]>,
    ) -> std::result::Result<Accepted, JournalError> {
        let OpKind::Splice { axis, at, delete, values } = &input.kind else {
            unreachable!("accept_splice is called for splices");
        };
        let (axis, at, delete) = (*axis, *at, *delete);
        let insert = u32::try_from(values.len()).unwrap_or(u32::MAX);
        let mark = Mark {
            log_len: self.log.len(),
            next_seq: self.next_seq,
        };
        let sheet = self.sheets[input.sheet];
        let mut fresh = fresh.map(|f| f.iter().copied());
        let mut steps: Vec<SpliceStep> = Vec::new();
        for (kind, count) in [(StepKind::Delete, delete), (StepKind::Insert, insert)] {
            if count == 0 {
                continue;
            }
            let step = OpInput {
                sheet: input.sheet,
                kind: OpKind::Structural { axis, kind, at, count },
            };
            let logged = fresh.as_mut().and_then(Iterator::next);
            match self.accept_structural(&step, seq, logged.as_ref().map(std::slice::from_ref)) {
                Ok(Accepted { op: Op::Structural { step, fresh, calc, .. }, .. }) => {
                    let [run] = fresh[..] else {
                        unreachable!("a structural step logs one run");
                    };
                    steps.push(SpliceStep::Structural { step, fresh: run, calc });
                    #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
                    if let Some((at, panic)) = self.splice_fault_after_first.take() {
                        self.shadow.fault = Some((at, panic));
                    }
                }
                Ok(_) => unreachable!("a structural step is logged as one"),
                Err(e) => return Err(self.splice_refused(e, mark, seq, !steps.is_empty())),
            }
        }
        let cells = splice_cells(axis, at, values);
        let (mut targets, mut snapshot_failed, mut wrote) = (Vec::new(), false, false);
        if !cells.is_empty() {
            let write = OpInput {
                sheet: input.sheet,
                kind: OpKind::WriteCells { cells, groups: false },
            };
            match self.accept(&write, seq, None) {
                Ok(Accepted {
                    op: Op::WriteCells { cells, .. },
                    targets: t,
                    snapshot_failed: failed,
                    applied,
                    ..
                }) => {
                    steps.push(SpliceStep::Write { cells, applied });
                    (targets, snapshot_failed, wrote) = (t, failed, applied);
                }
                Ok(_) => unreachable!("a write step is logged as one"),
                Err(e) => return Err(self.splice_refused(e, mark, seq, !steps.is_empty())),
            }
        }
        Ok(Accepted {
            fast: Fast::default(),
            applied: wrote || steps.iter().any(|s| matches!(s, SpliceStep::Structural { .. })),
            op: Op::Splice { sheet, steps },
            targets,
            snapshot_failed,
            style_sensitive: false,
        })
    }

    /// A sub-step refused. If an earlier one was applied, the call is undone
    /// by replay (§4.5) and the refusal is returned; if the replay itself
    /// fails the Journal is broken and that error is returned instead.
    fn splice_refused(&mut self, e: JournalError, mark: Mark, seq: u64, applied_before: bool) -> JournalError {
        let JournalError::Op(refusal) = e else {
            // `Internal` is undone by `append`, as for any op
            return e;
        };
        // a replay never refuses what it accepted before; do not recurse
        if !applied_before || self.broken {
            return JournalError::Op(refusal);
        }
        #[cfg(any(test, feature = "test-support"))]
        if self.splice_mutant() == Some(SpliceMutant::PartWayKeepsSteps) {
            return JournalError::Op(refusal);
        }
        let undone = self.recover(mark, seq, Error::Malformed("a splice refused part-way".into()));
        if self.broken {
            undone
        } else {
            JournalError::Op(refusal)
        }
    }

    /// A logged splice as the call that made it, in today's coordinates (the
    /// state before the splice runs): replay's input (§3.2).
    pub(super) fn splice_input(
        &self,
        sheet_index: usize,
        sheet: super::ids::SheetId,
        steps: &[SpliceStep],
    ) -> std::result::Result<OpInput, JournalError> {
        use super::ids::HandleId;
        let (mut axis, mut at, mut delete) = (Axis::Row, 0, 0);
        let mut insert: Option<(u32, Run)> = None;
        for s in steps {
            if let SpliceStep::Structural { step, fresh, .. } = s {
                (axis, at) = (step.axis, step.at);
                match step.kind {
                    StepKind::Delete => delete = step.count,
                    StepKind::Insert => insert = Some((step.count, *fresh)),
                }
            }
        }
        let mut values: Vec<Vec<(u32, super::op::WriteValue)>> =
            vec![Vec::new(); insert.map_or(0, |(n, _)| n as usize)];
        for s in steps {
            let SpliceStep::Write { cells, .. } = s else {
                continue;
            };
            let (_, run) = insert.ok_or(JournalError::Broken { at: self.commit_mark })?;
            for (row, col, v) in cells {
                let (main, cross) = match axis {
                    Axis::Row => (
                        run.offset_of(*row),
                        self.cols.get(&sheet).and_then(|c| c.index_of(*col)),
                    ),
                    Axis::Col => (
                        run.offset_of(*col),
                        self.rows.get(&sheet).and_then(|r| r.index_of(*row)),
                    ),
                };
                let (Some(main), Some(cross)) = (main, cross) else {
                    return Err(JournalError::StaleHandle {
                        id: match axis {
                            Axis::Row => HandleId::Col(*col),
                            Axis::Col => HandleId::Row(*row),
                        },
                    });
                };
                values[main as usize].push((cross, v.clone()));
            }
        }
        Ok(OpInput {
            sheet: sheet_index,
            kind: OpKind::Splice { axis, at, delete, values },
        })
    }
}
