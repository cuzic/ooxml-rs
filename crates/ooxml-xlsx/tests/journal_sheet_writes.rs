//! ADR-0039 G-W1..G-W4: the public style, merge, dimension and pane writes of the Journal.

use std::assert_matches;

use ooxml_xlsx::{
    Border, CellIndex, CellRange, CellWrite, Color, Error, Fill, Font, Journal, SheetRef, Side,
    Workbook,
};

fn at(row: u32, col: u32) -> CellIndex {
    CellIndex { row, col }
}

fn rng(a1: &str) -> CellRange {
    CellRange::parse(a1).unwrap()
}

fn s1<'a>() -> SheetRef<'a> {
    SheetRef::Name("Sheet1")
}

/// `Journal::new` at a fixed time: `Workbook::new` stamps docProps/core.xml with the wall
/// clock, so two Journals made across a second boundary differ (#822).
fn new_journal() -> Journal {
    Journal::from_bytes(Workbook::new_at(std::time::UNIX_EPOCH).unwrap().to_bytes().unwrap()).unwrap()
}

fn sheet_xml(j: &mut Journal) -> String {
    let bytes = j.to_bytes().unwrap();
    let pkg = ooxml_core::Package::from_bytes(bytes).unwrap();
    String::from_utf8(pkg.read_part("xl/worksheets/sheet1.xml").unwrap().to_vec()).unwrap()
}

fn styles_xml(j: &mut Journal) -> String {
    let pkg = ooxml_core::Package::from_bytes(j.to_bytes().unwrap()).unwrap();
    String::from_utf8(pkg.read_part("xl/styles.xml").unwrap().to_vec()).unwrap()
}

fn red() -> Color {
    Color::Rgb(0xFFFF0000)
}

#[test]
fn style_writes_reach_the_xml() {
    let font = Font { name: "Arial".into(), bold: true, ..Font::default() };
    let fill = Fill::Pattern { pattern: "solid".into(), fg: Some(red()), bg: None };
    let side = Side { style: "thin".into(), color: None };
    let border = Border { left: Some(side.clone()), ..Border::default() };
    let cells = [at(0, 0), at(1, 1)];

    let mut j = new_journal();
    j.set_font(s1(), &cells, &font).unwrap();
    j.set_fill(s1(), &cells, &fill).unwrap();
    j.set_border(s1(), &cells, &border).unwrap();
    j.set_num_format(s1(), &cells, "0.000").unwrap();

    let styles = styles_xml(&mut j);
    // one final xf carries all four patches (the Journal keeps no intermediate ones)
    assert!(styles.contains(r#"<cellXfs count="2">"#), "{styles}");
    assert!(styles.contains("Arial") && styles.contains("0.000") && styles.contains("FFFF0000"), "{styles}");
    assert!(sheet_xml(&mut j).contains(r#"<c r="B2" s=""#));
}

#[test]
fn a_style_batch_is_all_or_none() {
    let mut j = new_journal();
    let before = j.to_bytes().unwrap();
    let seq = j.current_seq();
    // the second cell is past the last row
    let e = j.set_num_format(s1(), &[at(0, 0), at(2_000_000, 0)], "0.0").unwrap_err();
    assert!(!e.to_string().is_empty());
    assert_eq!(j.current_seq(), seq);
    assert_eq!(j.to_bytes().unwrap(), before, "Err => byte-identical");
}

#[test]
fn merge_unmerge_and_freeze() {
    let mut j = new_journal();
    j.write_cells(s1(), &[(at(0, 0), CellWrite::Number(1.0)), (at(0, 1), CellWrite::Number(2.0))]).unwrap();
    j.merge(s1(), rng("A1:C1"), true).unwrap();
    let xml = sheet_xml(&mut j);
    assert!(xml.contains(r#"<mergeCell ref="A1:C1""#), "{xml}");
    assert!(!xml.contains("<v>2</v>"), "clearing dropped B1");
    j.unmerge(s1(), rng("A1:C1")).unwrap();
    assert!(!sheet_xml(&mut j).contains("<mergeCell "));
    j.merge(s1(), rng("D1:E1"), false).unwrap();
    assert!(sheet_xml(&mut j).contains(r#"<mergeCell ref="D1:E1""#));

    j.freeze_panes(s1(), 2, 1).unwrap();
    let xml = sheet_xml(&mut j);
    assert!(xml.contains(r#"state="frozen""#) && xml.contains(r#"topLeftCell="B3""#), "{xml}");
    j.unfreeze(s1()).unwrap();
    assert!(!sheet_xml(&mut j).contains("<pane "));
}

#[test]
fn dimensions() {
    let mut j = new_journal();
    j.set_column_width(s1(), 1, 2, 20.0).unwrap();
    j.set_column_hidden(s1(), 4, 4, true).unwrap();
    j.set_row_height(s1(), 2, 30.0).unwrap();
    j.set_row_hidden(s1(), 3, true).unwrap();
    let xml = sheet_xml(&mut j);
    assert!(xml.contains(r#"min="2" max="3" width="20""#), "{xml}");
    assert!(xml.contains(r#"min="5" max="5""#) && xml.contains(r#"hidden="1""#), "{xml}");
    assert!(xml.contains(r#"ht="30""#) && xml.contains(r#"customHeight="1""#), "{xml}");
    assert!(xml.contains(r#"<row r="4" hidden="1""#), "{xml}");
    j.set_row_hidden(s1(), 3, false).unwrap();
    assert!(!sheet_xml(&mut j).contains(r#"<row r="4" hidden="1""#));
}

#[test]
fn refusals_change_nothing() {
    type Call = fn(&mut Journal) -> ooxml_xlsx::Result<()>;
    let cases: [(&str, Call); 12] = [
        ("width too large", |j| j.set_column_width(s1(), 0, 0, 300.0)),
        ("width negative", |j| j.set_column_width(s1(), 0, 0, -1.0)),
        ("column past the last", |j| j.set_column_hidden(s1(), 20_000, 20_000, true)),
        ("height too large", |j| j.set_row_height(s1(), 0, 500.0)),
        ("row past the last", |j| j.set_row_hidden(s1(), 2_000_000, true)),
        ("overlapping merge", |j| j.merge(s1(), rng("B2:D4"), true)),
        ("unmerge of no merge", |j| j.unmerge(s1(), rng("H1:I1"))),
        ("freeze nothing", |j| j.freeze_panes(s1(), 0, 0)),
        ("unknown sheet, merge", |j| j.merge(SheetRef::Name("Nope"), rng("A1:B1"), true)),
        ("unknown sheet, width", |j| j.set_column_width(SheetRef::Name("Nope"), 0, 0, 5.0)),
        ("unknown sheet, font", |j| j.set_font(SheetRef::Name("Nope"), &[at(0, 0)], &Font::default())),
        ("sheet index past the end", |j| j.unfreeze(SheetRef::Index(9))),
    ];
    for (what, call) in cases {
        let mut j = new_journal();
        j.merge(s1(), rng("A2:C3"), true).unwrap();
        let (seq, before) = (j.current_seq(), j.to_bytes().unwrap());
        assert!(call(&mut j).is_err(), "{what}");
        assert_eq!(j.current_seq(), seq, "{what}");
        assert_eq!(j.to_bytes().unwrap(), before, "{what}: Err => byte-identical");
    }
}

/// The refused batch is undone with uncommitted ops in the log (truncate's replay path).
#[test]
fn a_refused_batch_after_uncommitted_ops_matches_a_journal_that_never_saw_it() {
    let prep = |j: &mut Journal| {
        j.write_cells(s1(), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
        j.insert_rows(s1(), 5, 1).unwrap();
        j.merge(s1(), rng("C1:D1"), true).unwrap();
    };
    let (mut j, mut clean) = (new_journal(), new_journal());
    prep(&mut j);
    prep(&mut clean);
    let seq = j.current_seq();
    assert!(j.set_num_format(s1(), &[at(0, 0), at(1, 1), at(2_000_000, 0)], "0.0").is_err());
    assert_eq!(j.current_seq(), seq);
    assert_eq!(j.to_bytes().unwrap(), clean.to_bytes().unwrap());
}

/// ADR-0024 §10.3: `truncate` inside a style batch is refused and changes nothing; at its end and
/// before it, it is accepted; after a rollback the next truncate is unaffected.
#[test]
fn truncate_inside_a_style_batch_is_refused() {
    let build = || {
        let mut j = new_journal();
        j.write_cells(s1(), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
        let entry = j.current_seq();
        j.set_num_format(s1(), &[at(0, 0), at(1, 0), at(2, 0)], "0.0").unwrap();
        (j, entry)
    };
    let (mut j, entry) = build();
    let (mut twin, _) = build();
    let end = j.current_seq();
    assert_eq!(end, entry + 3);
    for inside in [entry + 1, entry + 2] {
        let e = j.truncate(inside).unwrap_err();
        assert_matches!(e, Error::TruncateRefused { reason: ooxml_xlsx::TruncateRefusal::InsideCall { call_end }, .. } if call_end == end);
        assert_eq!(j.current_seq(), end);
    }
    // a refused batch leaves no record: a later one-op call is cut like any
    assert!(j.set_num_format(s1(), &[at(0, 1), at(2_000_000, 0)], "0.0").is_err());
    assert_eq!(j.current_seq(), end);
    j.write_cells(s1(), &[(at(5, 0), CellWrite::Number(2.0))]).unwrap();
    j.truncate(end).unwrap(); // the batch's end
    assert_eq!(j.to_bytes().unwrap(), twin.to_bytes().unwrap(), "the refused cuts changed nothing");
    // after the commit the batch is below the mark
    assert_matches!(j.truncate(entry), Err(Error::TruncateRefused { .. }));
    // and a fresh batch is cut back to the seq before it
    let (mut k, entry) = build();
    k.truncate(entry).unwrap();
    assert_eq!(k.current_seq(), entry);
}
