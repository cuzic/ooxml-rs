mod common;

use ooxml_core::{Package, PartNameRequest, RegistryPlan, Target};
use ooxml_xlsx::{
    CellIndex, CellRange, DateKind, DateRead, Error, Format, FormulaRead, FormulaRole, FormulaText,
    MergeRole, ReadOptions, ReadValue, SheetRef, UsedRange, Workbook,
};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const BOOK: &str = "xl/workbook.xml";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn options(dates: DateRead, formulas: FormulaRead) -> ReadOptions {
    ReadOptions {
        dates,
        formulas,
        ..ReadOptions::default()
    }
}

fn range(text: &str) -> CellRange {
    CellRange::parse(text).unwrap()
}

fn at(text: &str) -> CellIndex {
    CellIndex::parse(text).unwrap()
}

fn worksheet(cells: &str, features: &str) -> Vec<u8> {
    let input = common::p1::book(&[("Data", cells)], "", "");
    common::rebuild(
        &input,
        &[(
            SHEET,
            common::patched(
                &input,
                SHEET,
                "</worksheet>",
                &format!("{features}</worksheet>"),
            ),
        )],
    )
}

fn workbook_part(input: Vec<u8>, part: &str, rel: &str, content_type: &str, xml: &str) -> Vec<u8> {
    let mut pkg = Package::from_bytes(input).unwrap();
    let mut plan = RegistryPlan::new(&pkg);
    plan.add_part(
        &pkg,
        PartNameRequest::Exact(part.into()),
        content_type,
        xml.as_bytes(),
    )
    .unwrap();
    plan.add_relationship(
        &pkg,
        Some(BOOK),
        &format!("{REL}/{rel}"),
        Target::Part(part.into()),
    )
    .unwrap();
    pkg.apply(plan).unwrap();
    pkg.to_bytes().unwrap()
}

#[test]
fn dense_shared_merge_and_array_roles_are_independent() {
    let cells = concat!(
        "<row r='1'><c r='A1'><f t='shared' si='1' ref='A1:B1'>C4+1</f><v>8</v></c>",
        "<c r='B1'><f t='shared' si='1'/><v>9</v></c>",
        "<c r='C1'><f t='array' ref='C1:C4'>ROW(C1:C4)</f><v>1</v></c>",
        "<c r='D1'><f t='dataTable' ref='D1:D4' r1='A1'/><v>5</v></c>",
        "<c r='E1' t='str'><f>&quot;cached&quot;</f><v>cached</v></c>",
        "<c r='F1' t='b'><f>TRUE</f><v>1</v></c>",
        "<c r='G1' t='e'><f>1/0</f><v>#DIV/0!</v></c>",
        "<c r='H1'><f>1+1</f></c></row>",
        "<row r='2'><c r='C2'><v>2</v></c><c r='D2'><v>6</v></c></row>",
    );
    let input = worksheet(
        cells,
        "<mergeCells count='1'><mergeCell ref='A1:A2'/></mergeCells>",
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let bounds = CellRange {
        first: at("H4"),
        last: at("A1"),
    };
    let rw = wb
        .read_range(
            SheetRef::Name("data"),
            bounds,
            &options(DateRead::Typed, FormulaRead::Text),
        )
        .unwrap();
    assert_eq!(rw.range, range("A1:H4"));
    assert_eq!(rw.width, 8);
    assert_eq!(rw.cells.len(), 32);
    assert_eq!(rw.roles_incomplete, None);
    let cell = |address| {
        let pos = at(address);
        &rw.cells[(pos.row * rw.width + pos.col) as usize]
    };
    assert_eq!(
        cell("A1").role.merge,
        Some(MergeRole::Anchor(range("A1:A2")))
    );
    assert_eq!(
        cell("A1").role.formula,
        Some(FormulaRole::SharedMaster(range("A1:B1")))
    );
    assert_eq!(cell("B1").formula, FormulaText::Text("D4+1".into()));
    assert_eq!(
        cell("B1").role.formula,
        Some(FormulaRole::SharedMember {
            master: Some(at("A1"))
        })
    );
    assert_eq!(
        cell("A2").role.merge,
        Some(MergeRole::Member { anchor: at("A1") })
    );
    assert!(!cell("A2").stored);
    assert_eq!(
        cell("C1").role.formula,
        Some(FormulaRole::ArrayAnchor {
            range: range("C1:C4"),
            dynamic: false,
            data_table: false
        })
    );
    assert_eq!(cell("C2").value, ReadValue::Number(2.0));
    assert_eq!(cell("C2").formula, FormulaText::None);
    assert_eq!(
        cell("C4").role.formula,
        Some(FormulaRole::ArrayMember { anchor: at("C1") })
    );
    assert!(!cell("C4").stored && !cell("C4").has_formula);
    assert_eq!(
        cell("D1").role.formula,
        Some(FormulaRole::ArrayAnchor {
            range: range("D1:D4"),
            dynamic: false,
            data_table: true
        })
    );
    assert_eq!(
        cell("D4").role.formula,
        Some(FormulaRole::ArrayMember { anchor: at("D1") })
    );
    assert_eq!(cell("E1").value, ReadValue::Text("cached".into()));
    assert_eq!(cell("F1").value, ReadValue::Bool(true));
    assert_eq!(cell("G1").value, ReadValue::Error("#DIV/0!".into()));
    assert_eq!(cell("H1").value, ReadValue::Blank);
    assert!(cell("H1").has_formula && cell("H1").stored);
    let omit = wb
        .read_range(SheetRef::Index(0), range("B1:H1"), &ReadOptions::default())
        .unwrap();
    assert!(
        omit.cells
            .iter()
            .all(|cell| cell.has_formula && cell.formula == FormulaText::None)
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn missing_shared_master_does_not_invent_formula_text() {
    let input = worksheet(
        "<row r='1'><c r='B1'><f t='shared' si='4'/><v>12</v></c></row>",
        "",
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let out = wb
        .read_range(
            SheetRef::Index(0),
            range("B1"),
            &options(DateRead::Typed, FormulaRead::Text),
        )
        .unwrap();
    assert_eq!(
        out.cells[0].formula,
        FormulaText::Unavailable("no shared master")
    );
    assert_eq!(
        out.cells[0].role.formula,
        Some(FormulaRole::SharedMember { master: None })
    );
    assert_eq!(out.cells[0].value, ReadValue::Number(12.0));
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn refused_range_reads_leave_the_archive_identical() {
    let input = worksheet("<row r='1'><c r='A1' t='d'><v>not-a-date</v></c></row>", "");
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let opts = ReadOptions {
        max_cells: 1,
        ..ReadOptions::default()
    };
    let full = CellRange {
        first: at("A1"),
        last: at("XFD1048576"),
    };
    std::assert_matches!(
        wb.read_range(SheetRef::Index(0), full, &opts),
        Err(Error::RangeTooLarge {
            cells: 17_179_869_184,
            limit: 1
        })
    );
    std::assert_matches!(
        wb.read_range(SheetRef::Index(0), range("A1:B1"), &opts),
        Err(Error::RangeTooLarge { cells: 2, limit: 1 })
    );
    let outside = CellRange {
        first: at("A1"),
        last: CellIndex {
            row: 0,
            col: ooxml_xlsx::MAX_COLS,
        },
    };
    std::assert_matches!(
        wb.read_range(SheetRef::Index(0), outside, &opts),
        Err(Error::OutOfRange { .. })
    );
    std::assert_matches!(
        wb.read_range(SheetRef::Name("Missing"), range("A1"), &opts),
        Err(Error::NoSuchSheet(_))
    );
    std::assert_matches!(
        wb.read_range(SheetRef::Index(0), range("A1"), &opts),
        Err(Error::InvalidValue { .. })
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn numeric_date_projection_uses_styles_and_the_workbook_epoch() {
    let number_formats = [
        14, 18, 19, 20, 21, 22, 45, 46, 47, 27, 55, 164, 165, 166, 167,
    ];
    let xfs: String = number_formats
        .iter()
        .map(|id| format!("<xf numFmtId='{id}'/>"))
        .collect();
    let custom = concat!(
        "<numFmt numFmtId='164' formatCode='[h]:mm'/>",
        "<numFmt numFmtId='165' formatCode='[mm]:ss'/>",
        "<numFmt numFmtId='166' formatCode='h:mm AM/PM'/>",
        "<numFmt numFmtId='167' formatCode='[$-ja-JP]yyyy-mm-dd hh:mm'/>",
    );
    let ns = common::p1::SML;
    let styles = format!(
        "<styleSheet xmlns='{ns}'><numFmts>{custom}</numFmts><cellXfs>{xfs}</cellXfs></styleSheet>"
    );
    let cases = [
        0.0,
        1.0,
        59.0,
        60.0,
        61.0,
        2_958_465.0,
        -1.0,
        0.000000011574074,
    ];
    for date1904 in [false, true] {
        let mut cells = String::new();
        for (i, value) in cases.iter().copied().enumerate() {
            let value = if date1904 && i == 5 {
                2_957_003.0
            } else {
                value
            };
            cells.push_str(&format!(
                "<row r='{n}'><c r='A{n}'><v>{value}</v></c></row>",
                n = i + 1
            ));
        }
        for (i, _) in number_formats.iter().enumerate() {
            let value = if [7, 11, 12].contains(&i) {
                25.0 / 24.0
            } else if i == 2 {
                1.5
            } else if i == 3 {
                0.999_999_999
            } else {
                0.5
            };
            let n = i + 9;
            cells.push_str(&format!(
                "<row r='{n}'><c r='A{n}' s='{i}'><v>{value}</v></c></row>"
            ));
        }
        cells.push_str("<row r='24'><c r='A24' s='7'><v>-1</v></c></row>");
        let input = common::p1::book(
            &[("Data", &cells)],
            "",
            &format!("<workbookPr date1904='{}'/>", u8::from(date1904)),
        );
        let input = workbook_part(
            input,
            "xl/styles.xml",
            "styles",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml",
            &styles,
        );
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        let typed = wb
            .read_range(SheetRef::Index(0), range("A1:A24"), &ReadOptions::default())
            .unwrap();
        let serial = wb
            .read_range(
                SheetRef::Index(0),
                range("A1:A24"),
                &options(DateRead::Serial, FormulaRead::Omit),
            )
            .unwrap();
        std::assert_matches!(typed.cells[0].value, ReadValue::DateTime(d)
            if d.year() == Some(if date1904 { 1904 } else { 1899 }));
        if date1904 {
            std::assert_matches!(typed.cells[3].value, ReadValue::DateTime(_));
        } else {
            assert_eq!(typed.cells[3].value, ReadValue::Number(60.0));
        }
        assert_eq!(typed.cells[6].value, ReadValue::Number(-1.0));
        assert_eq!(serial.cells[3].value, ReadValue::Number(60.0));
        std::assert_matches!(typed.cells[5].value, ReadValue::DateTime(d) if d.year() == Some(9999) && d.month() == 12 && d.day() == 31);
        std::assert_matches!(typed.cells[7].value, ReadValue::DateTime(d) if d.second() == 0.001);
        for (cell, date_kind) in typed.cells[8..23].iter().zip([
            DateKind::Date,
            DateKind::Time,
            DateKind::Time,
            DateKind::Time,
            DateKind::Time,
            DateKind::DateTime,
            DateKind::Time,
            DateKind::Elapsed,
            DateKind::Time,
            DateKind::Date,
            DateKind::Date,
            DateKind::Elapsed,
            DateKind::Elapsed,
            DateKind::Time,
            DateKind::DateTime,
        ]) {
            assert_eq!(cell.date_kind, Some(date_kind));
        }
        std::assert_matches!(typed.cells[9].value, ReadValue::Time(time) if time.hour() == 12 && time.year().is_none());
        std::assert_matches!(typed.cells[10].value, ReadValue::DateTime(date) if date.hour() == 12 && date.year().is_some());
        std::assert_matches!(typed.cells[11].value, ReadValue::Time(time) if time.hour() == 0 && time.year().is_none());
        for i in [7, 11, 12] {
            assert_eq!(typed.cells[8 + i].value, ReadValue::Duration(25.0 / 24.0));
            assert_eq!(serial.cells[8 + i].date_kind, Some(DateKind::Elapsed));
        }
        assert_eq!(typed.cells[23].date_kind, Some(DateKind::Elapsed));
        assert_eq!(typed.cells[23].value, ReadValue::Number(-1.0));
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
}

#[test]
fn active_style_registry_preserves_date_projection() {
    let format = Format::new().set_num_format("yyyy-mm-dd");
    let mut wb = Workbook::new().unwrap();
    wb.worksheet()
        .unwrap()
        .cell_mut(0, 0)
        .unwrap()
        .set_number_with_format(61.0, &format)
        .unwrap();

    let mut wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    let mut ws = wb.worksheet().unwrap();
    let opts = ReadOptions::default();
    let before = ws.read_range(range("A1"), &opts).unwrap();
    assert_eq!(before.cells[0].date_kind, Some(DateKind::Date));
    std::assert_matches!(before.cells[0].value, ReadValue::DateTime(_));

    ws.cell_mut(0, 1)
        .unwrap()
        .set_number_with_format(62.0, &format)
        .unwrap();
    let after = ws.read_range(range("A1"), &opts).unwrap();
    assert_eq!(after.cells, before.cells);
}

#[test]
fn value_write_strips_dependent_cache_before_range_read() {
    let cells = "<row r='1'><c r='A1'><v>1</v></c><c r='B1'><f>A1+1</f><v>2</v></c></row>";
    let mut wb = Workbook::from_bytes(worksheet(cells, "")).unwrap();
    let mut ws = wb.worksheet().unwrap();
    let area = range("A1:B1");
    let opts = options(DateRead::Typed, FormulaRead::Text);
    assert_eq!(
        ws.read_range(area, &opts).unwrap().cells[1].value,
        ReadValue::Number(2.0)
    );

    ws.cell_mut(0, 0).unwrap().set_number(4.0).unwrap();
    let out = ws.read_range(area, &opts).unwrap();
    assert_eq!(out.cells[0].value, ReadValue::Number(4.0));
    assert!(out.cells[1].has_formula);
    assert_eq!(out.cells[1].formula, FormulaText::Text("A1+1".into()));
    assert_eq!(out.cells[1].value, ReadValue::Blank);
    let xml = common::text(&wb.to_bytes().unwrap(), SHEET);
    assert!(xml.contains("<f>A1+1</f></c>"));
}

#[test]
fn iso_dates_and_read_after_cache_stripping() {
    let cells = concat!(
        "<row r='1'><c r='A1' t='d'><v>1904-01-02</v></c>",
        "<c r='B1' t='d'><v>1904-01-02T12:00:00.000Z</v></c>",
        "<c r='C1' t='d'><v>12:00:00.000</v></c>",
        "<c r='D1'><v>1</v></c><c r='E1'><f>D1</f><v>1</v></c></row>",
    );
    let mut wb = Workbook::from_bytes(worksheet(cells, "")).unwrap();
    let typed = wb
        .read_range(SheetRef::Index(0), range("A1:C1"), &ReadOptions::default())
        .unwrap();
    std::assert_matches!(typed.cells[0].value, ReadValue::DateTime(d) if d.year() == Some(1904));
    std::assert_matches!(typed.cells[1].value, ReadValue::DateTime(d) if d.hour() == 12);
    std::assert_matches!(typed.cells[2].value, ReadValue::Time(d) if d.hour() == 12);
    let serial = wb
        .read_range(
            SheetRef::Index(0),
            range("A1:C1"),
            &options(DateRead::Serial, FormulaRead::Omit),
        )
        .unwrap();
    assert_eq!(serial.cells[2].value, ReadValue::Number(0.5));
    let mut ws = wb.worksheet().unwrap();
    ws.cell_mut(0, 3).unwrap().set_formula("10+1").unwrap();
    for cell in ws
        .read_range(range("D1:E1"), &ReadOptions::default())
        .unwrap()
        .cells
    {
        assert!(cell.has_formula);
        assert_eq!(cell.value, ReadValue::Blank);
    }
    assert!(!common::text(&wb.to_bytes().unwrap(), SHEET).contains("<f>10+1</f><v>"));
}

#[test]
fn unknown_merge_roles_do_not_block_value_reads() {
    let input = worksheet(
        "<row r='1'><c r='A1'><v>42</v></c></row>",
        "<mergeCells count='1'><mergeCell ref='A1:B1'/></mergeCells><mergeCells count='1'><mergeCell ref='C1:D1'/></mergeCells>",
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let result = wb
        .read_range(SheetRef::Index(0), range("A1:D1"), &ReadOptions::default())
        .unwrap();
    assert_eq!(result.cells[0].value, ReadValue::Number(42.0));
    assert_eq!(result.roles_incomplete, Some("Malformed"));
    assert!(result.cells.iter().all(|cell| cell.role.merge.is_none()));
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn fixture_reads_never_modify_the_package() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures/xlsx");
    let mut dirs = vec![root];
    let mut complete = 0;
    let mut skipped = [0; 4];
    let mut archive_metadata_rewritten = 0;
    let mut refused = std::collections::BTreeMap::new();
    while let Some(directory) = dirs.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if !path
                .extension()
                .is_some_and(|ext| ext == "xlsx" || ext == "xlsm")
            {
                continue;
            }
            let input = std::fs::read(&path).unwrap();
            let Ok(mut book) = Workbook::from_bytes(input.clone()) else {
                skipped[0] += 1;
                continue;
            };
            let before = book.to_bytes().unwrap();
            let generation = book.package().generation();
            archive_metadata_rewritten += usize::from(before != input);
            for sheet in 0..book.sheet_names().count() {
                let Ok(mut ws) = book.worksheet_ref(SheetRef::Index(sheet)) else {
                    skipped[1] += 1;
                    continue;
                };
                let extent = match ws.used_range(UsedRange::Stored) {
                    Ok(Some(extent)) => extent,
                    Ok(None) => {
                        skipped[2] += 1;
                        continue;
                    }
                    Err(_) => {
                        skipped[3] += 1;
                        continue;
                    }
                };
                for dates in [DateRead::Typed, DateRead::Serial] {
                    for formulas in [FormulaRead::Omit, FormulaRead::Text] {
                        match ws.read_range(extent, &options(dates, formulas)) {
                            Ok(_) => complete += 1,
                            Err(error) => *refused.entry(error.kind()).or_insert(0) += 1,
                        }
                    }
                }
            }
            let after = book.to_bytes().unwrap();
            assert!(after == before, "{path:?}: read changed archive bytes");
            assert_eq!(book.package().generation(), generation, "{path:?}");
            assert!(
                book.package().part_names().all(|part| {
                    book.package().state(part)
                        != Some(ooxml_core::PartStateKind::Parsed { dirty: true })
                }),
                "{path:?}: a part became dirty"
            );
            common::assert_l1_except(&input, &after, &[]);
        }
    }
    assert_eq!(complete, 272);
    assert_eq!(refused.get("RangeTooLarge"), Some(&4));
    assert_eq!(
        skipped,
        [2, 3, 12, 2],
        "open, worksheet, empty extent, invalid extent"
    );
    assert!(
        refused.keys().all(|kind| *kind == "RangeTooLarge"),
        "{refused:?}"
    );
    eprintln!(
        "Completed reads: {complete}; refusal kinds: {refused:?}; baseline ZIP metadata rewrites: {archive_metadata_rewritten}"
    );
}

#[test]
fn values_survive_incomplete_formula_census() {
    let cells = concat!(
        "<row r='1'><c r='A1'><v>42</v></c>",
        "<c r='B1'><f t='shared' si='4'/><v>17</v></c>",
        "<c r='C1' cm='1'><v>33</v></c><c r='D1'><f>1+1</f><v>2</v></c>",
        "<c r='E1'><f t='shared' si='4' ref='E1:F1'></f><v>5</v></c></row>",
    );
    let input = worksheet(
        cells,
        "<mergeCells count='1'><mergeCell ref='A1:A2'/></mergeCells>",
    );
    let mut wb = Workbook::from_bytes(input).unwrap();
    let before = wb.to_bytes().unwrap();
    let out = wb
        .read_range(
            SheetRef::Index(0),
            range("A1:E1"),
            &options(DateRead::Typed, FormulaRead::Text),
        )
        .unwrap();
    assert_eq!(out.roles_incomplete, Some("UnknownCellMetadata"));
    assert_eq!(out.cells[0].value, ReadValue::Number(42.0));
    assert_eq!(
        out.cells[0].role.merge,
        Some(MergeRole::Anchor(range("A1:A2")))
    );
    assert_eq!(out.cells[1].value, ReadValue::Number(17.0));
    assert_eq!(
        out.cells[1].formula,
        FormulaText::Unavailable("census incomplete")
    );
    assert_eq!(out.cells[1].role.formula, None);
    assert!(out.cells[2].cell_metadata);
    assert_eq!(out.cells[3].formula, FormulaText::Text("1+1".into()));
    assert!(out.cells[4].has_formula);
    assert_eq!(out.cells[4].value, ReadValue::Number(5.0));
    assert_eq!(
        out.cells[4].formula,
        FormulaText::Unavailable("census incomplete")
    );
    assert_eq!(out.cells[4].role.formula, None);
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn rich_strings_are_flagged_without_materializing_run_fonts() {
    let cells = "<row r='1'><c r='A1' t='s'><v>0</v></c><c r='B1' t='inlineStr'><is><r><t>in</t></r><r><t>line</t></r></is></c><c r='C1' t='s'><v>1</v></c></row>";
    let input = worksheet(cells, "");
    let ns = common::p1::SML;
    let sst = format!(
        "<sst xmlns='{ns}'><si><r><t>sha</t></r><r><t>red</t></r></si><si><t>base</t><rPh sb='0' eb='1'><t>guide</t></rPh></si></sst>"
    );
    let input = workbook_part(
        input,
        "xl/sharedStrings.xml",
        "sharedStrings",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml",
        &sst,
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let out = wb
        .read_range(SheetRef::Index(0), range("A1:C1"), &ReadOptions::default())
        .unwrap();
    for (cell, value, rich) in [
        (&out.cells[0], "shared", true),
        (&out.cells[1], "inline", true),
        (&out.cells[2], "base", false),
    ] {
        assert_eq!(cell.value, ReadValue::Text(value.into()));
        assert_eq!(cell.rich_text, rich);
    }
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn chart_sheet_refusal_does_not_change_the_book() {
    use ooxml_xlsx::{Chart, ChartType, Series};
    let mut wb = Workbook::new().unwrap();
    wb.worksheet()
        .unwrap()
        .cell_mut(0, 0)
        .unwrap()
        .set_number(1.0)
        .unwrap();
    let chart = Chart::new(ChartType::Column).series(Series::values("Sheet1!$A$1"));
    wb.add_chart_sheet("Plot", &chart, 1).unwrap();
    let input = wb.to_bytes().unwrap();
    std::assert_matches!(
        wb.read_range(SheetRef::Index(1), range("A1"), &ReadOptions::default()),
        Err(Error::NotAWorksheet(_))
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn a_spill_member_can_also_be_a_merge_anchor() {
    let input = common::read("poi/xlookup.xlsx");
    let markup = "</sheetData><mergeCells count='1'><mergeCell ref='D2:E2'/></mergeCells>";
    let input = common::rebuild(
        &input,
        &[(
            SHEET,
            common::patched(&input, SHEET, "</sheetData>", markup),
        )],
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let read = wb
        .read_range(
            SheetRef::Index(0),
            range("C2:E2"),
            &options(DateRead::Typed, FormulaRead::Text),
        )
        .unwrap();
    assert_eq!(read.roles_incomplete, None);
    assert!(read.cells[0].cell_metadata && read.cells[0].has_formula);
    assert_eq!(
        read.cells[0].role.formula,
        Some(FormulaRole::ArrayAnchor {
            range: range("C2:D2"),
            dynamic: true,
            data_table: false,
        })
    );
    assert_eq!(
        read.cells[1].role.formula,
        Some(FormulaRole::ArrayMember { anchor: at("C2") })
    );
    assert_eq!(
        read.cells[1].role.merge,
        Some(MergeRole::Anchor(range("D2:E2")))
    );
    assert_eq!(read.cells[1].formula, FormulaText::None);
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn ambiguous_shared_group_does_not_pick_a_master() {
    let cells = concat!(
        "<row r='1'><c r='A1'><f t='shared' si='1' ref='A1:B1'>C1</f></c>",
        "<c r='B1'><f t='shared' si='1'/><v>9</v></c>",
        "<c r='C1'><f t='shared' si='1' ref='C1:D1'>E1</f></c></row>",
    );
    let input = worksheet(cells, "");
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let out = wb
        .read_range(
            SheetRef::Index(0),
            range("B1"),
            &options(DateRead::Typed, FormulaRead::Text),
        )
        .unwrap();
    assert_eq!(out.cells[0].value, ReadValue::Number(9.0));
    assert_eq!(
        out.cells[0].formula,
        FormulaText::Unavailable("no shared master")
    );
    assert_eq!(
        out.cells[0].role.formula,
        Some(FormulaRole::SharedMember { master: None })
    );
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn same_handle_reads_after_a_grid_edit_on_the_second_sheet() {
    let bytes = common::p1::book(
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
    let result = sheet
        .read_range(range("D4:E9"), &ReadOptions::default())
        .unwrap();
    assert_eq!(result.roles_incomplete, None);
    assert_eq!(result.cells[0].value, ReadValue::Number(4.0));
    assert_eq!(
        result.cells[0].role.merge,
        Some(MergeRole::Anchor(range("D4:E9")))
    );
    assert_eq!(
        result.cells[11].role.merge,
        Some(MergeRole::Member { anchor: at("D4") })
    );
}

#[test]
fn range_reports_rich_metadata_stored_merge_cells_and_iso_formula_caches() {
    let input = common::p1::book(
        &[(
            "Data",
            "<row r='1'><c r='A1'><v>1</v></c><c r='B1' vm='1' t='e'><v>#VALUE!</v></c><c r='C1' t='d'><f>DATE(1904,1,2)</f><v>1904-01-02</v></c></row>",
        )],
        "",
        "<workbookPr date1904='1'/>",
    );
    let input = common::rebuild(
        &input,
        &[(
            SHEET,
            common::patched(
                &input,
                SHEET,
                "</worksheet>",
                "<mergeCells count='1'><mergeCell ref='A1:B1'/></mergeCells></worksheet>",
            ),
        )],
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let result = wb
        .read_range(
            SheetRef::Index(0),
            range("A1:C1"),
            &options(DateRead::Serial, FormulaRead::Text),
        )
        .unwrap();
    let member = &result.cells[1];
    assert!(member.stored && member.rich_value);
    assert_eq!(
        member.role.merge,
        Some(MergeRole::Member { anchor: at("A1") })
    );
    assert_eq!(member.value, ReadValue::Error("#VALUE!".into()));
    let cached = &result.cells[2];
    assert!(cached.has_formula);
    assert_eq!(cached.formula, FormulaText::Text("DATE(1904,1,2)".into()));
    assert_eq!(cached.value, ReadValue::Number(1.0));
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn shared_formula_translation_failure_keeps_the_cache() {
    let input = worksheet(
        "<row r='1'><c r='A1'><f t='shared' si='1' ref='A1:B1'>'Unterminated!A1</f></c><c r='B1'><f t='shared' si='1'/><v>9</v></c></row>",
        "",
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let result = wb
        .read_range(
            SheetRef::Index(0),
            range("B1"),
            &options(DateRead::Serial, FormulaRead::Text),
        )
        .unwrap();
    assert_eq!(
        result.cells[0].formula,
        FormulaText::Unavailable("untranslatable")
    );
    assert_eq!(result.cells[0].value, ReadValue::Number(9.0));
    assert!(wb.to_bytes().unwrap() == input);
}

#[test]
fn typed_iso_date_can_precede_the_workbook_serial_epoch() {
    let input = common::p1::book(
        &[(
            "Data",
            "<row r='1'><c r='A1' t='d'><v>1903-12-31</v></c></row>",
        )],
        "",
        "<workbookPr date1904='1'/>",
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let typed = wb
        .read_range(SheetRef::Index(0), range("A1"), &ReadOptions::default())
        .unwrap();
    std::assert_matches!(typed.cells[0].value, ReadValue::DateTime(date)
        if date.year() == Some(1903) && date.month() == 12 && date.day() == 31);
    std::assert_matches!(
        wb.read_range(
            SheetRef::Index(0),
            range("A1"),
            &options(DateRead::Serial, FormulaRead::Omit),
        ),
        Err(Error::InvalidValue { .. })
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

fn legacy_guards(sheet: &ooxml_xlsx::Worksheet<'_>) -> ooxml_xlsx::Result<Vec<CellRange>> {
    for cell in sheet.cells() {
        cell?;
    }
    sheet.non_scalar_ranges()
}

// Pre-U5 Wasm algorithm. Its positional merge exclusion is intentional here.
fn legacy_scalar(
    sheet: &mut ooxml_xlsx::Worksheet<'_>,
    guards: &[CellRange],
    merges: &[CellRange],
    at: CellIndex,
    opts: &ooxml_xlsx::ScalarOptions,
) -> ooxml_xlsx::Result<Option<ooxml_xlsx::CellValue>> {
    use ooxml_xlsx::{CellValue, ScalarDates};

    let excluded = if opts.allow_merge_anchor {
        merges.iter().position(|range| range.first == at)
    } else {
        None
    };
    if guards.iter().enumerate().any(|(index, range)| {
        Some(index) != excluded && range.contains(at)
    }) {
        return Ok(None);
    }
    let Some(cell) = sheet.cell(at.row, at.col)? else {
        return Ok(Some(CellValue::Empty));
    };
    if cell.has_complex_value(opts.allow_error)? {
        return Ok(None);
    }
    let value = cell.value()?;
    if matches!(value, CellValue::Number(number) if !number.is_finite()) {
        return Ok(None);
    }
    if opts.dates == ScalarDates::Unsupported
        && matches!(value, CellValue::Number(_))
        && sheet.is_date(at.row, at.col)?
    {
        return Ok(None);
    }
    Ok(Some(value))
}

fn error_signature(error: Error) -> (&'static str, String) {
    (error.kind(), error.to_string())
}

#[test]
fn scalar_classification_fails_closed_with_the_legacy_error() {
    use ooxml_xlsx::ScalarOptions;

    let input = worksheet(
        "<row r='1'><c r='A1'><v>42</v></c><c r='B1' cm='1'><v>7</v></c></row>",
        "",
    );
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let mut sheet = book.worksheet().unwrap();
    let opts = ScalarOptions::default();
    let expected = error_signature(legacy_guards(&sheet).unwrap_err());
    assert_eq!(expected.0, "UnknownCellMetadata");
    assert_eq!(
        error_signature(sheet.scalar_guards().unwrap_err()),
        expected
    );
    let read = sheet
        .read_range(range("A1:B1"), &ReadOptions::default())
        .unwrap();
    assert!(read.cells[1].cell_metadata);
    for (index, at) in [at("A1"), at("B1")].into_iter().enumerate() {
        assert_eq!(
            error_signature(read.scalar(index, &opts).unwrap_err()),
            expected
        );
        assert_eq!(
            error_signature(sheet.read_scalar(at, &opts).unwrap_err()),
            expected
        );
    }
    assert_eq!(book.to_bytes().unwrap(), input);
}

#[test]
fn scalar_reads_preserve_bytes_and_refuse_complex_edits() {
    use ooxml_xlsx::{CellValue, ScalarOptions};

    let input = worksheet(
        concat!(
            "<row r='1'><c r='A1'><f t='shared' si='1' ref='A1:B1'>1+2</f><v>3</v></c>",
            "<c r='B1'><f t='shared' si='1'/><v>3</v></c>",
            "<c r='C1'><f>1+1</f><v>2</v></c>",
            "<c r='D1' t='d'><v>2026-12-03</v></c><c r='E1'><v>5</v></c></row>",
        ),
        "<mergeCells><mergeCell ref='A1:A2'/></mergeCells>",
    );
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let mut sheet = book.worksheet().unwrap();
    let opts = ScalarOptions {
        allow_merge_anchor: true,
        ..ScalarOptions::default()
    };
    assert_eq!(sheet.scalar_guards().unwrap(), [range("A1:A2")]);
    let dense = sheet
        .read_range(range("A1:E1"), &options(DateRead::Typed, FormulaRead::Omit))
        .unwrap();
    for (index, name) in ["A1", "B1", "C1", "D1", "E1"].into_iter().enumerate() {
        let expected = (name == "E1").then_some(CellValue::Number(5.0));
        assert_eq!(dense.scalar(index, &opts).unwrap(), expected, "{name}");
        assert_eq!(
            sheet.read_scalar(at(name), &opts).unwrap(),
            expected,
            "{name}"
        );
    }
    assert_eq!(book.to_bytes().unwrap(), input);

    let mut sheet = book.worksheet().unwrap();
    let guards = sheet.scalar_guard_snapshot().unwrap();
    let error = sheet
        .check_scalar_edit(&guards, at("D1"), &opts, true)
        .unwrap_err();
    std::assert_matches!(&error, Error::NonScalarCell { cell, .. } if cell == "D1");
    assert_eq!(error.kind(), "NonScalarCell");
    assert_eq!(error.cell(), Some("D1"));
    assert_eq!(book.to_bytes().unwrap(), input);
}

#[test]
fn scalar_guards_follow_merge_and_formula_edits() {
    use ooxml_xlsx::{CellValue, ScalarOptions};

    let mut book =
        Workbook::from_bytes(worksheet("<row r='1'><c r='A1'><v>1</v></c></row>", "")).unwrap();
    let mut sheet = book.worksheet().unwrap();
    let opts = ScalarOptions::default();
    assert!(sheet.scalar_guards().unwrap().is_empty());
    assert_eq!(
        sheet.read_scalar(at("A1"), &opts).unwrap(),
        Some(CellValue::Number(1.0))
    );
    sheet.merge("A1:B1").unwrap();
    assert_eq!(sheet.scalar_guards().unwrap(), [range("A1:B1")]);
    assert_eq!(sheet.read_scalar(at("B1"), &opts).unwrap(), None);
    sheet.unmerge("A1:B1").unwrap();
    assert!(sheet.scalar_guards().unwrap().is_empty());
    assert_eq!(
        sheet.read_scalar(at("B1"), &opts).unwrap(),
        Some(CellValue::Empty)
    );
    sheet
        .cell_mut(0, 0)
        .unwrap()
        .set_array_formula("ROW(A1:A2)", range("A1:A2"), false)
        .unwrap();
    assert_eq!(sheet.scalar_guards().unwrap(), [range("A1:A2")]);
    assert_eq!(sheet.read_scalar(at("A2"), &opts).unwrap(), None);
}

#[test]
fn typed_scalar_uses_original_serial_and_legacy_date_predicate() {
    use ooxml_xlsx::{CellValue, ScalarDates, ScalarOptions};

    let raw = "0.123456789012345";
    let input = worksheet(
        &format!("<row r='1'><c r='A1'><v>{raw}</v></c><c r='B1' s='1'><v>1.5</v></c></row>"),
        "",
    );
    let input = workbook_part(
        input,
        "xl/styles.xml",
        "styles",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml",
        &format!(
            "<styleSheet xmlns='{}'><cellXfs><xf numFmtId='18'/><xf numFmtId='46'/></cellXfs></styleSheet>",
            common::p1::SML
        ),
    );
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let mut sheet = book.worksheet().unwrap();
    let dense = sheet
        .read_range(range("A1:B1"), &options(DateRead::Typed, FormulaRead::Omit))
        .unwrap();
    std::assert_matches!(dense.cells[0].value, ReadValue::Time(_));
    assert_eq!(dense.cells[1].value, ReadValue::Duration(1.5));
    let serial = ScalarOptions::default();
    let unsupported = ScalarOptions {
        dates: ScalarDates::Unsupported,
        ..serial
    };
    assert_eq!(
        dense.scalar(0, &serial).unwrap(),
        Some(CellValue::Number(raw.parse().unwrap()))
    );
    assert_eq!(dense.scalar(0, &unsupported).unwrap(), None);
    assert_eq!(
        dense.scalar(1, &unsupported).unwrap(),
        Some(CellValue::Number(1.5))
    );
    assert_eq!(
        sheet.read_scalar(at("B1"), &unsupported).unwrap(),
        Some(CellValue::Number(1.5))
    );
    assert_eq!(book.to_bytes().unwrap(), input);
}

#[test]
fn scalar_classifier_fixture_parity() {
    use ooxml_xlsx::{ScalarDates, ScalarOptions};

    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures/xlsx");
    let mut dirs = vec![root.clone()];
    let mut paths = Vec::new();
    while let Some(directory) = dirs.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path
                .extension()
                .is_some_and(|ext| ext == "xlsx" || ext == "xlsm")
            {
                paths.push(path);
            }
        }
    }
    paths.sort();
    let mut opened = 0;
    let mut stored = 0;
    let mut probes = 0;
    let mut unstored = 0;
    let mut differences = std::collections::BTreeSet::new();
    for path in &paths {
        let fixture = path.strip_prefix(&root).unwrap().display();
        let mut book = match Workbook::from_bytes(std::fs::read(path).unwrap()) {
            Ok(book) => book,
            Err(error) => {
                eprintln!("{fixture}: open refused: {error}");
                continue;
            }
        };
        opened += 1;
        for index in 0..book.sheet_names().count() {
            let mut sheet = match book.worksheet_by_index(index) {
                Ok(sheet) => sheet,
                Err(error) => {
                    eprintln!("{fixture}: sheet {index}: {error}");
                    continue;
                }
            };
            let legacy = legacy_guards(&sheet).map_err(error_signature);
            let merges = sheet.merged_ranges();
            assert_eq!(sheet.scalar_guards().map_err(error_signature), legacy);
            let all_cells = sheet
                .cells()
                .filter_map(Result::ok)
                .map(|cell| cell.index())
                .collect::<Vec<_>>();
            stored += all_cells.len();
            // Probe empty and unindexable sheets as well.
            let mut positions = if all_cells.is_empty() {
                vec![at("A1")]
            } else {
                all_cells
            };
            if let Ok(guards) = &legacy {
                let mut seen: std::collections::HashSet<_> = positions.iter().copied().collect();
                for guard in guards {
                    let coordinates = (guard.first.row..=guard.last.row).flat_map(|row| {
                        (guard.first.col..=guard.last.col).map(move |col| CellIndex { row, col })
                    });
                    // Bound the extra work even if a guard spans most of a sheet.
                    for at in coordinates.take(64) {
                        if seen.insert(at) {
                            positions.push(at);
                            unstored += 1;
                        }
                    }
                }
            }
            for at in positions {
                probes += 1;
                let one = CellRange {
                    first: at,
                    last: at,
                };
                let dense = [DateRead::Typed, DateRead::Serial]
                    .map(|dates| sheet.read_range(one, &options(dates, FormulaRead::Omit)));
                for allow_error in [false, true] {
                    for allow_merge_anchor in [false, true] {
                        for dates in [ScalarDates::Serial, ScalarDates::Unsupported] {
                            let opts = ScalarOptions {
                                allow_error,
                                dates,
                                allow_merge_anchor,
                            };
                            let expected = match &legacy {
                                Ok(guards) => legacy_scalar(&mut sheet, guards, &merges, at, &opts)
                                    .map_err(error_signature),
                                Err(error) => Err(error.clone()),
                            };
                            let actual = sheet.read_scalar(at, &opts).map_err(error_signature);
                            assert_eq!(
                                actual,
                                expected,
                                "{fixture}: {}!{at}, {opts:?}",
                                sheet.name()
                            );
                            for read in &dense {
                                let actual = match read {
                                    Ok(read) => read.scalar(0, &opts).map_err(error_signature),
                                    Err(error) => Err((error.kind(), error.to_string())),
                                };
                                if actual != expected {
                                    differences.insert(format!(
                                        "{fixture}: {}!{at}: {expected:?} vs {actual:?}",
                                        sheet.name()
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "{} files, {opened} opened, {stored} stored cells, {probes} coordinates ({unstored} extra unstored guarded), {} distinct differences",
        paths.len(),
        differences.len()
    );
    for difference in &differences {
        eprintln!("{difference}");
    }
    assert!(differences.is_empty());
}

#[test]
fn scalar_range_skips_cell_validation_outside_its_rectangle() {
    use ooxml_xlsx::{CellValue, ScalarOptions};

    let input = worksheet(
        concat!(
            "<row r='1'><c r='A1'><v>42</v></c></row>",
            "<row r='2'><c r='A2' t='inlineStr'><is>",
            "<mc:AlternateContent xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'>",
            "<mc:Fallback><t>alternate</t></mc:Fallback></mc:AlternateContent>",
            "</is></c></row>",
        ),
        "",
    );
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let mut sheet = book.worksheet().unwrap();
    let expected = error_signature(legacy_guards(&sheet).unwrap_err());
    let opts = ScalarOptions::default();
    assert_eq!(error_signature(sheet.read_scalar(at("A1"), &opts).unwrap_err()), expected);
    let read = sheet.read_range(range("A1"), &ReadOptions::default()).unwrap();
    assert_eq!(read.scalar(0, &opts).unwrap(), Some(CellValue::Number(42.0)));
    std::assert_matches!(read.scalar(1, &opts), Err(Error::InvalidArgument { .. }));
    assert_eq!(book.to_bytes().unwrap(), input);
}

#[test]
fn scalar_merge_anchor_exception_keeps_other_guards() {
    use ooxml_xlsx::ScalarOptions;

    let input = worksheet(
        "<row r='1'><c r='A1'><v>42</v></c></row>",
        "<mergeCells count='2'><mergeCell ref='A1:B1'/><mergeCell ref='A1:B1'/></mergeCells>",
    );
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let mut sheet = book.worksheet().unwrap();
    let opts = ScalarOptions { allow_merge_anchor: true, ..ScalarOptions::default() };
    assert_eq!(sheet.read_scalar(at("A1"), &opts).unwrap(), None);
    let dense = sheet.read_range(range("A1"), &ReadOptions::default()).unwrap();
    assert_eq!(dense.scalar(0, &opts).unwrap(), None);
    assert_eq!(book.to_bytes().unwrap(), input);
}

#[test]
fn scalar_snapshots_reject_wrong_sheet_stale_generation_and_blocked_census() {
    use ooxml_xlsx::{ScalarGuards, ScalarOptions, Worksheet};

    let opts = ScalarOptions::default();
    let cell = at("A1");
    let check = |sheet: &mut Worksheet<'_>, guards: &ScalarGuards, expected| {
        for error in [
            sheet.scalar_guard_contains(guards, cell, false).unwrap_err(),
            sheet.read_guarded_scalar(guards, cell, &opts).unwrap_err(),
            sheet.check_scalar_edit(guards, cell, &opts, true).unwrap_err(),
        ] {
            assert_eq!(error.kind(), expected);
        }
    };
    let input = common::p1::book(&[("First", ""), ("Second", "")], "", "");
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let guards = book.worksheet_by_index(0).unwrap().scalar_guard_snapshot().unwrap();
    check(&mut book.worksheet_by_index(1).unwrap(), &guards, "InvalidArgument");
    assert_eq!(book.to_bytes().unwrap(), input);

    // A separate workbook can have the same sheet index and generation.
    let mut other = Workbook::from_bytes(input.clone()).unwrap();
    check(&mut other.worksheet_by_index(0).unwrap(), &guards, "InvalidArgument");
    assert_eq!(other.to_bytes().unwrap(), input);

    let mut sheet = book.worksheet_by_index(0).unwrap();
    sheet.merge("A1:B1").unwrap();
    let edited = book.to_bytes().unwrap();
    check(&mut book.worksheet_by_index(0).unwrap(), &guards, "InvalidArgument");
    assert_eq!(book.to_bytes().unwrap(), edited);

    let blocked_input = worksheet("<row r='1'><c r='A1' cm='1'><v>7</v></c></row>", "");
    let mut blocked = Workbook::from_bytes(blocked_input.clone()).unwrap();
    let mut sheet = blocked.worksheet().unwrap();
    let expected = error_signature(legacy_guards(&sheet).unwrap_err());
    assert_eq!(error_signature(sheet.scalar_guard_snapshot().unwrap_err()), expected);
    check(&mut sheet, &guards, expected.0);
    assert_eq!(error_signature(sheet.read_guarded_scalar(&guards, cell, &opts).unwrap_err()), expected);
    assert_eq!(book.to_bytes().unwrap(), edited);
    assert_eq!(blocked.to_bytes().unwrap(), blocked_input);
}

#[test]
fn scalar_classifier_guard_rectangle_parity() {
    use ooxml_xlsx::{ScalarDates, ScalarOptions};

    let input = worksheet(
        concat!(
            "<row r='1'><c r='A1'><v>42</v></c>",
            "<c r='E1'><f t='array' ref='E1:F3'>ROW(E1:F3)</f><v>1</v></c></row>",
        ),
        "<mergeCells count='2'><mergeCell ref='A1:C3'/><mergeCell ref='B2:D4'/></mergeCells>",
    );
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let mut sheet = book.worksheet().unwrap();
    let guards = legacy_guards(&sheet).unwrap();
    let merges = sheet.merged_ranges();
    let mut absent = std::collections::BTreeSet::new();
    let mut differences = 0;
    // Each rectangle clips at least one merge. Both include overlapping
    // merge coordinates and unstored array result coordinates.
    let rectangles = [range("B1:F3"), range("A2:E4")];
    for rect in rectangles {
        let dense = [DateRead::Typed, DateRead::Serial].map(|dates| {
            sheet.read_range(rect, &options(dates, FormulaRead::Omit)).unwrap()
        });
        for row in rect.first.row..=rect.last.row {
            for col in rect.first.col..=rect.last.col {
                let at = CellIndex { row, col };
                let index = ((row - rect.first.row) * dense[0].width + col - rect.first.col) as usize;
                if !dense[0].cells[index].stored && guards.iter().any(|guard| guard.contains(at)) {
                    absent.insert(at);
                }
                for allow_error in [false, true] {
                    for allow_merge_anchor in [false, true] {
                        for dates in [ScalarDates::Serial, ScalarDates::Unsupported] {
                            let opts = ScalarOptions { allow_error, dates, allow_merge_anchor };
                            let expected = legacy_scalar(&mut sheet, &guards, &merges, at, &opts).unwrap();
                            let actual = [
                                sheet.read_scalar(at, &opts).unwrap(),
                                dense[0].scalar(index, &opts).unwrap(),
                                dense[1].scalar(index, &opts).unwrap(),
                            ];
                            for value in actual {
                                if value != expected {
                                    differences += 1;
                                    eprintln!("{rect} {at} {opts:?}: {expected:?} vs {value:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    eprintln!("{} rectangles, {} distinct unstored guarded coordinates, {differences} differences", rectangles.len(), absent.len());
    assert_eq!(differences, 0);
    assert_eq!(book.to_bytes().unwrap(), input);
}
