// Imports of the library module these tests used to sit in (unused ones are removed by cargo fix).
use crate::lib_journal::{Journal, JournalError};
use crate::{CellRange, UsedRange};

use crate::lib_journal::extent::*;
use crate::{
    CellValue, Workbook,
    journal::{at, c1, fixtures::oracle_workbook, num},
    lib_journal::op::{Api, CellCall},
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
        let crate::lib_journal::op::OpKind::Cell { at, call } = &operation.ts_kind() else {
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
        journal.read_normalized(0, at("C1")).unwrap().ts_value().clone(),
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
    *journal.ts_broken_mut() = true;
    std::assert_matches!(
        journal.used_range(0, UsedRange::Values),
        Err(JournalError::Broken { .. })
    );
    std::assert_matches!(
        journal.first_free_row(0, None, UsedRange::Stored),
        Err(JournalError::Broken { .. })
    );
}
