//! A row or column op walks the edited sheet once: `validate`'s walk also lists the formula cells
//! (`formula_paths` of that sheet), and `renumber` takes each row and cell by its path under the
//! `sheetData` found once. `VERIFY_RENUMBER` and `VERIFY_FORMULA_PATHS` (on in tests) compare
//! every op of the suite with the old search and second walk; these pin the outputs with the
//! verification on and off.

use super::fixtures::{group_workbook, large_workbook};
use crate::Workbook;
use crate::sheet_ops::grid::{VERIFY_FORMULA_PATHS, VERIFY_RENUMBER};

fn run(verify: bool, base: &[u8], op: fn(&mut Workbook)) -> (String, String) {
    VERIFY_RENUMBER.set(verify);
    VERIFY_FORMULA_PATHS.set(verify);
    let mut wb = Workbook::from_bytes(base.to_vec()).unwrap();
    op(&mut wb);
    VERIFY_RENUMBER.set(true);
    VERIFY_FORMULA_PATHS.set(true);
    let out = ooxml_core::Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
    let part = |p: &str| String::from_utf8(out.read_part(p).unwrap()).unwrap();
    let sheet2 = if out.part_names().any(|p| p == "xl/worksheets/sheet2.xml") { part("xl/worksheets/sheet2.xml") } else { String::new() };
    (part("xl/worksheets/sheet1.xml"), sheet2)
}

fn both(base: &[u8], op: fn(&mut Workbook), check: impl Fn(&str, &str)) {
    let on = run(true, base, op);
    let off = run(false, base, op);
    assert_eq!(on, off, "the verification changed the output");
    check(&on.0, &on.1);
}

fn ws(wb: &mut Workbook) -> crate::Worksheet<'_> {
    wb.worksheet_by_name("Sheet1").unwrap()
}

#[test]
fn row_inserts_rewrite_moved_and_unmoved_formulas() {
    // `H1` = `SUM(C2:E3)` stays in row 1 and is rewritten; the shared group moves down;
    // `Sheet2!A1` (another sheet, the second walk) follows it
    both(&group_workbook("A1:H6"), |wb| drop(ws(wb).insert_rows(1, 1).unwrap()), |s1, s2| {
        assert!(s1.contains(r#"<c r="H1"><f>SUM(C3:E4)</f>"#), "{s1}");
        assert!(s1.contains(r#"<c r="D3"><f t="shared" ref="C3:E4" si="0">$A3+D$1</f>"#), "{s1}");
        assert!(s1.contains(r#"<c r="B5"><f>D4+1</f>"#), "{s1}");
        assert!(s1.contains(r#"<row r="7"><c r="A7">"#), "{s1}");
        assert!(!s1.contains(r#"r="D2""#), "{s1}");
        assert!(s2.contains("<f>Sheet1!C3*2</f>"), "{s2}");
    });
}

#[test]
fn row_deletes_rewrite_the_formulas_below_and_drop_the_deleted_ones() {
    // `K{r}` = `A{r}*2`: the deleted row's formula goes, the ones below move up and are rewritten
    both(&large_workbook(6), |wb| drop(ws(wb).delete_rows(2, 1).unwrap()), |s1, _| {
        assert!(s1.contains(r#"<c r="K2"><f>A2*2</f></c></row><row r="3" spans="1:11"><c r="A3"><v>40</v>"#), "{s1}");
        assert!(s1.contains(r#"<c r="K3"><f>A3*2</f></c>"#), "{s1}");
        assert!(s1.contains(r#"<c r="K5"><f>A5*2</f></c>"#), "{s1}");
        assert!(!s1.contains(r#"r="K6""#) && !s1.contains("<v>30</v>"), "{s1}");
    });
}

#[test]
fn column_ops_renumber_cells_and_spans() {
    both(&large_workbook(3), |wb| drop(ws(wb).insert_cols(1, 2).unwrap()), |s1, _| {
        assert!(s1.contains(r#"<row r="2" spans="1:13"><c r="A2"><v>20</v></c><c r="D2"><v>21</v></c>"#), "{s1}");
        assert!(s1.contains(r#"<c r="M3"><f>A3*2</f>"#), "{s1}");
    });
    both(&large_workbook(3), |wb| drop(ws(wb).delete_cols(0, 1).unwrap()), |s1, _| {
        assert!(s1.contains(r#"<row r="1" spans="1:10"><c r="A1"><v>11</v></c>"#), "{s1}");
        assert!(s1.contains(r##"<c r="J2"><f>#REF!*2</f>"##), "{s1}");
    });
}
