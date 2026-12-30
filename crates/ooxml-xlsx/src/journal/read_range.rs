//! Dense range reads from the settled Journal shadow (ADR-0023 U4c).

use super::{Journal, JournalError};
use crate::edit::CalcInputs;
use crate::read_range::PendingCacheMask;
use crate::{CellRange, RangeRead, ReadOptions, Workbook};

impl Journal {
    /// Reads the shadow with pending cache strips applied to the projection.
    /// Style indices are internal to the shadow session.
    pub fn read_range(
        &mut self,
        sheet: usize,
        range: CellRange,
        options: &ReadOptions,
    ) -> Result<RangeRead, JournalError> {
        self.read_range_using(sheet, range, options, PendingCacheMask::for_range)
    }

    pub fn read_range_using<'a>(
        &'a mut self,
        sheet: usize,
        range: CellRange,
        options: &ReadOptions,
        mut select_mask: impl FnMut(&mut Workbook, CalcInputs<'a>, usize) -> PendingCacheMask<'a>,
    ) -> Result<RangeRead, JournalError> {
        if self.broken {
            return Err(JournalError::Broken {
                at: self.commit_mark,
            });
        }
        self.settle()?;
        // The calc inputs cost O(session-written cells) per generation (#745),
        // and only a formula cell holding a cache asks the mask. A first pass
        // that stops at that ask serves every other range without them.
        let mut asked = false;
        #[cfg(any(test, feature = "test-support"))]
        let skip_probe = self.norm_mutant() == Some(super::normalized::NormMutant::ReadAlwaysInputs);
        #[cfg(not(any(test, feature = "test-support")))]
        let skip_probe = false;
        if !skip_probe {
            let first = self.shadow.worksheet_by_index(sheet).and_then(|mut worksheet| {
                worksheet.read_range_with_cache_mask(
                    range,
                    options,
                    Some(&mut |_, _, _| {
                        asked = true;
                        Err(crate::Error::Malformed("mask asked".into()))
                    }),
                )
            });
            if !asked {
                return first.map_err(JournalError::Op);
            }
        }
        self.refresh_inputs().map_err(JournalError::Op)?;
        let inputs = self
            .calc_cache
            .as_ref()
            .expect("refreshed")
            .inputs
            .as_edit();
        self.shadow
            .worksheet_by_index(sheet)
            .and_then(|mut worksheet| {
                if !PendingCacheMask::has_pending(&inputs) {
                    return worksheet.read_range(range, options);
                }
                let mut mask = None;
                worksheet.read_range_with_cache_mask(
                    range,
                    options,
                    Some(&mut |workbook, at, candidates| {
                        mask.get_or_insert_with(|| select_mask(workbook, inputs, candidates))
                            .strips(workbook, sheet, at)
                    }),
                )
            })
            .map_err(JournalError::Op)
    }
}

