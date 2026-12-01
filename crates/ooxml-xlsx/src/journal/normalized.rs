//! Normalized reads (ADR-0024 §6.1, J1f): the shadow's read at an id's
//! current position with the two save-time rules applied ahead of the save,
//! so the read is what a reload of the next output gives.
//!
//! * A formula cell (or array result cell) for which C3b's `would_strip` is
//!   true reads with no cached value. The question is asked per cell, with
//!   the Journal's current `calc_inputs()`; the whole pending set is never
//!   built per read. The inputs are cached against the log's length and the
//!   commit mark, since every append (R1 skips included) logs an op and a
//!   save moves the mark.
//! * A formula cell restored by R2 already holds its original cache in the
//!   shadow (`restore_cell` puts the node back), so it reads with it unless
//!   `would_strip` says otherwise.
//!
//! Session style indices are not exposed (§6.1): the style is the resolved
//! format.

use super::state::{PContent, p_content, state_of};
use super::{Journal, commit::CalcInputs};
use crate::error::Result;
use crate::reference::CellIndex;
use crate::registry::read::FormatRead;
use crate::worksheet::CellValue;

/// A cell as the next output would read after a reload.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NormalizedCell {
    /// The cell exists (an empty `c` is a cell).
    pub(crate) present: bool,
    /// The decoded value; a stripped formula result reads `Empty`.
    pub(crate) value: CellValue,
    /// The content as P compares it (a shared member's text expanded).
    pub(crate) content: PContent,
    /// The resolved format of the cell's style (never a session index).
    pub(crate) style: FormatRead,
}

/// A deliberately wrong normalized read (oracle 9): one per rule.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NormMutant {
    /// `would_strip` is not asked: the stale cache is returned.
    IgnoreStrip,
    /// A restored formula cell reads without its original cache.
    DropRestoredCache,
    /// `would_strip` runs on inputs without the style seeds.
    NoStyleSeeds,
}

/// `calc_inputs()` as of a log length and commit mark.
pub(super) struct CalcCache {
    log_len: usize,
    mark: u64,
    pub(super) inputs: CalcInputs,
}

impl Journal {
    /// The cached `calc_inputs()` for the current log.
    fn refresh_inputs(&mut self) -> Result<()> {
        let key = (self.log.len(), self.commit_mark);
        if !self
            .calc_cache
            .as_ref()
            .is_some_and(|c| (c.log_len, c.mark) == key)
        {
            let inputs = self.calc_inputs()?;
            self.calc_cache = Some(CalcCache {
                log_len: key.0,
                mark: key.1,
                inputs,
            });
        }
        Ok(())
    }

    /// The normalized read of the cell at today's position `(sheet, at)`.
    pub(crate) fn read_normalized(&mut self, sheet: usize, at: CellIndex) -> Result<NormalizedCell> {
        let snap = self.shadow.snapshot_cell(sheet, at)?;
        let state = state_of(&mut self.shadow, sheet, at, snap.node())?;
        let mut content = p_content(&self.shadow, sheet, at, &state);
        let mut value = if state.present {
            self.shadow
                .worksheet_by_index(sheet)?
                .cell(at.row, at.col)?
                .map_or(Ok(CellValue::Empty), |c| c.value())?
        } else {
            CellValue::Empty
        };
        // only a cell holding a value can lose one
        if !matches!(value, CellValue::Empty) {
            let strip = self.strips(sheet, at, &content)?;
            if strip {
                value = CellValue::Empty;
                // an array result cell is its cache: the strip empties it
                if !content.is_formula() {
                    content = PContent::Empty;
                }
            }
        }
        let style = self.shadow.format_of_style(state.s)?;
        Ok(NormalizedCell {
            present: state.present,
            value,
            content,
            style,
        })
    }

    /// Whether the save would strip this cell's cache.
    fn strips(&mut self, sheet: usize, at: CellIndex, content: &PContent) -> Result<bool> {
        #[cfg(test)]
        match self.norm_mutant {
            Some(NormMutant::IgnoreStrip) => return Ok(false),
            Some(NormMutant::DropRestoredCache) if content.is_formula() => {
                let restored = self
                    .tracked
                    .iter()
                    .any(|(k, t)| !t.differs && self.cell_index(k) == Some((sheet, at)));
                if restored {
                    return Ok(true);
                }
            }
            _ => {}
        }
        let _ = content;
        #[cfg(test)]
        let no_style = self.norm_mutant == Some(NormMutant::NoStyleSeeds);
        #[cfg(not(test))]
        let no_style = false;
        self.refresh_inputs()?;
        let inputs = &self.calc_cache.as_ref().expect("refreshed").inputs;
        let style_seeds = if no_style { &[][..] } else { &inputs.style_seeds[..] };
        let inputs = crate::edit::CalcInputs::new(
            &inputs.seeds,
            style_seeds,
            &inputs.written,
            &inputs.cached,
        );
        // `inputs` borrows `self.calc_cache`; `would_strip` needs the shadow
        // alone, a disjoint field
        self.shadow.would_strip(&inputs, sheet, at)
    }
}
