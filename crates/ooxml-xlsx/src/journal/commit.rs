//! Commit under Q7 (A′) (ADR-0024 §7.2, §9.3, §10.1): the shadow is
//! serialized once and then reopened from the output. R3 (`finish_calc`),
//! R4 (`compact_sst`, `compact_styles`), C5 (`grow_dimension`) and C7
//! (`canonicalize_cells`) run on the shadow first; C6's rebase is not here
//! (the reopen replaces it, so every later restore reads the new Base).
//!
//! A save that fails or panics in steps 2-7 leaves the Base, the log and
//! the id vectors as they were; the shadow is rebuilt by replay from the old
//! Base (the stale mark is set before step 2 changes anything).

use std::collections::BTreeMap;
use std::sync::Arc;

use super::replay::Mark;
use super::state::{p_content, state_of};
use super::{CellKey, Journal, JournalError};
use crate::error::Result;
use crate::reference::CellIndex;

/// The inputs of R3's `finish_calc` (§7.1), read off the tracked cells.
#[derive(Debug, Default)]
pub(crate) struct CalcInputs {
    /// The content-changed cells (as P compares content).
    pub(crate) seeds: Vec<(usize, CellIndex)>,
    /// Sensitive-at-append style writes of cells still style-changed.
    pub(crate) style_seeds: Vec<(usize, CellIndex, u64)>,
    /// `seeds` with the seq of each cell's last content write.
    pub(crate) written: Vec<(usize, CellIndex, u64)>,
    /// Always empty in J1: a call that supplies a cache is `Unsupported`.
    pub(crate) cached: Vec<(usize, CellIndex)>,
    /// A content-changed cell gained or lost a formula.
    pub(crate) formula_set_changed: bool,
}

/// Where a test makes a save fail or panic (after the step's work, before
/// the next).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SaveStep {
    FinishCalc,
    Compact,
    Dimension,
    Canonical,
    Serialize,
    Reopen,
    /// Just before the state is exchanged.
    Swap,
}

/// A deliberately wrong save, one per piece of J1a's code (oracle 9).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SaveMutant {
    /// No `finish_calc` (R3 removed).
    NoR3,
    /// No registry compaction (R4 removed).
    NoR4,
    /// No canonical cell form (C7 off).
    NoC7,
    /// `dimension` grown by every tracked cell, restored ones included.
    DimensionByTracked,
    /// The stale mark is set after step 2 instead of before it.
    StaleAfterStep2,
    /// The shadow is kept, not reopened from the output.
    NoReopen,
    /// The log is emptied before serialization has succeeded.
    PublishEarly,
    /// R2 removed: no write-back restores a cell (J1e, oracle 11).
    NoR2,
    // ---- J1g's ledger: one switch per §7.1 / oracle-9 mutant J1 can hold ----
    /// R1 removed: every op is applied (and then restored by R2).
    NoR1,
    /// R1 judged before validation: a plan refusal on a merge follower or an
    /// array result cell is absorbed as a skipped op (F13).
    R1BeforeValidation,
    /// R1 (b) dropped: a write on a shared or array cell may be skipped
    /// (`mutant_r1_skip_group` / `mutant_r1_group_cells`).
    R1SkipGroup,
    /// R1 skipping part of a `write_cells`: a batch is skipped when any of
    /// its cells is a no-op.
    R1AnyCell,
    /// R1 (a) dropped: an op on a missing cell is a no-op when its `xf`
    /// equals the row or column default.
    R1MissingAsNoop,
    /// `dimension` grown by a cell R1 skipped.
    SkipGrowsDimension,
    /// R3 subtracting the whole changed set (style-only cells too; B1).
    R3SubtractChanged,
    /// R3 subtracting a hand-off's new master (M2, round 9).
    R3HandoffSeeded,
    /// R3 seeded by §4.4's raw equality, not P's (`adr_r3_seed_raw`).
    R3SeedRaw,
    /// A cell created by a style patch counted as a content change
    /// (`adr_missing_is_content`).
    R3MissingIsContent,
    /// Snapshots for the op's own cell only, not every target (M2, round 7).
    OwnCellSnapshots,
    /// A barrier op's targets without the members of a targeted master's
    /// shared group (the hand-off's new master is then not snapshotted).
    NoHandOffTargets,
    /// A replay (recovery) that drops the last logged op.
    RecoveryDropsLastOp,
    /// A restore that leaves the part dirty (`restore_cell` keeps the flags).
    RestoreKeepsDirty,
}

impl Journal {
    /// The last `seq` the Base includes (0 before the first save).
    pub(crate) fn commit_mark(&self) -> u64 {
        self.commit_mark
    }

    /// A cell key in today's indices; `None` for a dead id (J2).
    pub(super) fn cell_index(&self, k: &CellKey) -> Option<(usize, CellIndex)> {
        let sheet = self.sheet_index_of(k.sheet)?;
        let row = self.rows.get(&k.sheet)?.index_of(k.row)?;
        let col = self.cols.get(&k.sheet)?.index_of(k.col)?;
        Some((sheet, CellIndex { row, col }))
    }

    /// R3's inputs (§7.1). A cell restored to its snapshot has neither seed
    /// (`write_back` cleared them); a style seed needs the cell to still
    /// differ.
    pub(crate) fn calc_inputs(&mut self) -> Result<CalcInputs> {
        let mut out = CalcInputs::default();
        let mut keys: Vec<CellKey> = self.tracked.keys().copied().collect();
        keys.extend(self.carried.keys().filter(|k| !self.tracked.contains_key(k)));
        for k in keys {
            let Some((sheet, at)) = self.cell_index(&k) else {
                continue;
            };
            let (content_seq, style_seq, differs, base_p_formula) = match self.tracked.get(&k) {
                Some(t) => (
                    t.content_seq,
                    t.style_seqs.last().copied(),
                    t.differs,
                    Some(t.base_p.is_formula()),
                ),
                None => (None, None, false, None),
            };
            // §4.4: a carried content mark is a content change; R3 starts its
            // strip set at the content-changed cells
            let carried = self.carried.get(&k).copied();
            let content_seq = content_seq.or(carried.and_then(|c| c.content_seq));
            let base_formula = carried.map(|c| c.base_formula).or(base_p_formula);
            if let (Some(q), Some(base_formula)) = (content_seq, base_formula) {
                out.seeds.push((sheet, at));
                out.written.push((sheet, at, q));
                let snap = self.shadow.snapshot_cell(sheet, at)?;
                let cur = state_of(&mut self.shadow, sheet, at, snap.node())?;
                let cur_p = p_content(&self.shadow, sheet, at, &cur);
                if cur_p.is_formula() != base_formula {
                    out.formula_set_changed = true;
                }
            }
            if let Some(c) = carried {
                // a cell with a carried mark: the net rule against the Base's
                // style (J1g), the seq from this epoch or the carried one
                if let Some(q) = style_seq.filter(|_| differs).or(c.style_seq) {
                    let snap = self.shadow.snapshot_cell(sheet, at)?;
                    let cur = state_of(&mut self.shadow, sheet, at, snap.node())?;
                    if cur.s != c.base_s {
                        out.style_seeds.push((sheet, at, q));
                    }
                }
            } else if differs && let Some(q) = style_seq {
                out.style_seeds.push((sheet, at, q));
            }
            #[cfg(test)]
            if self.is_mutant(SaveMutant::R3SubtractChanged) && differs && content_seq.is_none() {
                // B1 (revision 8): the whole changed set is subtracted from the
                // strip set, a style-only changed cell too; it is excluded as a
                // written, cached cell whose last write is later than any input
                out.seeds.push((sheet, at));
                out.written.push((sheet, at, u64::MAX));
                out.cached.push((sheet, at));
            }
        }
        // a dead id's formula change is still a formula-set change
        // (`adr_dead_mark_drops_fx`)
        out.formula_set_changed |= self.dead_fx_changed;
        #[cfg(test)]
        let mutated = self.is_mutant(SaveMutant::R3SubtractChanged);
        #[cfg(not(test))]
        let mutated = false;
        debug_assert!(
            out.cached.is_empty() || mutated,
            "J1 has no call that supplies a cache (Unsupported), so no written cell is cached"
        );
        Ok(out)
    }

    /// The changed cells (§4.4: `differs`) per sheet index.
    pub(super) fn changed_by_sheet(&self, all_tracked: bool) -> BTreeMap<usize, Vec<CellIndex>> {
        let mut by: BTreeMap<usize, Vec<CellIndex>> = BTreeMap::new();
        for (k, t) in &self.tracked {
            if (t.differs || all_tracked)
                && let Some((sheet, at)) = self.cell_index(k)
            {
                by.entry(sheet).or_default().push(at);
            }
        }
        // a carried mark keeps the cell in the changed set, and its row in
        // `dimension` (§4.4, §7.2 step 4)
        for k in self.carried.keys() {
            // a tracked cell that differs is listed above; a restored one
            // (R2 in a later epoch) is in the set by its mark alone
            if !self.tracked.get(k).is_some_and(|t| t.differs || all_tracked)
                && let Some((sheet, at)) = self.cell_index(k)
            {
                by.entry(sheet).or_default().push(at);
            }
        }
        #[cfg(test)]
        if self.is_mutant(SaveMutant::SkipGrowsDimension) {
            for &(sheet, at) in &self.skipped {
                by.entry(sheet).or_default().push(at);
            }
        }
        by
    }

    #[cfg(test)]
    pub(super) fn is_mutant(&self, m: SaveMutant) -> bool {
        self.mutant == Some(m)
    }

    #[cfg(test)]
    fn save_fault_point(&mut self, step: SaveStep) -> Result<()> {
        #[cfg(feature = "fault-injection")]
        if let Some((at, panic)) = self.save_fault
            && at == step
        {
            self.save_fault = None;
            assert!(!panic, "injected panic after {step:?}");
            return Err(crate::error::Error::Malformed(format!(
                "injected save failure after {step:?}"
            )));
        }
        let _ = step;
        Ok(())
    }

    /// Commit (§7.2). `Ok` is the output, which is the new Base; `Err`
    /// leaves the Base and the log as they were (the shadow is rebuilt by
    /// replay). A panic leaves the stale mark, and the next call rebuilds.
    pub(crate) fn save(&mut self) -> std::result::Result<Vec<u8>, JournalError> {
        if self.broken {
            return Err(JournalError::Broken);
        }
        self.settle()?;
        self.generation += 1;
        // 1. empty log since the commit mark: the Base bytes (GetPut)
        if self.log.is_empty() {
            return Ok(self.base.to_vec());
        }
        let mark = Mark {
            log_len: self.log.len(),
            next_seq: self.next_seq,
        };
        // 2. mark the shadow stale before anything changes it
        #[cfg(test)]
        let late_mark = self.is_mutant(SaveMutant::StaleAfterStep2);
        #[cfg(not(test))]
        let late_mark = false;
        if !late_mark {
            self.stale = Some(mark);
        }
        let r = self.save_inner(mark);
        match r {
            Ok(bytes) => {
                self.stale = None;
                Ok(bytes)
            }
            Err(source) => {
                let seq = self.log.last().map_or(0, |o| o.seq);
                Err(self.recover(mark, seq, source))
            }
        }
    }

    fn save_inner(&mut self, mark: Mark) -> Result<Vec<u8>> {
        // R3 (step 2)
        let inputs = self.calc_inputs()?;
        #[cfg(test)]
        let skip_r3 = self.is_mutant(SaveMutant::NoR3);
        #[cfg(not(test))]
        let skip_r3 = false;
        // No seed, no style seed and no formula-set change: nothing was
        // written, so nothing is stripped and no flag is set. (`finish_calc`
        // would still strip every `Everything` formula, volatile ones among
        // them, which no write justifies: a row-property op alone stripped
        // 195 caches of a POI workbook; J1b, oracle 1.) J2b: a log with a
        // structural op needs its record (strips, calcChain, `fullCalcOnLoad`)
        // in this condition; J2a records none (marked hook).
        let nothing_written =
            inputs.seeds.is_empty() && inputs.style_seeds.is_empty() && !inputs.formula_set_changed;
        if !skip_r3 && !nothing_written {
            self.shadow.finish_calc(
                &inputs.seeds,
                &inputs.style_seeds,
                &inputs.written,
                &inputs.cached,
                inputs.formula_set_changed,
            )?;
        }
        #[cfg(test)]
        self.save_fault_point(SaveStep::FinishCalc)?;
        #[cfg(test)]
        if self.is_mutant(SaveMutant::StaleAfterStep2) {
            self.stale = Some(mark);
        }
        #[cfg(not(test))]
        let _ = mark;
        // R4 (step 3): `sst` first, then the style tables
        #[cfg(test)]
        let skip_r4 = self.is_mutant(SaveMutant::NoR4);
        #[cfg(not(test))]
        let skip_r4 = false;
        if !skip_r4 {
            if let Some(counts) = self.base_sst {
                self.shadow.compact_sst(&counts)?;
            }
            self.shadow.compact_styles(&self.base_counts)?;
        }
        #[cfg(test)]
        self.save_fault_point(SaveStep::Compact)?;
        // C5 (step 4): `dimension` grows by the changed set only
        #[cfg(test)]
        let all_tracked = self.is_mutant(SaveMutant::DimensionByTracked);
        #[cfg(not(test))]
        let all_tracked = false;
        for (sheet, cells) in self.changed_by_sheet(all_tracked) {
            self.shadow.grow_dimension(sheet, cells)?;
        }
        #[cfg(test)]
        self.save_fault_point(SaveStep::Dimension)?;
        // C7 (step 5)
        #[cfg(test)]
        let skip_c7 = self.is_mutant(SaveMutant::NoC7);
        #[cfg(not(test))]
        let skip_c7 = false;
        if !skip_c7 {
            for (sheet, cells) in self.changed_by_sheet(false) {
                self.shadow.canonicalize_cells(sheet, cells)?;
            }
        }
        // canonical attribute order of the rows and cols the session touched
        self.shadow.canonicalize_rows_cols()?;
        #[cfg(test)]
        self.save_fault_point(SaveStep::Canonical)?;
        // step 6: serialize once
        #[cfg(test)]
        if self.is_mutant(SaveMutant::PublishEarly) {
            self.log.clear();
        }
        let bytes = self.shadow.to_bytes()?;
        #[cfg(test)]
        self.save_fault_point(SaveStep::Serialize)?;
        // step 7 under (A′): the shadow is reopened from the output, so its
        // parse source and spans are the new Base's (what C6 will do in place)
        let new_base: Arc<[u8]> = Arc::from(bytes.as_slice());
        #[cfg(test)]
        let keep_shadow = self.is_mutant(SaveMutant::NoReopen);
        #[cfg(not(test))]
        let keep_shadow = false;
        let reopened = if keep_shadow {
            None
        } else {
            let mut shadow = Journal::open_shadow(&new_base)?;
            let counts = shadow.base_style_counts()?;
            let sst = shadow.base_sst_counts()?;
            Some((shadow, counts, sst))
        };
        #[cfg(test)]
        self.save_fault_point(SaveStep::Reopen)?;
        #[cfg(test)]
        self.save_fault_point(SaveStep::Swap)?;
        // §10.1, the minimal part: nothing below can fail. The Base is the
        // output, the log is empty, the commit mark is the last seq, the
        // snapshots and their marks are dropped. (Echo records and the key
        // index after a save are J1d.)
        self.base = new_base;
        if let Some((shadow, counts, sst)) = reopened {
            self.shadow = shadow;
            self.base_counts = counts;
            self.base_sst = sst;
        }
        self.log.clear();
        self.keys.clear();
        self.echo_ends.clear();
        self.raw_input.clear();
        self.tracked.clear();
        // a save clears every mark and starts epoch 0 (§10.1); ids keep their
        // names, so the vectors stay, and are the maps a replay starts from
        self.carried.clear();
        self.calcs.clear();
        self.dead_fx_changed = false;
        self.epoch = super::ids::Epoch(0);
        self.mark_maps = super::MapMark {
            sheets: self.sheets.clone(),
            rows: self.rows.clone(),
            cols: self.cols.clone(),
            dead: self.dead.clone(),
            dead_sheets: self.dead_sheets.clone(),
        };
        #[cfg(test)]
        self.skipped.clear();
        self.commit_mark = self.next_seq - 1;
        Ok(bytes)
    }
}
