//! #923: a column delete drops a `<row>` it leaves without cells, but only a plain one
//! (`r`, `spans`, `x14ac:dyDescent`); a row kept for an attribute or a child stays, and a row
//! that had no cells before the op is never touched.

use std::io::Read;

use super::scan_prefilter_tests::book;
use crate::Workbook;

fn sheet_data(rows: &str) -> String {
    let bytes = book(&[("S", rows, "")], "", &[]);
    let mut wb = Workbook::from_bytes(bytes).unwrap();
    wb.worksheet_mut("S").unwrap().delete_cols(0, 1).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(wb.to_bytes().unwrap())).unwrap();
    let mut xml = String::new();
    zip.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut xml).unwrap();
    let start = xml.find("<sheetData>").unwrap() + "<sheetData>".len();
    xml[start..xml.find("</sheetData>").unwrap()].to_owned()
}

const AC: &str = r#"xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac""#;

#[test]
fn a_plain_row_the_delete_empties_is_dropped() {
    let rows = format!(r#"<row r="1" spans="1:2" {AC} x14ac:dyDescent="0.25"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>1</v></c><c r="B2"><v>2</v></c></row>"#);
    let out = sheet_data(&rows);
    assert!(!out.contains(r#"r="1""#), "{out}");
    assert!(out.contains(r#"<row r="2"><c r="A2"><v>2</v></c></row>"#), "{out}");
}

#[test]
fn a_row_kept_for_an_attribute_or_child_stays() {
    for row in [
        r#"<row r="1" ht="20" customHeight="1"><c r="A1"/></row>"#,
        r#"<row r="1" s="1" customFormat="1"><c r="A1"/></row>"#,
        r#"<row r="1" hidden="1"><c r="A1"/></row>"#,
        r#"<row r="1" foo="x"><c r="A1"/></row>"#,
        r#"<row r="1"><c r="A1"/><extLst/></row>"#,
        r#"<row r="1"><c r="A1"/><!--keep--></row>"#,
        r#"<row r="1"><c r="A1"/><?pi keep?></row>"#,
        r#"<row r="1"><c r="A1"/>keep</row>"#,
    ] {
        let out = sheet_data(row);
        assert!(out.starts_with("<row r=\"1\""), "{row} -> {out}");
        assert!(!out.contains("<c "), "{row} -> {out}");
    }
}

#[test]
fn whitespace_between_the_cells_does_not_keep_the_row() {
    assert_eq!(sheet_data("<row r=\"1\">\n <c r=\"A1\"/>\n</row>"), "");
}

#[test]
fn a_row_with_no_cells_before_the_op_is_untouched() {
    let rows = r#"<row r="1"/><row r="2"><c r="A2"/><c r="B2"/></row>"#;
    assert_eq!(sheet_data(rows), r#"<row r="1"/><row r="2"><c r="A2"/></row>"#);
}

#[test]
fn nothing_else_changes() {
    let rows = r#"<row r="1"><c r="A1"/></row><row r="3" ht="9"><c r="B3"/></row><row r="5"><c r="C5"/></row>"#;
    assert_eq!(sheet_data(rows), r#"<row r="3" ht="9"><c r="A3"/></row><row r="5"><c r="B5"/></row>"#);
}
