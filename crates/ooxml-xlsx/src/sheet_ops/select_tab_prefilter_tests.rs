//! `select_tab`'s prefilter (`scan::lacks_tab_selected`): a worksheet that is not to be
//! selected, has no staged or parsed tree and whose raw bytes cannot spell `tabSelected` is
//! not parsed. Every case runs with the prefilter on and off (`TAB_OFF`, main's path) and the
//! two must agree: the output bytes, or the refusal and an unchanged package.

use super::scan::prefilter_mode::{TAB_OFF, TAB_SKIPS};
use super::scan_prefilter_tests::{book, hex};
use crate::{SheetState, Workbook};

/// What is written into every worksheet but `Data` (the deleted one), after its `sheetData`.
fn spellings() -> Vec<&'static str> {
    vec![
        "",
        r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews>"#,
        r#"<sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews>"#,
        r#"<sheetViews><sheetView tabSelected="true" workbookViewId="0"/></sheetViews>"#,
        r#"<sheetViews><sheetView tabSelected=" 1 " workbookViewId="0"/></sheetViews>"#,
        r#"<sheetViews><sheetView tabSelected="0" workbookViewId="0"/></sheetViews>"#,
        r#"<sheetViews><sheetView workbookViewId="0"/><sheetView tabSelected="1" workbookViewId="1"/></sheetViews>"#,
        r#"<sheetViews><sheetView xmlns:x="urn:x" x:tabSelected="1" workbookViewId="0"/></sheetViews>"#,
        r#"<sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><!--c-->"#,
        r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews><!--tabSelected-->"#,
        r#"<sheetViews><sheetView tabSel&#101;cted="1" workbookViewId="0"/></sheetViews>"#,
        r#"<sheetViews><sheetView _x0074_abSelected="1" workbookViewId="0"/></sheetViews>"#,
        r#"<extLst><ext uri="urn:x"><t>tabSelected</t></ext></extLst>"#,
        r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews><?pi tabSelected?>"#,
    ]
}

/// `book` with a DOCTYPE in `Other`'s part, or a workbook view naming `active`.
fn case(f: &str, active: Option<u32>, doctype: bool) -> Vec<u8> {
    let data = r#"<row r="1"><c r="A1"><v>1</v></c></row>"#;
    let bytes = book(&[("Host", "", f), ("Data", data, ""), ("Other", "", f), ("Last", "", f)], "", &[]);
    let mut edits: Vec<(&str, String, String)> = Vec::new();
    if let Some(a) = active {
        edits.push(("xl/workbook.xml", "<sheets>".into(), format!(r#"<bookViews><workbookView activeTab="{a}"/></bookViews><sheets>"#)));
    }
    if doctype {
        edits.push(("xl/worksheets/sheet3.xml", "<worksheet ".into(), "<!DOCTYPE worksheet><worksheet ".into()));
    }
    patch(&bytes, &edits)
}

/// `bytes` with each `(part, from, to)` replaced once.
fn patch(bytes: &[u8], edits: &[(&str, String, String)]) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let name = e.name().unwrap().into_owned();
        let mut body = String::new();
        e.read_to_string(&mut body).unwrap();
        for (part, from, to) in edits {
            if *part == name {
                assert!(body.contains(from.as_str()), "{name}: no {from}");
                body = body.replacen(from.as_str(), to, 1);
            }
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(body.as_bytes()).unwrap();
    }
    out.finish().unwrap().into_inner()
}

type Op = fn(&mut Workbook) -> crate::Result<()>;

const OPS: [(&str, Op); 3] = [
    ("delete Data", |wb| wb.delete_sheet("Data").map(drop)),
    ("hide Data", |wb| wb.set_sheet_state("Data", SheetState::Hidden)),
    ("hide Host", |wb| wb.set_sheet_state("Host", SheetState::Hidden)),
];

fn outcome(input: &[u8], op: Op) -> String {
    let Ok(mut wb) = Workbook::from_bytes(input.to_vec()) else { return "open refused".to_owned() };
    let before = wb.to_bytes().unwrap();
    match op(&mut wb) {
        Ok(()) => {
            let out = wb.to_bytes().unwrap();
            let changed = ["xl/worksheets/sheet1.xml", "xl/worksheets/sheet3.xml", "xl/worksheets/sheet4.xml"]
                .iter()
                .filter(|p| part(&out, p) != part(&before, p))
                .count();
            format!("ok {changed} {}", hex(&out))
        }
        Err(e) => {
            // Err => byte-identical
            assert_eq!(wb.to_bytes().unwrap(), before, "a refused op changed the package: {e}");
            format!("err {e}")
        }
    }
}

fn part(zip_bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).unwrap();
    let mut e = z.by_name(name).ok()?;
    let mut v = Vec::new();
    e.read_to_end(&mut v).unwrap();
    Some(v)
}

fn run_corpus(off: bool) -> Vec<(String, String)> {
    TAB_OFF.with(|m| m.set(off));
    let mut out = Vec::new();
    for f in spellings() {
        for active in [None, Some(0), Some(1), Some(2), Some(3)] {
            for doctype in [false, true] {
                for (name, op) in OPS {
                    out.push((format!("{name} active {active:?} doctype {doctype} {f:?}"), outcome(&case(f, active, doctype), op)));
                }
            }
        }
    }
    TAB_OFF.with(|m| m.set(false));
    out
}

#[test]
fn select_tab_prefilter_agrees_with_the_parse_on_the_fixed_corpus() {
    let reference = run_corpus(true);
    let count = |p: &dyn Fn(&str) -> bool| reference.iter().filter(|(_, o)| p(o)).count();
    let (refused, opened) = (count(&|o| o.starts_with("err")), count(&|o| o != "open refused"));
    // the corpus has teeth: worksheets lose `tabSelected`, the active one gains it, and the
    // DOCTYPE part is refused (the prefilter must not skip it)
    let (removed, many) = (count(&|o| o.starts_with("ok 1 ") || o.starts_with("ok 2 ")), count(&|o| o.starts_with("ok 2 ") || o.starts_with("ok 3 ")));
    assert!(opened == reference.len() && refused > 20 && removed > 20 && many > 5, "{refused} refused, {removed} with one or two sheets changed, {many} with two or more, {opened} opened of {}", reference.len());
    assert!(reference.iter().any(|(_, o)| o.starts_with("err") && o.contains("DTD")), "a DOCTYPE refusal occurs");
    let skips = TAB_SKIPS.get();
    let on = run_corpus(false);
    let skipped = TAB_SKIPS.get() - skips;
    eprintln!("select_tab skipped {skipped} parses");
    assert!(skipped > 50, "the prefilter skipped {skipped} parses");
    let diffs: Vec<String> = on.iter().zip(&reference).filter(|(a, b)| a.1 != b.1).map(|(a, b)| format!("{}: on {} / off {}", a.0, a.1, b.1)).collect();
    assert!(diffs.is_empty(), "the prefilter changed the outcome of: {diffs:#?}");
}

#[test]
fn the_select_tab_prefilter_is_not_vacuous() {
    use super::scan::lacks_tab_selected;
    assert!(lacks_tab_selected(br#"<worksheet><sheetViews><sheetView workbookViewId="0"/></sheetViews></worksheet>"#));
    assert!(!lacks_tab_selected(br#"<worksheet><sheetViews><sheetView tabSelected="1"/></sheetViews></worksheet>"#));
    assert!(!lacks_tab_selected(b"<!DOCTYPE worksheet><worksheet/>"));
    assert!(!lacks_tab_selected(b"<worksheet>\xff</worksheet>"));
}


