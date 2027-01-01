//! ADR-0011 §7: table rows, columns and merges. Unit documents (T2, T4:
//! Err ⇒ byte-identical), T5 read-back with docx-rs, and a fixture sweep
//! that checks the grid stays consistent.

mod common;

use std::assert_matches;

use common::*;
use ooxml_docx::{CellRef, Document, Error, RowTemplate, StoryIndex, TableRef};

fn t0() -> TableRef {
    TableRef::new(StoryIndex::MAIN, 0)
}

fn open(body: &str) -> Document {
    Document::from_bytes(package(&document_xml(body), &[])).unwrap()
}

fn body_of(doc: &Document) -> String {
    let s = String::from_utf8(doc.package().read_part("word/document.xml").unwrap()).unwrap();
    let a = s.find("<w:body>").unwrap() + 8;
    let b = s.rfind("</w:body>").unwrap();
    s[a..b].to_owned()
}

fn refused<T: std::fmt::Debug>(doc: &mut Document, f: impl FnOnce(&mut Document) -> Result<T, Error>) -> Error {
    let before = doc.to_bytes().unwrap();
    let e = f(doc).unwrap_err();
    assert_eq!(doc.to_bytes().unwrap(), before, "Err ⇒ byte-identical");
    e
}

fn cell(text: &str) -> String {
    if text.is_empty() { "<w:tc><w:p/></w:tc>".into() } else { format!("<w:tc><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>") }
}

fn table(grid: &[u32], rows: &[String]) -> String {
    let g: String = grid.iter().map(|w| format!(r#"<w:gridCol w:w="{w}"/>"#)).collect();
    format!("<w:tbl><w:tblPr/><w:tblGrid>{g}</w:tblGrid>{}</w:tbl>", rows.concat())
}

#[test]
fn insert_rows_copies_the_template() {
    let head = r#"<w:tr w14:paraId="0A0B0C0D" w:rsidR="00AB12CD" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"><w:trPr><w:tblHeader/><w:cantSplit/></w:trPr><w:tc><w:tcPr><w:tcW w:w="1000" w:type="dxa"/><w:shd w:val="clear" w:fill="FF0000"/></w:tcPr><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr><w:jc w:val="center"/></w:pPr><w:r><w:t>H</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc></w:tr>"#;
    let body_row = r#"<w:tr><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr>"#;
    let mut doc = open(&table(&[1000, 1000], &[head.into(), body_row.into()]));
    doc.insert_rows(t0(), 1, 1, RowTemplate::Above).unwrap();
    let b = body_of(&doc);
    // no attributes, no tblHeader, numPr dropped, vMerge continues (the row below continues it)
    assert!(
        b.contains(r#"<w:tr><w:trPr><w:cantSplit/></w:trPr><w:tc><w:tcPr><w:tcW w:w="1000" w:type="dxa"/><w:shd w:val="clear" w:fill="FF0000"/></w:tcPr><w:p><w:pPr><w:jc w:val="center"/></w:pPr></w:p></w:tc><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr>"#),
        "{b}"
    );
    assert_eq!(doc.table_row_count(t0()), Some(3));
    // appended below the last row: the vMerge is not continued (no row below)
    doc.insert_rows(t0(), 3, 2, RowTemplate::Above).unwrap();
    let b = body_of(&doc);
    assert_eq!(b.matches("<w:vMerge/>").count(), 2, "{b}");
    assert_eq!(doc.table_row_count(t0()), Some(5));
    // paragraphs moved: texts read back in order
    let texts: Vec<String> = doc.paragraphs().map(|p| p.text()).collect();
    assert_eq!(texts, ["H", "", "", "", "b", "", "", "", "", ""]);
    // refusals
    assert_matches!(refused(&mut doc, |d| d.insert_rows(t0(), 9, 1, RowTemplate::Above)), Error::InvalidValue { .. });
    assert_matches!(refused(&mut doc, |d| d.insert_rows(TableRef::new(StoryIndex::MAIN, 3), 0, 1, RowTemplate::Above)), Error::NoSuchTable(3));
    let tracked = r#"<w:tr><w:trPr><w:ins w:id="1" w:author="a"/></w:trPr><w:tc><w:p/></w:tc></w:tr>"#;
    let mut doc = open(&table(&[1000], &[tracked.into()]));
    assert_matches!(refused(&mut doc, |d| d.insert_rows(t0(), 1, 1, RowTemplate::Above)), Error::TrackedPropertyChange { .. });
}

#[test]
fn insert_rows_late_copy_refusal_is_byte_identical() {
    let input = package(
        &format!(concat!(
            r#"<document xmlns="{0}"><body><tbl><tblPr/><tblGrid><gridCol/></tblGrid>"#,
            r#"<tr xmlns:w="{0}"><trPr><trHeight w:val="240"/></trPr><tc><p/></tc></tr>"#,
            r#"</tbl><p><r><t>After</t></r></p></body></document>"#
        ), W_NS),
        &[],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let para = doc.paragraph(1).unwrap().para_ref();
    let generation = doc.generation(para);
    let error = doc.insert_rows(t0(), 1, 1, RowTemplate::Above).unwrap_err();
    assert_matches!(error, Error::Core(ooxml_core::Error::NamespaceNotInScope(ref ns)) if ns == W_NS);
    assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");
    assert_eq!(doc.table_row_count(t0()), Some(1));
    assert_eq!(doc.generation(para), generation);
}

#[test]
fn insert_rows_preserves_original_story_bytes_around_the_inserted_row() {
    let input = package(
        &document_xml(concat!(
            "<w:p><w:r><w:t>Before</w:t></w:r></w:p>",
            "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w='1000'/></w:tblGrid>",
            "<w:tr w:rsidR='00000001'><w:trPr><w:trHeight w:val='240'/></w:trPr>",
            "<w:tc><w:p><w:r><w:t>Model</w:t></w:r></w:p></w:tc></w:tr></w:tbl>",
            "<w:p><w:r><w:t>After</w:t></w:r></w:p>"
        )),
        &[],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    doc.insert_rows(t0(), 1, 1, RowTemplate::Above).unwrap();
    let saved = doc.to_bytes().unwrap();

    let before_entries = entries(&input);
    let after_entries = entries(&saved);
    assert_eq!(after_entries.len(), before_entries.len());
    for (before, after) in before_entries.iter().zip(&after_entries) {
        if before.0 != "word/document.xml" {
            assert_eq!(after, before);
        }
    }
    let before = String::from_utf8(part(&input, "word/document.xml")).unwrap();
    let after = String::from_utf8(part(&saved, "word/document.xml")).unwrap();
    let row = r#"<w:tr><w:trPr><w:trHeight w:val="240"/></w:trPr><w:tc><w:p/></w:tc></w:tr>"#;
    assert_eq!(after, before.replacen("</w:tr>", &format!("</w:tr>{row}"), 1));
    let reopened = Document::from_bytes(saved).unwrap();
    assert_eq!(reopened.table_row_count(t0()), Some(2));
    assert_eq!(reopened.paragraphs().map(|para| para.text()).collect::<Vec<_>>(), ["Before", "Model", "", "After"]);
}

#[test]
fn grid_preconditions() {
    // inconsistent: two cells in a one-column grid
    let mut doc = open(&table(&[1000], &[format!("<w:tr>{}{}</w:tr>", cell("a"), cell("b"))]));
    assert_matches!(refused(&mut doc, |d| d.insert_rows(t0(), 0, 1, RowTemplate::Below)), Error::InconsistentGrid);
    // no tblGrid
    let mut doc = open(&format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", cell("a")));
    assert_matches!(refused(&mut doc, |d| d.insert_column(t0(), 0, 500)), Error::InconsistentGrid);
    // a row-level content control
    let mut doc = open(&table(&[1000], &[format!("<w:sdt><w:sdtContent><w:tr>{}</w:tr></w:sdtContent></w:sdt>", cell("a"))]));
    assert_matches!(refused(&mut doc, |d| d.insert_column(t0(), 0, 500)), Error::UnsupportedContext { .. });
    // legacy hMerge
    let mut doc = open(&table(&[1000, 1000], &[r#"<w:tr><w:tc><w:tcPr><w:hMerge w:val="restart"/></w:tcPr><w:p/></w:tc><w:tc><w:tcPr><w:hMerge/></w:tcPr><w:p/></w:tc></w:tr>"#.into()]));
    assert_matches!(refused(&mut doc, |d| d.merge_cells(t0(), 0..1, 0..2)), Error::UnsupportedContext { ancestor: "w:hMerge" });
    // a table inside a content control
    let mut doc = open(&format!("<w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt>", table(&[1000], &[format!("<w:tr>{}</w:tr>", cell("a"))])));
    assert_matches!(refused(&mut doc, |d| d.insert_rows(t0(), 0, 1, RowTemplate::Below)), Error::UnsupportedContext { .. });
}

#[test]
fn delete_rows_and_vmerge_repair() {
    let rows = [
        r#"<w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>m</w:t></w:r></w:p></w:tc><w:tc><w:p/></w:tc></w:tr>"#.to_owned(),
        r#"<w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc><w:tc><w:p><w:bookmarkStart w:id="1" w:name="b"/><w:bookmarkEnd w:id="1"/></w:p></w:tc></w:tr>"#.to_owned(),
        r#"<w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc><w:tc><w:p><w:r><w:t>keep</w:t></w:r></w:p></w:tc></w:tr>"#.to_owned(),
    ];
    let mut doc = open(&table(&[1000, 1000], &rows));
    doc.delete_rows(t0(), 0..2).unwrap();
    assert_eq!(
        body_of(&doc),
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="1000"/><w:gridCol w:w="1000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc><w:tc><w:p><w:r><w:t>keep</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#
    );
    assert_matches!(refused(&mut doc, |d| d.delete_rows(t0(), 0..1)), Error::TableWouldBeEmpty);
    // refusals
    let with = |inner: &str| {
        let r = format!("<w:tr><w:tc><w:p>{inner}</w:p></w:tc></w:tr>");
        open(&table(&[1000], &[r, format!("<w:tr>{}</w:tr>", cell("x"))]))
    };
    let mut doc = with(r#"<w:r><w:footnoteReference w:id="1"/></w:r>"#);
    assert_matches!(refused(&mut doc, |d| d.delete_rows(t0(), 0..1)), Error::WouldRemoveNote);
    let mut doc = with(r#"<w:ins w:id="1" w:author="a"><w:r><w:t>x</w:t></w:r></w:ins>"#);
    assert_matches!(refused(&mut doc, |d| d.delete_rows(t0(), 0..1)), Error::RevisionInRange { .. });
    let mut doc = with(r#"<w:bookmarkStart w:id="4" w:name="open"/>"#);
    assert_matches!(refused(&mut doc, |d| d.delete_rows(t0(), 0..1)), Error::AnchorWouldBreak { .. });
    let mut doc = with(r#"<w:commentRangeStart w:id="2"/><w:commentRangeEnd w:id="2"/>"#);
    assert_matches!(refused(&mut doc, |d| d.delete_rows(t0(), 0..1)), Error::AnchorWouldBreak { .. });
    let mut doc = with(r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#);
    assert_matches!(refused(&mut doc, |d| d.delete_rows(t0(), 0..1)), Error::InsideField);
}

#[test]
fn delete_rows_late_merge_repair_refusal_is_byte_identical() {
    let input = package(
        &format!(concat!(
            r#"<document xmlns="{0}"><body><tbl><tblPr/><tblGrid><gridCol/><gridCol/></tblGrid>"#,
            r#"<tr xmlns:w="{0}"><tc><tcPr><vMerge w:val="restart"/></tcPr><p/></tc>"#,
            r#"<tc><tcPr><vMerge w:val="restart"/></tcPr><p/></tc></tr>"#,
            r#"<tr><tc><tcPr><vMerge xmlns:w="{0}"/></tcPr><p/></tc>"#,
            r#"<tc><tcPr><vMerge/></tcPr><p/></tc></tr></tbl>"#,
            r#"<p><r><t>After</t></r></p></body></document>"#
        ), W_NS),
        &[],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let cells = [0, 1].map(|cell| {
        doc.cell_at(ooxml_docx::CellRef::new(StoryIndex::MAIN, 0, 1, cell)).unwrap().cell_ref()
    });
    let after = doc.paragraph(4).unwrap().para_ref();
    let generation = doc.generation(after);
    let error = doc.delete_rows(t0(), 0..1).unwrap_err();
    assert_matches!(error, Error::Core(ooxml_core::Error::NamespaceNotInScope(ref ns)) if ns == W_NS);
    assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");
    assert_eq!(doc.table_row_count(t0()), Some(2));
    assert_eq!(doc.generation(after), generation);
    assert_eq!(doc.paragraph_at(after).unwrap().text(), "After");
    for cell in cells {
        assert_eq!(doc.cell_at(cell).unwrap().vertical_merge(), Some(ooxml_docx::CellMerge::Continue));
    }
}

#[test]
fn delete_rows_preserves_story_bytes_outside_the_removed_row_and_merge_repair() {
    const FIRST_ROW: &str = concat!(
        "<w:tr w:rsidR='00000001'><w:tc><w:tcPr><w:vMerge w:val='restart'/></w:tcPr>",
        "<w:p><w:r><w:t>Gone</w:t></w:r></w:p></w:tc>",
        "<w:tc><w:tcPr><w:vMerge w:val='restart'/></w:tcPr><w:p/></w:tc></w:tr>"
    );
    const NEXT_ROW: &str = concat!(
        "<w:tr w:rsidR='00000002'><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>",
        "<w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr>"
    );
    let input = package(
        &document_xml(&format!(concat!(
            "<w:p><w:r><w:t>Before</w:t></w:r></w:p>",
            "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w='1000'/><w:gridCol w:w='1000'/></w:tblGrid>",
            "{first}{next}</w:tbl><w:p><w:r><w:t>After</w:t></w:r></w:p>"
        ), first = FIRST_ROW, next = NEXT_ROW)),
        &[],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    doc.delete_rows(t0(), 0..1).unwrap();
    let saved = doc.to_bytes().unwrap();

    let before_entries = entries(&input);
    let after_entries = entries(&saved);
    assert_eq!(after_entries.len(), before_entries.len());
    for (before, after) in before_entries.iter().zip(&after_entries) {
        if before.0 != "word/document.xml" {
            assert_eq!(after, before);
        }
    }
    let before = String::from_utf8(part(&input, "word/document.xml")).unwrap();
    let after = String::from_utf8(part(&saved, "word/document.xml")).unwrap();
    let repaired = NEXT_ROW.replace("<w:vMerge/>", r#"<w:vMerge w:val="restart"/>"#);
    assert_eq!(after, before.replacen(&format!("{FIRST_ROW}{NEXT_ROW}"), &repaired, 1));

    let reopened = Document::from_bytes(saved).unwrap();
    assert_eq!(reopened.table_row_count(t0()), Some(1));
    for cell in 0..2 {
        let cell = ooxml_docx::CellRef::new(StoryIndex::MAIN, 0, 0, cell);
        assert_eq!(reopened.cell_at(cell).unwrap().vertical_merge(), Some(ooxml_docx::CellMerge::Restart));
    }
    assert_eq!(reopened.paragraphs().map(|para| para.text()).collect::<Vec<_>>(), ["Before", "", "", "After"]);
}

#[test]
fn columns() {
    // row 0: two cells; row 1: one cell spanning both; row 2: gridBefore 1 + one cell
    let rows = [
        format!("<w:tr>{}{}</w:tr>", r#"<w:tc><w:tcPr><w:tcW w:w="1000" w:type="dxa"/><w:shd w:fill="00FF00"/></w:tcPr><w:p/></w:tc>"#, cell("b")),
        r#"<w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>wide</w:t></w:r></w:p></w:tc></w:tr>"#.to_owned(),
        format!(r#"<w:tr><w:trPr><w:gridBefore w:val="1"/></w:trPr>{}</w:tr>"#, cell("c")),
    ];
    let mut doc = open(&table(&[1000, 1000], &rows));
    doc.insert_column(t0(), 1, 700).unwrap();
    assert_eq!(doc.table_grid_columns(t0()), Some(3));
    assert_eq!(
        body_of(&doc),
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="1000"/><w:gridCol w:w="700"/><w:gridCol w:w="1000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="1000" w:type="dxa"/><w:shd w:fill="00FF00"/></w:tcPr><w:p/></w:tc><w:tc><w:tcPr><w:tcW w:w="700" w:type="dxa"/><w:shd w:fill="00FF00"/></w:tcPr><w:p/></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:gridSpan w:val="3"/></w:tcPr><w:p><w:r><w:t>wide</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:trPr><w:gridBefore w:val="1"/></w:trPr><w:tc><w:tcPr><w:tcW w:w="700" w:type="dxa"/></w:tcPr><w:p/></w:tc><w:tc><w:p><w:r><w:t>c</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#
    );
    // and back: the new (empty) column goes, spans narrow
    doc.delete_column(t0(), 1).unwrap();
    assert_eq!(
        body_of(&doc),
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="1000"/><w:gridCol w:w="1000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="1000" w:type="dxa"/><w:shd w:fill="00FF00"/></w:tcPr><w:p/></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>wide</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:trPr><w:gridBefore w:val="1"/></w:trPr><w:tc><w:p><w:r><w:t>c</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#
    );
    // gridBefore covers column 0: it shrinks and goes
    doc.insert_column(t0(), 2, 500).unwrap();
    assert_eq!(doc.table_grid_columns(t0()), Some(3));
    assert_matches!(refused(&mut doc, |d| d.delete_column(t0(), 1)), Error::CellNotEmpty);
    let mut one = open(&table(&[1000, 1000], &[format!("<w:tr>{}{}</w:tr>", cell(""), cell(""))]));
    one.delete_column(t0(), 0).unwrap();
    assert_matches!(refused(&mut one, |d| d.delete_column(t0(), 0)), Error::TableWouldBeEmpty);
    let mut only = open(&table(&[1000, 1000], &[format!("<w:tr><w:trPr><w:gridAfter w:val=\"1\"/></w:trPr>{}</w:tr>", cell(""))]));
    assert_matches!(refused(&mut only, |d| d.delete_column(t0(), 0)), Error::RowWouldBeEmpty);
}

#[test]
fn merges() {
    let rows: Vec<String> = (0..3).map(|r| format!("<w:tr>{}{}{}</w:tr>", cell(&format!("r{r}")), cell(""), cell(""))).collect();
    let mut doc = open(&table(&[1000, 1500, 2000], &rows));
    // a 1×2 merge in row 0 needs empty cells other than the first
    doc.merge_cells(t0(), 0..1, 1..3).unwrap();
    assert!(body_of(&doc).contains(r#"<w:tc><w:tcPr><w:tcW w:w="3500" w:type="dxa"/><w:gridSpan w:val="2"/></w:tcPr><w:p/></w:tc></w:tr>"#), "{}", body_of(&doc));
    // a vertical merge of column 1..3 over rows 1..3
    doc.merge_cells(t0(), 1..3, 1..3).unwrap();
    let b = body_of(&doc);
    assert!(b.contains(r#"<w:gridSpan w:val="2"/><w:vMerge w:val="restart"/></w:tcPr>"#), "{b}");
    assert!(b.contains(r#"<w:gridSpan w:val="2"/><w:vMerge/></w:tcPr>"#), "{b}");
    // overlap: cuts the span of row 0
    assert_matches!(refused(&mut doc, |d| d.merge_cells(t0(), 0..1, 0..2)), Error::MergeOverlaps);
    // overlap: the rectangle's top cuts the vertical merge
    assert_matches!(refused(&mut doc, |d| d.merge_cells(t0(), 2..3, 1..3)), Error::MergeOverlaps);
    // non-empty
    assert_matches!(refused(&mut doc, |d| d.merge_cells(t0(), 0..2, 0..1)), Error::MergeNonEmpty);
    // T5: docx-rs reads gridSpan and vMerge
    let json: String = docx_rs::read_docx(&doc.to_bytes().unwrap()).unwrap().json().split_whitespace().collect();
    assert_eq!(json.matches(r#""gridSpan":2"#).count(), 3);
    assert!(json.contains(r#""verticalMerge":"restart""#) && json.contains(r#""verticalMerge":"continue""#));
}

/// Is every table of every story grid-consistent (ADR-0011 §7)?
fn consistent(doc: &Document) -> bool {
    doc.stories().all(|s| {
        (0..doc.table_count(s.index())).all(|i| {
            let t = TableRef::new(s.index(), i);
            // insert_rows refuses an inconsistent grid with InconsistentGrid only
            doc.table_grid_columns(t).is_some()
        })
    })
}

/// Fixture sweep: on every table of every writable fixture, insert a row at
/// 1, a grid column at 1, delete that column and that row again. Refusals
/// change nothing; after the round trip the story texts are those of the
/// input, and the output reopens.
#[test]
fn fixture_sweep() {
    let (mut ok, mut refusals) = (0, 0);
    for stem in writable() {
        let input = fixture(stem);
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        let texts: Vec<Vec<String>> = doc.stories().map(|s| s.paragraphs().map(|p| p.text()).collect()).collect();
        let stories: Vec<StoryIndex> = doc.stories().map(|s| s.index()).collect();
        for s in stories {
            for i in 0..doc.table_count(s) {
                let t = TableRef::new(s, i);
                let snap = doc.to_bytes().unwrap();
                match doc.insert_rows(t, 1.min(doc.table_row_count(t).unwrap()), 1, RowTemplate::Above) {
                    Ok(()) => {
                        ok += 1;
                        doc.delete_rows(t, 1..2).unwrap_or_else(|e| panic!("{stem} t{i}: delete the inserted row: {e}"));
                    }
                    Err(_) => {
                        refusals += 1;
                        assert_eq!(doc.to_bytes().unwrap(), snap, "{stem}");
                    }
                }
                let snap = doc.to_bytes().unwrap();
                match doc.insert_column(t, 1.min(doc.table_grid_columns(t).unwrap_or(0)), 500) {
                    Ok(()) => {
                        ok += 1;
                        doc.delete_column(t, 1.min(doc.table_grid_columns(t).unwrap() - 1)).unwrap_or_else(|e| panic!("{stem} t{i}: delete the inserted column: {e}"));
                    }
                    Err(_) => {
                        refusals += 1;
                        assert_eq!(doc.to_bytes().unwrap(), snap, "{stem}");
                    }
                }
            }
        }
        assert!(consistent(&doc));
        let re = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
        let got: Vec<Vec<String>> = re.stories().map(|s| s.paragraphs().map(|p| p.text()).collect()).collect();
        assert_eq!(got, texts, "{stem}");
    }
    eprintln!("tables sweep: {ok} inserts (each undone), {refusals} refusals");
    assert!(ok > 20, "{ok}");
}

#[test]
fn delete_rows_preserves_vertical_merge_boundaries() {
    let restart = r#"<w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc></w:tr>"#;
    let continuation = "<w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr>";
    let plain = "<w:tr><w:tc><w:p/></w:tc></w:tr>";
    for (rows, range, remaining) in [
        (vec![restart, continuation, restart, continuation], 1..3, vec![restart, restart]),
        (vec![restart, continuation, continuation, continuation], 1..3, vec![restart, continuation]),
        (vec![plain, restart, continuation, continuation], 1..3, vec![plain, restart]),
        (vec![restart, continuation, restart, continuation], 1..2, vec![restart, restart, continuation]),
        (vec![restart, continuation, restart, continuation], 2..4, vec![restart, continuation]),
    ] {
        let input = table(&[1000], &rows.into_iter().map(str::to_owned).collect::<Vec<_>>());
        let mut doc = open(&input);
        doc.delete_rows(t0(), range.clone()).unwrap();
        let expected = table(&[1000], &remaining.into_iter().map(str::to_owned).collect::<Vec<_>>());
        assert_eq!(body_of(&doc), expected, "deleted {range:?} from {input}");
    }
}

#[test]
fn cell_removal_refuses_revisions() {
    for (name, contents) in [
        ("cellIns", r#"<w:tcPr><w:cellIns w:id="1" w:author="a"/></w:tcPr><w:p/>"#),
        ("tcPrChange", r#"<w:tcPr><w:tcPrChange w:id="1" w:author="a"><w:tcPr/></w:tcPrChange></w:tcPr><w:p/>"#),
        ("ins", r#"<w:p><w:pPr><w:rPr><w:ins w:id="1" w:author="a"/></w:rPr></w:pPr></w:p>"#),
        ("pPrChange", r#"<w:p><w:pPr><w:pPrChange w:id="1" w:author="a"><w:pPr/></w:pPrChange></w:pPr></w:p>"#),
    ] {
        let row = format!("<w:tr>{}<w:tc>{contents}</w:tc></w:tr>", cell(""));
        let mut doc = open(&table(&[1000, 1000], &[row]));
        for err in [
            refused(&mut doc, |d| d.merge_cells(t0(), 0..1, 0..2)),
            refused(&mut doc, |d| d.delete_column(t0(), 1)),
        ] {
            assert_matches!(err, Error::RevisionInRange { element } if element == format!("w:{name}"));
        }
    }
}

#[test]
fn cell_removal_shares_note_field_and_comment_checks() {
    let cases = [
        (r#"<w:r><w:footnoteReference w:id="1"/></w:r>"#, Error::WouldRemoveNote),
        (r#"<w:fldSimple w:instr="PAGE"/>"#, Error::InsideField),
        (r#"<w:commentRangeStart w:id="1"/>"#, Error::AnchorWouldBreak { marker: "w:commentRangeStart".into() }),
    ];
    for (contents, expected) in cases {
        let row = format!("<w:tr>{}<w:tc><w:p>{contents}</w:p></w:tc></w:tr>", cell(""));
        let mut doc = open(&table(&[1000, 1000], &[row]));
        for err in [
            refused(&mut doc, |d| d.merge_cells(t0(), 0..1, 0..2)),
            refused(&mut doc, |d| d.delete_column(t0(), 1)),
        ] {
            assert_eq!(std::mem::discriminant(&err), std::mem::discriminant(&expected), "{err}");
        }
    }
}

#[test]
fn horizontal_merge_refuses_vertical_merge_crossing_bottom() {
    let rows = [
        format!(r#"<w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc>{}</w:tr>"#, cell("")),
        format!("<w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>{}</w:tr>", cell("")),
    ];
    let mut doc = open(&table(&[1000, 1000], &rows));
    assert_matches!(refused(&mut doc, |d| d.merge_cells(t0(), 0..1, 0..2)), Error::MergeOverlaps);
}

#[test]
fn span_changes_adjust_only_known_dxa_widths() {
    for (unit, grid_known, widened, narrowed) in [
        ("dxa", true, 2700, 1500),
        ("pct", true, 2000, 2000),
        ("dxa", false, 2000, 2000),
    ] {
        let row = format!(r#"<w:tr><w:tc><w:tcPr><w:tcW w:w="2000" w:type="{unit}"/><w:gridSpan w:val="2"/></w:tcPr><w:p/></w:tc></w:tr>"#);
        let mut input = table(&[1200, 800], &[row]);
        if !grid_known {
            input = input.replace(r#"<w:gridCol w:w="800"/>"#, "<w:gridCol/>");
        }
        let mut doc = open(&input);
        doc.insert_column(t0(), 1, 700).unwrap();
        assert!(body_of(&doc).contains(&format!(r#"<w:tcW w:w="{widened}" w:type="{unit}"/><w:gridSpan w:val="3"/>"#)));
        doc.delete_column(t0(), 0).unwrap();
        assert!(body_of(&doc).contains(&format!(r#"<w:tcW w:w="{narrowed}" w:type="{unit}"/><w:gridSpan w:val="2"/>"#)));
    }
}

#[test]
fn merge_keeps_preferred_width_when_grid_width_is_unknown() {
    let row = format!(r#"<w:tr><w:tc><w:tcPr><w:tcW w:w="1234" w:type="dxa"/></w:tcPr><w:p/></w:tc>{}</w:tr>"#, cell(""));
    let input = table(&[1200, 800], &[row]).replace(r#"<w:gridCol w:w="800"/>"#, "<w:gridCol/>");
    let mut doc = open(&input);
    doc.merge_cells(t0(), 0..1, 0..2).unwrap();
    assert!(body_of(&doc).contains(r#"<w:tcW w:w="1234" w:type="dxa"/><w:gridSpan w:val="2"/>"#));
}

#[test]
fn column_edits_and_merges_refuse_row_revisions() {
    for name in ["ins", "del", "trPrChange"] {
        let revision = if name == "trPrChange" {
            r#"<w:trPrChange w:id="1" w:author="a"><w:trPr/></w:trPrChange>"#.to_owned()
        } else {
            format!(r#"<w:{name} w:id="1" w:author="a"/>"#)
        };
        let cells = cell("").repeat(2);
        let plain = format!("<w:tr>{cells}</w:tr>");
        let tracked = format!("<w:tr><w:trPr>{revision}</w:trPr>{cells}</w:tr>");
        let mut doc = open(&table(&[1000, 1000], &[plain, tracked]));
        for err in [
            refused(&mut doc, |d| d.insert_column(t0(), 1, 500)),
            refused(&mut doc, |d| d.delete_column(t0(), 1)),
            refused(&mut doc, |d| d.merge_cells(t0(), 0..1, 0..2)),
        ] {
            assert_matches!(err, Error::RevisionInRange { element } if element == format!("w:{name}"));
        }
    }
}

#[test]
fn structural_edits_refuse_revisions_in_retained_cells() {
    for (name, revision) in [
        ("tcPrChange", r#"<w:tcPrChange w:id="1" w:author="a"><w:tcPr/></w:tcPrChange>"#),
        ("cellIns", r#"<w:cellIns w:id="1" w:author="a"/>"#),
        ("cellDel", r#"<w:cellDel w:id="1" w:author="a"/>"#),
        ("cellMerge", r#"<w:cellMerge w:id="1" w:author="a" w:vMerge="cont"/>"#),
    ] {
        let merged = format!(r#"<w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/>{revision}</w:tcPr><w:p/></w:tc></w:tr>"#);
        let mut doc = open(&table(&[1000, 1000], &[merged]));
        let retained = format!("<w:tr><w:tc><w:tcPr>{revision}</w:tcPr><w:p/></w:tc>{}</w:tr>", cell(""));
        let plain = format!("<w:tr>{}</w:tr>", cell("").repeat(2));
        let mut vertical = open(&table(&[1000, 1000], &[plain, retained]));
        for err in [
            refused(&mut doc, |d| d.insert_column(t0(), 1, 500)),
            refused(&mut doc, |d| d.delete_column(t0(), 1)),
            refused(&mut vertical, |d| d.merge_cells(t0(), 0..2, 0..1)),
        ] {
            assert_matches!(err, Error::RevisionInRange { element } if element == format!("w:{name}"));
        }
    }
}

#[test]
fn delete_rows_refuses_revisions_in_repaired_cell() {
    let restart = r#"<w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc></w:tr>"#;
    let continuation = r#"<w:tr><w:tc><w:tcPr><w:vMerge/><w:cellIns w:id="1" w:author="a"/></w:tcPr><w:p/></w:tc></w:tr>"#;
    let mut doc = open(&table(&[1000], &[restart.into(), continuation.into()]));
    assert_matches!(refused(&mut doc, |d| d.delete_rows(t0(), 0..1)), Error::RevisionInRange { element } if element == "w:cellIns");
}

#[test]
fn retained_cells_keep_tracked_paragraph_content_byte_identical() {
    let paragraph = r#"<w:p><w:ins w:author='a' w:id='1'><w:r><w:t>tracked</w:t></w:r></w:ins></w:p>"#;
    let untouched = "<w:tr><!-- untouched --><w:tc><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr>";
    let row = format!("<w:tr><w:tc>{paragraph}</w:tc>{}</w:tr>", cell(""));
    let mut doc = open(&table(&[1000, 1000], &[row, untouched.into()]));
    doc.merge_cells(t0(), 0..1, 0..2).unwrap();

    let merged = format!(r#"<w:tr><w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/><w:gridSpan w:val="2"/></w:tcPr>{paragraph}</w:tc></w:tr>"#);
    assert_eq!(body_of(&doc), table(&[1000, 1000], &[merged.clone(), untouched.into()]));

    let mut doc = open(&table(&[1000, 1000], std::slice::from_ref(&merged)));
    doc.insert_column(t0(), 1, 500).unwrap();
    let widened = merged.replace(r#"w:w="2000""#, r#"w:w="2500""#).replace(r#"w:val="2""#, r#"w:val="3""#);
    assert_eq!(body_of(&doc), table(&[1000, 500, 1000], &[widened]));
    doc.delete_column(t0(), 1).unwrap();
    assert_eq!(body_of(&doc), table(&[1000, 1000], &[merged]));

    let restart = r#"<w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc></w:tr>"#;
    let continuation = format!("<w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr>{paragraph}</w:tc></w:tr>");
    let mut doc = open(&table(&[1000], &[restart.into(), continuation.clone()]));
    doc.delete_rows(t0(), 0..1).unwrap();
    let repaired = continuation.replace("<w:vMerge/>", r#"<w:vMerge w:val="restart"/>"#);
    assert_eq!(body_of(&doc), table(&[1000], &[repaired]));
}

#[test]
fn merge_refuses_tracked_paragraph_marks_in_continuation_cells() {
    let plain = format!("<w:tr>{}</w:tr>", cell(""));
    let tracked = r#"<w:tr><w:tc><w:p><w:pPr><w:rPr><w:ins w:id="1" w:author="a"/></w:rPr></w:pPr></w:p></w:tc></w:tr>"#;
    let mut doc = open(&table(&[1000], &[plain, tracked.into()]));
    assert_matches!(refused(&mut doc, |d| d.merge_cells(t0(), 0..2, 0..1)), Error::RevisionInRange { element } if element == "w:ins");
}

#[test]
fn delete_rows_refuses_row_revisions_at_repair_destination() {
    let restart = r#"<w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc></w:tr>"#;
    for revision in ["ins", "del", "trPrChange"] {
        let continuation = format!(r#"<w:tr><w:trPr><w:{revision} w:id="1" w:author="a"/></w:trPr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr>"#);
        let mut doc = open(&table(&[1000], &[restart.into(), continuation]));
        assert_matches!(refused(&mut doc, |d| d.delete_rows(t0(), 0..1)), Error::RevisionInRange { element } if element == format!("w:{revision}"));
    }
}

#[test]
fn delete_rows_treats_a_different_span_as_a_vertical_merge_boundary() {
    let continuation = format!("<w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>{}</w:tr>", cell(""));
    let restart = r#"<w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc></w:tr>"#;
    let plain = format!("<w:tr>{}</w:tr>", cell("").repeat(2));
    // A differently sized restart cannot be the origin of this continuation.
    let mut doc = open(&table(&[1000, 1000], &[plain.clone(), restart.into(), continuation.clone()]));
    doc.delete_rows(t0(), 1..2).unwrap();
    assert_eq!(body_of(&doc), table(&[1000, 1000], &[plain, continuation]));
}

#[test]
fn positioned_table_edits_refuse_same_slot_alternate_content() {
    let ac = |child: &str| format!(
        r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="w">{child}</mc:Choice></mc:AlternateContent>"#,
        ooxml_core::name::MC_NS
    );
    let base = table(&[1000], &[format!("<w:tr>{}</w:tr>", cell("cell"))]);
    let mut doc = open(&base.replacen("</w:tbl>", &format!("{}</w:tbl>", ac("<w:tr/>")), 1));
    assert_matches!(
        refused(&mut doc, |doc| doc.insert_rows(t0(), 1, 1, RowTemplate::Above)),
        Error::Core(ooxml_core::Error::UnresolvedSibling(_))
    );
    for (end, child) in [
        ("</w:tblGrid>", r#"<w:gridCol w:w="1000"/>"#),
        ("</w:tr>", "<w:tc><w:p/></w:tc>"),
    ] {
        let mut doc = open(&base.replacen(end, &format!("{}{end}", ac(child)), 1));
        assert_matches!(
            refused(&mut doc, |doc| doc.insert_column(t0(), 1, 1000)),
            Error::Core(ooxml_core::Error::UnresolvedSibling(_))
        );
    }
}

#[test]
fn merge_cells_late_attribute_refusal_is_byte_identical() {
    let input = package(
        &format!(concat!(
            r#"<document xmlns="{0}"><body><tbl><tblPr/><tblGrid><gridCol/><gridCol/></tblGrid>"#,
            r#"<tr><tc><p><r><t>Anchor</t></r></p></tc><tc><p/></tc></tr>"#,
            r#"</tbl><p><r><t>After</t></r></p></body></document>"#
        ), W_NS),
        &[],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let after = doc.paragraph(2).unwrap().para_ref();
    let generation = doc.generation(after);
    let error = doc.merge_cells(t0(), 0..1, 0..2).unwrap_err();
    assert_matches!(error, Error::Core(ooxml_core::Error::NamespaceNotInScope(ref ns)) if ns == W_NS);
    assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");
    assert_eq!(doc.generation(after), generation);
    assert_eq!(doc.table_grid_columns(t0()), Some(2));
    assert_eq!(doc.cell_at(CellRef::new(StoryIndex::MAIN, 0, 0, 1)).unwrap().grid_span(), 1);
}

#[test]
fn merge_cells_preserves_story_bytes_outside_the_merged_cells() {
    const LEFT_CELL: &str = "<w:tc><w:p><w:r><w:t>Anchor</w:t></w:r></w:p></w:tc>";
    const RIGHT_CELL: &str = "<w:tc><w:p/></w:tc>";
    let input = package(
        &document_xml(&format!(concat!(
            "<w:p><w:r><w:t>Before</w:t></w:r></w:p>",
            "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w='1000'/><w:gridCol w:w='2000'/></w:tblGrid>",
            "<w:tr w:rsidR='00000001'>{left}{right}</w:tr></w:tbl>",
            "<w:p><w:r><w:t>After</w:t></w:r></w:p>"
        ), left = LEFT_CELL, right = RIGHT_CELL)),
        &[],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    doc.merge_cells(t0(), 0..1, 0..2).unwrap();
    let saved = doc.to_bytes().unwrap();
    let before_entries = entries(&input);
    let after_entries = entries(&saved);
    assert_eq!(after_entries.len(), before_entries.len());
    for (before, after) in before_entries.iter().zip(&after_entries) {
        if before.0 != "word/document.xml" {
            assert_eq!(after, before);
        }
    }
    let before = String::from_utf8(part(&input, "word/document.xml")).unwrap();
    let after = String::from_utf8(part(&saved, "word/document.xml")).unwrap();
    let props = r#"<w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:gridSpan w:val="2"/></w:tcPr>"#;
    let merged = LEFT_CELL.replacen("<w:tc>", &format!("<w:tc>{props}"), 1);
    assert_eq!(after, before.replacen(&format!("{LEFT_CELL}{RIGHT_CELL}"), &merged, 1));

    let reopened = Document::from_bytes(saved).unwrap();
    assert_eq!(reopened.cell_at(CellRef::new(StoryIndex::MAIN, 0, 0, 0)).unwrap().grid_span(), 2);
    assert_eq!(reopened.paragraphs().map(|para| para.text()).collect::<Vec<_>>(), ["Before", "Anchor", "After"]);
}

use ooxml_docx::{
    CellMerge, CellSpec, CellVAlign, ParaRef, Place, RowHeightRule, RowSpec,
    TableAlignment, TableLayout, TableSpec, TableWidth, TextOptions,
};

fn rectangle(rows: usize, cols: usize) -> TableSpec {
    let mut spec = TableSpec::default();
    spec.column_widths = vec![1200; cols];
    let mut row = RowSpec::default();
    row.cells = vec![CellSpec::default(); cols];
    spec.rows = vec![row; rows];
    spec
}

const MAIN: StoryIndex = StoryIndex::MAIN;

#[test]
fn create_table_local_and_editable() {
    let before = document_xml("<w:p/><!--keep--><w:sectPr/>");
    let pos = before.find("<w:sectPr/>").unwrap();
    let mut d = Document::from_bytes(package(&before, &[])).unwrap();
    let mut spec = rectangle(2, 3);
    spec.layout = Some(TableLayout::Fixed);
    spec.width = Some(TableWidth::Pct(5000));
    spec.indent = Some(TableWidth::Dxa(100));
    spec.alignment = Some(TableAlignment::Center);
    spec.rows[0].header = true;
    spec.rows[0].cant_split = true;
    spec.rows[0].cells[0].width = Some(TableWidth::Dxa(1200));
    spec.rows[0].cells[0].v_align = Some(CellVAlign::Bottom);
    let inserted = d.insert_table(Place::After(ParaRef::new(MAIN, 0)), &spec).unwrap();
    assert_eq!(inserted.table, t0());
    assert_eq!(inserted.cells[1][2], ParaRef::new(MAIN, 6));
    let saved = d.to_bytes().unwrap();
    let after = String::from_utf8(part(&saved, "word/document.xml")).unwrap();
    // diff_range would include the shared "<w:" prefix in the unchanged bytes.
    let added = after.strip_prefix(&before[..pos]).unwrap().strip_suffix(&before[pos..]).unwrap();
    assert!(added.starts_with("<w:tbl>") && added.ends_with("</w:tbl>"));
    assert_eq!(added.matches("<w:tc><w:p/></w:tc>").count(), 5);
    let xml = body_of(&d);
    assert!(xml.starts_with("<w:p/><!--keep--><w:tbl>") && xml.ends_with("</w:tbl><w:sectPr/>"), "{xml}");
    for expected in [r#"<w:tblW w:type="pct" w:w="5000"/>"#, r#"<w:jc w:val="center"/>"#,
        r#"<w:tblInd w:type="dxa" w:w="100"/>"#, r#"<w:tblLayout w:type="fixed"/>"#,
        "<w:cantSplit/>", "<w:tblHeader/>", r#"<w:vAlign w:val="bottom"/>"#, r#"<w:tcW w:type="dxa" w:w="1200"/>"#] {
        assert!(xml.contains(expected), "{xml}");
    }
    assert_eq!(xml.matches("<w:trPr>").count(), 1);
    let mut d = Document::from_bytes(saved).unwrap();
    assert_eq!(d.table_row_count(t0()), Some(2));
    assert_eq!(d.table_grid_columns(t0()), Some(3));
    d.insert_rows(t0(), 2, 1, RowTemplate::Above).unwrap();
    d.merge_cells(t0(), 1..3, 1..3).unwrap();
    d.set_cell_text(CellRef::new(MAIN, 0, 1, 1), "joined", &TextOptions::default()).unwrap();
    assert!(body_of(&d).contains("joined"));
}

#[test]
fn create_table_spans_heights_and_nesting() {
    let mut spec = rectangle(3, 3);
    for (i, rule) in [RowHeightRule::Auto, RowHeightRule::AtLeast, RowHeightRule::Exact].into_iter().enumerate() {
        let row = &mut spec.rows[i];
        row.height = Some((400, rule));
        row.cells.pop();
        row.cells[0].span = 2;
        row.cells[0].v_merge = Some(if i == 0 { CellMerge::Restart } else { CellMerge::Continue });
    }
    let mut d = open("<w:p/>");
    let generation = d.generation(ParaRef::new(MAIN, 0));
    let outer = d.insert_table(Place::Before(ParaRef::new(MAIN, 0)), &spec).unwrap();
    assert!(d.generation(ParaRef::new(MAIN, 0)) > generation);
    let inner = d.insert_table(Place::Before(outer.cells[2][1]), &rectangle(1, 1)).unwrap();
    assert_eq!(inner.table, TableRef::new(MAIN, 1));
    assert_eq!(inner.cells[0][0], outer.cells[2][1]);
    let d = Document::from_bytes(d.to_bytes().unwrap()).unwrap();
    let xml = body_of(&d);
    for rule in ["auto", "atLeast", "exact"] {
        assert!(xml.contains(&format!(r#"<w:trHeight w:val="400" w:hRule="{rule}"/>"#)));
    }
    assert!(xml.contains("</w:tbl><w:p/></w:tc>"));
    for i in 0..3 {
        let c = d.cell_at(CellRef::new(MAIN, 0, i, 0)).unwrap();
        assert_eq!(c.grid_span(), 2);
        assert_eq!(c.vertical_merge(), spec.rows[i].cells[0].v_merge);
    }
}

#[test]
fn create_table_trailing_paragraph() {
    let place = Place::After(ParaRef::new(MAIN, 0));
    let spec = rectangle(1, 1);
    // The final paragraph is either newly inserted or the existing second one.
    for content in ["<w:p/>", "<w:p/><w:p/>"] {
        let mut d = open(&format!("<w:tbl><w:tr><w:tc>{content}</w:tc></w:tr></w:tbl>"));
        d.insert_table(place, &spec).unwrap();
        let xml = body_of(&d);
        assert!(xml.contains("</w:tbl><w:p/></w:tc>"), "{xml}");
    }
    for marker in [r#"<w:bookmarkEnd w:id="0"/>"#, r#"<w:commentRangeEnd w:id="0"/>"#] {
        for (tail, expected) in [
            (marker.to_owned(), format!("<w:p/>{marker}")),
            (format!("{marker}<w:p/>"), format!("{marker}<w:p/>")),
        ] {
            let mut d = open(&format!("<w:tbl><w:tr><w:tc><w:p/>{tail}</w:tc></w:tr></w:tbl>"));
            d.insert_table(place, &spec).unwrap();
            let xml = body_of(&d);
            assert!(xml.contains(&format!("</w:tbl>{expected}</w:tc>")), "{xml}");
        }
    }
    let mut d = open("<w:p/>");
    d.insert_table(place, &spec).unwrap();
    assert!(body_of(&d).ends_with("</w:tbl>"));

    let header = story_xml("hdr", "<w:p/>");
    let mut d = Document::from_bytes(package(&document_xml("<w:p/>"), &[
        ("header", "header1.xml", &header),
    ])).unwrap();
    let story = d.stories().nth(1).unwrap().index();
    d.insert_table(Place::After(ParaRef::new(story, 0)), &spec).unwrap();
    let xml = String::from_utf8(part(&d.to_bytes().unwrap(), "word/header1.xml")).unwrap();
    assert!(xml.contains("</w:tbl><w:p/></w:hdr>"), "{xml}");
}

#[test]
fn create_table_other_stories() {
    let header = story_xml("hdr", "<w:p/>");
    let notes = story_xml("footnotes", "<w:footnote w:id='1'><w:p/></w:footnote>");
    let mut d = Document::from_bytes(package(&document_xml("<w:p/>"), &[
        ("header", "header1.xml", &header), ("footnotes", "footnotes.xml", &notes),
    ])).unwrap();
    let stories: Vec<_> = d.stories().skip(1).map(|s| s.index()).collect();
    assert_eq!(stories.len(), 2);
    for &story in &stories {
        d.insert_table(Place::Before(ParaRef::new(story, 0)), &rectangle(1, 1)).unwrap();
    }
    let d = Document::from_bytes(d.to_bytes().unwrap()).unwrap();
    for story in stories {
        assert_eq!(d.table_count(story), 1);
    }
}

#[test]
fn create_table_refusals_are_atomic() {
    let place = Place::After(ParaRef::new(MAIN, 0));
    let mut d = open("<w:p/>");
    let mut zero = rectangle(1, 1);
    zero.rows[0].cells[0].span = 0;
    let mut no_columns = rectangle(1, 1);
    no_columns.column_widths.clear();
    for spec in [rectangle(0, 1), no_columns, zero] {
        assert_matches!(refused(&mut d, |d| d.insert_table(place, &spec)), Error::InvalidValue { .. });
    }
    let mut spec = rectangle(2, 2);
    spec.rows[1].cells.clear();
    assert_matches!(refused(&mut d, |d| d.insert_table(place, &spec)), Error::InvalidValue { .. });
    let check = |s: &TableSpec| {
        assert_matches!(refused(&mut open("<w:p/>"), |d| d.insert_table(place, s)), Error::InconsistentGrid);
    };
    spec.rows[1].cells = vec![CellSpec::default(); 3]; // wider than the 2-column grid
    check(&spec);
    spec.rows[1].cells.truncate(1);
    spec.rows[1].cells[0].span = 2;
    spec.rows[1].cells[0].v_merge = Some(CellMerge::Continue);
    check(&spec);
    spec.rows[0].cells[0].v_merge = Some(CellMerge::Restart);
    check(&spec);
    spec.rows[0].cells[0].v_merge = Some(CellMerge::Continue);
    check(&spec);
    let mut shifted = rectangle(2, 2);
    shifted.rows[0].cells[1].v_merge = Some(CellMerge::Restart);
    shifted.rows[1].cells[0].v_merge = Some(CellMerge::Continue);
    check(&shifted);
    // Grid column 2 moves from the second physical cell to the third.
    let mut split = rectangle(2, 3);
    split.rows[0].cells.pop();
    split.rows[0].cells[0].span = 2;
    split.rows[0].cells[1].v_merge = Some(CellMerge::Restart);
    split.rows[1].cells[2].v_merge = Some(CellMerge::Continue);
    d.insert_table(place, &split).unwrap();
    split.rows[1].cells[2].v_merge = None;
    split.rows[1].cells[1].v_merge = Some(CellMerge::Continue);
    check(&split);
    let mut gap = rectangle(3, 1);
    gap.rows[0].cells[0].v_merge = Some(CellMerge::Restart);
    gap.rows[2].cells[0].v_merge = Some(CellMerge::Continue);
    check(&gap);
    let mut first = rectangle(1, 1);
    first.rows[0].cells[0].v_merge = Some(CellMerge::Continue);
    check(&first);
    let valid = rectangle(1, 1);
    let mut d = open("<w:p><w:pPr><w:sectPr/></w:pPr></w:p>");
    assert_matches!(refused(&mut d, |d| d.insert_table(place, &valid)), Error::SectionBreakAtEnd);
    let mut d = open("<w:sdt><w:sdtContent><w:p/></w:sdtContent></w:sdt>");
    assert_matches!(refused(&mut d, |d| d.insert_table(place, &valid)), Error::UnsupportedContext { .. });
}

#[test]
fn create_table_layer_two_refusals_are_atomic() {
    let place = Place::Before(ParaRef::new(MAIN, 0));
    let spec = rectangle(1, 1);
    let xml = format!(r#"<document xmlns="{W_NS}"><body><p/></body></document>"#);
    let mut d = Document::from_bytes(package(&xml, &[])).unwrap();
    assert_matches!(refused(&mut d, |d| d.insert_table(place, &spec)),
        Error::Core(ooxml_core::Error::NamespaceNotInScope(_)));
    let body = (0..84).fold("<w:p/>".to_owned(), |inner, _| {
        table(&[100], &[format!("<w:tr><w:tc>{inner}</w:tc></w:tr>")])
    });
    let mut d = open(&body);
    assert_matches!(refused(&mut d, |d| d.insert_table(place, &spec)),
        Error::Core(ooxml_core::Error::TooDeep { .. }));
}

use ooxml_docx::{Border, BorderStyle, CellBorders, CellMargins, Color, Shading, ShadingPattern, TableBorders};

fn decorated_table() -> TableSpec {
    let mut spec = rectangle(1, 1);
    let line = |size| Some(Border {
        style: BorderStyle::Single, size, space: 3, color: Color::Rgb(1, 2, 3),
    });
    spec.borders = Some(TableBorders {
        top: line(1), left: line(2), bottom: line(3), right: line(4),
        inside_h: line(5), inside_v: line(6),
    });
    spec.shading = Some(Shading {
        pattern: ShadingPattern::Clear, color: Color::Auto, fill: Color::Rgb(255, 0, 0),
    });
    spec.cell_margins = Some(CellMargins {
        top: Some(TableWidth::Dxa(10)), left: Some(TableWidth::Pct(20)),
        bottom: Some(TableWidth::Nil), right: Some(TableWidth::Auto),
    });
    spec.layout = Some(TableLayout::Fixed);
    let cell = &mut spec.rows[0].cells[0];
    cell.borders = Some(CellBorders {
        top: line(7), left: line(8), bottom: line(9), right: line(10),
        inside_h: line(11), inside_v: line(12), tl2br: line(13), tr2bl: line(14),
    });
    cell.shading = Some(Shading {
        pattern: ShadingPattern::Pct37, color: Color::Auto, fill: Color::Rgb(0, 255, 0),
    });
    cell.margins = Some(CellMargins { top: Some(TableWidth::Dxa(99)), ..spec.cell_margins.unwrap() });
    cell.v_align = Some(CellVAlign::Bottom);
    spec
}

#[test]
fn auto_width_with_a_size_writes_it() {
    let mut d = open("<w:p/>");
    let mut spec = rectangle(1, 1);
    spec.width = Some(TableWidth::AutoSized(100));
    d.insert_table(Place::Before(ParaRef::new(MAIN, 0)), &spec).unwrap();
    let body = body_of(&d);
    assert!(body.contains("w:type=\"auto\"") && body.contains("w:w=\"100\""), "{body}");
    spec.width = Some(TableWidth::Auto);
    let mut d = open("<w:p/>");
    d.insert_table(Place::Before(ParaRef::new(MAIN, 0)), &spec).unwrap();
    assert!(body_of(&d).contains("w:w=\"0\""));
}

#[test]
fn decorated_table_round_trip_and_locality() {
    let before = document_xml("<!--keep--><w:p/>");
    let pos = before.find("<w:p/>").unwrap();
    let input = package(&before, &[]);
    let insert = || {
        let mut d = Document::from_bytes(input.clone()).unwrap();
        d.insert_table(Place::Before(ParaRef::new(MAIN, 0)), &decorated_table()).unwrap();
        d.to_bytes().unwrap()
    };
    let saved = insert();
    assert_eq!(saved, insert());
    let d = Document::from_bytes(saved).unwrap();
    let xml = String::from_utf8(d.package().read_part("word/document.xml").unwrap()).unwrap();
    let added = xml.strip_prefix(&before[..pos]).unwrap().strip_suffix(&before[pos..]).unwrap();
    let borders = |first, count| {
        ["top", "left", "bottom", "right", "insideH", "insideV", "tl2br", "tr2bl"]
            .into_iter().take(count).enumerate().map(|(i, side)| {
                let size = first + i;
                format!(r#"<w:{side} w:val="single" w:sz="{size}" w:space="3" w:color="010203"/>"#)
            }).collect::<String>()
    };
    let margins = |top| format!(r#"<w:top w:type="dxa" w:w="{top}"/><w:left w:type="pct" w:w="20"/><w:bottom w:type="nil" w:w="0"/><w:right w:type="auto" w:w="0"/>"#);
    assert_eq!(added, format!(concat!(
        "<w:tbl><w:tblPr><w:tblBorders>{}</w:tblBorders>",
        r#"<w:shd w:val="clear" w:color="auto" w:fill="FF0000"/><w:tblLayout w:type="fixed"/>"#,
        "<w:tblCellMar>{}</w:tblCellMar></w:tblPr>",
        r#"<w:tblGrid><w:gridCol w:w="1200"/></w:tblGrid><w:tr><w:tc><w:tcPr>"#,
        "<w:tcBorders>{}</w:tcBorders>",
        r#"<w:shd w:val="pct37" w:color="auto" w:fill="00FF00"/><w:tcMar>{}</w:tcMar>"#,
        r#"<w:vAlign w:val="bottom"/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>"#
    ), borders(1, 6), margins(10), borders(7, 8), margins(99)));
}

#[test]
fn decorated_table_empty_groups_are_omitted() {
    let insert = |spec: &TableSpec| {
        let mut d = open("<w:p/>");
        d.insert_table(Place::Before(ParaRef::new(MAIN, 0)), spec).unwrap();
        body_of(&d)
    };
    let mut spec = rectangle(1, 1);
    let plain = insert(&spec);
    spec.borders = Some(TableBorders::default());
    spec.cell_margins = Some(CellMargins::default());
    spec.rows[0].cells[0].borders = Some(CellBorders::default());
    spec.rows[0].cells[0].margins = Some(CellMargins::default());
    assert_eq!(insert(&spec), plain);
}

#[test]
fn ragged_rows_are_written_as_given_and_wider_rows_refused() {
    let place = Place::After(ParaRef::new(MAIN, 0));
    let mut spec = rectangle(2, 3);
    spec.rows[1].cells.truncate(1);
    let mut d = open("<w:p/>");
    d.insert_table(place, &spec).unwrap();
    let body = body_of(&d);
    assert_eq!(body.matches("<w:gridCol").count(), 3);
    assert_eq!(body.matches("<w:tc>").count(), 4, "row 1 is written short, not padded: {body}");
    spec.rows[1].cells = vec![CellSpec::default(); 4];
    assert_matches!(refused(&mut open("<w:p/>"), |d| d.insert_table(place, &spec)), Error::InconsistentGrid);
}

#[test]
fn ragged_table_is_refused_by_later_grid_edits() {
    let mut spec = rectangle(2, 3);
    spec.rows[1].cells.truncate(1);
    let mut d = open("<w:p/>");
    d.insert_table(Place::After(ParaRef::new(MAIN, 0)), &spec).unwrap();
    let mut d = Document::from_bytes(d.to_bytes().unwrap()).unwrap();
    let rows = |d: &mut Document| refused(d, |d| d.insert_rows(t0(), 0, 1, RowTemplate::Below));
    assert_matches!(rows(&mut d), Error::InconsistentGrid);
    assert_matches!(refused(&mut d, |d| d.delete_rows(t0(), 0..1)), Error::InconsistentGrid);
    assert_matches!(refused(&mut d, |d| d.insert_column(t0(), 0, 500)), Error::InconsistentGrid);
    assert_matches!(refused(&mut d, |d| d.delete_column(t0(), 0)), Error::InconsistentGrid);
    assert_matches!(refused(&mut d, |d| d.merge_cells(t0(), 0..1, 0..2)), Error::InconsistentGrid);
}

#[test]
fn decorated_table_atomic_refusals() {
    let place = Place::Before(ParaRef::new(MAIN, 0));
    let mut spec = decorated_table();
    let extra = spec.rows[0].cells[0].clone();
    spec.rows[0].cells.push(extra); // one cell wider than the grid
    assert_matches!(refused(&mut open("<w:p/>"), |d| d.insert_table(place, &spec)), Error::InconsistentGrid);
    let body = (0..83).fold("<w:p/>".to_owned(), |inner, _| {
        table(&[100], &[format!("<w:tr><w:tc>{inner}</w:tc></w:tr>")])
    });
    let mut d = open(&body);
    let mut spec = decorated_table();
    assert_matches!(refused(&mut d, |d| d.insert_table(place, &spec)), Error::Core(ooxml_core::Error::TooDeep { .. }));
    spec.rows[0].cells[0].borders = None;
    assert_matches!(refused(&mut d, |d| d.insert_table(place, &spec)), Error::Core(ooxml_core::Error::TooDeep { .. }));
    spec.rows[0].cells[0].margins = None;
    d.insert_table(place, &spec).unwrap();
}

// ---------------------------------------------------------------- append_blocks (#945)

use ooxml_docx::{NewBlock, NewParagraph};

fn text_block(t: &str) -> NewBlock {
    NewBlock::Paragraph(NewParagraph { runs: vec![ooxml_docx::NewRun { pieces: vec![ooxml_docx::RunPiece::Text(t.into())], ..Default::default() }], ..Default::default() })
}

/// What a loop of `append_paragraph`, `insert_table` and `insert_paragraph_with` does (the reference of the batch):
/// one kept empty paragraph is the insertion point; a paragraph fills it, a table goes before it.
fn by_loop(doc: &mut Document, blocks: &[NewBlock], mut anchor: Option<ParaRef>) -> Result<(), Error> {
    let mut previous: Option<ParaRef> = None;
    for block in blocks {
        let p = if let Some(p) = anchor.take() {
            p
        } else if let Some(prev) = previous {
            doc.insert_paragraph_with(Place::After(prev), &NewParagraph::default())?
        } else {
            let i = doc.append_paragraph("")?;
            doc.paragraph(i).unwrap().para_ref()
        };
        match block {
            NewBlock::Paragraph(item) => {
                doc.format_paragraph(p, &item.format)?;
                if !item.runs.is_empty() {
                    doc.insert_runs(ooxml_docx::RunPosition::EndOf(p), &item.runs)?;
                }
                previous = Some(p);
            }
            NewBlock::Table { spec, cells } => {
                let before = doc.story_at(p.story()).unwrap().paragraph_count();
                let inserted = doc.insert_table(Place::Before(p), spec)?;
                for (r, c, children) in cells.iter().rev() {
                    by_loop(doc, children, Some(inserted.cells[*r][*c]))?;
                }
                let now = doc.story_at(p.story()).unwrap().paragraph_count();
                anchor = Some(ParaRef::new(p.story(), p.index() + now - before));
                previous = None;
            }
        }
    }
    Ok(())
}

fn tbl_block(rows: usize, cols: usize, cells: Vec<(usize, usize, Vec<NewBlock>)>) -> NewBlock {
    NewBlock::Table { spec: rectangle(rows, cols), cells }
}

fn batch_shapes() -> Vec<Vec<NewBlock>> {
    let inner = || tbl_block(1, 1, vec![(0, 0, vec![text_block("in")])]);
    let t = || tbl_block(2, 2, vec![(0, 0, vec![text_block("a"), text_block("b")]), (1, 0, vec![inner(), inner()]), (1, 1, vec![text_block("c"), inner()])]);
    vec![
        vec![t()], vec![text_block("p"), t()], vec![t(), text_block("p")], vec![text_block("p"), t(), text_block("q")],
        vec![t(), t()], vec![inner(), text_block("p"), inner(), inner()], vec![tbl_block(2, 3, vec![])],
        vec![tbl_block(1, 1, vec![(0, 0, vec![inner()])])],
    ]
}

#[test]
fn append_blocks_is_the_loop() {
    for body in ["<w:p/>", "", "<w:p/><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"1\"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>"] {
        for blocks in batch_shapes() {
            let (mut a, mut b) = (open_body(body), open_body(body));
            a.append_blocks(&blocks).unwrap();
            by_loop(&mut b, &blocks, None).unwrap();
            let xml = |d: &Document| String::from_utf8(d.package().read_part("word/document.xml").unwrap()).unwrap();
            assert_eq!(xml(&a), xml(&b), "{body}");
            assert_eq!(a.paragraph_count(), b.paragraph_count());
        }
    }
}

fn open_body(body: &str) -> Document {
    Document::from_bytes(package(&document_xml(&format!("{body}<w:sectPr/>")), &[])).unwrap()
}

/// Every refusal comes before the first write, and the table's own checks (a zero span, a merge that
/// does not continue, a cell outside the grid or given twice, a list in a cell, deep nesting) name no partial result.
#[test]
fn append_blocks_refusals_write_nothing() {
    let mut doc = open_body("<w:p/>");
    let mut bad = rectangle(1, 1);
    bad.rows[0].cells[0].span = 0;
    let cases: Vec<Vec<NewBlock>> = vec![
        vec![text_block("ok"), NewBlock::Table { spec: bad, cells: vec![] }],
        vec![text_block("ok"), tbl_block(1, 1, vec![(1, 0, vec![])])],
        vec![text_block("ok"), tbl_block(1, 1, vec![(0, 0, vec![text_block("x")]), (0, 0, vec![text_block("y")])])],
        vec![text_block("ok"), NewBlock::Paragraph(NewParagraph { style: Some("NoSuchStyle".into()), ..Default::default() })],
        vec![text_block("ok"), tbl_block(1, 1, vec![(0, 0, vec![NewBlock::Paragraph(NewParagraph { list: Some((1, 0)), ..Default::default() })])])],
    ];
    for blocks in cases {
        refused(&mut doc, |d| d.append_blocks(&blocks));
    }
    // nesting past the depth limit
    let mut deep = tbl_block(1, 1, vec![]);
    for _ in 0..200 {
        deep = tbl_block(1, 1, vec![(0, 0, vec![deep])]);
    }
    refused(&mut doc, |d| d.append_blocks(&[text_block("ok"), deep]));
    assert!(doc.append_blocks(&[]).is_ok());
}

/// The nesting-depth limit (default 256; a cell adds 3 levels, the table 5 with its cell properties):
/// at the last accepted depth the batch writes the loop's bytes, one deeper both refuse, and the refused
/// batch leaves the package byte-identical (the planner's `depth + 3` must equal the writer's check).
#[test]
fn append_blocks_depth_boundary_is_the_loops() {
    let line = Some(Border { style: BorderStyle::Single, size: 4, space: 0, color: Color::Rgb(1, 2, 3) });
    let leaf = |bordered: bool| {
        let mut spec = rectangle(1, 1);
        if bordered {
            spec.rows[0].cells[0].borders = Some(CellBorders { top: line, ..Default::default() });
        }
        NewBlock::Table { spec, cells: vec![] }
    };
    let nested = |levels: usize, bordered: bool| {
        let mut block = leaf(bordered);
        for _ in 1..levels {
            block = tbl_block(1, 1, vec![(0, 0, vec![block])]);
        }
        block
    };
    for bordered in [false, true] {
        let (mut last_ok, mut seen_err) = (0, false);
        for levels in 70..=95 {
            let blocks = [text_block("a"), nested(levels, bordered)];
            let (mut fresh, mut looped) = (open_body("<w:p/>"), open_body("<w:p/>"));
            let ok_loop = by_loop(&mut looped, &blocks, None).is_ok();
            let ok_batch = fresh.append_blocks(&blocks).is_ok();
            assert_eq!(ok_batch, ok_loop, "{levels} levels, bordered {bordered}");
            if ok_batch {
                assert!(!seen_err, "accepted depths form a prefix");
                let xml = |d: &Document| String::from_utf8(d.package().read_part("word/document.xml").unwrap()).unwrap();
                assert_eq!(xml(&fresh), xml(&looped), "{levels}");
                last_ok = levels;
            } else {
                seen_err = true;
                let mut doc = open_body("<w:p/>");
                assert_matches!(refused(&mut doc, |d| d.append_blocks(&blocks)), Error::Core(ooxml_core::Error::TooDeep { .. }));
            }
        }
        // the boundary lies inside the range: the last accepted depth and the first refused one are both tried
        assert!(last_ok > 70 && last_ok < 95, "{last_ok}");
    }
}
