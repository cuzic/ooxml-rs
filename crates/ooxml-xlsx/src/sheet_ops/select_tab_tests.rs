//! `select_tab` parses every worksheet it may have to change, so a worksheet the parse refuses
//! keeps `set_sheet_state` refusing even when nothing else in the op reads that sheet
//! (PR #603 round 1 M1: a raw-byte prefilter had turned these refusals into `Ok`).

use super::scan_prefilter_tests::book;
use crate::{SheetState, Workbook};

/// What the parse refuses but a raw-byte scan for `tabSelected` does not see.
fn refused_by_the_parse() -> Vec<(&'static str, String)> {
    let deep = format!(r#"<extLst><ext uri="urn:x">{}{}</ext></extLst>"#, "<d>".repeat(300), "</d>".repeat(300));
    vec![("duplicated attribute", r#"<x a="1" a="2"/>"#.to_owned()), ("unbound prefix", "<x:y/>".to_owned()), ("depth", deep)]
}

#[test]
fn hiding_a_sheet_still_refuses_an_unparsable_worksheet_elsewhere() {
    let data = r#"<row r="1"><c r="A1"><v>1</v></c></row>"#;
    for (what, tail) in refused_by_the_parse() {
        // only `Last` (sheet4) holds it; neither hide reads `Last` but through `select_tab`
        let input = book(&[("Host", "", ""), ("Data", data, ""), ("Other", "", ""), ("Last", "", &tail)], "", &[]);
        for target in ["Data", "Host"] {
            let mut wb = Workbook::from_bytes(input.clone()).unwrap();
            let before = wb.to_bytes().unwrap();
            let r = wb.set_sheet_state(target, SheetState::Hidden);
            assert!(r.is_err(), "{what}: hide {target} accepted an unparsable worksheet");
            // Err => byte-identical
            assert_eq!(wb.to_bytes().unwrap(), before, "{what}: hide {target} changed the package");
        }
    }
}
