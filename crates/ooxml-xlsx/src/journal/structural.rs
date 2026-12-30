//! Row and column structural ops in the Journal (ADR-0024 §4.1, §4.4, §5.2,
//! §5.3, §5.5; J2a).
//!
//! The shadow's own ADR-0018 operation validates and applies the op and
//! rewrites every formula; the step map only updates the id vectors (§5.3).
//! Every structural op closes **every** open snapshot in the workbook (§4.4,
//! the epoch rule): a closed cell that is not back in its snapshot state
//! keeps a carried mark, the others are dropped, and the cell's next write
//! takes a new snapshot. Cells whose ids die leave the maps.
//!
//! The op's `StructuralCalc` record (J2b) is mapped to ids before the vectors
//! move and logged with the op (`IdCalc`); the save reads it (`calc_inputs`).

use super::ids::{Axis, Epoch, Run, StepKind, StepMap};
use super::op::{IdCalc, Key, Op, OpInput, OpKind};
use super::state::{p_content, state_of};
use super::{Accepted, CellKey, Carry, Fast, Journal, JournalError};
use crate::error::{Error, Result};

/// Hand mutants of the structural ops (mutation checks).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StructuralMutant {
    /// A replay draws fresh ids instead of reusing the logged ones (§3.2).
    ReplayDraws,
    /// Ids are handed out without moving the counter (an id issued twice).
    NoCounterAdvance,
    /// A structural op closes only its own sheet's snapshots (round 9 M1).
    OwnSheetOnly,
    /// A restore clears the carried mark (round 8 M3).
    RestoreClearsCarried,
    /// The step map is applied to logged formula text (§5.3).
    StepMapOnText,
    /// The shadow is kept after a failed call (round 2 M4).
    NoRecover,
    /// A structural op drops the style seeds of the cells it closes (round 1 M1).
    DropCarriedStyleSeeds,
    /// The op's calc record is not logged (round 8, M6: structural strip
    /// records dropped).
    CalcDropped,
}

#[cfg(any(test, feature = "test-support"))]
crate::mutant_env::named_mutant!(StructuralMutant, "structural.rs", [
    ReplayDraws,
    NoCounterAdvance,
    OwnSheetOnly,
    RestoreClearsCarried,
    StepMapOnText,
    NoRecover,
    DropCarriedStyleSeeds,
    CalcDropped,
]);

/// `text` with the rows of its A1 references past the step shifted, as a
/// mutant that applies the step map to formula text would.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn shift_text(text: &str, at: u32, count: u32, kind: StepKind) -> String {
    let b: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_uppercase() {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_uppercase() {
                j += 1;
            }
            let mut k = j;
            while k < b.len() && b[k].is_ascii_digit() {
                k += 1;
            }
            if k > j {
                let row: u32 = b[j..k].iter().collect::<String>().parse().unwrap();
                let row = if row > at {
                    match kind {
                        StepKind::Insert => row + count,
                        StepKind::Delete => row.saturating_sub(count).max(1),
                    }
                } else {
                    row
                };
                out.extend(&b[i..j]);
                out.push_str(&row.to_string());
                i = k;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

impl Journal {
    /// A row or column insert or delete: the shadow applies it (a refusal is
    /// the sequential call's and changes nothing), then the vectors take the
    /// step map, the epoch closes every snapshot, and the op is logged with
    /// the `New` ids it allocated (a replay passes them as `fresh`, §3.2).
    pub(super) fn accept_structural(
        &mut self,
        input: &OpInput,
        seq: u64,
        fresh: Option<&[Run]>,
    ) -> std::result::Result<Accepted, JournalError> {
        let OpKind::Structural {
            axis,
            kind,
            at,
            count,
        } = input.kind
        else {
            unreachable!("accept_structural is called for structural ops");
        };
        let internal = |source| JournalError::Internal { seq, source };
        let sheet = self.sheets[input.sheet];
        let step = StepMap {
            axis,
            kind,
            at,
            count,
        };
        // read-only, before the shadow moves the cells: did a dying cell's
        // formula-ness differ from the Base's (R3's calcChain test)?
        let dying_fx = self.dying_formula_changed(input.sheet, &step).map_err(internal)?;
        // the session formulas' texts, to see which this op rewrites (§6.1)
        // (inside a splice the net text after the whole call is judged, once)
        let formula_before = if self.in_splice { Vec::new() } else { self.formula_echo_texts().map_err(internal)? };
        // validation and application: the sequential call
        if let Err(e) = super::op::apply_seq(&mut self.shadow, input) {
            if self.shadow.check_poisoned().is_err() {
                return Err(JournalError::Internal { seq, source: e });
            }
            return Err(JournalError::Op(e));
        }
        // the op's `StructuralCalc` (§4.2 `calc`): strips by id with the vectors
        // from before this op, so it is read here, before they change; it is
        // logged next to the op and read again at the save and by the View
        let rec = self.shadow.take_structural_calc();
        let calc = self.id_calc(rec);
        let run = self.structural_ids(count, fresh);
        let vec_err = || Error::Malformed("a structural op on a sheet without id maps".into());
        let dead = match axis {
            Axis::Row => {
                let v = self.rows.get_mut(&sheet).ok_or_else(vec_err).map_err(internal)?;
                match kind {
                    StepKind::Insert => v.insert_run(at, run),
                    StepKind::Delete => v.delete_run(at, run),
                }
            }
            Axis::Col => {
                let v = self.cols.get_mut(&sheet).ok_or_else(vec_err).map_err(internal)?;
                match kind {
                    StepKind::Insert => v.insert_run(at, run),
                    StepKind::Delete => v.delete_run(at, run),
                }
            }
        };
        // mutant: the step map applied to the logged formula text (§5.3)
        #[cfg(any(test, feature = "test-support"))]
        if self.structural_mutant() == Some(StructuralMutant::StepMapOnText) {
            for logged in &mut self.log {
                if let Op::Cell { sheet: s, call: super::op::CellCall::Formula(t), .. } = &mut logged.op
                    && *s == sheet
                    && axis == Axis::Row
                {
                    *t = self::shift_text(t, at, count, kind);
                }
            }
        }
        // §6.1: an echo ends by its id's death and by this op rewriting the
        // shadow's text of its session formula (stored as this op's seq)
        self.end_dead_echoes(sheet, axis, &dead, seq);
        if !self.in_splice {
            self.end_rewritten_echoes(&formula_before, seq).map_err(internal)?;
        }
        self.dead.extend(dead.into_iter().map(|r| (sheet, axis, r)));
        self.dead_fx_changed |= dying_fx;
        self.close_epoch(sheet);
        self.epoch = Epoch(self.epoch.0 + 1);
        // (a splice's two steps share one `seq` and one key)
        let own = self.keys.entry(Key::Barrier(seq)).or_default();
        if own.last() != Some(&seq) {
            own.push(seq);
        }
        Ok(Accepted {
            fast: Fast::default(),
            op: Op::Structural {
                sheet,
                step,
                fresh: vec![run],
                calc,
            },
            targets: Vec::new(),
            snapshot_failed: false,
            applied: true,
            style_sensitive: false,
        })
    }

    /// A record's strips by id, with the vectors as they are now (before the
    /// op's own step map moves them). No record (a no-op call) is the empty one.
    fn id_calc(&self, rec: Option<crate::sheet_ops::StructuralCalc>) -> IdCalc {
        let Some(rec) = rec else { return IdCalc::default() };
        #[cfg(any(test, feature = "test-support"))]
        if self.structural_mutant() == Some(StructuralMutant::CalcDropped) {
            return IdCalc::default();
        }
        let strips = rec
            .strips
            .iter()
            .filter_map(|&(s, at)| {
                let sheet = *self.sheets.get(s)?;
                let row = self.rows.get(&sheet)?;
                let col = self.cols.get(&sheet)?;
                (at.row < row.len() && at.col < col.len())
                    .then(|| (sheet, row.id_at(at.row), col.id_at(at.col)))
            })
            .collect();
        IdCalc {
            strips,
            removes_calc_chain: rec.removes_calc_chain,
            needs_full_calc: rec.needs_full_calc,
            sst_cells_removed: rec.sst_cells_removed,
        }
    }

    /// The `New` ids of a step: the logged ones in a replay, else drawn from
    /// the counter (never reused, §5.1).
    fn structural_ids(&mut self, count: u32, fresh: Option<&[Run]>) -> Run {
        #[cfg(any(test, feature = "test-support"))]
        {
            use StructuralMutant as M;
            match self.structural_mutant() {
                // a replay that draws again instead of reusing the logged ids
                Some(M::ReplayDraws) => return Run::fresh(&mut self.ids, count),
                // ids handed out without moving the counter
                Some(M::NoCounterAdvance) => {
                    let saved = self.ids.clone();
                    let run = fresh.and_then(|f| f.first().copied()).unwrap_or_else(|| Run::fresh(&mut self.ids, count));
                    self.ids = saved;
                    return run;
                }
                _ => {}
            }
        }
        match fresh.and_then(|f| f.first().copied()) {
            Some(run) => {
                debug_assert_eq!(run.len(), count, "a logged step keeps its length");
                run
            }
            None => Run::fresh(&mut self.ids, count),
        }
    }

    /// §4.4: closes every open snapshot of the workbook. A cell that differs
    /// from its snapshot gets (or keeps) a carried mark, with a carried
    /// content mark if its content differed; one that is back (R2 restored
    /// it) gets none. Dead cells leave the sets. `own` is the op's sheet.
    pub(super) fn close_epoch(&mut self, own: super::ids::SheetId) {
        let tracked = std::mem::take(&mut self.tracked);
        for (k, t) in tracked {
            #[cfg(any(test, feature = "test-support"))]
            if self.structural_mutant() == Some(StructuralMutant::OwnSheetOnly)
                && k.sheet != own
            {
                // mutant: only the op's own sheet is closed
                self.tracked.insert(k, t);
                continue;
            }
            #[cfg(not(any(test, feature = "test-support")))]
            let _ = own;
            if self.cell_index(&k).is_none() {
                continue;
            }
            // a cell back at a later epoch's snapshot keeps its carried mark and
            // adds the epoch's sensitive style writes to it (#582)
            if t.differs || (!t.style_seqs.is_empty() && self.carried.contains_key(&k)) {
                let prev = self.carried.get(&k).copied();
                let base_formula = prev.map_or_else(|| t.base_p.is_formula(), |c| c.base_formula);
                let base_s = prev.map_or_else(|| t.state.present.then_some(t.state.s), |c| c.base_s);
                #[cfg(any(test, feature = "test-support"))]
                let drop_style = self.structural_mutant()
                    == Some(StructuralMutant::DropCarriedStyleSeeds);
                #[cfg(not(any(test, feature = "test-support")))]
                let drop_style = false;
                let style_seq = if drop_style {
                    None
                } else {
                    t.style_seqs.last().copied().or(prev.and_then(|c| c.style_seq))
                };
                self.carried.insert(
                    k,
                    Carry {
                        content_seq: t.content_seq.or(prev.and_then(|c| c.content_seq)),
                        base_formula,
                        style_seq,
                        base_s,
                    },
                );
            }
        }
        // a carried cell whose id died is gone with it
        let dead: Vec<CellKey> = self
            .carried
            .keys()
            .filter(|k| self.cell_index(k).is_none())
            .copied()
            .collect();
        for k in dead {
            self.carried.remove(&k);
        }
        let live: Vec<CellKey> = self
            .tracked
            .keys()
            .filter(|k| self.cell_index(k).is_none())
            .copied()
            .collect();
        for k in live {
            self.tracked.remove(&k);
        }
    }

    /// Does a cell the step kills (`step`'s deleted band, or the lines an
    /// insert pushes off the sheet) hold a formula-ness different from its
    /// Base's? Reads only.
    fn dying_formula_changed(&mut self, sheet: usize, step: &StepMap) -> Result<bool> {
        let sid = self.sheets[sheet];
        let len = match step.axis {
            Axis::Row => self.rows[&sid].len(),
            Axis::Col => self.cols[&sid].len(),
        };
        let band = match step.kind {
            StepKind::Delete => step.at..step.at.saturating_add(step.count),
            StepKind::Insert => len.saturating_sub(step.count)..len,
        };
        let keys: Vec<CellKey> = self
            .tracked
            .keys()
            .chain(self.carried.keys())
            .filter(|k| k.sheet == sid)
            .copied()
            .collect();
        let keys: Vec<CellKey> = keys
            .into_iter()
            .filter(|k| {
                self.cell_index(k).is_some_and(|(_, at)| {
                    band.contains(&match step.axis {
                        Axis::Row => at.row,
                        Axis::Col => at.col,
                    })
                })
            })
            .collect();
        self.formula_changed_among(&keys)
    }

    /// Did any of these cells (live, tracked or carried) change formula-ness
    /// against its Base? Reads only.
    pub(super) fn formula_changed_among(&mut self, keys: &[CellKey]) -> Result<bool> {
        let mut changed = false;
        for k in keys {
            let Some((s, at)) = self.cell_index(k) else {
                continue;
            };
            let k = *k;
            // as Commit reads a live cell: only a content mark can change formula-ness. A copy's
            // style-only mark had `base_formula = false` over a copied formula (#778). Since #783
            // the skip changes no result (#826): without a content mark the cell's content is P-equal
            // to its snapshot's (`write_back` clears `content_seq` then); a carried `content_seq` is
            // kept when `close_epoch` carries the mark, so a later epoch's snapshot of a cell without
            // one has its Base formula-ness; and a copy cell without one holds its source's unmarked
            // content, whose formula-ness is the `base_formula` it takes.
            // An exhaustive probe (18,144 cases: writes, copies, epoch closes, row/column and sheet
            // deletes) found no cell where it matters; the skip stays, as Commit's seeds read it so
            let (c, t) = (self.carried.get(&k), self.tracked.get(&k));
            if t.and_then(|t| t.content_seq).or(c.and_then(|c| c.content_seq)).is_none() {
                continue;
            }
            let base_formula = match (c, t) {
                (Some(c), _) => c.base_formula,
                (None, Some(t)) => t.base_p.is_formula(),
                (None, None) => continue,
            };
            let snap = self.shadow.snapshot_cell(s, at)?;
            let cur = state_of(&mut self.shadow, s, at, snap.node())?;
            changed |= p_content(&self.shadow, s, at, &cur).is_formula() != base_formula;
        }
        Ok(changed)
    }
}
