use ooxml_xlsx::{CellIndex, CellValue, CellWrite, Error, SheetRef, SheetState, Workbook};
use std::assert_matches;
use std::io::{Cursor, Write};

const RELS: &str = "xl/_rels/workbook.xml.rels";
const SHEET: &str = "xl/worksheets/sheet1.xml";
const EXACT: &str = "worksheets/sheet1.xml";
const CASE_ALIAS: &str = "worksheets/SHEET1.xml";
const PERCENT_ALIAS: &str = "worksheets/%73heet1.xml";
const CONTROL: &str = "worksheets/control.xml";

fn workbook(targets: &[(&str, &str, bool)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut sheets = String::new();
    let mut rels = String::new();
    for (index, (name, target, external)) in targets.iter().enumerate() {
        let id = index + 1;
        let mode = if *external {
            r#" TargetMode="External""#
        } else {
            ""
        };
        sheets.push_str(&format!(
            r#"<sheet name="{name}" sheetId="{id}" r:id="rId{id}"/>"#
        ));
        rels.push_str(&format!(r#"<Relationship Id="rId{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="{target}"{mode}/>"#));
    }
    let parts = [
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/control.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#.to_owned()),
        ("_rels/.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.to_owned()),
        ("xl/workbook.xml", format!(r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><bookViews><workbookView activeTab="0"/></bookViews><sheets>{sheets}</sheets></workbook>"#)),
        (RELS, format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#)),
        (SHEET, r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0" tabSelected="1"/></sheetViews><sheetData><row r="1"><c r="A1"><v>42</v></c></row></sheetData></worksheet>"#.to_owned()),
        ("xl/worksheets/control.xml", r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData/></worksheet>"#.to_owned()),
    ];
    for (name, xml) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn exact_and_equivalent_targets_allow_lossless_open_and_edit() {
    for target in [EXACT, CASE_ALIAS, PERCENT_ALIAS] {
        let input = workbook(&[("Data", target, false)]);
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        assert_eq!(wb.sheet_name(), "Data");
        assert_eq!(wb.worksheet_part(), SHEET);
        let read = wb
            .worksheet()
            .unwrap()
            .cell_a1("A1")
            .unwrap()
            .unwrap()
            .value()
            .unwrap();
        assert_eq!(read, CellValue::Number(42.0));
        assert_eq!(wb.to_bytes().unwrap(), input);
        let original_rels = wb.package().read_part(RELS).unwrap();
        let at = CellIndex::parse("A1").unwrap();
        wb.write_cells(SheetRef::Name("Data"), &[(at, CellWrite::Number(43.0))])
            .unwrap();

        let mut reopened = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
        assert_eq!(reopened.package().read_part(RELS).unwrap(), original_rels);
        let edited = reopened
            .worksheet_by_name("Data")
            .unwrap()
            .cell_a1("A1")
            .unwrap()
            .unwrap()
            .value()
            .unwrap();
        assert_eq!(edited, CellValue::Number(43.0));
    }
}

#[test]
fn equivalent_target_survives_structure_edits_and_cleans_up_on_delete() {
    let input = workbook(&[("Data", CASE_ALIAS, false), ("Control", CONTROL, false)]);
    let mut wb = Workbook::from_bytes(input).unwrap();
    let original_rels = wb.package().read_part(RELS).unwrap();
    wb.move_sheet(0, 1).unwrap();
    assert_eq!(wb.sheet_names().collect::<Vec<_>>(), ["Control", "Data"]);
    wb.set_sheet_state("Data", SheetState::Hidden).unwrap();
    assert_eq!(wb.sheet_state("Data").unwrap(), SheetState::Hidden);
    let mut wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    assert_eq!(wb.sheet_name(), "Control");
    assert_eq!(wb.package().read_part(RELS).unwrap(), original_rels);

    wb.delete_sheet("Data").unwrap();
    let reopened = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    assert!(!reopened.package().contains(SHEET));
    assert!(
        reopened
            .package()
            .relationships("xl/workbook.xml")
            .unwrap()
            .by_id("rId1")
            .is_none()
    );
    assert_eq!(reopened.sheet_names().collect::<Vec<_>>(), ["Control"]);
}

#[test]
fn missing_external_and_colliding_aliases_stay_unavailable() {
    for (target, external, second) in [
        ("worksheets/missing.xml", false, CONTROL),
        (CASE_ALIAS, true, CONTROL),
        (CASE_ALIAS, false, EXACT),
        (CASE_ALIAS, false, PERCENT_ALIAS),
    ] {
        let input = workbook(&[
            ("Data", target, external),
            ("Second", second, false),
            ("Control", CONTROL, false),
        ]);
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        assert_matches!(wb.worksheet_by_name("Data"), Err(Error::NotAWorksheet(_)));
        let at = CellIndex::parse("A1").unwrap();
        assert_matches!(
            wb.write_cells(SheetRef::Name("Data"), &[(at, CellWrite::Number(43.0))]),
            Err(Error::NotAWorksheet(_))
        );
        if second == EXACT {
            assert!(wb.worksheet_by_name("Second").is_ok());
            assert_matches!(
                wb.delete_sheet("Second"),
                Err(Error::Core(ooxml_core::Error::RegistryRefused {
                    reason: ooxml_core::RegistryRefusal::Remove(
                        ooxml_core::RemoveRefusal::StillReferenced { source, id },
                    ),
                    ..
                })) if source == "xl/workbook.xml" && id == "rId1"
            );
        } else if second == PERCENT_ALIAS {
            assert_matches!(wb.worksheet_by_name("Second"), Err(Error::NotAWorksheet(_)));
        }
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
}

#[test]
fn existing_exact_double_registration_still_reads() {
    let input = workbook(&[("Data", EXACT, false), ("Second", EXACT, false)]);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    assert!(wb.worksheet_by_name("Data").is_ok());
    assert!(wb.worksheet_by_name("Second").is_ok());
    assert_eq!(wb.to_bytes().unwrap(), input);
}
