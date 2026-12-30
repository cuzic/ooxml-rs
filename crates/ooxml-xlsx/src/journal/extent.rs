//! Worksheet extents read from the settled Journal shadow (ADR-0023 U3).

use super::{Journal, JournalError};
use crate::{CellRange, UsedRange};

impl Journal {
    pub(crate) fn used_range(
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

    pub(crate) fn first_free_row(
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
    pub(crate) fn with_sheet<T>(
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
    pub(crate) fn with_workbook<T>(&mut self, f: impl FnOnce(&mut crate::Workbook) -> crate::Result<T>) -> Result<T, JournalError> {
        if self.broken {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        self.settle()?;
        f(&mut self.shadow).map_err(JournalError::Op)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CellValue, Workbook,
        journal::{
            op::{Api, CellCall},
            tests::{at, c1, fixtures::oracle_workbook, num},
        },
    };

    #[test]
    fn reads_extents_from_the_settled_shadow() {
        let base = oracle_workbook("A1:C5");
        let mut workbook = Workbook::from_bytes(base.clone()).unwrap();
        let mut journal = Journal::open(base).unwrap();
        for operation in [
            num("A1", 11.0),
            num("H12", 55.0),
            c1("D10", CellCall::NumFormat("0.00".into())),
            c1("H12", CellCall::ClearValue),
        ] {
            let crate::journal::op::OpKind::Cell { at, call } = &operation.kind else {
                unreachable!()
            };
            let mut worksheet = workbook.worksheet_by_index(0).unwrap();
            let cell = worksheet.cell_mut(at.row, at.col).unwrap();
            match call {
                CellCall::Number(number) => cell.set_number(*number),
                CellCall::NumFormat(format) => cell.set_num_format(format),
                CellCall::ClearValue => cell.clear_value(),
                _ => unreachable!(),
            }
            .unwrap();
            journal.append(Api::Native, operation).unwrap();
            let worksheet = workbook.worksheet_by_index(0).unwrap();
            for mode in [UsedRange::Values, UsedRange::Stored] {
                assert_eq!(
                    journal.used_range(0, mode).unwrap(),
                    worksheet.used_range(mode).unwrap()
                );
                for column in [None, Some(2), Some(3), Some(7)] {
                    assert_eq!(
                        journal.first_free_row(0, column, mode).unwrap(),
                        worksheet.first_free_row(column, mode).unwrap(),
                    );
                }
            }
        }
        assert_eq!(
            journal.read_normalized(0, at("C1")).unwrap().value,
            CellValue::Empty
        );
        let before_save = journal.used_range(0, UsedRange::Values).unwrap();
        let bytes = journal.save().unwrap();
        let mut saved = Workbook::from_bytes(bytes).unwrap();
        assert_eq!(
            saved
                .worksheet_by_index(0)
                .unwrap()
                .used_range(UsedRange::Values)
                .unwrap(),
            before_save
        );
    }

    #[test]
    fn broken_journal_refuses_extent_reads() {
        let mut journal = Journal::open(oracle_workbook("A1:C5")).unwrap();
        journal.broken = true;
        std::assert_matches!(
            journal.used_range(0, UsedRange::Values),
            Err(JournalError::Broken { .. })
        );
        std::assert_matches!(
            journal.first_free_row(0, None, UsedRange::Stored),
            Err(JournalError::Broken { .. })
        );
    }
}
