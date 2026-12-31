//! ADR-0018 §3.6.5: grid edits on pivot cache source ranges.

mod common;

use common::{assert_l1_except, p1, part, text};
use ooxml_core::{Package, PartNameRequest, Target};
use ooxml_xlsx::{Error, Workbook};

const SOURCE: &str = "xl/worksheets/sheet1.xml";
const CACHE: &str = "xl/pivotCache/pivotCacheDefinition1.xml";
const RECORDS: &str = "xl/pivotCache/pivotCacheRecords1.xml";
const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const PIVOT_SAMPLE: &[u8] =
    include_bytes!("../../../reference/fixtures/xlsx/poi/ExcelPivotTableSample.xlsx");

fn book(reference: &str, attributes: &str) -> Vec<u8> {
    let mut pkg = Package::from_bytes(p1::book(
        &[
            (
                "Data",
                "<row r='3'><c r='B3'><v>10</v></c></row><row r='5'><c r='D5'><v>20</v></c></row>",
            ),
            ("Pivot", ""),
        ],
        "",
        "",
    ))
    .unwrap();
    let cache = text(PIVOT_SAMPLE, CACHE).replace(
        r#"<worksheetSource ref="A1:C4" sheet="Tabelle1"/>"#,
        &format!("<worksheetSource ref='{reference}' sheet='dAtA'{attributes}/>"),
    );
    for (name, kind, bytes) in [
        (CACHE, "pivotCacheDefinition", cache.into_bytes()),
        (RECORDS, "pivotCacheRecords", part(PIVOT_SAMPLE, RECORDS)),
    ] {
        pkg.add_part(
            PartNameRequest::Exact(name.into()),
            &format!("application/vnd.openxmlformats-officedocument.spreadsheetml.{kind}+xml"),
            bytes,
        )
        .unwrap();
    }
    pkg.add_relationship(
        Some(CACHE),
        &format!("{RELS}pivotCacheRecords"),
        Target::Part(RECORDS.into()),
    )
    .unwrap();
    pkg.to_bytes().unwrap()
}

#[test]
fn cache_source_moves_in_each_axis_and_the_cache_records_stay_byte_identical() {
    let before = book("B3:D5", "");
    let cache = text(&before, CACHE);
    let mut book = Workbook::from_bytes(before.clone()).unwrap();

    let mut sheet = book.worksheet_mut("Data").unwrap();
    let rows = sheet.insert_rows(2, 2).unwrap();
    assert_eq!(
        rows.rewritten
            .iter()
            .filter(|item| item.part == CACHE)
            .map(|item| (item.before.as_str(), item.after.as_str()))
            .collect::<Vec<_>>(),
        [("B3:D5", "B5:D7")]
    );
    sheet.insert_cols(1, 1).unwrap();

    let moved = book.to_bytes().unwrap();
    assert_l1_except(&before, &moved, &[SOURCE, CACHE]);
    assert_eq!(
        text(&moved, CACHE),
        cache.replace("ref='B3:D5'", r#"ref="C5:E7""#)
    );

    let mut reopened = Workbook::from_bytes(moved).unwrap();
    let mut sheet = reopened.worksheet_mut("Data").unwrap();
    sheet.delete_rows(2, 2).unwrap();
    sheet.delete_cols(1, 1).unwrap();
    let restored = reopened.to_bytes().unwrap();
    assert_eq!(
        text(&restored, CACHE),
        cache.replace("ref='B3:D5'", r#"ref="B3:D5""#)
    );
    assert_l1_except(&before, &restored, &[SOURCE, CACHE]);
}

#[test]
fn resize_or_delete_cache_source_refuses_without_changing_bytes() {
    for (reference, op, at, count) in [
        ("B3:D5", "insert_rows", 3, 1),
        ("B3:D5", "delete_rows", 3, 1),
        // #867: the source's last row (index 4) is inside the source
        ("B3:D5", "insert_rows", 4, 1),
        ("B3:D5", "delete_rows", 4, 1),
        ("B3:D5", "delete_rows", 2, 3),
        ("B3:D5", "insert_cols", 2, 1),
        ("B3:D5", "delete_cols", 2, 1),
        ("B3:D5", "delete_cols", 1, 3),
        ("B1:D1048576", "insert_rows", 3, 1),
        ("B3:D1048576", "delete_rows", 0, 1),
        ("A3:XFD5", "delete_cols", 2, 1),
    ] {
        let before = book(reference, "");
        let mut book = Workbook::from_bytes(before.clone()).unwrap();
        let mut sheet = book.worksheet_mut("Data").unwrap();
        let result = match op {
            "insert_rows" => sheet.insert_rows(at, count),
            "delete_rows" => sheet.delete_rows(at, count),
            "insert_cols" => sheet.insert_cols(at, count),
            "delete_cols" => sheet.delete_cols(at, count),
            _ => unreachable!(),
        };
        std::assert_matches!(result, Err(Error::StructureBlocked { part, place }) if part == CACHE && place == "worksheetSource");
        assert_eq!(book.to_bytes().unwrap(), before, "{reference} {op}");
    }

    let before = book("B1048575:D1048576", "");
    let mut book = Workbook::from_bytes(before.clone()).unwrap();
    std::assert_matches!(
        book.worksheet_mut("Data").unwrap().insert_rows(0, 1),
        Err(Error::ShiftOffSheet { .. })
    );
    assert_eq!(book.to_bytes().unwrap(), before);
}

#[test]
fn unrelated_and_unresolved_cache_sources_keep_their_boundaries() {
    let before = book("B3:D5", "");
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    wb.worksheet_mut("Pivot")
        .unwrap()
        .insert_rows(0, 1)
        .unwrap();
    wb.worksheet_mut("Data").unwrap().insert_cols(5, 1).unwrap();
    assert_eq!(part(&wb.to_bytes().unwrap(), CACHE), part(&before, CACHE));

    for attributes in [" name='Table1'", " r:id='rId99'"] {
        let before = book("B3:D5", attributes);
        let mut wb = Workbook::from_bytes(before.clone()).unwrap();
        std::assert_matches!(
            wb.worksheet_mut("Data").unwrap().insert_rows(0, 1),
            Err(Error::StructureBlocked { part, .. }) if part == CACHE
        );
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
}

#[test]
fn pivot_table_on_the_edited_sheet_still_blocks_a_move() {
    let mut book = Workbook::from_bytes(PIVOT_SAMPLE.to_vec()).unwrap();
    let before = book.to_bytes().unwrap();
    std::assert_matches!(
        book.worksheet_mut("Tabelle2").unwrap().insert_rows(1, 1),
        Err(Error::StructureBlocked { part, place }) if part == "xl/pivotTables/pivotTable1.xml" && place == "location"
    );
    assert_eq!(book.to_bytes().unwrap(), before);
    book.worksheet_mut("Tabelle2")
        .unwrap()
        .insert_rows(8, 1)
        .unwrap();
    assert_eq!(part(&book.to_bytes().unwrap(), CACHE), part(&before, CACHE));
}

/// #867: one row past the source's last row (index 5), an insert or a delete leaves the source.
#[test]
fn an_edit_just_past_the_source_leaves_it_unchanged() {
    for delete in [false, true] {
        let before = book("B3:D5", "");
        let mut wb = Workbook::from_bytes(before.clone()).unwrap();
        let mut sheet = wb.worksheet_mut("Data").unwrap();
        if delete {
            sheet.delete_rows(5, 1).unwrap();
        } else {
            sheet.insert_rows(5, 1).unwrap();
        }
        assert_eq!(part(&wb.to_bytes().unwrap(), CACHE), part(&before, CACHE), "delete {delete}");
    }
}
