//! ADR-0038 dg13: read-only `Section::format`, `numbering_ids`, `bookmark_names`.

mod common;

use common::*;
use ooxml_docx::{
    Column, Columns, Document, NumberFormat, Orientation, PageMargins, PageNumbering, PageSize, Prop, SectionBreak,
    SectionFormat,
};

const NUMBERING: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="7"/><w:num w:numId="3"><w:abstractNumId w:val="7"/></w:num><w:num w:numId="x"/><w:num w:numId="1"><w:abstractNumId w:val="7"/></w:num></w:numbering>"#;

fn section_doc(sect_pr: &str) -> Document {
    Document::from_bytes(package(&document_xml(&format!("<w:p/><w:sectPr>{sect_pr}</w:sectPr>")), &[])).unwrap()
}

fn format_of(sect_pr: &str) -> SectionFormat {
    section_doc(sect_pr).section(0).unwrap().format()
}

#[test]
fn format_reads_every_field() {
    let f = format_of(
        r#"<w:type w:val="continuous"/><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/>
<w:pgMar w:top="-1" w:right="2" w:bottom="3" w:left="4" w:header="5" w:footer="6" w:gutter="7"/>
<w:pgNumType w:start="9" w:fmt="upperRoman"/><w:cols w:num="2" w:space="10" w:sep="1" w:equalWidth="0"><w:col w:w="100" w:space="5"/><w:col w:w="200"/></w:cols><w:titlePg/>"#,
    );
    assert_eq!(f, SectionFormat {
        page_size: Prop::Set(PageSize { width: 16838, height: 11906, orientation: Some(Orientation::Landscape) }),
        margins: Prop::Set(PageMargins { top: -1, right: 2, bottom: 3, left: 4, header: 5, footer: 6, gutter: 7 }),
        kind: Prop::Set(SectionBreak::Continuous),
        title_page: Prop::Set(true),
        columns: Prop::Set(Columns {
            count: 2, space: Some(10), separator: true, equal_width: false,
            widths: vec![Column { width: 100, space: Some(5) }, Column { width: 200, space: None }],
        }),
        page_numbering: PageNumbering { start: Prop::Set(9), format: Prop::Set(NumberFormat::UpperRoman) },
    });
}

#[test]
fn format_of_an_empty_section_is_all_keep() {
    assert_eq!(format_of(""), SectionFormat::default());
    // No orientation attribute stays None inside a Set page size.
    let f = format_of(r#"<w:pgSz w:w="1" w:h="2"/><w:titlePg w:val="0"/>"#);
    assert_eq!(f.page_size, Prop::Set(PageSize { width: 1, height: 2, orientation: None }));
    assert_eq!(f.title_page, Prop::Set(false));
}

#[test]
fn format_keeps_what_it_cannot_read() {
    let f = format_of(
        r#"<w:type w:val="bogus"/><w:pgSz w:w="abc" w:h="2" w:orient="landscape"/><w:pgMar w:top="1" w:right="2" w:bottom="3" w:left="4"/>
<w:pgNumType w:start="-3" w:fmt="nope"/><w:cols w:num="x"/><w:titlePg w:val="maybe"/>"#,
    );
    assert_eq!(f, SectionFormat::default());
}

#[test]
fn numbering_ids_with_and_without_the_part() {
    let doc = Document::from_bytes(package(&document_xml("<w:p/>"), &[("numbering", "numbering.xml", NUMBERING)])).unwrap();
    assert_eq!(doc.numbering_ids(), [3, 1]); // document order; abstractNumId 7 and "x" absent
    assert!(Document::from_bytes(package(&document_xml("<w:p/>"), &[])).unwrap().numbering_ids().is_empty());
}

#[test]
fn bookmark_names_cover_every_story_and_duplicates() {
    let bm = |id, n| format!(r#"<w:bookmarkStart w:id="{id}" w:name="{n}"/><w:bookmarkEnd w:id="{id}"/>"#);
    let body = format!("<w:p>{}{}{}</w:p><w:p>{}</w:p>", bm(1, "_GoBack"), bm(2, "_Toc1"), bm(3, "dup"), bm(4, "dup"));
    let hdr = story_xml("hdr", &format!("<w:p>{}</w:p>", bm(5, "inHeader")));
    let notes = story_xml("footnotes", &format!(r#"<w:footnote w:id="1"><w:p>{}</w:p></w:footnote>"#, bm(6, "inNote")));
    let doc = Document::from_bytes(package(
        &document_xml(&body),
        &[("header", "header1.xml", &hdr), ("footnotes", "footnotes.xml", &notes)],
    ))
    .unwrap();
    let mut names = doc.bookmark_names();
    names.sort();
    assert_eq!(names, ["_GoBack", "_Toc1", "dup", "dup", "inHeader", "inNote"]);
    assert!(section_doc("").bookmark_names().is_empty());
}

#[test]
fn reading_leaves_the_bytes_unchanged() {
    let body = r#"<w:p><w:bookmarkStart w:id="1" w:name="a"/></w:p><w:sectPr><w:pgSz w:w="1" w:h="2"/></w:sectPr>"#;
    let bytes = package(&document_xml(body), &[("numbering", "numbering.xml", NUMBERING)]);
    let doc = Document::from_bytes(bytes.clone()).unwrap();
    let before = doc.to_bytes().unwrap();
    let _ = (doc.section(0).unwrap().format(), doc.numbering_ids(), doc.bookmark_names());
    assert_eq!(doc.to_bytes().unwrap(), before);
}
