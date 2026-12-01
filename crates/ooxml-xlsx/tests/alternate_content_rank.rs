//! ADR-0020 U2: rank worksheet and workbook markup without rewriting it.

mod common;

use common::{a1, assert_l1_except, calamine_cells, part, read};
use ooxml_core::Package;
use ooxml_xlsx::{Error, Note, Workbook};

const WORKBOOK: &str = "xl/workbook.xml";
const SHEET: &str = "xl/worksheets/sheet1.xml";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const SML: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const ABS_PATH: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/ac";

fn with_part(input: Vec<u8>, name: &str, xml: String) -> Vec<u8> {
    let mut pkg = Package::from_bytes(input).unwrap();
    pkg.set_part(name, xml.into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

fn workbook_with_branch(child: &str, before: &str) -> Vec<u8> {
    let input = read("minimal");
    let xml = String::from_utf8(part(&input, WORKBOOK)).unwrap();
    assert!(!xml.contains("<definedNames"));
    assert!(!xml.contains("<calcPr"));
    assert!(xml.contains(before));
    let branch = format!(
        r#"<mc:AlternateContent xmlns:mc="{MC}"><mc:Choice xmlns:x15ac="{ABS_PATH}" Requires="x15ac">{child}</mc:Choice></mc:AlternateContent>"#
    );
    with_part(
        input,
        WORKBOOK,
        xml.replacen(before, &format!("{branch}{before}"), 1),
    )
}

#[test]
fn autofilter_creates_defined_names_next_to_absolute_path() {
    let input = workbook_with_branch(r#"<x15ac:absPath url="file:///templates"/>"#, "<sheets>");
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    book.worksheet().unwrap().set_autofilter("A1:B2").unwrap();
    let output = book.to_bytes().unwrap();
    assert_l1_except(&input, &output, &[WORKBOOK, SHEET]);
    let xml = String::from_utf8(part(&output, WORKBOOK)).unwrap();
    let start = xml.find("<definedNames>").unwrap();
    let end = xml.find("</definedNames>").unwrap() + "</definedNames>".len();
    assert!(xml.find("</mc:AlternateContent>").unwrap() < start);
    assert_eq!(
        format!("{}{}", &xml[..start], &xml[end..]).as_bytes(),
        part(&input, WORKBOOK)
    );
    let names = calamine_cells(&output);
    assert_eq!(names, calamine_cells(&input));
    let reopened = Workbook::from_bytes(output.clone()).unwrap();
    assert_eq!(reopened.to_bytes().unwrap(), output);
    assert!(xml[start..end].contains("_xlnm._FilterDatabase"));
}

#[test]
fn recalculation_inserts_calc_pr_next_to_absolute_path() {
    let input = workbook_with_branch(r#"<x15ac:absPath url="file:///templates"/>"#, "<sheets>");
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    book.set_full_calc_on_load(true).unwrap();
    let output = book.to_bytes().unwrap();
    assert_l1_except(&input, &output, &[WORKBOOK]);
    let xml = String::from_utf8(part(&output, WORKBOOK)).unwrap();
    assert!(xml.contains(r#"<calcPr fullCalcOnLoad="1"/>"#), "{xml}");
    assert_eq!(
        xml.replace(r#"<calcPr fullCalcOnLoad="1"/>"#, "")
            .as_bytes(),
        part(&input, WORKBOOK)
    );
    assert_eq!(calamine_cells(&output), calamine_cells(&input));
    let reopened = Workbook::from_bytes(output.clone()).unwrap();
    assert!(reopened.full_calc_on_load());
    assert_eq!(reopened.to_bytes().unwrap(), output);
}

#[test]
fn wrapped_singletons_refuse_without_changes() {
    let input = workbook_with_branch("<definedNames/>", "</workbook>");
    let mut book = Workbook::from_bytes(input).unwrap();
    let before = book.to_bytes().unwrap();
    let result = book.worksheet().unwrap().set_autofilter("A1:B2");
    std::assert_matches!(
        result,
        Err(Error::Core(ooxml_core::Error::AlreadyPresent(_)))
    );
    assert_eq!(book.to_bytes().unwrap(), before);

    let input = workbook_with_branch("<calcPr/>", "</workbook>");
    let mut book = Workbook::from_bytes(input).unwrap();
    let before = book.to_bytes().unwrap();
    let result = book.set_full_calc_on_load(true);
    std::assert_matches!(
        result,
        Err(Error::Core(ooxml_core::Error::AlreadyPresent(_)))
    );
    assert_eq!(book.to_bytes().unwrap(), before);
}

#[test]
fn cannot_clear_a_recalculation_flag_in_a_branch() {
    let input = workbook_with_branch(r#"<calcPr fullCalcOnLoad="1"/>"#, "</workbook>");
    let mut book = Workbook::from_bytes(input).unwrap();
    let before = book.to_bytes().unwrap();
    let result = book.set_full_calc_on_load(false);
    std::assert_matches!(
        result,
        Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_)))
    );
    assert_eq!(book.to_bytes().unwrap(), before);
}

#[test]
fn autofilter_refuses_when_a_direct_defined_names_has_a_wrapped_peer() {
    let input = workbook_with_branch("<definedNames/>", "</workbook>");
    let xml = String::from_utf8(part(&input, WORKBOOK)).unwrap();
    let xml = xml.replace(
        "<mc:AlternateContent",
        "<definedNames/><mc:AlternateContent",
    );
    let input = with_part(input, WORKBOOK, xml);
    let mut book = Workbook::from_bytes(input).unwrap();
    let before = book.to_bytes().unwrap();
    let result = book.worksheet().unwrap().set_autofilter("A1:B2");
    std::assert_matches!(
        result,
        Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_)))
    );
    assert_eq!(book.to_bytes().unwrap(), before);
}

#[test]
fn adds_note_to_macro_fixture_with_wrapped_controls() {
    // Report already has a legacy drawing. Adding the note must preserve
    // the worksheet, including its wrapped controls.
    let input = read("poi/62629_target.xlsm");
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let at = a1("Z100");
    let mut sheet = book.worksheet_by_name("Report").unwrap();
    let sheet_part = sheet.part_name().to_owned();
    let original_sheet = part(&input, &sheet_part);
    assert!(String::from_utf8_lossy(&original_sheet).contains("<controls>"));
    sheet
        .add_note(at, Note::new("Keep the wrapped controls"))
        .unwrap();

    let output = book.to_bytes().unwrap();
    assert_eq!(part(&output, &sheet_part), original_sheet);
    assert_eq!(
        part(&output, "xl/vbaProject.bin"),
        part(&input, "xl/vbaProject.bin")
    );
    let mut reopened = Workbook::from_bytes(output.clone()).unwrap();
    assert_eq!(
        reopened
            .worksheet_by_name("Report")
            .unwrap()
            .note_text(at)
            .unwrap()
            .as_deref(),
        Some("Keep the wrapped controls")
    );
    assert_eq!(reopened.to_bytes().unwrap(), output);
}

#[test]
fn inserts_legacy_drawing_before_wrapped_controls() {
    let xml = format!(
        r#"<worksheet xmlns="{SML}" xmlns:mc="{MC}" xmlns:x14="urn:test:x14"><sheetData/><mc:AlternateContent><mc:Choice Requires="x14"><controls/></mc:Choice></mc:AlternateContent></worksheet>"#
    );
    let input = with_part(read("minimal"), SHEET, xml.clone());
    let mut book = Workbook::from_bytes(input).unwrap();
    let at = a1("A1");
    book.worksheet()
        .unwrap()
        .add_note(at, Note::new("Next to controls"))
        .unwrap();

    let output = book.to_bytes().unwrap();
    let edited = String::from_utf8(part(&output, SHEET)).unwrap();
    let start = edited.find("<legacyDrawing").unwrap();
    let end = start + edited[start..].find("/>").unwrap() + 2;
    assert!(
        end <= edited.find("<mc:AlternateContent>").unwrap(),
        "{edited}"
    );
    assert_eq!(format!("{}{}", &edited[..start], &edited[end..]), xml);
    let mut reopened = Workbook::from_bytes(output.clone()).unwrap();
    assert_eq!(
        reopened
            .worksheet()
            .unwrap()
            .note_text(at)
            .unwrap()
            .as_deref(),
        Some("Next to controls")
    );
    assert_eq!(reopened.to_bytes().unwrap(), output);
}

#[test]
fn inserts_sheet_data_before_wrapped_controls() {
    let xml = format!(
        r#"<worksheet xmlns="{SML}" xmlns:mc="{MC}" xmlns:x14="urn:test:x14"><mc:AlternateContent><mc:Choice Requires="x14"><controls/></mc:Choice></mc:AlternateContent></worksheet>"#
    );
    let input = with_part(read("minimal"), SHEET, xml.clone());
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    book.worksheet()
        .unwrap()
        .cell_mut(0, 0)
        .unwrap()
        .set_number(42.0)
        .unwrap();

    let output = book.to_bytes().unwrap();
    assert_l1_except(&input, &output, &[SHEET]);
    let edited = String::from_utf8(part(&output, SHEET)).unwrap();
    let inserted = r#"<sheetData><row r="1"><c r="A1"><v>42</v></c></row></sheetData>"#;
    let start = edited.find(inserted).unwrap();
    assert!(start < edited.find("<mc:AlternateContent>").unwrap());
    assert_eq!(edited.replacen(inserted, "", 1), xml);
    assert_eq!(
        calamine_cells(&output)["Sheet1"].get(&(0, 0)),
        Some(&calamine::Data::Float(42.0))
    );
    assert_eq!(
        Workbook::from_bytes(output.clone())
            .unwrap()
            .to_bytes()
            .unwrap(),
        output
    );
}

fn workbook_with_conflicting_calc_properties() -> Vec<u8> {
    let input = workbook_with_branch(r#"<calcPr calcMode="manual"/>"#, "</workbook>");
    let xml = String::from_utf8(part(&input, WORKBOOK)).unwrap();
    let xml = xml.replace("<mc:AlternateContent", "<calcPr/><mc:AlternateContent");
    let input = with_part(input, WORKBOOK, xml);
    let sheet = format!(
        r#"<worksheet xmlns="{SML}"><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" t="str"><f>CELL("address",A1)</f><v>$A$1</v></c></row></sheetData></worksheet>"#
    );
    with_part(input, SHEET, sheet)
}

fn assert_conflicting_calculation_refused(
    edit: impl FnOnce(&mut Workbook) -> ooxml_xlsx::Result<()>,
) {
    let input = workbook_with_conflicting_calc_properties();
    let mut workbook = Workbook::from_bytes(input).unwrap();
    let before = workbook.to_bytes().unwrap();
    std::assert_matches!(
        edit(&mut workbook),
        Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_)))
    );
    assert_eq!(workbook.to_bytes().unwrap(), before);
}

#[test]
fn implicit_recalculation_refuses_direct_and_wrapped_calc_properties() {
    use ooxml_xlsx::{CellRange, Table};

    assert_conflicting_calculation_refused(|book| {
        book.worksheet()?.cell_mut(0, 0)?.set_number(2.0)
    });
    assert_conflicting_calculation_refused(|book| {
        book.worksheet()?.cell_mut(0, 0)?.set_formula("1+2")
    });
    assert_conflicting_calculation_refused(|book| {
        book.worksheet()?
            .add_table(Table::new(CellRange::parse("D1:D2")?).name("Sales"))
            .map(drop)
    });
}

#[test]
fn row_insertion_refuses_direct_and_wrapped_calc_properties() {
    assert_conflicting_calculation_refused(|book| book.worksheet()?.insert_rows(0, 1).map(drop));
}

#[test]
fn sheet_rename_refuses_direct_and_wrapped_calc_properties() {
    assert_conflicting_calculation_refused(|book| book.rename_sheet("Sheet1", "Report").map(drop));
}
