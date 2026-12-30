//! ADR-0039 M3 RT: `set_rich_string_declared` writes the run fonts a script declared and nothing else,
//! reads back through `declared_rich_text`, and a refusal leaves the save byte-identical.

use std::assert_matches;

use super::fixtures::package;
use crate::{CellIndex, CellRange, DECLARED_FONT_NAME, DECLARED_FONT_SIZE, DeclaredFont, Font, SheetRef};

fn blank() -> Font {
    Font { color: None, family: None, scheme: None, name: String::new(), ..Font::default() }
}

fn bold() -> Option<DeclaredFont> {
    Some(DeclaredFont { font: Font { bold: true, ..blank() }, fields: 0 })
}

fn italic_sz() -> Option<DeclaredFont> {
    Some(DeclaredFont { font: Font { italic: true, size: crate::FontSize::new(20.0).unwrap(), ..blank() }, fields: DECLARED_FONT_SIZE })
}

fn runs(v: Vec<(Option<DeclaredFont>, &str)>) -> Vec<(Option<DeclaredFont>, String)> {
    v.into_iter().map(|(f, t)| (f, t.to_owned())).collect()
}

fn a1() -> CellIndex {
    CellIndex { row: 0, col: 0 }
}

type Runs = Vec<(String, Option<DeclaredFont>)>;

fn read(j: &mut crate::Journal) -> Vec<(CellIndex, Runs)> {
    j.declared_rich_text(SheetRef::Index(0), CellRange { first: a1(), last: CellIndex { row: 9, col: 9 } }).unwrap()
}

fn sheet_xml(bytes: &[u8]) -> String {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut s).unwrap();
    s
}

fn sst_xml(bytes: &[u8]) -> String {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name("xl/sharedStrings.xml").unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn declared_run_fonts_are_written_as_declared_and_read_back() {
    let want = runs(vec![(bold(), "ab"), (None, "c"), (italic_sz(), "d")]);
    // a workbook with a shared-string table (one `si` of runs), and one without (an inline `is`)
    let with_sst = package(&[("Sheet1", "<sheetData><row r=\"2\"><c r=\"A2\"><v>1</v></c></row></sheetData>".into())], &["x".into()], None, "");
    let mut no_sst = rust_xlsxwriter::Workbook::new();
    no_sst.add_worksheet().write_number(1, 0, 1.0).unwrap();
    for (bytes, sst) in [(with_sst, true), (no_sst.save_to_buffer().unwrap(), false)] {
        let mut j = crate::Journal::from_bytes(bytes).unwrap();
        j.set_rich_string_declared(SheetRef::Index(0), a1(), &want).unwrap();
        let saved = j.to_bytes().unwrap();
        let xml = if sst { sst_xml(&saved) } else { sheet_xml(&saved) };
        // neither a name nor a size for the bold run, the size alone for the italic one
        assert!(xml.contains("<r><rPr><b/></rPr><t>ab</t></r><r><t>c</t></r><r><rPr><i/><sz val=\"20\"/></rPr><t>d</t></r>"), "{xml}");
        let expect = vec![(a1(), want.iter().map(|(f, t)| (t.clone(), f.clone())).collect::<Vec<_>>())];
        assert_eq!(read(&mut j), expect);
        assert_eq!(read(&mut crate::Journal::from_bytes(saved).unwrap()), expect);
    }
}

#[test]
fn a_plain_string_has_no_runs() {
    let mut j = crate::Journal::new().unwrap();
    j.write_cells(SheetRef::Index(0), &[(a1(), crate::CellWrite::String("plain"))]).unwrap();
    assert!(read(&mut j).is_empty());
}

#[test]
fn a_refused_rich_write_changes_nothing() {
    let mut j = crate::Journal::new().unwrap();
    j.set_rich_string_declared(SheetRef::Index(0), a1(), &runs(vec![(bold(), "keep")])).unwrap();
    let before = j.to_bytes().unwrap();
    let seq = j.current_seq();
    let long = "x".repeat(32_768);
    let cases: Vec<(&str, crate::Result<()>)> = vec![
        ("no runs", j.set_rich_string_declared(SheetRef::Index(0), a1(), &[])),
        ("an empty run", j.set_rich_string_declared(SheetRef::Index(0), a1(), &runs(vec![(bold(), "a"), (None, "")]))),
        ("too long", j.set_rich_string_declared(SheetRef::Index(0), a1(), &runs(vec![(None, &long)]))),
        ("a missing sheet", j.set_rich_string_declared(SheetRef::Name("Nope"), a1(), &runs(vec![(None, "a")]))),
        (
            "an invalid font",
            j.set_rich_string_declared(SheetRef::Index(0), a1(), &[(Some(DeclaredFont { font: Font { size: crate::FontSize::new(20.0).unwrap(), name: "x".repeat(300), ..blank() }, fields: DECLARED_FONT_NAME }), "a".into())]),
        ),
    ];
    for (what, r) in cases {
        assert!(r.is_err(), "{what}");
    }
    assert_matches!(j.set_rich_string_declared(SheetRef::Name("Nope"), a1(), &runs(vec![(None, "a")])), Err(crate::Error::NoSuchSheet(_)));
    assert_eq!((j.to_bytes().unwrap(), j.current_seq()), (before, seq), "Err => byte-identical, nothing logged");
}

#[test]
fn a_later_write_replaces_the_runs() {
    let mut j = crate::Journal::new().unwrap();
    j.set_rich_string_declared(SheetRef::Index(0), a1(), &runs(vec![(bold(), "a"), (None, "b")])).unwrap();
    j.set_rich_string_declared(SheetRef::Index(0), a1(), &runs(vec![(italic_sz(), "z")])).unwrap();
    let got = read(&mut j);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].1.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), ["z"]);
    j.write_cells(SheetRef::Index(0), &[(a1(), crate::CellWrite::Number(1.0))]).unwrap();
    assert!(read(&mut j).is_empty());
}
