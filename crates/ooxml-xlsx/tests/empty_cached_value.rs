//! An empty `<v>` (openpyxl writes `<f>..</f><v></v>`) is no cached value.

mod common;

use common::p1::{book, with_part};
use ooxml_xlsx::{CellIndex, CellRange, CellValue, Journal, ReadOptions, SheetRef, Workbook};

const ROWS: &str = concat!(
    r#"<row r="1"><c r="A1"><v>2</v></c></row>"#,
    r#"<row r="2"><c r="A2"><f>A1*2</f><v></v></c><c r="B2"><f>A1*2</f><v/></c><c r="C2"><v/></c>"#,
    r#"<c r="D2" t="b"><v></v></c><c r="E2" t="e"><v/></c><c r="F2" t="str"><f>A1</f><v></v></c></row>"#,
);

/// A workbook with a styles part, as openpyxl writes one.
fn styled() -> Vec<u8> {
    let base = Workbook::new().unwrap().to_bytes().unwrap();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{ROWS}</sheetData></worksheet>"#
    );
    with_part(&base, "xl/worksheets/sheet1.xml", &xml)
}

fn at(row: u32, col: u32) -> CellIndex {
    CellIndex { row, col }
}

#[test]
fn cell_value_reads_empty_v_as_empty() {
    let mut wb = Workbook::from_bytes(book(&[("Sheet1", ROWS)], "", "")).unwrap();
    let ws = wb.worksheet().unwrap();
    for (r, c) in [(1, 0), (1, 1), (1, 2), (1, 3), (1, 4)] {
        assert_eq!(ws.cell(r, c).unwrap().unwrap().value().unwrap(), CellValue::Empty, "{r},{c}");
    }
    assert_eq!(ws.cell(1, 5).unwrap().unwrap().value().unwrap(), CellValue::String(String::new()));
}

#[test]
fn read_range_and_journal_accept_empty_v() {
    let bytes = styled();
    let range = CellRange { first: at(0, 0), last: at(1, 5) };
    let o = ReadOptions::default();
    let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
    wb.read_range(SheetRef::Index(0), range, &o).unwrap();
    let mut j = Journal::from_bytes(bytes).unwrap();
    j.read_range(SheetRef::Index(0), range, &o).unwrap();
}

#[test]
fn used_range_accepts_empty_v() {
    let mut wb = Workbook::from_bytes(book(&[("Sheet1", ROWS)], "", "")).unwrap();
    wb.used_range(SheetRef::Index(0), ooxml_xlsx::UsedRange::Values).unwrap();
}

#[test]
fn empty_shared_string_index_still_errors() {
    let rows = r#"<row r="1"><c r="A1" t="s"><v></v></c></row>"#;
    let mut wb = Workbook::from_bytes(book(&[("Sheet1", rows)], "", "")).unwrap();
    assert!(wb.worksheet().unwrap().cell(0, 0).unwrap().unwrap().value().is_err());
}
