//! `Workbook::style_sensitive` from outside the crate (ADR-0024 C3b).

use ooxml_xlsx::Workbook;

#[test]
fn style_sensitive_plain_and_cell() {
    let mut plain = Workbook::new().unwrap();
    plain.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number(1.0).unwrap();
    plain.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_formula("A1*2").unwrap();
    assert!(!plain.style_sensitive().unwrap());

    let mut sens = Workbook::new().unwrap();
    sens.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number(1.0).unwrap();
    sens.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap().set_formula("CELL(\"row\",A1)").unwrap();
    assert!(sens.style_sensitive().unwrap());
}
