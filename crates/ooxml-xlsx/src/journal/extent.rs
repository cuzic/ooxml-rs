//! Worksheet extents read from the settled Journal shadow (ADR-0023 U3).

use super::{Journal, JournalError};
use crate::{CellRange, UsedRange};

impl Journal {
    pub fn used_range(
        &mut self,
        sheet: usize,
        mode: UsedRange,
    ) -> Result<Option<CellRange>, JournalError> {
        if self.broken {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        self.settle()?;
        self.shadow
            .worksheet_by_index(sheet)
            .and_then(|worksheet| worksheet.used_range(mode))
            .map_err(JournalError::Op)
    }

    pub fn first_free_row(
        &mut self,
        sheet: usize,
        column: Option<u32>,
        mode: UsedRange,
    ) -> Result<Option<u32>, JournalError> {
        if self.broken {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        self.settle()?;
        self.shadow
            .worksheet_by_index(sheet)
            .and_then(|worksheet| worksheet.first_free_row(column, mode))
            .map_err(JournalError::Op)
    }
}

// ADR-0039 G-R2..G-R4
impl Journal {
    /// Runs a read-only `f` on worksheet `sheet` of the settled shadow.
    pub fn with_sheet<T>(
        &mut self,
        sheet: usize,
        f: impl FnOnce(&mut crate::Worksheet<'_>) -> crate::Result<T>,
    ) -> Result<T, JournalError> {
        if self.broken {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        self.settle()?;
        self.shadow.worksheet_by_index(sheet).and_then(|mut w| f(&mut w)).map_err(JournalError::Op)
    }

    /// As `with_sheet`, for a read that needs no sheet (so it works with zero sheets).
    pub fn with_workbook<T>(&mut self, f: impl FnOnce(&mut crate::Workbook) -> crate::Result<T>) -> Result<T, JournalError> {
        if self.broken {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        self.settle()?;
        f(&mut self.shadow).map_err(JournalError::Op)
    }
}

