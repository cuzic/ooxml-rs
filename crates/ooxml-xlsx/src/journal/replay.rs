//! Recovery by replay (ADR-0024 §3.2, §4.5, §9.3): a call that goes wrong
//! (a poisoned shadow, a failed restore, a snapshot inconsistency, a panic)
//! is undone by rebuilding the shadow from the Base and re-running the log
//! without the failing op, through the same pipeline `append` uses.
//!
//! Replay keeps every logged op's `seq` and `origin`, and the id counter is
//! never reset (§5.1). The Journal breaks only when the replay itself fails.

use std::sync::Arc;

use super::ids::{ColId, HandleId, RowId, SheetId};
use super::op::{Op, OpInput, OpKind, SheetCall, SheetLogged};
use super::{Journal, JournalError};
use crate::error::{Error, Result};
use crate::reference::CellIndex;
use crate::workbook::{CalcPolicy, Workbook};

/// The state before a call: what a recovery truncates the log to.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub(super) log_len: usize,
    pub(super) next_seq: u64,
}

#[cfg(feature = "test-support")]
impl Mark {
    #[doc(hidden)]
    pub fn new(log_len: usize, next_seq: u64) -> Self {
        Self { log_len, next_seq }
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Tests only: the `max_part_bytes` of every shadow `open_shadow` builds (`None`: the default).
    pub static SHADOW_MAX_PART_BYTES: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    /// Tests only: the `max_package_bytes` of every shadow `open_shadow` builds (`None`: the default).
    pub static SHADOW_MAX_PACKAGE_BYTES: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

impl Journal {
    /// A shadow over `base` with every flag `open` sets, opened under `id`, the Base's
    /// `ArchiveId` (ADR-0032 §3). `open` and replay both use it, so a replayed shadow cannot
    /// differ in policy, and its parts have the source ids the text memo holds.
    pub fn open_shadow(base: &Arc<[u8]>, id: ooxml_core::ArchiveId) -> Result<Workbook> {
        #[cfg(any(test, feature = "test-support"))]
        let options = {
            let mut options = ooxml_core::ParseOptions::default();
            if let Some(limit) = SHADOW_MAX_PART_BYTES.get() {
                options = options.with_max_part_bytes(limit);
            }
            if let Some(limit) = SHADOW_MAX_PACKAGE_BYTES.get() {
                options = options.with_max_package_bytes(limit);
            }
            options
        };
        #[cfg(not(any(test, feature = "test-support")))]
        let options = ooxml_core::ParseOptions::default();
        let mut shadow = Workbook::from_package(ooxml_core::Package::from_bytes_under(base.clone(), options, id)?)?;
        Self::configure_shadow(&mut shadow);
        Ok(shadow)
    }

    /// The flags every shadow carries, however it was built.
    pub(super) fn configure_shadow(shadow: &mut Workbook) {
        // R3 (ADR-0024 §7.1): no strip, flag or calcChain step at write; the
        // save's `finish_calc` decides once (J1; the J0 shadow kept stale caches)
        shadow.set_calc_policy(CalcPolicy::Deferred);
        // the strip is deferred (C3's), its refusals are not: ADR §4.5
        shadow.validate_strips = true;
        // cell writes leave `dimension` to the save (ADR-0024 C5)
        shadow.freeze_dimension = true;
    }

    /// A logged op in today's indices. An id that is not on its axis was
    /// killed by a structural delete or a sheet op: [`JournalError::StaleHandle`]
    /// (§5.5).
    pub fn input_of(&self, op: &Op) -> std::result::Result<OpInput, JournalError> {
        let sheet_of = |s: SheetId| {
            self.sheet_index_of(s)
                .ok_or(JournalError::StaleHandle { id: HandleId::Sheet(s) })
        };
        let row_of = |sheet, id: RowId| {
            self.rows
                .get(&sheet)
                .and_then(|v| v.index_of(id))
                .ok_or(JournalError::StaleHandle { id: HandleId::Row(id) })
        };
        let col_of = |sheet, id: ColId| {
            self.cols
                .get(&sheet)
                .and_then(|v| v.index_of(id))
                .ok_or(JournalError::StaleHandle { id: HandleId::Col(id) })
        };
        Ok(match op {
            Op::Cell {
                sheet,
                row,
                col,
                call,
            } => OpInput {
                sheet: sheet_of(*sheet)?,
                kind: OpKind::Cell {
                    at: CellIndex {
                        row: row_of(*sheet, *row)?,
                        col: col_of(*sheet, *col)?,
                    },
                    call: call.clone(),
                },
            },
            Op::WriteCells { sheet, cells, groups } => {
                let mut out = Vec::with_capacity(cells.len());
                for (row, col, v) in cells {
                    out.push((
                        CellIndex {
                            row: row_of(*sheet, *row)?,
                            col: col_of(*sheet, *col)?,
                        },
                        v.clone(),
                    ));
                }
                OpInput {
                    sheet: sheet_of(*sheet)?,
                    kind: OpKind::WriteCells { cells: out, groups: *groups },
                }
            }
            Op::Row { sheet, id, call } => OpInput {
                sheet: sheet_of(*sheet)?,
                kind: OpKind::Row {
                    row: row_of(*sheet, *id)?,
                    call: call.clone(),
                },
            },
            Op::Cols {
                sheet,
                first,
                last,
                call,
            } => OpInput {
                sheet: sheet_of(*sheet)?,
                kind: OpKind::Cols {
                    first: col_of(*sheet, *first)?,
                    last: col_of(*sheet, *last)?,
                    call: call.clone(),
                },
            },
            Op::Structural { sheet, step, .. } => OpInput {
                sheet: sheet_of(*sheet)?,
                kind: OpKind::Structural {
                    axis: step.axis,
                    kind: step.kind,
                    at: step.at,
                    count: step.count,
                },
            },
            Op::Sheet { call, .. } => self.sheet_input_of(call)?,
            Op::Names(call) => self.names_input_of(call)?,
            Op::Table(call) => OpInput { sheet: 0, kind: OpKind::Table(call.clone()) },
            Op::MoveRange { sheet, first, last, rows, cols, translate } => {
                let at = |(r, c): &(RowId, ColId)| -> std::result::Result<CellIndex, JournalError> {
                    Ok(CellIndex { row: row_of(*sheet, *r)?, col: col_of(*sheet, *c)? })
                };
                OpInput {
                    sheet: sheet_of(*sheet)?,
                    kind: OpKind::MoveRange {
                        range: crate::CellRange { first: at(first)?, last: at(last)? },
                        rows: *rows,
                        cols: *cols,
                        translate: *translate,
                    },
                }
            }
            Op::Splice { sheet, steps } => self.splice_input(sheet_of(*sheet)?, *sheet, steps)?,
            Op::Barrier {
                sheet,
                range,
                call,
            } => OpInput {
                // a workbook-scoped call ignores the sheet
                sheet: match sheet {
                    Some(s) => sheet_of(*s)?,
                    None => 0,
                },
                kind: OpKind::Barrier {
                    range: match (sheet, range) {
                        (Some(s), Some(spec)) => Some(self.range_text(*s, spec)?),
                        (_, Some(spec)) => Some(spec.text.clone()),
                        (_, None) => None,
                    },
                    call: call.clone(),
                },
            },
        })
    }

    /// A logged sheet op in today's indices and names.
    fn sheet_input_of(&self, call: &SheetLogged) -> std::result::Result<OpInput, JournalError> {
        let index = |s: SheetId| {
            self.sheet_index_of(s)
                .ok_or(JournalError::StaleHandle { id: HandleId::Sheet(s) })
        };
        let name = |i: usize| self.shadow.sheets[i].name.clone();
        let (sheet, call) = match call {
            SheetLogged::Add { name, position, req_id, .. } => (
                0,
                SheetCall::Add { name: name.clone(), position: *position, id: *req_id },
            ),
            SheetLogged::AddChart { name, chart, position, .. } => (
                0,
                SheetCall::AddChart { name: name.clone(), chart: chart.clone(), position: *position },
            ),
            SheetLogged::Delete { sheet, mode } => {
                let i = index(*sheet)?;
                (i, SheetCall::Delete { name: name(i), mode: *mode })
            }
            SheetLogged::Rename { sheet, new_name } => {
                let i = index(*sheet)?;
                (i, SheetCall::Rename { name: name(i), new_name: new_name.clone() })
            }
            SheetLogged::Move { sheet, to } => (index(*sheet)?, SheetCall::Move { to: *to }),
            SheetLogged::Copy { source, new_name, position, .. } => {
                (0, SheetCall::Copy { source: index(*source)?, new_name: new_name.clone(), position: *position })
            }
        };
        Ok(OpInput { sheet, kind: OpKind::Sheet(call) })
    }

    /// Undoes the call that failed with `source`: truncates the log to
    /// `mark`, restores `next_seq` (the op is not logged and no seq is
    /// consumed), and replays what is left. Always returns `Internal`; the
    /// Journal is `broken` only if the replay failed.
    pub(super) fn recover(&mut self, mark: Mark, seq: u64, source: Error) -> JournalError {
        self.generation += 1;
        self.log.truncate(mark.log_len);
        drop(self.raw_input.split_off(&mark.next_seq));
        self.next_seq = mark.next_seq;
        self.stale = None;
        // mutant: the shadow is kept after a failed call (round 2 M4)
        #[cfg(any(test, feature = "test-support"))]
        if self.structural_mutant() == Some(super::structural::StructuralMutant::NoRecover) {
            return JournalError::Internal { seq, source };
        }
        match self.replay() {
            Ok(()) => JournalError::Internal { seq, source },
            Err(e) => {
                self.broken = true;
                JournalError::Internal { seq, source: e }
            }
        }
    }

    /// Replays the whole log onto a fresh shadow (J3's `truncate` will call
    /// it; tests and measurements do). No truncation.
    pub fn rebuild(&mut self) -> std::result::Result<(), JournalError> {
        match self.replay() {
            Ok(()) => Ok(()),
            Err(source) => {
                self.broken = true;
                Err(JournalError::Internal {
                    seq: self.log.last().map_or(0, |o| o.seq),
                    source,
                })
            }
        }
    }

    /// The replay: a fresh shadow, empty `tracked` and `keys`, the same id
    /// vectors, then every logged op through `accept` and `r2` under its own
    /// `seq`. On `Err` the Journal's state is partial and the caller breaks it.
    ///
    /// The Journal is `broken` for the whole replay and only a replay that
    /// returns `Ok` clears it again (§3.2, §9.3): a panic part-way leaves the
    /// half-rebuilt state refused (`Broken`), never accepted.
    fn replay(&mut self) -> Result<()> {
        self.generation += 1;
        let was_broken = std::mem::replace(&mut self.broken, true);
        // a replay that failed before its copy took them leaves the GUIDs behind (PR #639 m1)
        self.replay_guids = None;
        let r = self.replay_inner();
        if r.is_ok() {
            self.broken = was_broken;
        }
        r
    }

    fn replay_inner(&mut self) -> Result<()> {
        #[cfg(any(test, feature = "test-support"))]
        let stats = self.stats.clone();
        // under the Base's id, so the text memo's entries hold for the fresh shadow (ADR-0032 §3)
        #[cfg(any(test, feature = "test-support"))]
        let id = if crate::mutant_hooks::on(crate::mutant_hooks::Hook::ReplayUnderFreshArchiveId) { ooxml_core::ArchiveId::fresh() } else { self.base.1 };
        #[cfg(not(any(test, feature = "test-support")))]
        let id = self.base.1;
        let mut fresh = Journal::open_shadow(&self.base.0, id)?;
        fresh.text_memo = std::mem::take(&mut self.shadow.text_memo);
        self.shadow = fresh;
        self.style_comparison.reset();
        self.shadow_restored = false;
        // the id maps of the commit mark; every structural op in the log is
        // re-applied in order, with its own logged ids (the counter is never
        // reset, §5.1)
        self.sheets = self.mark_maps.sheets.clone();
        self.rows = self.mark_maps.rows.clone();
        self.cols = self.mark_maps.cols.clone();
        self.dead = self.mark_maps.dead.clone();
        self.dead_sheets = self.mark_maps.dead_sheets.clone();
        self.calcs.clear();
        self.epoch = super::ids::Epoch(0);
        self.carried.clear();
        self.copy_arrays.clear();
        self.rename_tags.clear();
        self.rename_row_tags.clear();
        self.rename_col_tags.clear();
        self.dead_fx_changed = false;
        self.in_splice = false;
        self.quiet_keys = false;
        self.tracked.clear();
        self.seed_keys(true);
        #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
        {
            self.shadow.fault = self.replay_fault.take();
        }
        let r = self.replay_log();
        #[cfg(any(test, feature = "test-support"))]
        {
            self.stats = stats;
        }
        r
    }

    fn replay_log(&mut self) -> Result<()> {
        let as_error = |e: JournalError| match e {
            JournalError::Op(e) | JournalError::Internal { source: e, .. } => e,
            other => Error::Malformed(format!("replay: {other:?}")),
        };
        #[cfg(any(test, feature = "test-support"))]
        let n = self.log.len() - usize::from(self.is_mutant(super::commit::SaveMutant::RecoveryDropsLastOp) && !self.log.is_empty());
        #[cfg(not(any(test, feature = "test-support")))]
        let n = self.log.len();
        for i in 0..n {
            let logged = self.log[i].clone();
            let input = self.input_of(&logged.op).map_err(as_error)?;
            let splice_runs: Vec<super::ids::Run>;
            let fresh: Option<&[super::ids::Run]> = match &logged.op {
                Op::Structural { fresh, .. } | Op::Sheet { fresh, .. } => Some(fresh),
                Op::Splice { steps, .. } => {
                    splice_runs = steps
                        .iter()
                        .filter_map(|s| match s {
                            super::op::SpliceStep::Structural { fresh, .. } => Some(*fresh),
                            super::op::SpliceStep::Write { .. } => None,
                        })
                        .collect();
                    Some(&splice_runs)
                }
                _ => None,
            };
            // a copy takes back the GUIDs it logged (ADR-0031 §6.3)
            if let Op::Sheet { call: SheetLogged::Copy { guids, .. }, .. } = &logged.op {
                self.replay_guids = Some(guids.clone());
            }
            debug_assert_eq!(self.epoch, logged.born, "a replayed op is born in its epoch");
            let acc = self.accept(&input, logged.seq, fresh).map_err(as_error)?;
            debug_assert_eq!(
                format!("{:?}", acc.op),
                format!("{:?}", logged.op),
                "a replayed op is logged as it was"
            );
            #[cfg(not(any(test, feature = "test-support")))]
            drop(acc.op);
            self.r2(&input, &acc.targets, acc.snapshot_failed, logged.seq, acc.style_sensitive)
                .map_err(as_error)?;
        }
        Ok(())
    }
}

