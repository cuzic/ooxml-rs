//! ADR-0023 U4b-1: `Workbook::write_changed_cells` and `Workbook::clear_range`
//! (sequential side). Oracles 2, 3 (second half) and 7.

mod common;

use std::collections::BTreeSet;

use common::p1::{book, cell_spans, synthetic};
use common::{part, read};
use ooxml_xlsx::{
    CellIndex, CellRange, CellValue, CellWrite, Col, DateKind, ExcelDateTime, FormulaRead,
    FormulaText, RangeRead, ReadOptions, ReadValue, SheetRef, Table, Workbook, MAX_COLS,
};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const S0: SheetRef<'static> = SheetRef::Index(0);

fn at(a1: &str) -> CellIndex {
    CellIndex::parse(a1).unwrap()
}

fn range(a1: &str) -> CellRange {
    CellRange::parse(a1).unwrap()
}

fn open(bytes: &[u8]) -> Workbook {
    Workbook::from_bytes(bytes.to_vec()).unwrap()
}

/// Cells (of sheet 1) whose source text differs between two saves.
fn changed(before: &[u8], after: &[u8]) -> BTreeSet<String> {
    let (a, b) = (cell_spans(&part(before, SHEET)), cell_spans(&part(after, SHEET)));
    a.keys()
        .chain(b.keys())
        .filter(|k| a.get(k) != b.get(k))
        .map(ToString::to_string)
        .collect()
}

fn names(cells: &[&str]) -> BTreeSet<String> {
    cells.iter().map(|c| (*c).to_owned()).collect()
}

/// A save with no edit: what a refusal must reproduce (saving can rewrite
/// the ZIP container of an archive made elsewhere, so the input's own bytes
/// are the baseline only for archives this crate wrote).
fn baseline(input: &[u8]) -> Vec<u8> {
    open(input).to_bytes().unwrap()
}

/// `write_changed_cells` refuses with `kind` and leaves every byte as it was.
fn refused_write(input: &[u8], writes: &[(CellIndex, CellWrite<'_>)], kind: &str) {
    let mut wb = open(input);
    let error = wb.write_changed_cells(S0, writes).expect_err(kind);
    assert_eq!(error.kind(), kind, "{error:?}");
    assert!(wb.to_bytes().unwrap() == baseline(input), "{kind}: bytes changed");
}

fn refused_clear(input: &[u8], target: &str, kind: &str) {
    let mut wb = open(input);
    let error = wb.clear_range(S0, range(target)).expect_err(kind);
    assert_eq!(error.kind(), kind, "{error:?}");
    assert!(wb.to_bytes().unwrap() == baseline(input), "{kind}: bytes changed");
}

/// Sheet 1 of a hand-built workbook (inline strings, no styles part).
fn sheet(cells: &str) -> Vec<u8> {
    book(&[("Data", cells)], "", "")
}

fn with_sheet_xml(input: &[u8], extra_after_data: &str) -> Vec<u8> {
    common::rebuild(input, &[(SHEET, common::patched(input, SHEET, "</sheetData>", &format!("</sheetData>{extra_after_data}")))])
}

// ---- fixtures -----------------------------------------------------------

/// A fill-down shared group `B1:B4` (`A*2`), plus a second one `C1:C4` (`A+1`).
const TWO_GROUPS: &str = concat!(
    "<row r='1'><c r='A1'><v>1</v></c>",
    "<c r='B1'><f t='shared' ref='B1:B4' si='0'>A1*2</f><v>2</v></c>",
    "<c r='C1'><f t='shared' ref='C1:C4' si='1'>A1+1</f><v>2</v></c>",
    "<c r='D1'><f>B1+C1</f><v>4</v></c></row>",
    "<row r='2'><c r='A2'><v>2</v></c><c r='B2'><f t='shared' si='0'/><v>4</v></c>",
    "<c r='C2'><f t='shared' si='1'/><v>3</v></c><c r='D2'><f>B2+C2</f><v>7</v></c></row>",
    "<row r='3'><c r='A3'><v>3</v></c><c r='B3'><f t='shared' si='0'/><v>6</v></c>",
    "<c r='C3'><f t='shared' si='1'/><v>4</v></c></row>",
    "<row r='4'><c r='A4'><v>4</v></c><c r='B4'><f t='shared' si='0'/><v>8</v></c>",
    "<c r='C4'><f t='shared' si='1'/><v>5</v></c></row>",
);

fn two_groups() -> Vec<u8> {
    sheet(TWO_GROUPS)
}

// ---- oracle 7: shared groups ---------------------------------------------

#[test]
fn clear_range_over_a_whole_fill_down_group_clears_it_in_one_call() {
    let input = two_groups();
    let mut wb = open(&input);
    // B1:B4 only: the whole of group 0, none of group 1
    assert_eq!(wb.clear_range(S0, range("B1:B4")).unwrap(), 4);
    let out = wb.to_bytes().unwrap();
    let xml = String::from_utf8(part(&out, SHEET)).unwrap();
    assert!(!xml.contains("si='0'") && !xml.contains(r#"si="0""#), "orphan shared formula: {xml}");
    assert!(!xml.contains("A1*2"));
    // group 1 is untouched, D1/D2 (depend on column B) lose their caches
    assert!(xml.contains("A1+1"));
    assert_eq!(
        changed(&input, &out),
        names(&["B1", "B2", "B3", "B4", "D1", "D2"]),
    );
    let spans = cell_spans(&part(&out, SHEET));
    assert!(!spans[&at("D1")].contains("<v>"), "{}", spans[&at("D1")]);
    // the cleared cells still exist (styles are kept), without content
    assert!(spans[&at("B2")].contains("B2") && !spans[&at("B2")].contains("<f"));
}

#[test]
fn a_call_over_two_whole_groups_clears_both() {
    let input = two_groups();
    let mut wb = open(&input);
    assert_eq!(wb.clear_range(S0, range("B1:C4")).unwrap(), 8);
    let xml = String::from_utf8(part(&wb.to_bytes().unwrap(), SHEET)).unwrap();
    assert!(!xml.contains("t='shared'") && !xml.contains(r#"t="shared""#), "{xml}");
    assert!(!xml.contains("A1*2") && !xml.contains("A1+1"));
}

#[test]
fn write_changed_cells_replaces_whole_groups_in_one_call() {
    let input = two_groups();
    let mut wb = open(&input);
    let writes: Vec<_> = (1..=4)
        .flat_map(|row| {
            [
                (at(&format!("B{row}")), CellWrite::Number(100.0 + f64::from(row))),
                (at(&format!("C{row}")), CellWrite::Number(200.0 + f64::from(row))),
            ]
        })
        .collect();
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 8);
    let xml = String::from_utf8(part(&wb.to_bytes().unwrap(), SHEET)).unwrap();
    assert!(!xml.contains("t='shared'") && !xml.contains(r#"t="shared""#), "{xml}");
    assert!(xml.contains("<v>101</v>") && xml.contains("<v>204</v>"));
    // D1 and D2 depend on them: caches stripped
    let spans = cell_spans(&part(&wb.to_bytes().unwrap(), SHEET));
    assert!(!spans[&at("D1")].contains("<v>"));
}

// ---- refusals leave every byte alone --------------------------------------

#[test]
fn a_range_covering_part_of_a_shared_group_refuses_byte_identically() {
    let input = two_groups();
    // B2:B3 are members of a four-cell group
    refused_clear(&input, "B2:B3", "SharedFormulaMaster");
    // the whole of group 0 is covered, but half of group 1
    refused_clear(&input, "B1:C2", "SharedFormulaMaster");
    refused_write(
        &input,
        &[(at("B2"), CellWrite::Number(1.0)), (at("B3"), CellWrite::Number(1.0))],
        "SharedFormulaMaster",
    );
}

#[test]
fn a_drop_that_leaves_part_of_a_group_still_refuses() {
    // B1 and B2 already read equal (their caches), B3 and B4 change: the
    // writes left after the drop cover half of the group, so it is not cleared
    let input = two_groups();
    refused_write(
        &input,
        &[
            (at("B1"), CellWrite::Number(2.0)),
            (at("B2"), CellWrite::Number(4.0)),
            (at("B3"), CellWrite::Number(60.0)),
            (at("B4"), CellWrite::Number(80.0)),
        ],
        "SharedFormulaMaster",
    );
}

#[test]
fn duplicate_writes_refuse_before_the_drop() {
    let input = sheet("<row r='1'><c r='A1'><v>1</v></c></row>");
    // both writes equal the cell: still a duplicate
    refused_write(&input, &[(at("A1"), CellWrite::Number(1.0)), (at("A1"), CellWrite::Number(1.0))], "DuplicateCellWrite");
}

#[test]
fn an_invalid_value_refuses_even_when_another_write_would_drop() {
    let input = sheet("<row r='1'><c r='A1'><v>1</v></c></row>");
    refused_write(&input, &[(at("A1"), CellWrite::Number(1.0)), (at("B1"), CellWrite::Number(f64::NAN))], "InvalidNumber");
    refused_write(&input, &[(at("A1"), CellWrite::Number(1.0)), (at("B1"), CellWrite::Error("#BOGUS"))], "InvalidArgument");
    refused_write(
        &input,
        &[(at("A1"), CellWrite::DateTime(ExcelDateTime::from_ymd(2020, 1, 1).unwrap(), DateKind::Elapsed))],
        "InvalidArgument",
    );
}

#[test]
fn array_anchor_and_member_refuse() {
    let cells = concat!(
        "<row r='1'><c r='A1'><v>1</v></c><c r='B1'><f t='array' ref='B1:B3'>A1:A3*2</f><v>2</v></c></row>",
        "<row r='2'><c r='A2'><v>2</v></c><c r='B2'><v>4</v></c></row>",
        "<row r='3'><c r='A3'><v>3</v></c><c r='B3'><v>6</v></c></row>",
    );
    let input = sheet(cells);
    refused_write(&input, &[(at("B1"), CellWrite::Number(9.0))], "ArrayAnchor");
    refused_write(&input, &[(at("B2"), CellWrite::Number(9.0))], "ArrayResultCell");
    refused_clear(&input, "B1:B3", "ArrayAnchor");
    refused_clear(&input, "B2:B3", "ArrayResultCell");
}

#[test]
fn spill_anchor_and_member_refuse() {
    let input = read("poi/xlookup.xlsx");
    // C2 is the dynamic-array anchor of C2:D2
    refused_write(&input, &[(at("C2"), CellWrite::Number(1.0))], "ArrayAnchor");
    refused_write(&input, &[(at("D2"), CellWrite::Number(1.0))], "ArrayResultCell");
    refused_clear(&input, "C2:D2", "ArrayAnchor");
    refused_clear(&input, "D2:D2", "ArrayResultCell");
}

#[test]
fn a_rich_value_cell_refuses() {
    let input = sheet("<row r='1'><c r='A1' vm='1'><v>1</v></c><c r='B1'><v>2</v></c></row>");
    refused_write(&input, &[(at("A1"), CellWrite::Number(9.0))], "RichValueCell");
    refused_clear(&input, "A1:B1", "RichValueCell");
}

#[test]
fn a_table_header_refuses() {
    let mut wb = Workbook::new().unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        ws.write_string(0, 0, "A").unwrap();
        ws.write_string(0, 1, "B").unwrap();
        ws.write_number(1, 0, 1.0).unwrap();
        ws.add_table(Table::new(range("A1:B3")).name("Sales").columns([Col::new("A"), Col::new("B")])).unwrap();
    }
    let input = wb.to_bytes().unwrap();
    // a text write renames the column (as `write_cells` does); anything else refuses
    refused_write(&input, &[(at("A1"), CellWrite::Number(7.0))], "TableHeaderCell");
    refused_clear(&input, "A1:B3", "TableHeaderCell");
    // a header that already reads equal is dropped, not refused
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::String("A"))]).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn a_merge_member_with_content_refuses_unless_the_value_is_unchanged() {
    let mut wb = Workbook::new().unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        ws.write_number(0, 0, 1.0).unwrap();
        ws.write_number(0, 1, 5.0).unwrap();
        ws.merge_preserving_covered_values("A1:B1").unwrap();
    }
    let input = wb.to_bytes().unwrap();
    refused_write(&input, &[(at("B1"), CellWrite::Number(6.0))], "MergedCell");
    refused_clear(&input, "A1:B1", "MergedCell");
    // the same value: dropped before any guard sees it
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("B1"), CellWrite::Number(5.0))]).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn an_incomplete_census_refuses() {
    let input = synthetic("o1_unknown_cm.xlsx");
    let mut wb = open(&input);
    let first = wb.write_changed_cells(S0, &[(at("A1"), CellWrite::Number(1.0))]).expect_err("census");
    assert_eq!(first.kind(), "UnknownCellMetadata", "{first:?}");
    assert!(wb.to_bytes().unwrap() == input);
    let mut wb = open(&input);
    let second = wb.clear_range(S0, range("A1:C3")).expect_err("census");
    assert_eq!(second.kind(), "UnknownCellMetadata", "{second:?}");
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn elapsed_through_datetime_refuses() {
    let input = sheet("<row r='1'><c r='A1'><v>1</v></c></row>");
    refused_write(
        &input,
        &[(at("A1"), CellWrite::DateTime(ExcelDateTime::from_hms(1, 0, 0.0).unwrap(), DateKind::Elapsed))],
        "InvalidArgument",
    );
}

#[test]
fn a_protected_sheet_is_not_a_refusal_of_cell_writes() {
    // `write_cells` writes protected sheets (workbook_writes.rs); the range
    // writes follow it, so there is no refusal to assert here (PR open question)
    let input = with_sheet_xml(&sheet("<row r='1'><c r='A1'><v>1</v></c></row>"), r#"<sheetProtection sheet="1"/>"#);
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::Number(2.0))]).unwrap(), 1);
    assert_eq!(wb.clear_range(S0, range("A1:A1")).unwrap(), 1);
}

// ---- oracle 3 (second half): read, then write back --------------------------

/// A sheet with a table header, a merge whose member stores a value, a
/// fill-down shared column, a plain formula with a cache, a date, an array
/// (anchor and members) and blanks.
fn rich() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        ws.write_string(0, 0, "h1").unwrap();
        ws.write_string(0, 1, "h2").unwrap();
        for (row, (a, b)) in [(1.0, 10.0), (2.0, 20.0), (3.0, 30.0)].into_iter().enumerate() {
            ws.write_number(1 + row as u32, 0, a).unwrap();
            ws.write_number(1 + row as u32, 1, b).unwrap();
        }
        ws.add_table(Table::new(range("A1:B4")).name("T").columns([Col::new("h1"), Col::new("h2")])).unwrap();
        ws.write_string(0, 3, "title").unwrap();
        ws.write_number(0, 4, 5.0).unwrap();
        ws.merge_preserving_covered_values("D1:E1").unwrap();
        let cached = vec![CellValue::Number(2.0), CellValue::Number(4.0), CellValue::Number(6.0)];
        ws.set_shared_formula(range("C2:C4"), "A2*2", cached).unwrap();
        ws.cell_mut(0, 5).unwrap().set_formula_with_result("SUM(A2:A4)", CellValue::Number(6.0)).unwrap();
        ws.cell_mut(0, 6).unwrap().set_datetime(ExcelDateTime::from_ymd(2020, 1, 2).unwrap()).unwrap();
        ws.write_string(4, 8, "text").unwrap();
        // an array over K2:K4: members first, then the anchor
        ws.write_number(2, 10, 4.0).unwrap();
        ws.write_number(3, 10, 6.0).unwrap();
        ws.cell_mut(1, 10)
            .unwrap()
            .set_array_formula_with_result("A2:A4*2", range("K2:K4"), false, CellValue::Number(2.0))
            .unwrap();
    }
    wb.to_bytes().unwrap()
}

const REGION: &str = "A1:L6";

fn read_region(wb: &mut Workbook, formulas: FormulaRead) -> RangeRead {
    let opts = ReadOptions { formulas, ..ReadOptions::default() };
    wb.read_range(S0, range(REGION), &opts).unwrap()
}

fn cell_at(read: &RangeRead, i: usize) -> CellIndex {
    CellIndex {
        row: read.range.first.row + i as u32 / read.width,
        col: read.range.first.col + i as u32 % read.width,
    }
}

/// What a binding writes back after a read: every non-blank value, or, in
/// formula mode, the formula text of every formula cell.
fn writes_of(read: &RangeRead, formula_mode: bool) -> Vec<(CellIndex, CellWrite<'_>)> {
    let mut out = Vec::new();
    for (i, cell) in read.cells.iter().enumerate() {
        let at = cell_at(read, i);
        if formula_mode && let FormulaText::Text(text) = &cell.formula {
            out.push((at, CellWrite::Formula(text)));
            continue;
        }
        let write = match &cell.value {
            ReadValue::Blank => continue,
            ReadValue::Number(n) => CellWrite::Number(*n),
            ReadValue::Text(s) => CellWrite::String(s),
            ReadValue::Bool(b) => CellWrite::Bool(*b),
            ReadValue::Error(e) => CellWrite::Error(e),
            ReadValue::DateTime(d) | ReadValue::Time(d) => CellWrite::DateTime(*d, cell.date_kind.unwrap()),
            ReadValue::Duration(d) => CellWrite::Duration(*d),
        };
        out.push((at, write));
    }
    out
}

fn replace<'a>(writes: &mut [(CellIndex, CellWrite<'a>)], a1: &str, with: CellWrite<'a>) {
    writes.iter_mut().find(|(at_, _)| *at_ == at(a1)).expect(a1).1 = with;
}

#[test]
fn the_fixture_has_the_roles_the_oracle_needs() {
    let input = rich();
    let mut wb = open(&input);
    let read = read_region(&mut wb, FormulaRead::Text);
    let cell = |a1: &str| &read.cells[((at(a1).row * read.width) + at(a1).col) as usize];
    assert!(cell("E1").role.merge.is_some() && cell("E1").stored, "merge member with a value");
    assert!(cell("C3").has_formula && cell("C3").formula == FormulaText::Text("A3*2".into()), "shared member");
    assert!(cell("K3").role.formula.is_some(), "array member");
    assert_eq!(cell("G1").date_kind, Some(DateKind::Date));
    assert_eq!(cell("H1").value, ReadValue::Blank);
}

#[test]
fn a_value_mode_round_trip_changes_nothing() {
    let input = rich();
    let mut wb = open(&input);
    let read = read_region(&mut wb, FormulaRead::Omit);
    let writes = writes_of(&read, false);
    assert!(writes.len() > 15, "{}", writes.len());
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input, "value mode, every cache equal: nothing changes");
}

#[test]
fn a_formula_mode_round_trip_changes_nothing() {
    let input = rich();
    let mut wb = open(&input);
    let read = read_region(&mut wb, FormulaRead::Text);
    let writes = writes_of(&read, true);
    assert!(writes.iter().any(|(_, w)| matches!(w, CellWrite::Formula(_))));
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn a_formula_mode_round_trip_over_part_of_a_shared_column_changes_nothing() {
    let input = rich();
    let mut wb = open(&input);
    // the members C3:C4, without the master
    let writes = [(at("C3"), CellWrite::Formula("A3*2")), (at("C4"), CellWrite::Formula("A4*2"))];
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0);
    // the master alone, and the master with its own text spelt with `=`
    let writes = [(at("C2"), CellWrite::Formula("=A2*2"))];
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn one_changed_value_touches_that_cell_and_its_dependents_only() {
    let input = rich();
    let mut wb = open(&input);
    let read = read_region(&mut wb, FormulaRead::Omit);
    let mut writes = writes_of(&read, false);
    replace(&mut writes, "B3", CellWrite::Number(21.0));
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 1);
    let out = wb.to_bytes().unwrap();
    assert_eq!(changed(&input, &out), names(&["B3"]), "nothing depends on B");
    // the same single write, made sequentially, gives the same bytes
    let mut sequential = open(&input);
    sequential.write_cells(S0, &[(at("B3"), CellWrite::Number(21.0))]).unwrap();
    assert!(out == sequential.to_bytes().unwrap());
}

#[test]
fn a_changed_input_strips_the_dependents_as_a_sequential_write_does() {
    let input = rich();
    let mut wb = open(&input);
    let read = read_region(&mut wb, FormulaRead::Omit);
    let mut writes = writes_of(&read, false);
    replace(&mut writes, "A3", CellWrite::Number(9.0));
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 1);
    let out = wb.to_bytes().unwrap();
    let diff = changed(&input, &out);
    assert!(diff.contains("A3") && diff.contains("C3") && diff.contains("F1"), "{diff:?}");
    for untouched in ["A1", "B1", "D1", "E1", "G1", "I5", "C2", "C4"] {
        assert!(!diff.contains(untouched), "{untouched} changed: {diff:?}");
    }
    let mut sequential = open(&input);
    sequential.write_cells(S0, &[(at("A3"), CellWrite::Number(9.0))]).unwrap();
    assert!(out == sequential.to_bytes().unwrap());
}

#[test]
fn changing_one_cache_value_replaces_exactly_that_formula() {
    let input = rich();
    let mut wb = open(&input);
    let read = read_region(&mut wb, FormulaRead::Omit);
    let mut writes = writes_of(&read, false);
    replace(&mut writes, "F1", CellWrite::Number(7.0));
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 1);
    let out = wb.to_bytes().unwrap();
    assert_eq!(changed(&input, &out), names(&["F1"]));
    let spans = cell_spans(&part(&out, SHEET));
    assert!(!spans[&at("F1")].contains("<f") && spans[&at("F1")].contains("<v>7</v>"), "{}", spans[&at("F1")]);
    // the shared column keeps its formulas
    assert!(spans[&at("C2")].contains("<f") && spans[&at("C3")].contains("<f"));
}

#[test]
fn a_changed_formula_in_formula_mode_replaces_only_that_cell() {
    let input = rich();
    let mut wb = open(&input);
    let read = read_region(&mut wb, FormulaRead::Text);
    let mut writes = writes_of(&read, true);
    replace(&mut writes, "F1", CellWrite::Formula("SUM(A2:A3)"));
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 1);
    let out = wb.to_bytes().unwrap();
    assert_eq!(changed(&input, &out), names(&["F1"]));
    assert!(cell_spans(&part(&out, SHEET))[&at("F1")].contains("SUM(A2:A3)"));
}

#[test]
fn a_formula_with_a_result_is_never_dropped() {
    let input = rich();
    let mut wb = open(&input);
    let same = CellValue::Number(6.0);
    let n = wb.write_changed_cells(S0, &[(at("F1"), CellWrite::FormulaWithResult("SUM(A2:A4)", &same))]).unwrap();
    assert_eq!(n, 1);
}

#[test]
fn a_stripped_cache_is_not_equal_to_anything() {
    let input = sheet("<row r='1'><c r='A1'><f>1+1</f></c><c r='B1'><f>1+1</f><v>2</v></c></row>");
    let mut wb = open(&input);
    // no cache: the constant replaces the formula
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::Number(2.0))]).unwrap(), 1);
    let spans = cell_spans(&part(&wb.to_bytes().unwrap(), SHEET));
    assert!(!spans[&at("A1")].contains("<f"));
    // a cache that equals: dropped, the formula stays
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("B1"), CellWrite::Number(2.0))]).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn typed_caches_compare_by_type_and_value() {
    let cells = concat!(
        "<row r='1'><c r='A1' t='str'><f>\"x\"</f><v>x</v></c><c r='B1' t='b'><f>TRUE</f><v>1</v></c>",
        "<c r='C1' t='e'><f>1/0</f><v>#DIV/0!</v></c><c r='D1'><f>2*3</f><v>6.0</v></c></row>",
    );
    let input = sheet(cells);
    let equal = [
        (at("A1"), CellWrite::String("x")),
        (at("B1"), CellWrite::Bool(true)),
        (at("C1"), CellWrite::Error("#DIV/0!")),
        (at("D1"), CellWrite::Number(6.0)),
    ];
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &equal).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
    // the same value in another type is a change
    for write in [
        (at("A1"), CellWrite::String("y")),
        (at("A1"), CellWrite::Number(0.0)),
        (at("B1"), CellWrite::Bool(false)),
        (at("B1"), CellWrite::Number(1.0)),
        (at("C1"), CellWrite::Error("#N/A")),
        (at("C1"), CellWrite::String("#DIV/0!")),
        (at("D1"), CellWrite::String("6")),
        (at("D1"), CellWrite::Number(7.0)),
    ] {
        let mut wb = open(&input);
        assert_eq!(wb.write_changed_cells(S0, &[write]).unwrap(), 1, "{write:?}");
    }
}

#[test]
fn a_string_formula_cache_equal_to_the_write_drops_with_shared_strings_too() {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().cell_mut(0, 0).unwrap().set_formula_with_result("\"x\"", CellValue::String("x".into())).unwrap();
    let input = wb.to_bytes().unwrap();
    let mut wb = open(&input);
    assert!(wb.shared_strings_available().unwrap());
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::String("x"))]).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::String("z"))]).unwrap(), 1);
}

// ---- the effective formula --------------------------------------------------

#[test]
fn a_shared_member_is_compared_by_its_translated_master_text() {
    let input = two_groups();
    // B2 stores no text; its effective formula is `A2*2`
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("B2"), CellWrite::Formula("A2*2"))]).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
    // the master's own text applied to a member is a change (it is not B2's text)
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("B2"), CellWrite::Formula("A1*2"))]).unwrap(), 1);
    // an ordinary formula compares its stored text
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("D1"), CellWrite::Formula("B1+C1"))]).unwrap(), 0);
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("D1"), CellWrite::Formula("B1+C2"))]).unwrap(), 1);
}

#[test]
fn a_member_that_cannot_be_verified_never_drops() {
    // no master at all
    let orphan = sheet("<row r='1'><c r='A1'><v>1</v></c><c r='B2'><f t='shared' si='5'/><v>1</v></c></row>");
    let mut wb = open(&orphan);
    let r = wb.write_changed_cells(S0, &[(at("B2"), CellWrite::Formula("A2*2"))]);
    assert!(!matches!(r, Ok(0)), "{r:?}");
    // two masters share one si: ambiguous
    let ambiguous = sheet(concat!(
        "<row r='1'><c r='A1'><f t='shared' ref='A1:A2' si='0'>1+1</f><v>2</v></c>",
        "<c r='B1'><f t='shared' ref='B1:B2' si='0'>2+2</f><v>4</v></c></row>",
        "<row r='2'><c r='A2'><f t='shared' si='0'/><v>3</v></c></row>",
    ));
    let mut wb = open(&ambiguous);
    let r = wb.write_changed_cells(S0, &[(at("A2"), CellWrite::Formula("1+2"))]);
    assert!(!matches!(r, Ok(0)), "{r:?}");
}

// ---- dates ------------------------------------------------------------------

#[test]
fn a_date_write_drops_only_when_the_current_format_has_that_kind() {
    let day = ExcelDateTime::from_ymd(2020, 1, 2).unwrap();
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().cell_mut(0, 0).unwrap().set_datetime(day).unwrap(); // format 14: a date
    let input = wb.to_bytes().unwrap();
    let same = (at("A1"), CellWrite::DateTime(day, DateKind::Date));
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[same]).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
    // the same serial, but a time or a date-time format: the format changes
    for kind in [DateKind::Time, DateKind::DateTime] {
        let mut wb = open(&input);
        assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::DateTime(day, kind))]).unwrap(), 1, "{kind:?}");
        assert!(wb.to_bytes().unwrap() != input, "{kind:?}");
    }
}

#[test]
fn a_duration_drops_only_over_an_elapsed_format() {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().write_number(0, 0, 1.5).unwrap(); // General
    wb.worksheet().unwrap().write_cells(&[(at("B1"), CellWrite::Duration(1.5))]).unwrap(); // [h]:mm:ss
    let input = wb.to_bytes().unwrap();
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("B1"), CellWrite::Duration(1.5))]).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input);
    // the same number in General format: the format must change
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::Duration(1.5))]).unwrap(), 1);
    assert!(wb.to_bytes().unwrap() != input);
}

// ---- strings ----------------------------------------------------------------

#[test]
fn strings_that_read_equal_are_dropped_and_do_not_reserve_shared_strings() {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().write_string(0, 0, "keep").unwrap();
    let input = wb.to_bytes().unwrap();
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::String("keep"))]).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == input, "the table is not touched");
    let writes = [(at("A1"), CellWrite::String("keep")), (at("B1"), CellWrite::String("new"))];
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 1);
    let sst = String::from_utf8(part(&wb.to_bytes().unwrap(), "xl/sharedStrings.xml")).unwrap();
    assert_eq!(sst.matches("<si>").count(), 2, "{sst}");
}

#[test]
fn a_call_that_writes_nothing_leaves_the_package_as_it_was() {
    let input = rich();
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[]).unwrap(), 0);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A2"), CellWrite::Number(1.0))]).unwrap(), 0);
    assert_eq!(wb.write_changed_cells(S0, &[(at("Z9"), CellWrite::ClearValue)]).unwrap(), 0, "no cell, nothing to clear");
    assert!(wb.to_bytes().unwrap() == input);
}

// ---- clear_range ------------------------------------------------------------

#[test]
fn clear_range_clears_only_stored_cells_with_content_and_keeps_their_style() {
    let cells = concat!(
        "<row r='1'><c r='A1' s='3'><v>1</v></c><c r='B1' s='3'/><c r='C1' t='inlineStr' s='3'><is><t>x</t></is></c>",
        "<c r='D1'><f>1+1</f></c></row>",
        "<row r='2'><c r='A2'><v>2</v></c></row>",
    );
    let input = sheet(cells);
    let mut wb = open(&input);
    // A1, C1, D1 (a formula without a cache has content) in A1:D1; B1 has none
    assert_eq!(wb.clear_range(S0, range("A1:D1")).unwrap(), 3);
    let out = wb.to_bytes().unwrap();
    let spans = cell_spans(&part(&out, SHEET));
    for cleared in ["A1", "C1", "D1"] {
        let span = &spans[&at(cleared)];
        assert!(!span.contains("<v") && !span.contains("<is") && !span.contains("<f"), "{span}");
        assert_eq!(span.replace('"', "'").contains("s='3'"), cleared != "D1", "{span}");
    }
    assert_eq!(spans[&at("B1")], "<c r='B1' s='3'/>", "an empty stored cell is not rewritten");
    assert!(spans[&at("A2")].contains("<v>2</v>"), "outside the range");
    assert!(!spans.contains_key(&at("E1")), "no cell is created");
    // a second call finds nothing left to clear
    assert_eq!(wb.clear_range(S0, range("A1:D1")).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == out);
}

#[test]
fn clear_range_skips_content_less_merge_members_and_an_inverted_range_clears_nothing() {
    let cells = "<row r='1'><c r='A1'><v>1</v></c><c r='B1'/></row><row r='2'><c r='A2'/><c r='B2'/></row>";
    let input = with_sheet_xml(&sheet(cells), r#"<mergeCells count="1"><mergeCell ref="A1:B2"/></mergeCells>"#);
    let mut wb = open(&input);
    // an inverted range (`parse` would order it) is empty: nothing cleared, bytes unchanged (#926)
    let inverted = CellRange { first: at("B2"), last: at("A1") };
    assert_eq!(wb.clear_range(S0, inverted).unwrap(), 0);
    assert_eq!(wb.to_bytes().unwrap(), input);
    assert_eq!(wb.clear_range(S0, range("B2:A1")).unwrap(), 1);
    let spans = cell_spans(&part(&wb.to_bytes().unwrap(), SHEET));
    assert_eq!(spans[&at("B1")], "<c r='B1'/>");
}

#[test]
fn clear_range_refuses_a_coordinate_outside_the_sheet() {
    let input = sheet("<row r='1'><c r='A1'><v>1</v></c></row>");
    let outside = CellRange { first: at("A1"), last: CellIndex { row: 0, col: MAX_COLS } };
    let mut wb = open(&input);
    let error = wb.clear_range(S0, outside).unwrap_err();
    assert_eq!(error.kind(), "OutOfRange", "{error:?}");
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn clear_range_strips_dependents_like_a_clear() {
    let input = two_groups();
    let mut wb = open(&input);
    assert_eq!(wb.clear_range(S0, range("A2:A2")).unwrap(), 1);
    let mut sequential = open(&input);
    sequential.write_cells(S0, &[(at("A2"), CellWrite::ClearValue)]).unwrap();
    assert!(wb.to_bytes().unwrap() == sequential.to_bytes().unwrap());
}

// ---- round 1 fixes (M1, M2, m1) ---------------------------------------------

/// Reads `A1:{last}` of `input` and writes it back through
/// `write_changed_cells`; the call must change nothing.
fn assert_round_trip_is_free(input: &[u8], region: &str, formulas: FormulaRead, formula_mode: bool) {
    let mut wb = open(input);
    let opts = ReadOptions { formulas, ..ReadOptions::default() };
    let read = wb.read_range(S0, range(region), &opts).unwrap();
    let writes = writes_of(&read, formula_mode);
    assert!(!writes.is_empty());
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == baseline(input), "a free round trip changes no byte");
}

// M1: Excel stores 17 significant digits and `E` notation; a stored number
// is compared by value, not by its spelling.
#[test]
fn excel_spelled_numbers_in_array_and_spill_regions_round_trip_for_free() {
    let cells = concat!(
        "<row r='1'><c r='A1'><f t='array' ref='A1:A2'>1/{3;3}</f><v>0.33333333333333331</v></c>",
        "<c r='B1'><f t='array' ref='B1:B2'>{1;2}*1E-3</f><v>1E-3</v></c>",
        "<c r='C1'><v>0.10000000000000001</v></c></row>",
        "<row r='2'><c r='A2'><v>0.33333333333333331</v></c><c r='B2'><v>2E-3</v></c></row>",
    );
    let input = sheet(cells);
    for (formulas, formula_mode) in [(FormulaRead::Omit, false), (FormulaRead::Text, true)] {
        assert_round_trip_is_free(&input, "A1:C2", formulas, formula_mode);
    }
    // a different number still applies to a plain cell
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("C1"), CellWrite::Number(0.5))]).unwrap(), 1);
    // and to an array member, which refuses as before
    refused_write(&input, &[(at("A2"), CellWrite::Number(0.5))], "ArrayResultCell");
}

#[test]
fn a_date_cell_with_an_unusual_serial_spelling_round_trips_for_free() {
    let input = rich();
    let patched = common::rebuild(&input, &[(SHEET, {
        let xml = String::from_utf8(part(&input, SHEET)).unwrap();
        let g = cell_spans(&part(&input, SHEET))[&at("G1")].clone();
        let serial = g.split("<v>").nth(1).unwrap().split("</v>").next().unwrap().to_owned();
        xml.replacen(&format!("<v>{serial}</v>"), &format!("<v>{serial}.0</v>"), 1).into_bytes()
    })]);
    assert_round_trip_is_free(&patched, REGION, FormulaRead::Omit, false);
}

/// A one-sheet package whose shared strings are exactly `items` (cells A1..).
fn with_sst(items: &[&str], indexes: &[usize]) -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        for (col, _) in indexes.iter().enumerate() {
            ws.write_string(0, col as u32, &format!("seed{col}")).unwrap();
        }
    }
    let input = wb.to_bytes().unwrap();
    let sst = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="{n}" uniqueCount="{u}">{}</sst>"#,
        items.concat(),
        n = indexes.len(),
        u = items.len(),
    );
    let mut sheet_xml = String::from_utf8(part(&input, SHEET)).unwrap();
    for (col, i) in indexes.iter().enumerate() {
        let from = format!("<v>{col}</v>");
        assert!(sheet_xml.contains(&from), "{sheet_xml}");
        sheet_xml = sheet_xml.replacen(&from, &format!("<v>{i}</v>"), 1);
    }
    common::rebuild(&input, &[("xl/sharedStrings.xml", sst.into_bytes()), (SHEET, sheet_xml.into_bytes())])
}

// M2: a string is compared by the plain text the cell reads as.
#[test]
fn strings_with_phonetics_rich_runs_or_duplicate_items_round_trip_for_free() {
    let input = with_sst(
        &[
            "<si><t>東京</t><phoneticPr fontId=\"1\"/></si>",
            "<si><r><rPr><b/></rPr><t>a</t></r><r><t>b</t></r></si>",
            "<si><t>dup</t></si>",
            "<si><t>dup</t><rPh sb=\"0\" eb=\"1\"><t>x</t></rPh></si>",
        ],
        &[0, 1, 2, 3],
    );
    assert_round_trip_is_free(&input, "A1:D1", FormulaRead::Omit, false);
    assert_round_trip_is_free(&input, "A1:D1", FormulaRead::Text, true);
}

#[test]
fn a_different_string_over_phonetic_or_rich_items_still_applies() {
    let input = with_sst(
        &["<si><t>東京</t><phoneticPr fontId=\"1\"/></si>", "<si><r><t>a</t></r><r><t>b</t></r></si>"],
        &[0, 1],
    );
    let mut wb = open(&input);
    let writes = [(at("A1"), CellWrite::String("大阪")), (at("B1"), CellWrite::String("ab")), (at("C1"), CellWrite::String("new"))];
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 2);
    let out = wb.to_bytes().unwrap();
    assert_eq!(changed(&input, &out), names(&["A1", "C1"]));
}

// m1: the clearing set's three conditions, each with a test that fails
// without it (a clear over everything the group holds must still refuse).
#[test]
fn a_group_with_two_masters_is_not_cleared_as_a_whole() {
    let input = sheet(concat!(
        "<row r='1'><c r='A1'><v>1</v></c><c r='B1'><f t='shared' ref='B1:B3' si='0'>A1*2</f><v>2</v></c></row>",
        "<row r='2'><c r='A2'><v>2</v></c><c r='B2'><f t='shared' ref='B1:B3' si='0'>A2*2</f><v>4</v></c></row>",
        "<row r='3'><c r='A3'><v>3</v></c><c r='B3'><f t='shared' si='0'/><v>6</v></c></row>",
    ));
    refused_clear(&input, "B1:B3", "SharedFormulaMaster");
}

#[test]
fn a_member_outside_the_master_ref_is_not_cleared_as_a_whole() {
    let input = sheet(concat!(
        "<row r='1'><c r='A1'><v>1</v></c><c r='B1'><f t='shared' ref='B1:B2' si='0'>A1*2</f><v>2</v></c></row>",
        "<row r='2'><c r='A2'><v>2</v></c><c r='B2'><f t='shared' si='0'/><v>4</v></c></row>",
        "<row r='3'><c r='A3'><v>3</v></c><c r='B3'><f t='shared' si='0'/><v>6</v></c></row>",
    ));
    refused_clear(&input, "B1:B3", "SharedFormulaMaster");
}

#[test]
fn members_without_a_master_are_not_cleared_as_a_whole() {
    let input = sheet(concat!(
        "<row r='1'><c r='A1'><v>1</v></c><c r='B1'><f t='shared' si='0'/><v>2</v></c></row>",
        "<row r='2'><c r='A2'><v>2</v></c><c r='B2'><f t='shared' si='0'/><v>4</v></c></row>",
    ));
    let mut wb = open(&input);
    // no census-verifiable group: whatever the call does, it never clears a group
    if wb.clear_range(S0, range("B1:B2")).is_ok() {
        panic!("an orphan shared group must not be cleared");
    }
    assert!(wb.to_bytes().unwrap() == baseline(&input));
}

// m2 (ADR note): an equal formula drops without the text validation.
#[test]
fn an_equal_formula_drops_without_validating_its_text() {
    let input = sheet("<row r='1'><c r='A1'><f>XLOOKUP(1,B1:B2,C1:C2)</f><v>1</v></c></row>");
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::Formula("XLOOKUP(1,B1:B2,C1:C2)"))]).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == baseline(&input));
    // a changed one is validated as write_cells validates it
    refused_write(&input, &[(at("A1"), CellWrite::Formula("XLOOKUP(2,B1:B2,C1:C2)"))], "MissingFunctionPrefix");
}

// round 2 (M1): a string is compared with the text `read_range` returns
// (`text_of`), not with the raw `t` text.
#[test]
fn an_unpreserved_outer_space_string_compares_as_read_range_reads_it() {
    let input = sheet("<row r='1'><c r='A1' t='inlineStr'><is><t> a </t></is></c></row>");
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::String(" a "))]).unwrap(), 1);
    let mut wb = open(&input);
    let read = wb.read_range(S0, range("A1:A1"), &ReadOptions::default()).unwrap();
    let writes = writes_of(&read, false);
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == baseline(&input));
}

#[test]
fn an_escape_split_across_runs_compares_as_read_range_reads_it() {
    let input = sheet("<row r='1'><c r='A1' t='inlineStr'><is><r><t>_x00</t></r><r><t>41_</t></r></is></c></row>");
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::String("A"))]).unwrap(), 1);
    let mut wb = open(&input);
    let read = wb.read_range(S0, range("A1:A1"), &ReadOptions::default()).unwrap();
    let writes = writes_of(&read, false);
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == baseline(&input));
}

// round 3 (M1): a `t="str"` formula cache compares as `read_range` reads it
// (`escape::decode`), not as `encode` spells the write.
#[test]
fn a_str_formula_cache_with_escapes_round_trips_for_free_and_a_different_string_applies() {
    for (cache, read) in [("a_x000D_", "a\r"), ("a_x000d_", "a\r"), ("_x0041_", "A"), ("x_x000A_y", "x\ny")] {
        let input = sheet(&format!("<row r='1'><c r='A1' t='str'><f>\"q\"</f><v>{cache}</v></c></row>"));
        let mut wb = open(&input);
        let r = wb.read_range(S0, range("A1:A1"), &ReadOptions::default()).unwrap();
        let writes = writes_of(&r, false);
        assert!(matches!(&writes[..], [(_, CellWrite::String(s))] if *s == read), "{cache}");
        assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0, "{cache}");
        assert!(wb.to_bytes().unwrap() == baseline(&input), "{cache}: byte-identical");
        let mut wb = open(&input);
        assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), CellWrite::String("other"))]).unwrap(), 1, "{cache}");
    }
}

// round 3 (m1): the shared-string arm compares with the resolved item.
#[test]
fn shared_items_with_unpreserved_space_or_split_escapes_compare_as_read_range_reads_them() {
    let input = with_sst(&["<si><t> a </t></si>", "<si><r><t>_x00</t></r><r><t>41_</t></r></si>"], &[0, 1]);
    assert_round_trip_is_free(&input, "A1:B1", FormulaRead::Omit, false);
    let mut wb = open(&input);
    let writes = [(at("A1"), CellWrite::String(" a ")), (at("B1"), CellWrite::String("A"))];
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 2);
    let mut wb = open(&input);
    let writes = [(at("A1"), CellWrite::String("a")), (at("B1"), CellWrite::String("_x0041_"))];
    assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0);
    assert!(wb.to_bytes().unwrap() == baseline(&input));
}

// round 4 (M1): a constant `t="str"` (Excel's array result cell) compares as
// read, so a string-valued array region round-trips for free.
#[test]
fn a_constant_str_array_result_cell_round_trips_for_free_and_a_different_string_refuses() {
    let cells = concat!(
        "<row r='1'><c r='A1' t='str'><f t='array' ref='A1:A3'>{\"a\";\"b\";\"c\"}</f><v>a</v></c></row>",
        "<row r='2'><c r='A2' t='str'><v>b</v></c></row>",
        "<row r='3'><c r='A3' t='str'><v>c_x000D_</v></c></row>",
    );
    let input = sheet(cells);
    for (formulas, formula_mode) in [(FormulaRead::Omit, false), (FormulaRead::Text, true)] {
        assert_round_trip_is_free(&input, "A1:A3", formulas, formula_mode);
    }
    refused_write(&input, &[(at("A2"), CellWrite::String("z"))], "ArrayResultCell");
    refused_write(&input, &[(at("A3"), CellWrite::String("c"))], "ArrayResultCell");
}

// #509 round 5 (m1): a non-formula array result cell with a spelling Excel
// never writes (`t` with a space, a padded bool) compares as `read_range`
// reads it, so an unchanged round trip is free.
#[test]
fn oddly_spelled_array_result_cells_round_trip_for_free() {
    let cells = concat!(
        "<row r='1'><c r='A1'><f t='array' ref='A1:A6'>{1;2;3;4;5;6}</f><v>1</v></c></row>",
        "<row r='2'><c r='A2' t=' str'><v>b</v></c></row>",
        "<row r='3'><c r='A3' t='b'><v> 1</v></c></row>",
        "<row r='4'><c r='A4' t=' n'><v>4</v></c></row>",
        "<row r='5'><c r='A5' t=' b'><v>0</v></c></row>",
        "<row r='6'><c r='A6' t=' e'><v>#N/A</v></c></row>",
    );
    let input = sheet(cells);
    for (formulas, formula_mode) in [(FormulaRead::Omit, false), (FormulaRead::Text, true)] {
        let mut wb = open(&input);
        let opts = ReadOptions { formulas, ..ReadOptions::default() };
        let read = wb.read_range(S0, range("A1:A6"), &opts).unwrap();
        let writes = writes_of(&read, formula_mode);
        assert_eq!(wb.write_changed_cells(S0, &writes).unwrap(), 0, "{read:?}");
        assert!(wb.to_bytes().unwrap() == baseline(&input));
    }
    // a different value still refuses
    refused_write(&input, &[(at("A3"), CellWrite::Bool(false))], "ArrayResultCell");
}

// #526 (m1): the pre-drop reads the SpreadsheetML `<v>` like `read_range`, not
// a foreign-namespace `v` that comes first.
fn foreign_v_first_is_written(attrs: &str, foreign: &str, real: &str, write: CellWrite<'_>) {
    let cells = format!(
        "<row r='1'><c r='A1' {attrs}><x:v xmlns:x='urn:x'>{foreign}</x:v><v>{real}</v></c></row>"
    );
    let input = sheet(&cells);
    let mut wb = open(&input);
    assert_eq!(wb.write_changed_cells(S0, &[(at("A1"), write)]).unwrap(), 1);
    assert!(wb.to_bytes().unwrap() != baseline(&input));
}

#[test]
fn foreign_namespace_v_first_does_not_swallow_a_number_write() {
    foreign_v_first_is_written("", "1", "2", CellWrite::Number(1.0));
}

#[test]
fn foreign_namespace_v_first_does_not_swallow_a_bool_write() {
    foreign_v_first_is_written("t='b'", "1", "0", CellWrite::Bool(true));
}

#[test]
fn foreign_namespace_v_first_does_not_swallow_an_error_write() {
    foreign_v_first_is_written("t='e'", "#N/A", "#DIV/0!", CellWrite::Error("#N/A"));
}
