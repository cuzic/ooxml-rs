//! ADR-0018 L54: grid edits on XML-mapped cells.

mod common;

use common::{assert_l1_except, p1, text};
use ooxml_core::{Package, PartNameRequest, Target};
use ooxml_xlsx::{Error, Workbook};

const DATA: &str = "xl/worksheets/sheet1.xml";
const OTHER: &str = "xl/worksheets/sheet2.xml";
const MAPPING: &str = "xl/tables/tableSingleCells1.xml";
const CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.tableSingleCells+xml";
const REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableSingleCells";

fn mapped_book(reference: &str, shared: bool, wrapped: bool) -> Vec<u8> {
    let mut pkg = Package::from_bytes(p1::book(
        &[
            (
                "Data",
                "<row r='3'><c r='B3'><v>7</v></c></row><row r='5'><c r='D5'><v>8</v></c></row>",
            ),
            ("Other", "<row r='3'><c r='B3'><v>12</v></c></row>"),
        ],
        "",
        "",
    ))
    .unwrap();
    let entry = format!(
        r#"<singleXmlCell id='1' r="{reference}" connectionId='0'><xmlCellPr id='1' uniqueName='Field'><xmlPr mapId='1' xpath='/Data/Field' xmlDataType='double'/></xmlCellPr></singleXmlCell>"#
    );
    let entry = if wrapped {
        format!("<unknown>{entry}</unknown>")
    } else {
        entry
    };
    let xml = format!(
        r#"<singleXmlCells xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{entry}<singleXmlCell id='2' r="A1" connectionId='0'><xmlCellPr id='2' uniqueName='Header'><xmlPr mapId='1' xpath='/Data/Header' xmlDataType='string'/></xmlCellPr></singleXmlCell></singleXmlCells>"#
    );
    pkg.add_part(PartNameRequest::Exact(MAPPING.into()), CT, xml.into_bytes())
        .unwrap();
    pkg.add_relationship(Some(DATA), REL, Target::Part(MAPPING.into()))
        .unwrap();
    if shared {
        pkg.add_relationship(Some(OTHER), REL, Target::Part(MAPPING.into()))
            .unwrap();
        let rels = "xl/worksheets/_rels/sheet2.xml.rels";
        let xml = String::from_utf8(pkg.read_part(rels).unwrap()).unwrap();
        let alias = xml.replace(
            "../tables/tableSingleCells1.xml",
            "../TABLES/tableSingleCells1.xml",
        );
        assert_ne!(alias, xml);
        pkg.set_part(rels, alias.into_bytes()).unwrap();
    }
    pkg.to_bytes().unwrap()
}

#[test]
fn mapped_cell_moves_in_both_axes_without_changing_its_map_and_relationships() {
    let before = mapped_book("$B$3", false, false);
    let original = text(&before, MAPPING);
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    let mut sheet = wb.worksheet_mut("Data").unwrap();
    let first = sheet.insert_rows(2, 2).unwrap();
    assert_eq!(
        first
            .rewritten
            .iter()
            .filter(|item| item.part == MAPPING)
            .map(|item| (item.before.as_str(), item.after.as_str()))
            .collect::<Vec<_>>(),
        [("$B$3", "$B$5")]
    );
    sheet.insert_cols(1, 1).unwrap();
    let after = wb.to_bytes().unwrap();
    assert_l1_except(&before, &after, &[DATA, MAPPING]);
    assert_eq!(text(&after, MAPPING), original.replace("$B$3", "$C$5"));

    let mut wb = Workbook::from_bytes(after).unwrap();
    let mut sheet = wb.worksheet_mut("Data").unwrap();
    sheet.delete_rows(2, 2).unwrap();
    sheet.delete_cols(1, 1).unwrap();
    assert_eq!(text(&wb.to_bytes().unwrap(), MAPPING), original);
}

#[test]
fn an_unrelated_sheet_and_a_later_edit_keep_the_mapping_bytes() {
    let before = mapped_book("B3", false, false);
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    wb.worksheet_mut("Other")
        .unwrap()
        .insert_rows(0, 1)
        .unwrap();
    wb.worksheet_mut("Data").unwrap().delete_cols(2, 1).unwrap();
    let after = wb.to_bytes().unwrap();
    assert_l1_except(&before, &after, &[DATA, OTHER]);
}

#[test]
fn removing_a_mapped_cell_or_shifting_it_off_sheet_refuses_atomically() {
    let before = mapped_book("B3", false, false);
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    let mut sheet = wb.worksheet_mut("Data").unwrap();
    std::assert_matches!(sheet.delete_rows(2, 1), Err(Error::ReferenceDeleted { part, location }) if part == MAPPING && location == "singleXmlCell@r");
    std::assert_matches!(sheet.delete_cols(1, 1), Err(Error::ReferenceDeleted { part, .. }) if part == MAPPING);
    assert_eq!(wb.to_bytes().unwrap(), before);

    let before = mapped_book("XFD3", false, false);
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    std::assert_matches!(
        wb.worksheet_mut("Data").unwrap().insert_cols(1, 1),
        Err(Error::ShiftOffSheet { .. })
    );
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn shared_or_unregistered_mappings_still_refuse_a_move_atomically() {
    for (shared, wrapped) in [(true, false), (false, true)] {
        let before = mapped_book("B3", shared, wrapped);
        let mut wb = Workbook::from_bytes(before.clone()).unwrap();
        std::assert_matches!(wb.worksheet_mut("Data").unwrap().insert_rows(1, 1),
            Err(Error::StructureBlocked { part, .. }) if part == MAPPING);
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
}
