//! Issue #521: a range write is linear in its cell count. The Journal's
//! per-cell lookups are hashed, and `stored_extent`'s pass over the sheet runs
//! a constant number of times per call, not once per cell. Counted, not timed.

use crate::lib_journal::ids::{ColId, RowId, SheetId};
use crate::lib_journal::op::{Field, Key, Op, StyleGroup, WriteValue};
use super::fixtures::oracle_workbook;
use super::*;
use crate::index::STORED_COLUMN_PASSES;
use crate::{CellWrite, SheetRef};

const CELLS: u32 = 20_000;

fn batch(first_row: u32) -> Vec<(CellIndex, CellWrite<'static>)> {
    (0..CELLS).map(|i| (CellIndex { row: first_row + i / 10, col: i % 10 }, CellWrite::Number(f64::from(i)))).collect()
}

fn passes() -> usize {
    STORED_COLUMN_PASSES.with(std::cell::Cell::get)
}

/// A new Journal's sheet has `<dimension ref="A1"/>`, which is not a read
/// bound, so every planned cell used to rescan the sheet.
#[test]
fn journal_range_write_scans_the_sheet_a_constant_number_of_times() {
    let mut j = crate::Journal::new().unwrap();
    let before = passes();
    j.write_cells(SheetRef::Index(0), &batch(0)).unwrap();
    let first = passes() - before;
    // a second batch below the first, over a sheet that now has cells
    let before = passes();
    j.write_changed_cells(SheetRef::Index(0), &batch(CELLS / 10)).unwrap();
    let second = passes() - before;
    assert!(first <= 4 && second <= 4, "stored_columns passes for {CELLS} cells: {first} then {second}");
}

#[test]
fn sequential_range_write_scans_the_sheet_a_constant_number_of_times() {
    let mut wb = crate::Workbook::new().unwrap();
    let before = passes();
    wb.write_cells(SheetRef::Index(0), &batch(0)).unwrap();
    wb.write_changed_cells(SheetRef::Index(0), &batch(CELLS / 10)).unwrap();
    let n = passes() - before;
    assert!(n <= 4, "stored_columns passes for two batches of {CELLS} cells: {n}");
}

/// The keys of a `write_cells` op keep first-occurrence order and take each
/// cell's fields from its last item.
#[test]
fn write_cells_keys_follow_the_first_occurrence_and_the_last_item() {
    let j = Journal::open(oracle_workbook("A1:C3")).unwrap();
    let (r, a, b) = (RowId::Base(1), ColId::Base(1), ColId::Base(2));
    let sheet = SheetId::Base(1);
    let op = Op::WriteCells {
        sheet,
        cells: vec![(r, a, WriteValue::Number(1.0)), (r, b, WriteValue::Number(2.0)), (r, a, WriteValue::Duration(1.0)), (r, b, WriteValue::Number(3.0))],
        groups: false,
    };
    let key = |col, field| Key::Cell { sheet, row: r, col, field };
    let keys = j.keys_of(&op);
    let date = [Field::Content, Field::Style(StyleGroup::NumFmt)];
    let want: Vec<Key> = date.iter().map(|&f| key(a, f)).chain([key(b, Field::Content)]).collect();
    assert_eq!(keys, want);
}
