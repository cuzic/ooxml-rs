use std::io::Read;
use std::time::{Duration, UNIX_EPOCH};

use calamine::Reader;
use proptest::prelude::*;

use super::*;

fn options(strings: RowStrings, deflate_level: u8) -> RowWriterOptions {
    RowWriterOptions { strings, deflate_level, created: Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)) }
}

fn writer(strings: RowStrings) -> RowWriter {
    RowWriter::with_options(options(strings, 6)).unwrap()
}

const BOTH: [RowStrings; 2] = [RowStrings::Shared, RowStrings::Inline];

fn inflated(zip: &[u8], name: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    let mut out = Vec::new();
    archive.by_name(name).unwrap().read_to_end(&mut out).unwrap();
    out
}

fn calamine_sheet(bytes: &[u8], name: &str) -> calamine::Range<calamine::Data> {
    let mut book: calamine::Xlsx<_> = calamine::open_workbook_from_rs(std::io::Cursor::new(bytes.to_vec())).unwrap();
    book.worksheet_range(name).unwrap()
}

#[test]
fn values_read_back_through_workbook_and_calamine() {
    for strings in BOTH {
        let mut w = writer(strings);
        let a = w.add_sheet("Data").unwrap();
        let b = w.add_sheet("Other").unwrap();
        w.append_row(a, [RowValue::from("name <&> \r x"), RowValue::from(1.5), RowValue::from(true), RowValue::error("#N/A"), RowValue::empty(), RowValue::from(-3)]).unwrap();
        w.write_row(a, 4, [(2, RowValue::from("late")), (5, RowValue::from(1e20))], RowOptions { height: Some(20.0), hidden: true, outline_level: 2, collapsed: true }).unwrap();
        w.append_row(b, [RowValue::from("name <&> \r x")]).unwrap();
        let bytes = w.finish().unwrap();

        let mut book = Workbook::from_bytes(bytes.clone()).unwrap();
        assert_eq!(book.worksheet_names().collect::<Vec<_>>(), ["Data", "Other"]);
        let sheet = book.worksheet_by_name("Data").unwrap();
        assert_eq!(sheet.cell(0, 0).unwrap().unwrap().value().unwrap(), CellValue::String("name <&> \r x".into()));
        assert_eq!(sheet.cell(0, 1).unwrap().unwrap().value().unwrap(), CellValue::Number(1.5));
        assert_eq!(sheet.cell(0, 2).unwrap().unwrap().value().unwrap(), CellValue::Bool(true));
        assert_eq!(sheet.cell(0, 3).unwrap().unwrap().value().unwrap(), CellValue::Error("#N/A".into()));
        assert!(sheet.cell(0, 4).unwrap().is_none(), "an unstyled empty cell writes nothing");
        assert_eq!(sheet.cell(0, 5).unwrap().unwrap().value().unwrap(), CellValue::Number(-3.0));
        assert_eq!(sheet.cell(4, 2).unwrap().unwrap().value().unwrap(), CellValue::String("late".into()));
        assert_eq!(sheet.cell(4, 5).unwrap().unwrap().value().unwrap(), CellValue::Number(1e20));

        let range = calamine_sheet(&bytes, "Data");
        assert_eq!(range.start(), Some((0, 0)));
        assert_eq!(range.end(), Some((4, 5)));
        assert_eq!(range.get_value((0, 0)), Some(&calamine::Data::String("name <&> \r x".into())));
        assert_eq!(range.get_value((0, 1)), Some(&calamine::Data::Float(1.5)));
        assert_eq!(range.get_value((0, 2)), Some(&calamine::Data::Bool(true)));
        assert_eq!(range.get_value((4, 2)), Some(&calamine::Data::String("late".into())));
        let sheet1 = String::from_utf8(sheet_text(&bytes)).unwrap();
        assert!(sheet1.contains(r#"<dimension ref="A1:F5"/>"#), "{sheet1}");
        assert!(sheet1.contains(r#"<row r="5" ht="20" customHeight="1" hidden="1" outlineLevel="2" collapsed="1">"#), "{sheet1}");
        let has_sst = Workbook::from_bytes(bytes.clone()).unwrap().package().contains(SST_PART);
        assert_eq!(has_sst, strings == RowStrings::Shared);
        // the result edits like any workbook
        let mut book = Workbook::from_bytes(bytes).unwrap();
        book.worksheet_by_name("Other").unwrap().cell_mut(1, 0).unwrap().set_number(7.0).unwrap();
        Workbook::from_bytes(book.to_bytes().unwrap()).unwrap();
    }
}

#[test]
fn a_sheet_with_no_cell_keeps_a1() {
    let mut w = writer(RowStrings::Inline);
    let s = w.add_sheet("S").unwrap();
    w.write_row(s, 3, [], RowOptions { hidden: true, ..RowOptions::default() }).unwrap();
    let bytes = w.finish().unwrap();
    let text = String::from_utf8(sheet_text(&bytes)).unwrap();
    assert!(text.contains(r#"<dimension ref="A1"/>"#) && text.contains(r#"<row r="4" hidden="1"></row>"#), "{text}");
}

/// A call that is refused, with the calls around it.
type Bad = Box<dyn Fn(&mut RowWriter, SheetId) -> Result<()>>;

fn refusals() -> Vec<(&'static str, Bad)> {
    let row = |cells: Vec<(u32, RowValue)>, options: RowOptions, at: u32| -> Bad {
        Box::new(move |w, s| w.write_row(s, at, cells.clone(), options))
    };
    let none = RowOptions::default();
    vec![
        ("duplicate sheet", Box::new(|w, _| w.add_sheet("A").map(drop))),
        ("empty sheet name", Box::new(|w, _| w.add_sheet("").map(drop))),
        ("row not above the last", row(vec![(0, "fresh string".into())], none, 1)),
        ("row equal to the last", row(vec![(0, "fresh string".into())], none, 1)),
        ("columns out of order", row(vec![(1, "fresh string".into()), (0, 1.0.into())], none, 5)),
        ("duplicate column", row(vec![(0, "fresh string".into()), (0, 1.0.into())], none, 5)),
        ("column past the last", row(vec![(0, "fresh string".into()), (16_384, 1.0.into())], none, 5)),
        ("row past the last", row(vec![(0, "fresh string".into())], none, 1_048_576)),
        ("NaN after a fresh string", row(vec![(0, "fresh string".into()), (1, f64::NAN.into())], none, 5)),
        ("infinity", row(vec![(0, "fresh string".into()), (1, f64::INFINITY.into())], none, 5)),
        ("string too long", row(vec![(0, "fresh string".into()), (1, "x".repeat(32_768).into())], none, 5)),
        ("bad error text", row(vec![(0, "fresh string".into()), (1, RowValue::error("#BOGUS"))], none, 5)),
        ("height", row(vec![(0, "fresh string".into())], RowOptions { height: Some(410.0), ..none }, 5)),
        ("height NaN", row(vec![(0, "fresh string".into())], RowOptions { height: Some(f64::NAN), ..none }, 5)),
        ("outline level", row(vec![(0, "fresh string".into())], RowOptions { outline_level: 8, ..none }, 5)),
        ("a sheet id of another writer", {
            let mut other = RowWriter::new().unwrap();
            let foreign = other.add_sheet("A").unwrap();
            Box::new(move |w, _| w.append_row(foreign, ["fresh string".into()]))
        }),
    ]
}

/// S, then `bad`, then T.
fn run(strings: RowStrings, level: u8, limit: Option<u64>, bad: Option<(&str, &Bad)>) -> Vec<u8> {
    let mut w = RowWriter::with_options(options(strings, level)).unwrap();
    if let Some(limit) = limit {
        w = w.with_limit(limit);
    }
    let a = w.add_sheet("A").unwrap();
    w.append_row(a, ["kept".into(), 1.0.into()]).unwrap();
    w.append_row(a, ["kept".into(), 2.0.into()]).unwrap();
    if let Some((name, bad)) = bad {
        assert!(bad(&mut w, a).is_err(), "{name} was not refused");
    }
    w.append_row(a, ["after".into(), 3.0.into()]).unwrap();
    let b = w.add_sheet("B").unwrap();
    w.append_row(b, ["more".into()]).unwrap();
    w.finish().unwrap()
}

#[test]
fn a_refused_call_leaves_the_writer_unchanged() {
    for strings in BOTH {
        let plain = run(strings, 6, None, None);
        for (name, bad) in refusals() {
            assert!(run(strings, 6, None, Some((name, &bad))) == plain, "{name} ({strings:?}) changed the output");
        }
        assert!(plain == run(strings, 6, None, None), "the same calls give the same bytes");
    }
}

#[test]
fn the_size_limit_refuses_a_row_and_gives_back_its_strings() {
    for strings in BOTH {
        // each kept row is below 100 bytes; the sheet's total may not reach the limit
        let limit = 400;
        let big: Bad = Box::new(|w, s| w.append_row(s, std::iter::once("a fresh string".into()).chain((0..60).map(|i| f64::from(i).into()))));
        let plain = run(strings, 6, Some(limit), None);
        assert!(run(strings, 6, Some(limit), Some(("big", &big))) == plain, "{strings:?}");
    }
    // the row whose text reaches the limit is refused, the one below it is not
    let mut w = writer(RowStrings::Inline).with_limit(1000);
    let s = w.add_sheet("A").unwrap();
    let mut written = 0;
    while w.append_row(s, [1.0.into()]).is_ok() {
        written += 1;
    }
    let bytes = w.finish().unwrap();
    let text = String::from_utf8(sheet_text(&bytes)).unwrap();
    let rows = text.matches("<row ").count();
    assert_eq!(rows, written);
    let body = text.split("<sheetData>").nth(1).unwrap().split("</sheetData>").next().unwrap();
    assert!(body.len() < 1000 && body.len() + 40 >= 1000, "{} bytes of rows for a limit of 1000", body.len());
}

#[test]
fn finish_without_a_sheet_gives_the_writer_back() {
    for strings in BOTH {
        let w = writer(strings);
        let FinishError::Refused { error, writer: mut w } = w.finish().unwrap_err() else { panic!("not refused") };
        assert!(matches!(error, Error::InvalidArgument { .. }), "{error:?}");
        let s = w.add_sheet("A").unwrap();
        w.append_row(s, ["x".into()]).unwrap();
        let mut fresh = writer(strings);
        let s = fresh.add_sheet("A").unwrap();
        fresh.append_row(s, ["x".into()]).unwrap();
        assert!(w.finish().unwrap() == fresh.finish().unwrap());
    }
}

#[test]
fn a_panic_in_a_call_poisons_the_writer() {
    let mut w = writer(RowWriterOptions::default().strings);
    let s = w.add_sheet("A").unwrap();
    let panicking = std::iter::from_fn(|| -> Option<RowValue> { panic!("caller's iterator") });
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| w.append_row(s, panicking)));
    assert!(caught.is_err());
    assert!(matches!(w.append_row(s, [RowValue::from(1.0)]), Err(Error::Poisoned(_))));
    assert!(matches!(w.add_sheet("B"), Err(Error::Poisoned(_))));
    assert!(matches!(w.finish(), Err(FinishError::Refused { error: Error::Poisoned(_), .. })));
}

#[test]
fn a_level_above_nine_is_refused() {
    assert!(RowWriter::with_options(options(RowStrings::Shared, 10)).is_err());
}

/// Rows of a few cells, enough of them for several deflate groups; sheets given in turn or interleaved.
fn fill(w: &mut RowWriter, s: &[SheetId], rows: u32, interleaved: bool) {
    let row = |sheet: usize, n: u32| -> Vec<RowValue> {
        vec![format!("s{sheet} r{n}").into(), f64::from(n).into(), (n % 3 == 0).into()]
    };
    if interleaved {
        for n in 0..rows {
            for (i, &sheet) in s.iter().enumerate() {
                w.append_row(sheet, row(i, n)).unwrap();
            }
        }
    } else {
        for (i, &sheet) in s.iter().enumerate() {
            for n in 0..rows {
                w.append_row(sheet, row(i, n)).unwrap();
            }
        }
    }
}

#[test]
fn interleaved_sheets_equal_sequential_ones() {
    for strings in BOTH {
        let build = |interleaved| {
            let mut w = writer(strings);
            let ids = [w.add_sheet("A").unwrap(), w.add_sheet("B").unwrap()];
            fill(&mut w, &ids, 2500, interleaved);
            w.finish().unwrap()
        };
        // Shared strings are numbered in call order, so only Inline is equal byte for byte
        if strings == RowStrings::Inline {
            assert!(build(true) == build(false));
        } else {
            let (a, b) = (build(true), build(false));
            for name in ["A", "B"] {
                assert!(calamine_sheet(&a, name).rows().eq(calamine_sheet(&b, name).rows()));
                assert_eq!(calamine_sheet(&a, name).rows().count(), 2500);
            }
        }
    }
}

/// The inflated text of the first sheet's part of a one-sheet output.
fn sheet_text(bytes: &[u8]) -> Vec<u8> {
    inflated(bytes, &first_sheet_part(bytes))
}

fn first_sheet_part(bytes: &[u8]) -> String {
    Workbook::from_bytes(bytes.to_vec()).unwrap().worksheet_part().to_owned()
}

/// §7: the sheet entry is what `Package` writes for the same text at the same level.
fn assert_entry_equals_package(bytes: &[u8], level: u8) {
    let text = sheet_text(bytes);
    let mut book = Workbook::from_bytes(bytes.to_vec()).unwrap();
    book.pkg.set_deflate_level(level).unwrap();
    let part = book.worksheet_part().to_owned();
    book.pkg.set_part(&part, text).unwrap();
    let expected = book.pkg.to_bytes().unwrap();
    assert!(bytes == expected.as_slice(), "the writer's bytes differ from Package's (level {level})");
}

/// A one-sheet workbook whose sheet text is `target` bytes, padded with long strings in the last row.
fn sheet_of_len(target: usize, level: u8) -> Vec<u8> {
    let build = |pad: usize| {
        let mut w = RowWriter::with_options(options(RowStrings::Inline, level)).unwrap();
        let s = w.add_sheet("A").unwrap();
        for n in 0..6000u32 {
            w.append_row(s, [f64::from(n).into(), f64::from(n * 3).into(), "row".into()]).unwrap();
        }
        let chunks: Vec<RowValue> = (0..pad.div_ceil(30_000)).map(|i| "p".repeat((pad - i * 30_000).min(30_000)).into()).collect();
        w.append_row(s, chunks).unwrap();
        w.finish().unwrap()
    };
    let mut pad = 0usize;
    for _ in 0..8 {
        let bytes = build(pad);
        let len = sheet_text(&bytes).len();
        if len == target {
            return bytes;
        }
        pad = (pad as i64 + target as i64 - len as i64).max(0) as usize;
    }
    panic!("cannot reach {target} bytes");
}

#[test]
fn the_sheet_entry_is_what_package_writes() {
    let mib = 1usize << 20;
    for level in [6u8, 3] {
        for target in [mib - 1, mib] {
            let bytes = sheet_of_len(target, level);
            assert_eq!(sheet_text(&bytes).len(), target);
            assert_entry_equals_package(&bytes, level);
        }
    }
    // streamed: more than 1 MiB of rows, several groups
    for level in [6u8, 0, 9] {
        let mut w = RowWriter::with_options(options(RowStrings::Shared, level)).unwrap();
        let s = w.add_sheet("A").unwrap();
        for n in 0..40_000u32 {
            w.append_row(s, [format!("name{n}").into(), f64::from(n).into(), 0.25.into(), true.into()]).unwrap();
        }
        let bytes = w.finish().unwrap();
        assert!(sheet_text(&bytes).len() > 2 * mib);
        assert_entry_equals_package(&bytes, level);
        assert_eq!(calamine_sheet(&bytes, "A").get_value((39_999, 0)), Some(&calamine::Data::String("name39999".into())));
    }
}

#[derive(Clone, Debug)]
enum Gen {
    Text(String),
    Num(f64),
    Bool(bool),
    Err(usize),
    Empty,
}

fn generated() -> impl Strategy<Value = Vec<(u32, Vec<(u32, Gen)>)>> {
    let value = prop_oneof![
        "[a-zA-Z0-9 <>&_]{0,12}".prop_map(Gen::Text),
        (-1e6f64..1e6).prop_map(Gen::Num),
        any::<bool>().prop_map(Gen::Bool),
        (0..7usize).prop_map(Gen::Err),
        Just(Gen::Empty),
    ];
    // rows ascend by the gaps, columns by theirs
    let row = (1..1500u32, prop::collection::vec((1..4u32, value), 0..6));
    prop::collection::vec(row, 0..12).prop_map(|rows| {
        let mut at = 0u32;
        rows.into_iter()
            .enumerate()
            .map(|(i, (gap, cells))| {
                at += if i == 0 { gap - 1 } else { gap };
                let mut column = 0;
                let cells = cells.into_iter().map(|(skip, v)| { column += skip; (column - 1, v) }).collect();
                (at, cells)
            })
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    #[test]
    fn generated_rows_read_back(rows in generated(), inline in any::<bool>()) {
        const ERRORS: [&str; 8] = ["#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A", "#GETTING_DATA"];
        let mut w = writer(if inline { RowStrings::Inline } else { RowStrings::Shared });
        let s = w.add_sheet("S").unwrap();
        for (row, cells) in &rows {
            let cells: Vec<(u32, RowValue)> = cells.iter().map(|(c, g)| (*c, match g {
                Gen::Text(t) => t.as_str().into(),
                Gen::Num(n) => (*n).into(),
                Gen::Bool(b) => (*b).into(),
                Gen::Err(e) => RowValue::error(ERRORS[*e]),
                Gen::Empty => RowValue::empty(),
            })).collect();
            w.write_row(s, *row, cells, RowOptions::default()).unwrap();
        }
        let bytes = w.finish().unwrap();
        let mut book = Workbook::from_bytes(bytes.clone()).unwrap();
        let sheet = book.worksheet_by_name("S").unwrap();
        let range = calamine_sheet(&bytes, "S");
        for (row, cells) in &rows {
            for (column, g) in cells {
                let got = sheet.cell(*row, *column).unwrap().map(|c| c.value().unwrap());
                let want = match g {
                    Gen::Text(t) => Some(CellValue::String(t.clone())),
                    Gen::Num(n) => Some(CellValue::Number(*n)),
                    Gen::Bool(b) => Some(CellValue::Bool(*b)),
                    Gen::Err(e) => Some(CellValue::Error(ERRORS[*e].into())),
                    Gen::Empty => None,
                };
                prop_assert_eq!(&got, &want);
                let at = (*row, *column);
                match g {
                    Gen::Text(t) if !t.is_empty() => prop_assert_eq!(range.get_value(at), Some(&calamine::Data::String(t.clone()))),
                    Gen::Num(n) => prop_assert_eq!(range.get_value(at), Some(&calamine::Data::Float(*n))),
                    Gen::Bool(b) => prop_assert_eq!(range.get_value(at), Some(&calamine::Data::Bool(*b))),
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn the_shared_string_table_counts_cells_and_distinct_strings() {
    let mut w = writer(RowStrings::Shared);
    let s = w.add_sheet("A").unwrap();
    w.append_row(s, ["x".into(), "y".into(), 1.0.into()]).unwrap();
    w.append_row(s, ["x".into(), "x".into()]).unwrap();
    let bytes = w.finish().unwrap();
    let sst = String::from_utf8(inflated(&bytes, SST_PART)).unwrap();
    assert!(sst.contains(r#"count="4" uniqueCount="2">"#), "{sst}");
}
