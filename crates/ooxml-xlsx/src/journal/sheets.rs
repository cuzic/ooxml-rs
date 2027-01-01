//! Sheet ops in the Journal (ADR-0024 §4.1, §4.4, §5.6, §6.1; J2c):
//! `add_sheet`, `add_chart_sheet`, `delete_sheet*`, `rename_sheet`,
//! `move_sheet`.
//!
//! The shadow's own ADR-0009 operation validates and applies the op and
//! rewrites every formula and name; the Journal only keeps the id maps:
//! the sheets vector (`Journal::sheets`), a new sheet's one `New` run per
//! axis (§5.6), the tombstone of a deleted sheet's id. Like a row or
//! column op, a sheet op closes **every** open snapshot of the workbook
//! (§4.4, round 9 M1: a sheet op changes the meaning of formulas on other
//! sheets without rewriting their text the way the epoch rule needs), ends
//! the echoes of what died or was rewritten (the J2d hooks), and records
//! the op's `StructuralCalc` by id, for J2b to apply at the save.

#[cfg(any(test, feature = "test-support"))]
use std::collections::BTreeMap;

use super::ids::{AxisVec, Epoch, Run, SheetId};
use super::op::{Key, Op, OpKind, SheetCall, SheetLogged};
use super::{Accepted, CellKey, Fast, Journal, JournalError};
use crate::error::{Error, Result};
use crate::reference::{MAX_COLS, MAX_ROWS};
use crate::sheet_ops::StructuralCalc;

/// A structural op's [`StructuralCalc`] with its strips by id (ADR-0024 §4.2,
/// decision 3 of the J2 brief): the cells are named with the vectors from
/// **before** the op, so they stay valid whatever later ops do. A strip that
/// is dead at the save is dropped there, as a dead cell holds nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoggedCalc {
    pub(crate) strips: Vec<CellKey>,
    pub(crate) removes_calc_chain: bool,
    pub(crate) needs_full_calc: bool,
    pub(crate) sst_cells_removed: u64,
}

/// Hand mutants of the sheet ops (`tests/sheets.rs`).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetMutant {
    /// A sheet op logs no strips (round 8, m1).
    NoStrips,
    /// A chart reads unmasked source caches.
    ChartReadsStaleCache,
    /// Replay lets a future structural record mask an earlier chart.
    ChartReadsFutureStrips,
    /// Chart projection cannot construct the pending input set.
    ChartProjectionFails,
    /// `delete_sheet` records `removes_calc_chain = false` (round 8, m1).
    DeleteKeepsChain,
    /// A new sheet takes the id of the last dead sheet (§5.1: never reused).
    ReuseDeadId,
    /// The echoes of a deleted sheet's keys are not ended (§6.1).
    EchoKeptOnDelete,
    /// A name op does not close the epoch (ADR-0031 §3).
    NameNoEpoch,
    /// A name op logs its sheets by position, not by id (ADR-0031 §2.3): the position is
    /// read in the Base's sheet order. (A position logged and replayed as a position replays
    /// the same, since ops replay in order; the order a position is read in is what a move
    /// changes.)
    NameScopeByIndex,
    /// A name op's `StructuralCalc` is not kept (ADR-0031 §2.4).
    NameCalcDropped,
    /// `set_autofilter` does not close the epoch (ADR-0031 §3 "Interactions", Q5).
    AutofilterNoEpoch,
    /// A tab colour op logs its sheet by position, read in the Base's sheet order (ADR-0031 §4).
    TabColorByIndex,
    /// A tab colour call that sets the attributes the tab colour holds is logged (ADR-0031 §4).
    TabColorNoOpLogged,
    /// A table rename's `StructuralCalc` is not kept (ADR-0031 §5).
    TableRenameNoRecord,
    /// The header cell of a column rename is not a target: no snapshot, no R2, no carried mark.
    HeaderNotTarget,
    /// The echoes whose formula text a table rename rewrote are not ended.
    EchoKeptOnTableRename,
    /// The header cell's `Content` echo is not ended by a column rename (round 1 B2).
    HeaderEchoKept,
    /// A table rename does not close the epoch.
    TableNoEpoch,
    /// A replayed copy draws new GUIDs instead of taking its logged ones (ADR-0031 §6.3).
    CopyRedrawsGuids,
    /// The copy's own strips are not kept in its record (§6.2).
    CopyStripsDropped,
    /// The copy does not inherit the source's changed set (§6.2).
    CopyNoInheritance,
    /// A replayed copy draws new ids instead of its logged `fresh` (§6.1).
    CopyFreshRedrawn,
    /// A copy does not close the epoch (§6.4).
    CopyNoEpoch,
    /// The source's recorded strips are not mapped to the copy (round 1 B1).
    CopyDropsPendingRecords,
    /// Only recorded positions holding a formula cell are mapped (round 2 M1).
    CopySkipsResultCells,
    /// The records of later ops are mapped too (`calc_inputs()`, round 2 m1).
    CopyMapsFutureStrips,
}

#[cfg(any(test, feature = "test-support"))]
crate::mutant_env::named_mutant!(SheetMutant, "sheets.rs", [
    NoStrips,
    ChartReadsStaleCache,
    ChartReadsFutureStrips,
    ChartProjectionFails,
    DeleteKeepsChain,
    ReuseDeadId,
    EchoKeptOnDelete,
    NameNoEpoch,
    NameScopeByIndex,
    NameCalcDropped,
    AutofilterNoEpoch,
    TabColorByIndex,
    TabColorNoOpLogged,
    TableRenameNoRecord,
    HeaderNotTarget,
    EchoKeptOnTableRename,
    HeaderEchoKept,
    TableNoEpoch,
    CopyRedrawsGuids,
    CopyStripsDropped,
    CopyNoInheritance,
    CopyFreshRedrawn,
    CopyNoEpoch,
    CopyDropsPendingRecords,
    CopySkipsResultCells,
    CopyMapsFutureStrips,
]);

impl Journal {
    /// The records the sheet ops logged, by `seq`.
    /// `save_inner` reads these through `structural_inputs` (J2b), with the
    /// row/column ops' own records, which are logged in the op.
    #[cfg(any(test, feature = "test-support"))]
    pub fn structural_calcs(&self) -> &BTreeMap<u64, LoggedCalc> {
        &self.calcs
    }

    /// `calc` with its cells named by id, with the vectors as they are now
    /// (before the op's own update).
    pub(super) fn calc_by_id(&self, calc: StructuralCalc) -> LoggedCalc {
        #[cfg(any(test, feature = "test-support"))]
        let no_strips = self.sheet_mutant() == Some(SheetMutant::NoStrips);
        #[cfg(not(any(test, feature = "test-support")))]
        let no_strips = false;
        LoggedCalc {
            strips: if no_strips {
                Vec::new()
            } else {
                calc.strips
                    .iter()
                    .map(|&(sheet, at)| self.cell_key(sheet, at))
                    .collect()
            },
            removes_calc_chain: calc.removes_calc_chain,
            needs_full_calc: calc.needs_full_calc,
            sst_cells_removed: calc.sst_cells_removed,
        }
    }

    /// A sheet call the sequential API takes as a no-op (`move_sheet(i, i)`,
    /// a rename to the byte-identical name) leaves no trace (§9.2): its own
    /// validation runs, and nothing is logged, closed or consumed.
    pub(super) fn is_sheet_noop(&mut self, input: &super::op::OpInput) -> bool {
        match &input.kind {
            OpKind::Sheet(SheetCall::Move { to }) => input.sheet == *to && input.sheet < self.sheets.len(),
            OpKind::Sheet(SheetCall::Rename { name, new_name }) => {
                self.shadow.sheet_index(name).is_ok_and(|i| self.shadow.sheets[i].name == *new_name)
            }
            _ => false,
        }
    }

    pub(super) fn accept_sheet(
        &mut self,
        input: &super::op::OpInput,
        seq: u64,
        fresh: Option<&[Run]>,
    ) -> std::result::Result<Accepted, JournalError> {
        let OpKind::Sheet(call) = &input.kind else {
            unreachable!("accept_sheet is called for sheet ops");
        };
        let internal = |source| JournalError::Internal { seq, source };
        // the sheet the op names, before it runs (a refusal of the call is
        // the sequential one: an unknown sheet fails there)
        let target = match call {
            SheetCall::Delete { name, .. } | SheetCall::Rename { name, .. } => self.shadow.sheet_index(name).ok(),
            SheetCall::Move { .. } => Some(input.sheet).filter(|&i| i < self.sheets.len()),
            _ => None,
        };
        let target_id = target.map(|i| self.sheets[i]);
        // read-only, before the shadow moves anything: a deleted sheet's
        // cells whose formula-ness differed from the Base's (R3)
        let dying_fx = match (call, target_id) {
            (SheetCall::Delete { .. }, Some(sid)) => self.dying_sheet_formula_changed(sid).map_err(internal)?,
            _ => false,
        };
        let formula_before = self.formula_echo_texts().map_err(internal)?;
        // a copy: what it inherits from its source, read before the call (ADR-0031 §6.2), and
        // where its GUIDs come from (§6.3): drawn and recorded live, the logged ones in a replay
        let replay_guids = self.replay_guids.take();
        let copy_inputs = match call {
            SheetCall::Copy { source, .. } => {
                #[cfg(any(test, feature = "test-support"))]
                let redraw = self.sheet_mutant() == Some(SheetMutant::CopyRedrawsGuids);
                #[cfg(not(any(test, feature = "test-support")))]
                let redraw = false;
                self.shadow.guid_source = match &replay_guids {
                    Some(g) if !redraw => crate::workbook::GuidSource::Replay(g.iter().cloned().collect()),
                    _ => crate::workbook::GuidSource::Record(Vec::new()),
                };
                Some(self.copy_inputs(*source, seq).map_err(|e| {
                    self.shadow.guid_source = crate::workbook::GuidSource::Draw;
                    internal(e)
                })?)
            }
            _ => None,
        };
        let source_id = match call {
            SheetCall::Copy { source, .. } => self.sheets.get(*source).copied(),
            _ => None,
        };
        // validation and application: the sequential call
        let projection_failed = std::cell::Cell::new(false);
        let applied = match call {
            SheetCall::AddChart { name, chart, position } => {
                #[cfg(any(test, feature = "test-support"))]
                let unmasked = self.sheet_mutant() == Some(SheetMutant::ChartReadsStaleCache);
                #[cfg(not(any(test, feature = "test-support")))]
                let unmasked = false;
                #[cfg(any(test, feature = "test-support"))]
                let includes_future = self.sheet_mutant() == Some(SheetMutant::ChartReadsFutureStrips);
                #[cfg(not(any(test, feature = "test-support")))]
                let includes_future = false;
                let before = (!includes_future).then_some(seq);
                let inputs = (!unmasked).then(|| {
                    #[cfg(any(test, feature = "test-support"))]
                    let fail_projection = self.sheet_mutant() == Some(SheetMutant::ChartProjectionFails);
                    #[cfg(not(any(test, feature = "test-support")))]
                    let fail_projection = false;
                    let inputs = if fail_projection {
                        Err(Error::Malformed("injected chart projection failure".into()))
                    } else {
                        self.calc_inputs_before(before)
                    };
                    crate::charts::ChartCacheInputs { inputs, projection_failed: &projection_failed }
                });
                self.shadow.add_chart_sheet_with_inputs(name, chart, *position, inputs)
            }
            _ => super::op::apply_seq(&mut self.shadow, input),
        };
        // the source is `Draw` again after every op (§6.3 (1))
        let drawn = std::mem::take(&mut self.shadow.guid_source);
        if let Err(e) = applied {
            // a call given logged GUIDs fails only on a bad log: short of GUIDs (PR #639 m1)
            let replayed = matches!(drawn, crate::workbook::GuidSource::Replay(_));
            if replayed || projection_failed.get() || self.shadow.check_poisoned().is_err() {
                return Err(JournalError::Internal { seq, source: e });
            }
            return Err(JournalError::Op(e));
        }
        // the op's record, by id with the vectors from before the op (a copy's own strips are
        // in the copy's coordinates: mapped once its vectors exist)
        let mut raw = self.shadow.take_structural_calc();
        let copy_strips = raw.as_mut().map(|c| std::mem::take(&mut c.copy_strips)).unwrap_or_default();
        let calc = raw.map(|c| self.calc_by_id(c));
        let guids = match drawn {
            crate::workbook::GuidSource::Record(g) => g,
            crate::workbook::GuidSource::Replay(left) if left.is_empty() => replay_guids.unwrap_or_default(),
            crate::workbook::GuidSource::Replay(_) => {
                return Err(internal(Error::Malformed("a replayed copy left logged GUIDs unused".into())));
            }
            crate::workbook::GuidSource::Draw => Vec::new(),
        };
        let vec_err = || Error::Malformed("a sheet op on a sheet without id maps".into());
        let (logged, ids, own) = match call {
            SheetCall::Add { name, position, id } => {
                let (sid, ids) = self.new_sheet_ids(fresh);
                self.add_sheet_vectors(*position, sid, ids);
                (
                    SheetLogged::Add {
                        id: sid,
                        name: name.clone(),
                        position: *position,
                        req_id: *id,
                    },
                    ids.to_vec(),
                    sid,
                )
            }
            SheetCall::AddChart { name, chart, position } => {
                let (sid, ids) = self.new_sheet_ids(fresh);
                self.add_sheet_vectors(*position, sid, ids);
                (
                    SheetLogged::AddChart {
                        id: sid,
                        name: name.clone(),
                        chart: chart.clone(),
                        position: *position,
                    },
                    ids.to_vec(),
                    sid,
                )
            }
            SheetCall::AddWorksheet => {
                return Err(internal(Error::Malformed("add_worksheet succeeded on an opened file".into())));
            }
            SheetCall::Delete { mode, .. } => {
                let (d, sid) = target.zip(target_id).ok_or_else(vec_err).map_err(internal)?;
                self.sheets.remove(d);
                self.rows.remove(&sid);
                self.cols.remove(&sid);
                self.dead_sheets.push(sid);
                (SheetLogged::Delete { sheet: sid, mode: *mode }, Vec::new(), sid)
            }
            SheetCall::Rename { new_name, .. } => {
                let sid = target_id.ok_or_else(vec_err).map_err(internal)?;
                (SheetLogged::Rename { sheet: sid, new_name: new_name.clone() }, Vec::new(), sid)
            }
            SheetCall::Copy { new_name, position, .. } => {
                let source = source_id.ok_or_else(vec_err).map_err(internal)?;
                #[cfg(any(test, feature = "test-support"))]
                let fresh = fresh.filter(|_| self.sheet_mutant() != Some(SheetMutant::CopyFreshRedrawn));
                let (sid, ids) = self.new_sheet_ids(fresh);
                self.add_sheet_vectors(*position, sid, ids);
                (
                    SheetLogged::Copy { source, id: sid, new_name: new_name.clone(), position: *position, guids },
                    ids.to_vec(),
                    sid,
                )
            }
            SheetCall::Move { to } => {
                let (from, sid) = target.zip(target_id).ok_or_else(vec_err).map_err(internal)?;
                let moved = self.sheets.remove(from);
                self.sheets.insert(*to, moved);
                (SheetLogged::Move { sheet: sid, to: *to }, Vec::new(), sid)
            }
        };
        // §6.1: an echo ends by its sheet's death and by this op rewriting
        // the shadow's text of its session formula
        if let (SheetCall::Delete { .. }, Some(sid)) = (call, target_id) {
            self.end_dead_sheet_echoes(sid, seq);
        }
        self.end_rewritten_echoes(&formula_before, seq).map_err(internal)?;
        let mut calc = calc;
        #[cfg(any(test, feature = "test-support"))]
        if self.sheet_mutant() == Some(SheetMutant::DeleteKeepsChain)
            && matches!(call, SheetCall::Delete { .. })
            && let Some(c) = &mut calc
        {
            c.removes_calc_chain = false;
        }
        // a copy's record also names its own strips and the source's recorded strips, by the
        // copy's ids (§6.2, B1); its inherited marks are carried
        if let (SheetCall::Copy { position, .. }, Some(inputs)) = (call, &copy_inputs) {
            #[cfg(any(test, feature = "test-support"))]
            let own_strips = self.sheet_mutant() != Some(SheetMutant::CopyStripsDropped);
            #[cfg(not(any(test, feature = "test-support")))]
            let own_strips = true;
            let mapped: Vec<CellKey> = copy_strips
                .iter()
                .filter(|_| own_strips)
                .chain(&inputs.pending)
                .map(|&at| self.cell_key(*position, at))
                .collect();
            #[cfg(any(test, feature = "test-support"))]
            super::copy::COPIES.with(|c| {
                let (n, p, m) = c.get();
                c.set((n, p + u32::from(!inputs.pending.is_empty()), m));
            });
            calc.get_or_insert_default().strips.extend(mapped);
            self.copy_marks(*position, &inputs.marks, &inputs.arrays, seq);
            self.dead_fx_changed |= inputs.fx_changed;
        }
        if let Some(c) = calc {
            self.calcs.insert(seq, c);
        }
        self.dead_fx_changed |= dying_fx;
        #[cfg(any(test, feature = "test-support"))]
        let no_epoch = self.sheet_mutant() == Some(SheetMutant::CopyNoEpoch) && matches!(call, SheetCall::Copy { .. });
        #[cfg(not(any(test, feature = "test-support")))]
        let no_epoch = false;
        if !no_epoch {
            self.close_epoch(own);
            self.epoch = Epoch(self.epoch.0 + 1);
        }
        self.keys.entry(Key::Barrier(seq)).or_default().push(seq);
        debug_assert_eq!(self.sheets.len(), self.shadow.sheets.len(), "the sheets vector follows the shadow");
        Ok(Accepted {
            fast: Fast::default(),
            op: Op::Sheet { call: logged, fresh: ids },
            targets: Vec::new(),
            snapshot_failed: false,
            applied: true,
            style_sensitive: false,
        })
    }

    /// The ids of a new sheet: the logged ones in a replay, else drawn from
    /// the counter (never reused, §5.1): the sheet, then one `New` run per
    /// axis (§5.6, J2 brief decision 5).
    fn new_sheet_ids(&mut self, fresh: Option<&[Run]>) -> (SheetId, [Run; 3]) {
        let ids = match fresh {
            Some(&[a, b, c]) => [a, b, c],
            _ => [
                Run::fresh(&mut self.ids, 1),
                Run::fresh(&mut self.ids, MAX_ROWS),
                Run::fresh(&mut self.ids, MAX_COLS),
            ],
        };
        let Run::New { first, .. } = ids[0] else {
            unreachable!("a new sheet's id is a `New` id");
        };
        #[cfg(any(test, feature = "test-support"))]
        if fresh.is_none()
            && self.sheet_mutant() == Some(SheetMutant::ReuseDeadId)
            && let Some(dead) = self.dead_sheets.last().copied()
        {
            return (dead, ids);
        }
        (SheetId::New(first), ids)
    }

    fn add_sheet_vectors(&mut self, position: usize, sid: SheetId, ids: [Run; 3]) {
        self.sheets.insert(position, sid);
        self.rows.insert(sid, AxisVec::from_run(ids[1]));
        self.cols.insert(sid, AxisVec::from_run(ids[2]));
    }

    /// The echoes of every key of a deleted sheet end with op `by` (§6.1).
    fn end_dead_sheet_echoes(&mut self, sheet: SheetId, by: u64) {
        #[cfg(any(test, feature = "test-support"))]
        if self.sheet_mutant() == Some(SheetMutant::EchoKeptOnDelete) {
            return;
        }
        let killed: Vec<Key> = self
            .keys
            .keys()
            .filter(|k| match k {
                Key::Cell { sheet: s, .. } | Key::Row { sheet: s, .. } | Key::Col { sheet: s, .. } => *s == sheet,
                _ => false,
            })
            .copied()
            .collect();
        for k in killed {
            self.end_echo(&k, by);
        }
    }

    /// Does a cell of the sheet about to be deleted hold a formula-ness
    /// different from its Base's? Reads only.
    fn dying_sheet_formula_changed(&mut self, sheet: SheetId) -> Result<bool> {
        let keys: Vec<CellKey> = self
            .tracked
            .keys()
            .chain(self.carried.keys())
            .filter(|k| k.sheet == sheet)
            .copied()
            .collect();
        self.formula_changed_among(&keys)
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl LoggedCalc {
    #[doc(hidden)]
    pub fn ts_needs_full_calc(&self) -> bool {
        self.needs_full_calc
    }
    #[doc(hidden)]
    pub fn ts_needs_full_calc_mut(&mut self) -> &mut bool {
        &mut self.needs_full_calc
    }

    #[doc(hidden)]
    pub fn ts_removes_calc_chain(&self) -> bool {
        self.removes_calc_chain
    }
    #[doc(hidden)]
    pub fn ts_removes_calc_chain_mut(&mut self) -> &mut bool {
        &mut self.removes_calc_chain
    }

    #[doc(hidden)]
    pub fn ts_strips(&self) -> &Vec<CellKey> {
        &self.strips
    }
    #[doc(hidden)]
    pub fn ts_strips_mut(&mut self) -> &mut Vec<CellKey> {
        &mut self.strips
    }
}
