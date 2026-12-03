//! ADR-0023 U3: extents derived from stored worksheet content.

mod common;

use common::{p1, text};
use ooxml_xlsx::{CellRange, Error, SheetRef, UsedRange, Workbook};

const SHEET: &str = "xl/worksheets/sheet1.xml";

fn book(rows: &str, dimension: &str, after_data: &str) -> Vec<u8> {
    let bytes = p1::book(&[("Data", rows)], "", "");
    let sheet = text(&bytes, SHEET)
        .replace(
            "<sheetData>",
            &format!(r#"<dimension ref="{dimension}"/><sheetData>"#),
        )
        .replace("</sheetData>", &format!("</sheetData>{after_data}"));
    p1::with_part(&bytes, SHEET, &sheet)
}

fn range(a1: &str) -> Option<CellRange> {
    Some(CellRange::parse(a1).unwrap())
}

#[test]
fn values_and_stored_ranges_ignore_the_declared_dimension() {
    for dimension in ["A1", "A1:Z100", "A1:B3"] {
        let mut wb = Workbook::from_bytes(book(
            "<row r='2'/><row r='4'><c r='B4' s='3'/><c r='D4' t='inlineStr'><is><t/></is></c></row><row r='7'><c r='F7' t='str'><v/></c></row><row r='9'><c r='E9'><f>7</f></c></row><row r='12'/>",
            dimension,
            "",
        ))
        .unwrap();
        let before = wb.to_bytes().unwrap();
        let sheet = wb.worksheet().unwrap();
        assert_eq!(sheet.used_range(UsedRange::Values).unwrap(), range("D4:F9"));
        assert_eq!(
            sheet.used_range(UsedRange::Stored).unwrap(),
            range("B2:F12")
        );
        assert_eq!(sheet.stored_extent().unwrap(), range("B2:F12"));
        assert_eq!(
            sheet.first_free_row(None, UsedRange::Values).unwrap(),
            Some(9)
        );
        assert_eq!(
            sheet.first_free_row(None, UsedRange::Stored).unwrap(),
            Some(12)
        );
        assert_eq!(
            sheet.first_free_row(Some(1), UsedRange::Values).unwrap(),
            Some(0)
        );
        assert_eq!(
            sheet.first_free_row(Some(1), UsedRange::Stored).unwrap(),
            Some(4)
        );
        assert_eq!(wb.to_bytes().unwrap(), before);
    }

    let bytes = book("<row r='5'/><row r='10'/>", "A1:Z100", "");
    let mut wb = Workbook::from_bytes(bytes).unwrap();
    let sheet = wb.worksheet().unwrap();
    for mode in [UsedRange::Values, UsedRange::Stored] {
        assert_eq!(sheet.used_range(mode).unwrap(), None);
        assert_eq!(sheet.first_free_row(None, mode).unwrap(), Some(0));
    }
}

#[test]
fn merge_anchors_and_column_gaps_determine_the_append_row() {
    let mut wb = Workbook::from_bytes(book(
        "<row r='3'><c r='D3'><v>4</v></c></row><row r='10'><c r='B10'><v>8</v></c></row><row r='13'><c r='D13' s='3'/></row>",
        "A1",
        "<mergeCells count='2'><mergeCell ref='D3:E8'/><mergeCell ref='D13:E21'/></mergeCells>",
    ))
    .unwrap();
    let before = wb.to_bytes().unwrap();
    let sheet = wb.worksheet().unwrap();
    assert_eq!(
        sheet.used_range(UsedRange::Values).unwrap(),
        range("B3:E10")
    );
    assert_eq!(
        sheet.used_range(UsedRange::Stored).unwrap(),
        range("B3:D13")
    );
    for mode in [UsedRange::Values, UsedRange::Stored] {
        assert_eq!(sheet.first_free_row(Some(4), mode).unwrap(), Some(8));
        assert_eq!(sheet.first_free_row(Some(1), mode).unwrap(), Some(10));
        assert_eq!(sheet.first_free_row(Some(0), mode).unwrap(), Some(0));
    }
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn final_row_is_full_and_invalid_column_is_rejected() {
    let mut wb = Workbook::from_bytes(book(
        "<row r='1048576'><c r='XFD1048576'><v>1</v></c></row>",
        "A1",
        "",
    ))
    .unwrap();
    let before = wb.to_bytes().unwrap();
    let sheet = wb.worksheet().unwrap();
    for mode in [UsedRange::Values, UsedRange::Stored] {
        assert_eq!(sheet.first_free_row(None, mode).unwrap(), None);
        assert_eq!(sheet.first_free_row(Some(16_383), mode).unwrap(), None);
        assert_eq!(sheet.first_free_row(Some(0), mode).unwrap(), Some(0));
        std::assert_matches!(
            sheet.first_free_row(Some(16_384), mode),
            Err(Error::OutOfRange { .. })
        );
    }
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn shared_empty_strings_count_and_undecodable_values_refuse() {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().write_string(4, 2, "").unwrap();
    let bytes = wb.to_bytes().unwrap();
    let mut reopened = Workbook::from_bytes(bytes.clone()).unwrap();
    assert_eq!(
        reopened
            .worksheet()
            .unwrap()
            .used_range(UsedRange::Values)
            .unwrap(),
        range("C5")
    );
    assert_eq!(reopened.to_bytes().unwrap(), bytes);

    for cell in [
        "<c r='C3'><v>bad</v></c>",
        "<c r='C3' t='s'><v>99</v></c>",
        "<c r='C3' t='b'><v>maybe</v></c>",
        "<c r='C3'><f>1+2</f><v>bad</v></c>",
    ] {
        let mut wb =
            Workbook::from_bytes(book(&format!("<row r='3'>{cell}</row>"), "A1", "")).unwrap();
        let before = wb.to_bytes().unwrap();
        let sheet = wb.worksheet().unwrap();
        std::assert_matches!(
            sheet.used_range(UsedRange::Values),
            Err(Error::InvalidValue { cell, .. }) if cell == "C3"
        );
        std::assert_matches!(
            sheet.first_free_row(Some(2), UsedRange::Values),
            Err(Error::InvalidValue { cell, .. }) if cell == "C3"
        );
        assert_eq!(sheet.used_range(UsedRange::Stored).unwrap(), range("C3"));
        assert_eq!(
            sheet.first_free_row(Some(2), UsedRange::Stored).unwrap(),
            Some(3)
        );
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
}

#[test]
fn shared_string_index_is_checked_against_table_length() {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().write_string(4, 2, "value").unwrap();
    let bytes = wb.to_bytes().unwrap();
    let sheet = text(&bytes, SHEET).replace("<v>0</v>", "<v>1</v>");
    let bytes = p1::with_part(&bytes, SHEET, &sheet);
    let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
    let sheet = wb.worksheet().unwrap();
    std::assert_matches!(
        sheet.used_range(UsedRange::Values),
        Err(Error::InvalidValue { cell, .. }) if cell == "C5"
    );
    assert_eq!(sheet.used_range(UsedRange::Stored).unwrap(), range("C5"));
    assert_eq!(wb.to_bytes().unwrap(), bytes);
}

#[test]
#[ignore = "release measurement for ADR-0023 U3"]
fn measure_one_million_cells() {
    use std::fmt::Write as _;
    use std::time::Instant;

    let mut rows = String::new();
    for row in 1..=10_000 {
        write!(rows, "<row r='{row}'>").unwrap();
        for col in 0..100 {
            let column = ooxml_xlsx::CellIndex::column_name(col);
            write!(rows, "<c r='{column}{row}'><v>7</v></c>").unwrap();
        }
        rows.push_str("</row>");
    }
    let mut wb = Workbook::from_bytes(book(&rows, "A1", "")).unwrap();
    let sheet = wb.worksheet().unwrap();
    for mode in [UsedRange::Values, UsedRange::Stored] {
        let start = Instant::now();
        let actual = sheet.used_range(mode).unwrap();
        eprintln!("{mode:?}: {:?}", start.elapsed());
        assert_eq!(actual, range("A1:CV10000"));
    }
}

#[test]
fn extent_reads_preserve_fixture_bytes() {
    for name in common::all_zip_fixtures() {
        let bytes = common::read(&name);
        let mut workbook = match Workbook::from_bytes(bytes.clone()) {
            Ok(workbook) => workbook,
            Err(Error::Core(ooxml_core::Error::StrictNotSupported(_))) => continue,
            Err(err) => panic!("{name}: {err}"),
        };
        // Compare with the ordinary no-edit save, which may reserialize ZIP
        // metadata even when every original package entry is preserved.
        let before = workbook.to_bytes().unwrap();
        for index in 0..workbook.sheet_names().count() {
            let Ok(sheet) = workbook.worksheet_by_index(index) else {
                continue;
            };
            for mode in [UsedRange::Values, UsedRange::Stored] {
                let _ = sheet.used_range(mode);
                let _ = sheet.first_free_row(None, mode);
                let _ = sheet.first_free_row(Some(0), mode);
            }
        }
        let after = workbook.to_bytes().unwrap();
        assert!(after == before, "{name}: extent reads changed bytes");
        common::assert_l1_except(&bytes, &after, &[]);
    }
}

#[test]
fn extent_reads_keep_working_on_the_same_handle_after_a_grid_edit() {
    let bytes = p1::book(
        &[
            ("First", ""),
            ("Data", "<row r='3'><c r='D3'><v>4</v></c></row>"),
        ],
        "",
        "",
    );
    let mut workbook = Workbook::from_bytes(bytes).unwrap();
    let mut sheet = workbook.worksheet_mut("Data").unwrap();
    sheet.merge("D3:E8").unwrap();
    sheet.insert_rows(1, 1).unwrap();
    assert_eq!(sheet.used_range(UsedRange::Values).unwrap(), range("D4:E9"));
    assert_eq!(sheet.used_range(UsedRange::Stored).unwrap(), range("D4"));
    assert_eq!(
        sheet.first_free_row(Some(4), UsedRange::Values).unwrap(),
        Some(9)
    );
}

#[test]
fn workbook_extent_resolves_the_requested_worksheet() {
    let bytes = p1::book(
        &[
            ("First", ""),
            (
                "Data",
                "<row r='3'><c r='B3'><v>4</v></c></row><row r='9'><c r='D9' s='3'/></row>",
            ),
        ],
        "",
        "",
    );
    let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
    for sheet in [SheetRef::Name("dAtA"), SheetRef::Index(1)] {
        for (mode, expected, next) in [
            (UsedRange::Values, "B3", 3),
            (UsedRange::Stored, "B3:D9", 9),
        ] {
            assert_eq!(wb.used_range(sheet, mode).unwrap(), range(expected));
            assert_eq!(wb.first_free_row(sheet, None, mode).unwrap(), Some(next));
            assert_eq!(wb.first_free_row(sheet, Some(1), mode).unwrap(), Some(3));
        }
    }
    assert_eq!(wb.to_bytes().unwrap(), bytes);
}

#[test]
fn workbook_extent_rejects_missing_and_nonworksheet_references_without_edits() {
    let bytes = p1::book(&[("Data", ""), ("Chart", "")], "", "");
    let rels_part = "xl/_rels/workbook.xml.rels";
    let rels = text(&bytes, rels_part).replace(
        r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet""#,
        r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet""#,
    );
    let bytes = p1::with_part(&bytes, rels_part, &rels);
    let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
    for sheet in [SheetRef::Name("Missing"), SheetRef::Index(2)] {
        std::assert_matches!(
            wb.used_range(sheet, UsedRange::Values),
            Err(Error::NoSuchSheet(_))
        );
        assert_eq!(wb.to_bytes().unwrap(), bytes);
        std::assert_matches!(
            wb.first_free_row(sheet, None, UsedRange::Stored),
            Err(Error::NoSuchSheet(_))
        );
        assert_eq!(wb.to_bytes().unwrap(), bytes);
    }
    for sheet in [SheetRef::Name("Chart"), SheetRef::Index(1)] {
        std::assert_matches!(
            wb.used_range(sheet, UsedRange::Values),
            Err(Error::NotAWorksheet(name)) if name == "Chart"
        );
        assert_eq!(wb.to_bytes().unwrap(), bytes);
        std::assert_matches!(
            wb.first_free_row(sheet, Some(0), UsedRange::Stored),
            Err(Error::NotAWorksheet(name)) if name == "Chart"
        );
        assert_eq!(wb.to_bytes().unwrap(), bytes);
    }
}

#[test]
fn stored_append_row_counts_content_merges_only_with_a_column() {
    for (merge, next) in [("A2:C9", Some(9)), ("A2:B1048576", None)] {
        let bytes = book(
            "<row r='2'><c r='A2' t='str'><v/></c></row>",
            "A1",
            &format!("<mergeCells count='1'><mergeCell ref='{merge}'/></mergeCells>"),
        );
        let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
        let sheet = wb.worksheet().unwrap();
        assert_eq!(
            sheet.first_free_row(None, UsedRange::Stored).unwrap(),
            Some(2)
        );
        assert_eq!(
            sheet.first_free_row(Some(0), UsedRange::Stored).unwrap(),
            next
        );
        assert_eq!(wb.to_bytes().unwrap(), bytes);
    }
}

#[test]
fn stored_append_row_checks_invalid_merge_anchors_only_with_a_column() {
    let bytes = book(
        "<row r='2'><c r='A2'><v>bad</v></c></row>",
        "A1",
        "<mergeCells count='1'><mergeCell ref='A2:C9'/></mergeCells>",
    );
    let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
    let sheet = wb.worksheet().unwrap();
    assert_eq!(sheet.used_range(UsedRange::Stored).unwrap(), range("A2"));
    assert_eq!(
        sheet.first_free_row(None, UsedRange::Stored).unwrap(),
        Some(2)
    );
    std::assert_matches!(
        sheet.first_free_row(Some(1), UsedRange::Stored),
        Err(Error::InvalidValue { cell, .. }) if cell == "A2"
    );
    assert_eq!(wb.to_bytes().unwrap(), bytes);
}
