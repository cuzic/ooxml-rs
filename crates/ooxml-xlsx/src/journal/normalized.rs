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
//! format, or, for an `xf` that `Format` cannot express, its resolved content.

use super::state::{PContent, p_content, state_of};
use super::{Journal, JournalError, commit::CalcInputs};
use crate::error::Result;
use crate::reference::CellIndex;
use crate::registry::read::FormatRead;
use crate::registry::styles::ResolvedXf;
use crate::worksheet::CellValue;

/// A cell as the next output would read after a reload.
#[derive(Clone, Debug, PartialEq)]
pub struct NormalizedCell {
    /// The cell exists (an empty `c` is a cell).
    pub(crate) present: bool,
    /// The decoded value; a stripped formula result reads `Empty`.
    pub(crate) value: CellValue,
    /// The content as P compares it (a shared member's text expanded).
    pub(crate) content: PContent,
    /// The cell's style, never an index of a `NotExpressible` `xf`.
    pub(crate) style: NormStyle,
}

/// A cell's style as a reload gives it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum NormStyle {
    /// An expressible format.
    Read(FormatRead),
    /// An `xf` outside the `Format` model (Base or session alike), compared
    /// by its resolved content: a save renumbers it and reopening turns a
    /// session entry into a Base one, so no index can be the key.
    Resolved { reasons: Vec<String>, xf: Box<ResolvedXf> },
}

/// A deliberately wrong normalized read (oracle 9): one per rule.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NormMutant {
    /// `would_strip` is not asked: the stale cache is returned.
    IgnoreStrip,
    /// A restored formula cell reads without its original cache.
    DropRestoredCache,
    /// `would_strip` runs on inputs without the style seeds.
    NoStyleSeeds,
    /// The read skips `settle()` and the broken check (PR 215 M1).
    NoSettle,
    /// The calc-inputs cache is keyed by `(log length, commit mark)` (m1).
    OldCacheKey,
    /// `would_strip` runs on inputs without the structural records (J2b).
    NoStructural,
    /// A `NotExpressible` `xf` reads by its index (PR 779 M1).
    KeepIndex,
    /// `read_range` rebuilds the calc inputs for every read (#745).
    ReadAlwaysInputs,
}

#[cfg(any(test, feature = "test-support"))]
crate::mutant_env::named_mutant!(NormMutant, "normalized.rs", [
    IgnoreStrip,
    DropRestoredCache,
    NoStyleSeeds,
    NoSettle,
    OldCacheKey,
    NoStructural,
    KeepIndex,
    ReadAlwaysInputs,
]);

/// `calc_inputs()` as of a log length and commit mark.
pub struct CalcCache {
    generation: u64,
    pub(super) inputs: CalcInputs,
}

impl Journal {
    #[cfg(any(test, feature = "test-support"))]
    fn cache_generation(&self) -> u64 {
        // the old key `(log length, mark)`: blind to truncation and replay
        if self.norm_mutant() == Some(NormMutant::OldCacheKey) {
            return self.log.len() as u64 * 1_000_003 + self.commit_mark;
        }
        self.generation
    }

    #[cfg(not(any(test, feature = "test-support")))]
    fn cache_generation(&self) -> u64 {
        self.generation
    }

    /// Refreshes the cached `calc_inputs()` for the current generation.
    pub fn refresh_inputs(&mut self) -> Result<()> {
        let key = self.cache_generation();
        if !self.calc_cache.as_ref().is_some_and(|c| c.generation == key) {
            #[cfg(any(test, feature = "test-support"))]
            {
                self.calc_inputs_built += 1;
            }
            let inputs = self.calc_inputs()?;
            self.calc_cache = Some(CalcCache {
                generation: key,
                inputs,
            });
        }
        Ok(())
    }

    /// The normalized read of the cell at today's position `(sheet, at)`.
    ///
    /// Like every Journal read it first refuses a broken Journal and settles
    /// a stale or poisoned shadow by replay (§10.3), so a read right after a
    /// panic part-way through a write is the pre-panic read.
    pub fn read_normalized(
        &mut self,
        sheet: usize,
        at: CellIndex,
    ) -> std::result::Result<NormalizedCell, JournalError> {
        #[cfg(any(test, feature = "test-support"))]
        let enter = self.norm_mutant() != Some(NormMutant::NoSettle);
        #[cfg(not(any(test, feature = "test-support")))]
        let enter = true;
        if enter {
            if self.broken {
                return Err(JournalError::Broken { at: self.commit_mark });
            }
            self.settle()?;
        }
        self.read_settled(sheet, at).map_err(JournalError::Op)
    }

    fn read_settled(&mut self, sheet: usize, at: CellIndex) -> Result<NormalizedCell> {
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
        let style = match self.shadow.format_of_style(state.s)? {
            #[cfg(any(test, feature = "test-support"))]
            FormatRead::NotExpressible { style_index, .. } if self.norm_mutant() == Some(NormMutant::KeepIndex) => {
                NormStyle::Read(FormatRead::NotExpressible { style_index, reasons: Vec::new() })
            }
            FormatRead::NotExpressible { style_index, reasons } => {
                NormStyle::Resolved { reasons, xf: Box::new(self.shadow.xf_resolved(style_index)?) }
            }
            f => NormStyle::Read(f),
        };
        Ok(NormalizedCell {
            present: state.present,
            value,
            content,
            style,
        })
    }

    /// Whether the save would strip this cell's cache.
    fn strips(&mut self, sheet: usize, at: CellIndex, content: &PContent) -> Result<bool> {
        #[cfg(any(test, feature = "test-support"))]
        match self.norm_mutant() {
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
        #[cfg(any(test, feature = "test-support"))]
        let no_style = self.norm_mutant() == Some(NormMutant::NoStyleSeeds);
        #[cfg(not(any(test, feature = "test-support")))]
        let no_style = false;
        self.refresh_inputs()?;
        let inputs_s = &self.calc_cache.as_ref().expect("refreshed").inputs;
        let inputs = inputs_s;
        let style_seeds = if no_style { &[][..] } else { &inputs.style_seeds[..] };
        let inputs = crate::edit::CalcInputs::new(
            &inputs.seeds,
            style_seeds,
            &inputs.written,
            &inputs.cached,
        );
        #[cfg(any(test, feature = "test-support"))]
        let no_structural = self.norm_mutant() == Some(NormMutant::NoStructural);
        #[cfg(not(any(test, feature = "test-support")))]
        let no_structural = false;
        let inputs = if no_structural {
            inputs
        } else {
            inputs.with_structural(&inputs_s.structural, inputs_s.structural_full_calc, inputs_s.structural_chain)
        };
        // `inputs` borrows `self.calc_cache`; `would_strip` needs the shadow
        // alone, a disjoint field
        self.shadow.would_strip(&inputs, sheet, at)
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl NormalizedCell {
    #[doc(hidden)]
    pub fn ts_content(&self) -> &PContent {
        &self.content
    }
    #[doc(hidden)]
    pub fn ts_content_mut(&mut self) -> &mut PContent {
        &mut self.content
    }

    #[doc(hidden)]
    pub fn ts_value(&self) -> &CellValue {
        &self.value
    }
    #[doc(hidden)]
    pub fn ts_value_mut(&mut self) -> &mut CellValue {
        &mut self.value
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl CalcCache {
    #[doc(hidden)]
    pub fn ts_inputs(&self) -> &CalcInputs {
        &self.inputs
    }
    #[doc(hidden)]
    pub fn ts_inputs_mut(&mut self) -> &mut CalcInputs {
        &mut self.inputs
    }
}
