mod common;

use common::{
    p1::{book, synthetic, with_part},
    part, read,
};
use ooxml_xlsx::{
    CellIndex, CellValue, CellWrite, DateKind, ExcelDateTime, Format, SheetRef, Workbook,
};

fn at(address: &str) -> CellIndex {
    CellIndex::parse(address).unwrap()
}

fn refused(input: &[u8], sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)], kind: &str) {
    let mut workbook = Workbook::from_bytes(input.to_vec()).unwrap();
    let error = workbook.write_cells(sheet, writes).expect_err(kind);
    assert_eq!(error.kind(), kind, "{error:?}");
    if kind == "InvalidArgument" {
        let cell = writes.last().unwrap().0.to_string();
        assert_eq!(error.cell(), Some(cell.as_str()));
    }
    assert!(
        workbook.to_bytes().unwrap() == input,
        "{kind} changed the workbook"
    );
}

#[test]
fn workbook_batch_matches_worksheet_batch_on_the_selected_sheet() {
    let input = synthetic("o1_precise.xlsx");
    let mut workbook = Workbook::from_bytes(input.clone()).unwrap();
    let mut worksheet = Workbook::from_bytes(input).unwrap();
    let writes = [
        (at("A1"), CellWrite::Number(42.0)),
        (at("ZY999"), CellWrite::Duration(1.5)),
    ];
    workbook
        .write_cells(SheetRef::Name("sHeEt2"), &writes)
        .unwrap();
    worksheet
        .worksheet_by_index(1)
        .unwrap()
        .write_cells(&writes)
        .unwrap();
    assert!(workbook.to_bytes().unwrap() == worksheet.to_bytes().unwrap());
}

#[test]
fn workbook_resolves_exact_folded_and_nonworksheet_references() {
    let bytes = book(
        &[("Data", ""), ("DATA", ""), ("Chart", ""), ("Other", "")],
        "",
        "",
    );
    let rels = String::from_utf8(part(&bytes, "xl/_rels/workbook.xml.rels")).unwrap();
    let rels = rels.replace(
        r#"<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet""#,
        r#"<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet""#,
    );
    let input = with_part(&bytes, "xl/_rels/workbook.xml.rels", &rels);
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    for (sheet, name) in [
        (SheetRef::Name("Data"), "Data"),
        (SheetRef::Name("DATA"), "DATA"),
        (SheetRef::Name("oThEr"), "Other"),
        (SheetRef::Index(3), "Other"),
    ] {
        assert_eq!(book.worksheet_ref(sheet).unwrap().name(), name);
    }

    let writes = [(at("A1"), CellWrite::Number(1.0))];
    for sheet in [
        SheetRef::Name("Missing"),
        SheetRef::Name("data"),
        SheetRef::Index(4),
    ] {
        refused(&input, sheet, &writes, "NoSuchSheet");
    }
    for sheet in [SheetRef::Name("Chart"), SheetRef::Index(2)] {
        refused(&input, sheet, &writes, "NotAWorksheet");
    }
}

#[test]
fn date_serials_round_trip_in_each_date_system() {
    for (date1904, max) in [(false, 2_958_465.0), (true, 2_957_003.0)] {
        let mut workbook = Workbook::new().unwrap();
        workbook.set_date1904(date1904).unwrap();
        let input = workbook.to_bytes().unwrap();
        let mut workbook = Workbook::from_bytes(input.clone()).unwrap();
        let serials = [0.0, 1.0, 59.0, 61.0, max, 61.0 + 45_296.123 / 86_400.0];
        let writes: Vec<_> = serials
            .iter()
            .enumerate()
            .map(|(index, &serial)| {
                let value = ExcelDateTime::from_serial(serial, date1904).unwrap();
                let at = CellIndex::new(index as u32, 0).unwrap();
                (at, CellWrite::DateTime(value, DateKind::DateTime))
            })
            .collect();
        workbook.write_cells(SheetRef::Index(0), &writes).unwrap();

        let mut output = Workbook::from_bytes(workbook.to_bytes().unwrap()).unwrap();
        let mut worksheet = output.worksheet().unwrap();
        for ((at, write), serial) in writes.into_iter().zip(serials) {
            let CellWrite::DateTime(expected, _) = write else {
                unreachable!()
            };
            let actual = worksheet.datetime(at.row, at.col).unwrap().unwrap();
            assert_eq!(actual, expected);
            let value = worksheet
                .cell(at.row, at.col)
                .unwrap()
                .unwrap()
                .value()
                .unwrap();
            let CellValue::Number(actual_serial) = value else {
                panic!("{value:?}")
            };
            assert!((actual_serial - serial).abs() < 0.0005 / 86_400.0);
            assert_eq!(
                worksheet.number_format_parts(at.row, at.col).unwrap().0,
                Some(22)
            );
        }

        if date1904 {
            // The civil day represented by 2,958,465 in the 1904 system.
            let out_of_range = ExcelDateTime::from_ymd(10004, 1, 1).unwrap();
            refused(
                &input,
                SheetRef::Index(0),
                &[(at("A1"), CellWrite::DateTime(out_of_range, DateKind::Date))],
                "DateOutOfRange",
            );
        } else {
            assert!(ExcelDateTime::from_serial(60.0, false).is_none());
            let style = output
                .register_streaming_style(Format::new().set_num_format_index(14))
                .unwrap();
            output
                .write_cells_with_styles(
                    SheetRef::Index(0),
                    &[(at("B1"), CellWrite::Number(60.0))],
                    &[Some(style)],
                )
                .unwrap();
            std::assert_matches!(
                output.worksheet().unwrap().datetime(0, 1),
                Err(ooxml_xlsx::Error::NonexistentDate)
            );
        }
    }
}

#[test]
fn temporal_writes_retain_only_matching_number_formats() {
    let mut workbook = Workbook::new().unwrap();
    let date = ExcelDateTime::from_ymd(2026, 12, 1).unwrap();
    let time = ExcelDateTime::from_hms(12, 34, 56.789).unwrap();
    let cases = [
        (18, CellWrite::DateTime(time, DateKind::Time), 18),
        (19, CellWrite::DateTime(time, DateKind::Time), 19),
        (20, CellWrite::DateTime(time, DateKind::Time), 20),
        (21, CellWrite::DateTime(date, DateKind::Date), 14),
        (22, CellWrite::DateTime(date, DateKind::DateTime), 22),
        (45, CellWrite::DateTime(time, DateKind::Time), 45),
        (46, CellWrite::Duration(25.0 / 24.0), 46),
        (47, CellWrite::DateTime(time, DateKind::Time), 47),
        (14, CellWrite::DateTime(time, DateKind::Time), 21),
        (22, CellWrite::Duration(25.0 / 24.0), 46),
    ];
    let mut writes = Vec::new();
    for (row, (id, write, _)) in cases.into_iter().enumerate() {
        let index = workbook
            .register_streaming_style(Format::new().set_num_format_index(id))
            .unwrap();
        let cell = CellIndex::new(row as u32, 0).unwrap();
        workbook
            .worksheet()
            .unwrap()
            .cell_mut(cell.row, cell.col)
            .unwrap()
            .set_style_index(index)
            .unwrap();
        writes.push((cell, write));
    }
    workbook
        .write_cells_with_styles(SheetRef::Index(0), &writes, &[None; 10])
        .unwrap();

    let mut sheet = workbook.worksheet().unwrap();
    for (row, (_, _, expected)) in cases.into_iter().enumerate() {
        assert_eq!(
            sheet.number_format_parts(row as u32, 0).unwrap().0,
            Some(expected)
        );
    }
    assert_eq!(
        sheet.cell_a1("A10").unwrap().unwrap().value().unwrap(),
        CellValue::Number(25.0 / 24.0)
    );
}

#[test]
fn temporal_writes_preserve_matching_custom_formats() {
    let mut workbook = Workbook::new().unwrap();
    let time = ExcelDateTime::from_hms(12, 34, 56.789).unwrap();
    let cases = [
        ("hh:mm:ss.000", CellWrite::DateTime(time, DateKind::Time)),
        ("[mm]:ss", CellWrite::Duration(25.0 / 24.0)),
    ];
    for (row, (code, write)) in cases.into_iter().enumerate() {
        let style = workbook
            .register_streaming_style(Format::new().set_num_format(code))
            .unwrap();
        let at = CellIndex::new(row as u32, 0).unwrap();
        workbook
            .worksheet()
            .unwrap()
            .cell_mut(at.row, at.col)
            .unwrap()
            .set_style_index(style)
            .unwrap();
        workbook
            .write_cells(SheetRef::Index(0), &[(at, write)])
            .unwrap();
        let mut sheet = workbook.worksheet().unwrap();
        assert_eq!(
            sheet.effective_cell_style_index(at.row, at.col).unwrap(),
            Some(style)
        );
        assert_eq!(
            sheet
                .number_format_parts(at.row, at.col)
                .unwrap()
                .1
                .as_deref(),
            Some(code)
        );
    }
}

#[test]
fn date_writes_derive_from_column_style_only_for_new_cells() {
    let mut workbook = Workbook::new().unwrap();
    let index = workbook
        .register_streaming_style(Format::new().set_bold().set_num_format_index(16))
        .unwrap();
    let mut sheet = workbook.worksheet().unwrap();
    sheet.cell_mut(0, 0).unwrap().set_number(1.0).unwrap();
    sheet.set_column_style_index(0, 0, index).unwrap();
    let date = CellWrite::DateTime(
        ExcelDateTime::from_ymd(2026, 12, 1).unwrap(),
        DateKind::Date,
    );
    workbook
        .write_cells(SheetRef::Index(0), &[(at("A1"), date), (at("A2"), date)])
        .unwrap();
    let mut sheet = workbook.worksheet().unwrap();
    assert_eq!(sheet.number_format_parts(0, 0).unwrap().0, Some(14));
    assert_eq!(
        sheet.cell_a1("A2").unwrap().unwrap().style_index().unwrap(),
        index
    );

    let time = CellWrite::DateTime(ExcelDateTime::from_hms(12, 0, 0.0).unwrap(), DateKind::Time);
    workbook
        .write_cells(SheetRef::Index(0), &[(at("A3"), time)])
        .unwrap();
    let mut sheet = workbook.worksheet().unwrap();
    assert_eq!(sheet.number_format_parts(2, 0).unwrap().0, Some(21));
    let Some(ooxml_xlsx::FormatRead::Expressible(format)) = sheet.format(2, 0).unwrap() else {
        panic!("the new cell should have an expressible format");
    };
    assert!(format.font.unwrap().bold);
}

#[test]
fn workbook_batch_refusals_leave_input_bytes_identical() {
    let input = Workbook::new().unwrap().to_bytes().unwrap();
    let sh = "xl/worksheets/sheet1.xml";
    let sheet = |content: &str| {
        with_part(
            &input,
            sh,
            &format!(
                r#"<worksheet xmlns="{}">{content}</worksheet>"#,
                common::p1::SML
            ),
        )
    };
    // Canonicalize the third-party ZIP container before asserting a
    // package-wide byte comparison. Its worksheet markup is preserved.
    let spill = Workbook::from_bytes(read("poi/xlookup.xlsx"))
        .unwrap()
        .to_bytes()
        .unwrap();
    let scalar = CellWrite::Number(1.0);
    let date = ExcelDateTime::from_ymd(2026, 12, 1).unwrap();
    let cases = [
        (
            sheet(r#"<sheetData/><mergeCells><mergeCell ref="A1:B1"/></mergeCells>"#),
            "B1",
            scalar,
            "MergedCell",
        ),
        (
            sheet(r#"<sheetData><row r="1"><c r="A2"><v>1</v></c></row></sheetData>"#),
            "A1",
            scalar,
            "InvalidReference",
        ),
        (
            sheet(r#"<sheetData><row r="1"><c r="A1" vm="1"><v>1</v></c></row></sheetData>"#),
            "A1",
            scalar,
            "RichValueCell",
        ),
        (synthetic("o1_arrays.xlsx"), "B1", scalar, "ArrayAnchor"),
        (synthetic("o1_arrays.xlsx"), "B2", scalar, "ArrayResultCell"),
        (spill.clone(), "C2", scalar, "ArrayAnchor"),
        (spill, "D2", scalar, "ArrayResultCell"),
        (
            input.clone(),
            "A1",
            CellWrite::DateTime(date, DateKind::Elapsed),
            "InvalidArgument",
        ),
        (
            input.clone(),
            "A1",
            CellWrite::Duration(-1.0),
            "InvalidArgument",
        ),
        (
            input.clone(),
            "A1",
            CellWrite::Duration(f64::NAN),
            "InvalidArgument",
        ),
        (
            input.clone(),
            "A1",
            CellWrite::Duration(f64::INFINITY),
            "InvalidArgument",
        ),
    ];
    for (input, cell, value, kind) in cases {
        refused(
            &input,
            SheetRef::Index(0),
            &[(at("Z20"), scalar), (at(cell), value)],
            kind,
        );
    }
    refused(
        &input,
        SheetRef::Index(0),
        &[(at("A1"), scalar); 2],
        "DuplicateCellWrite",
    );
    refused(
        &synthetic("o1_shared.xlsx"),
        SheetRef::Name("Sheet2"),
        &[(at("D2"), scalar), (at("E3"), scalar)],
        "SharedFormulaMaster",
    );

    let mut workbook = Workbook::new().unwrap();
    workbook
        .worksheet()
        .unwrap()
        .add_table(
            ooxml_xlsx::Table::new(ooxml_xlsx::CellRange::parse("A1:B3").unwrap())
                .name("Sales")
                .columns([ooxml_xlsx::Col::new("A"), ooxml_xlsx::Col::new("B")]),
        )
        .unwrap();
    let input = workbook.to_bytes().unwrap();
    refused(
        &input,
        SheetRef::Index(0),
        &[(at("A1"), scalar)],
        "TableHeaderCell",
    );
}

#[test]
fn workbook_batch_can_write_a_protected_sheet() {
    let input = Workbook::new().unwrap().to_bytes().unwrap();
    let protected = with_part(
        &input,
        "xl/worksheets/sheet1.xml",
        &format!(
            r#"<worksheet xmlns="{}"><sheetData/><sheetProtection sheet="1"/></worksheet>"#,
            common::p1::SML
        ),
    );
    let mut workbook = Workbook::from_bytes(protected.clone()).unwrap();
    let mut sequential = Workbook::from_bytes(protected).unwrap();
    let writes = [(at("A1"), CellWrite::Number(1.0))];
    workbook.write_cells(SheetRef::Index(0), &writes).unwrap();
    sequential
        .worksheet()
        .unwrap()
        .write_cells(&writes)
        .unwrap();
    let bytes = workbook.to_bytes().unwrap();
    assert!(bytes == sequential.to_bytes().unwrap());
    let xml = String::from_utf8(part(&bytes, "xl/worksheets/sheet1.xml")).unwrap();
    assert!(xml.contains(r#"<sheetProtection sheet="1"/>"#));
    assert!(xml.contains(r#"<c r="A1"><v>1</v></c>"#));
}

#[test]
fn explicit_style_refusal_is_atomic_with_temporal_and_string_writes() {
    let input = Workbook::new().unwrap().to_bytes().unwrap();
    let mut workbook = Workbook::from_bytes(input.clone()).unwrap();
    let result = workbook.write_cells_with_styles(
        SheetRef::Index(0),
        &[
            (at("A1"), CellWrite::String("not committed")),
            (at("B1"), CellWrite::Duration(1.5)),
        ],
        &[None, Some(u32::MAX)],
    );
    std::assert_matches!(result, Err(ooxml_xlsx::Error::StyleIndexOutOfRange { .. }));
    assert!(workbook.to_bytes().unwrap() == input);
}

const TEMPORAL_STYLES: &str = "xl/styles.xml";

fn new_workbook_with_builtin_style(id: u16) -> (Vec<u8>, u32) {
    let mut book = Workbook::new().unwrap();
    let style = book.register_streaming_style(Format::new().set_num_format_index(id)).unwrap();
    book.worksheet().unwrap().cell_mut(0, 0).unwrap().set_style_index(style).unwrap();
    (book.to_bytes().unwrap(), style)
}

fn with_redefined_format(bytes: &[u8], id: u16, code: &str, custom: Option<&str>) -> Vec<u8> {
    let styles = String::from_utf8(part(bytes, TEMPORAL_STYLES)).unwrap();
    assert!(!styles.contains("<numFmts"));
    let existing = custom.map_or_else(String::new, |code| {
        format!(r#"<numFmt numFmtId="170" formatCode="{code}"/>"#)
    });
    let count = 1 + usize::from(custom.is_some());
    let formats = format!(
        r#"<numFmts count="{count}"><numFmt numFmtId="{id}" formatCode="{code}"/>{existing}</numFmts>"#,
    );
    let styles = styles.replacen("<fonts", &format!("{formats}<fonts"), 1);
    with_part(bytes, TEMPORAL_STYLES, &styles)
}

#[test]
fn typed_temporal_writes_use_custom_fallbacks_for_redefined_builtins() {
    let date = ExcelDateTime::from_ymd(2026, 12, 1).unwrap();
    let time = ExcelDateTime::from_hms(12, 30, 0.0).unwrap();
    let datetime = ExcelDateTime::from_serial(46_500.75, false).unwrap();
    let duration = 25.0 / 24.0;
    let cases = [
        (14, "yyyy-mm-dd", CellWrite::DateTime(date, DateKind::Date)),
        (21, "h:mm:ss", CellWrite::DateTime(time, DateKind::Time)),
        (22, "m/d/yyyy h:mm", CellWrite::DateTime(datetime, DateKind::DateTime)),
        (46, "[h]:mm:ss", CellWrite::Duration(duration)),
    ];

    for (builtin, code, write) in cases {
        let (styled, _) = new_workbook_with_builtin_style(builtin);
        for preexisting in [false, true] {
            let input = with_redefined_format(&styled, builtin, "0.000", preexisting.then_some(code));
            let mut book = Workbook::from_bytes(input).unwrap();
            book.write_cells(SheetRef::Index(0), &[(at("A1"), write), (at("A2"), write)])
                .unwrap();
            book.write_cells(SheetRef::Index(0), &[(at("A3"), write)])
                .unwrap();
            let output = book.to_bytes().unwrap();
            let styles_doc = ooxml_core::XmlDocument::parse(&part(&output, TEMPORAL_STYLES)).unwrap();
            let formats = styles_doc.root().elements()
                .find(|child| child.name().local() == "numFmts").unwrap();
            assert_eq!(formats.elements().count(), 2, "built-in {builtin}");
            let mut book = Workbook::from_bytes(output).unwrap();
            let mut sheet = book.worksheet().unwrap();
            let id = if preexisting { 170 } else { 164 };
            for row in 0..3 {
                assert_eq!(
                    sheet.number_format_parts(row, 0).unwrap(),
                    (Some(id), Some(code.into())),
                );
                match write {
                    CellWrite::DateTime(_, DateKind::Time) => {
                        // Serial readback supplies the epoch date for a time-only write.
                        let expected = ExcelDateTime::from_serial(12.5 / 24.0, false);
                        assert_eq!(sheet.datetime(row, 0).unwrap(), expected);
                    }
                    CellWrite::DateTime(expected, _) => {
                        assert_eq!(sheet.datetime(row, 0).unwrap(), Some(expected));
                    }
                    CellWrite::Duration(expected) => {
                        assert_eq!(
                            sheet.cell(row, 0).unwrap().unwrap().value().unwrap(),
                            CellValue::Number(expected),
                        );
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

#[test]
fn typed_temporal_writes_preserve_a_matching_redefined_builtin() {
    let (styled, style) = new_workbook_with_builtin_style(21);
    let input = with_redefined_format(&styled, 21, "hh:mm:ss.000", None);
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let time = ExcelDateTime::from_hms(12, 30, 0.0).unwrap();
    book.write_cells(SheetRef::Index(0), &[(at("A1"), CellWrite::DateTime(time, DateKind::Time))])
        .unwrap();

    let output = book.to_bytes().unwrap();
    assert_eq!(part(&output, TEMPORAL_STYLES), part(&input, TEMPORAL_STYLES));
    let mut book = Workbook::from_bytes(output).unwrap();
    let mut sheet = book.worksheet().unwrap();
    assert_eq!(sheet.effective_cell_style_index(0, 0).unwrap(), Some(style));
    assert_eq!(sheet.number_format_parts(0, 0).unwrap(), (Some(21), Some("hh:mm:ss.000".into())));
    assert_eq!(sheet.datetime(0, 0).unwrap(), ExcelDateTime::from_serial(12.5 / 24.0, false));
}
