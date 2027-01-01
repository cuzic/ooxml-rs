//! ADR-0011 part 1: new paragraphs (§9.1), section breaks (§6, A2 lifted)
//! and hyperlinks (§4). Unit documents (T2, T4: Err ⇒ byte-identical),
//! T-OPC on the added relationships, T5 read-back with docx-rs, and a
//! fixture sweep.

mod common;

use std::assert_matches;

use common::*;
use ooxml_core::Error as CoreError;
use ooxml_docx::{
    BatchStep,
    Document, Error, HyperlinkTarget, Operation, ParaRef, ParagraphSpec, Place, ReplaceOptions, RunPosition, RunRef,
    SectionBreak, StoryIndex,
};

const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn p(i: usize) -> ParaRef {
    ParaRef::new(StoryIndex::MAIN, i)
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

fn texts(doc: &Document) -> Vec<String> {
    doc.paragraphs().map(|p| p.text()).collect()
}

#[test]
fn insert_paragraphs() {
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/></w:style>"#);
    let body = r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr><w:sectPr/></w:pPr><w:r><w:t>one</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>two</w:t></w:r></w:p>"#;
    let mut doc = Document::from_bytes(package(&document_xml(body), &[("styles", "styles.xml", &styles)])).unwrap();
    let m = doc.find("two", &ReplaceOptions::default()).unwrap().remove(0);
    let new = doc.insert_paragraph(Place::After(p(0)), "a\tb", &ParagraphSpec::LikeNeighbour).unwrap();
    assert_eq!(new, p(1));
    doc.insert_paragraph(Place::Before(p(0)), "zero", &ParagraphSpec::Style("Quote".into())).unwrap();
    doc.insert_paragraph(Place::After(p(3)), "in cell", &ParagraphSpec::Plain).unwrap();
    assert_eq!(texts(&doc), ["zero", "one", "a\tb", "cell", "in cell", "two"]);
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:pPr><w:pStyle w:val="Quote"/></w:pPr><w:r><w:t>zero</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr><w:sectPr/></w:pPr><w:r><w:t>one</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr></w:pPr><w:r><w:t>a</w:t><w:tab/><w:t>b</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p><w:p><w:r><w:t>in cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>two</w:t></w:r></w:p>"#
    );
    // a match found before the inserts is stale: its paragraph moved
    assert_matches!(doc.replace_at(&m, "2", &ReplaceOptions::default()), Err(Error::StaleMatch));
    // the same text moving into a match's index is still stale (generations shift)
    let mut doc = open(r#"<w:p><w:r><w:t>x</w:t></w:r></w:p><w:p><w:r><w:t>x</w:t></w:r></w:p>"#);
    let second = doc.find("x", &ReplaceOptions::default()).unwrap().remove(1);
    doc.insert_paragraph(Place::Before(p(0)), "y", &ParagraphSpec::Plain).unwrap();
    assert_eq!(doc.paragraph(1).unwrap().text(), "x", "the old first paragraph is now at the match's index");
    assert_matches!(doc.replace_at(&second, "z", &ReplaceOptions::default()), Err(Error::StaleMatch));
    // in a header
    let hdr = story_xml("hdr", r#"<w:p><w:r><w:t>h</w:t></w:r></w:p>"#);
    let mut doc = Document::from_bytes(package(&document_xml("<w:p/>"), &[("header", "header1.xml", &hdr)])).unwrap();
    let h = doc.stories().nth(1).unwrap().index();
    doc.insert_paragraph(Place::After(ParaRef::new(h, 0)), "h2", &ParagraphSpec::Plain).unwrap();
    let texts: Vec<String> = doc.story_at(h).unwrap().paragraphs().map(|p| p.text()).collect();
    assert_eq!(texts, ["h", "h2"]);
}

#[test]
fn insert_paragraph_refusals() {
    let mut doc = open(r#"<w:sdt><w:sdtContent><w:p><w:r><w:t>a</w:t></w:r></w:p></w:sdtContent></w:sdt>"#);
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "x", &ParagraphSpec::Plain)), Error::UnsupportedContext { .. });
    let fld = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let mut doc = open(fld);
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "x", &ParagraphSpec::Plain)), Error::InsideField);
    let mut doc = open(r#"<w:p><w:pPr><w:pPrChange w:id="1" w:author="a"><w:pPr/></w:pPrChange></w:pPr></w:p>"#);
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "x", &ParagraphSpec::LikeNeighbour)), Error::TrackedPropertyChange { .. });
    let mut doc = open("<w:p/>");
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "x", &ParagraphSpec::Style("Nope".into()))), Error::UnknownStyle { .. });
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "\u{1}", &ParagraphSpec::Plain)), Error::InvalidXmlChar { .. });
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph(Place::After(p(5)), "x", &ParagraphSpec::Plain)), Error::NoSuchParagraph(5));
    // W2: the structure column allows TC/XE only
    let seq = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>SEQ a</w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p><w:p/>"#;
    let mut doc = open(seq);
    assert!(doc.write_gate_for(Operation::Text).is_ok());
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph(Place::After(p(1)), "x", &ParagraphSpec::Plain)), Error::StaleFieldRisk { .. });
    let tc = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>TC "a"</w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p><w:p/>"#;
    open(tc).insert_paragraph(Place::After(p(1)), "x", &ParagraphSpec::Plain).unwrap();
}

fn rels(doc: &Document, part: &str) -> String {
    let name = match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    };
    String::from_utf8(doc.package().read_part(&name).unwrap_or_default()).unwrap()
}

fn nested_paragraph_body(tables: usize) -> String {
    (0..tables).fold("<w:p/>".to_owned(), |body, _| {
        format!(
            "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w='1000'/></w:tblGrid><w:tr><w:tc>{body}<w:p/></w:tc></w:tr></w:tbl>"
        )
    })
}

#[test]
fn positioned_text_paragraph_depth_refusal_is_atomic() {
    let input = package(&document_xml(&nested_paragraph_body(84)), &[]);
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let generation = doc.generation(p(0));
    for spec in [ParagraphSpec::Plain, ParagraphSpec::LikeNeighbour] {
        let error = doc.insert_paragraph(Place::Before(p(0)), "Text", &spec).unwrap_err();
        assert_matches!(error, Error::Core(CoreError::TooDeep { .. }));
        assert_eq!(doc.generation(p(0)), generation);
        assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");
    }

    let inserted = doc.insert_paragraph(Place::Before(p(0)), "", &ParagraphSpec::Plain).unwrap();
    let reopened = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
    assert_eq!(reopened.paragraph_count(), doc.paragraph_count());
    assert_eq!(reopened.paragraph_at(inserted).unwrap().text(), "");
}

#[test]
fn positioned_styled_paragraph_depth_refusal_is_atomic() {
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="Para"/>"#);
    let input = package(
        &document_xml(&nested_paragraph_body(84)),
        &[("styles", "styles.xml", &styles)],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let generation = doc.generation(p(0));
    let error = doc.insert_paragraph(Place::After(p(0)), "", &ParagraphSpec::Style("Para".into())).unwrap_err();
    assert_matches!(error, Error::Core(CoreError::TooDeep { .. }));
    assert_eq!(doc.generation(p(0)), generation);
    assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");
}

#[test]
fn positioned_styled_text_paragraph_succeeds_at_the_depth_limit() {
    let header = story_xml("hdr", &nested_paragraph_body(84));
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="Para"/>"#);
    let input = package(
        &document_xml(r#"<w:p/><w:sectPr><w:headerReference w:type="default" r:id="rIdX0"/></w:sectPr>"#),
        &[("header", "header1.xml", &header), ("styles", "styles.xml", &styles)],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let anchor = doc.stories().nth(1).unwrap().paragraphs().next().unwrap().para_ref();
    let inserted = doc.insert_paragraph(Place::After(anchor), "Text", &ParagraphSpec::Style("Para".into())).unwrap();
    let saved = doc.to_bytes().unwrap();
    let before = entries(&input);
    let after = entries(&saved);
    assert_eq!(before.len(), after.len());
    for (original, edited) in before.iter().zip(&after) {
        if original.0 != "word/header1.xml" {
            assert_eq!(original, edited);
        }
    }
    let before = String::from_utf8(part(&input, "word/header1.xml")).unwrap();
    let after = String::from_utf8(part(&saved, "word/header1.xml")).unwrap();
    let new_paragraph = r#"<w:p><w:pPr><w:pStyle w:val="Para"/></w:pPr><w:r><w:t>Text</w:t></w:r></w:p>"#;
    assert_ne!(after, before);
    assert_eq!(after.replacen(new_paragraph, "", 1), before);
    let reopened = Document::from_bytes(saved).unwrap();
    assert_eq!(reopened.paragraph_at(inserted).unwrap().text(), "Text");
}

fn sectioned(final_sect: &str, rels_for_header: bool) -> Document {
    let body = format!(r#"<w:p><w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>two</w:t></w:r></w:p>{final_sect}"#);
    let hdr = story_xml("hdr", "<w:p/>");
    let related: Vec<(&str, &str, &str)> = if rels_for_header { vec![("header", "header1.xml", &hdr)] } else { vec![] };
    Document::from_bytes(package(&document_xml(&body), &related)).unwrap()
}

#[test]
fn section_breaks() {
    let s = r#"<w:sectPr><w:headerReference w:type="default" r:id="rIdX0"/><w:pgSz w:w="12240" w:h="15840"/><w:lnNumType w:countBy="1" w:restart="newSection"/><w:pgNumType w:fmt="lowerRoman" w:start="3"/><w:titlePg/></w:sectPr>"#;
    let mut doc = sectioned(s, true);
    let untouched_entries = |bytes: &[u8]| {
        let mut entries = entries(bytes);
        entries.retain(|(name, ..)| name != "word/document.xml");
        entries
    };
    let before = untouched_entries(&doc.to_bytes().unwrap());
    doc.insert_section_break(p(0), SectionBreak::Continuous).unwrap();
    let saved = doc.to_bytes().unwrap();
    assert_eq!(untouched_entries(&saved), before);
    let reopened = Document::from_bytes(saved).unwrap();
    assert_eq!(body_of(&reopened), body_of(&doc));
    assert_eq!(texts(&reopened), ["one", "two"]);
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rIdX0"/><w:pgSz w:w="12240" w:h="15840"/><w:lnNumType w:countBy="1" w:restart="newSection"/><w:pgNumType w:fmt="lowerRoman" w:start="3"/><w:titlePg/></w:sectPr></w:pPr><w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>two</w:t></w:r></w:p><w:sectPr><w:headerReference w:type="default" r:id="rIdX0"/><w:type w:val="continuous"/><w:pgSz w:w="12240" w:h="15840"/><w:lnNumType w:countBy="1" w:restart="continuous"/><w:pgNumType w:fmt="lowerRoman"/><w:titlePg/></w:sectPr>"#
    );
    assert_matches!(refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::NextPage)), Error::AlreadySectionEnd);
    // a break inside a table, a revision, an undefined reference, no sectPr at all
    let mut doc = open(r#"<w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:sectPr/>"#);
    assert_matches!(refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::NextPage)), Error::UnsupportedContext { .. });
    let mut doc = sectioned(r#"<w:sectPr><w:sectPrChange w:id="1" w:author="a"><w:sectPr/></w:sectPrChange></w:sectPr>"#, false);
    assert_matches!(refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::NextPage)), Error::TrackedPropertyChange { element: "w:sectPrChange" });
    let mut doc = sectioned(r#"<w:sectPr><w:headerReference w:type="default" r:id="rId9"/></w:sectPr>"#, true);
    assert_matches!(refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::NextPage)), Error::RelIdReferenced { .. });
    let mut doc = sectioned("", false);
    assert_matches!(refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::NextPage)), Error::NoSectionProperties);
    // printerSettings carries r:id: the copy is refused (NotDetachable)
    let mut doc = sectioned(r#"<w:sectPr><w:printerSettings r:id="rIdX0"/></w:sectPr>"#, true);
    assert_matches!(refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::NextPage)), Error::Core(CoreError::NotDetachable { .. }));
    // a section ended by a later paragraph: that paragraph's sectPr is S
    let body = r#"<w:p/><w:p><w:pPr><w:sectPr><w:pgSz w:w="1"/></w:sectPr></w:pPr></w:p><w:sectPr><w:pgSz w:w="2"/></w:sectPr>"#;
    let mut doc = open(body);
    let generations = [doc.generation(p(0)), doc.generation(p(1))];
    doc.insert_section_break(p(0), SectionBreak::OddPage).unwrap();
    assert_ne!(doc.generation(p(0)), generations[0]);
    assert_ne!(doc.generation(p(1)), generations[1]);
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="1"/></w:sectPr></w:pPr></w:p><w:p><w:pPr><w:sectPr><w:type w:val="oddPage"/><w:pgSz w:w="1"/></w:sectPr></w:pPr></w:p><w:sectPr><w:pgSz w:w="2"/></w:sectPr>"#
    );
}

#[test]
fn append_moves_the_last_section_with_its_references() {
    let body = r#"<w:p><w:r><w:t>one</w:t></w:r></w:p><w:p><w:pPr><w:sectPr><w:footerReference w:type="first" r:id="rIdX0"/><w:pgSz w:w="11906"/></w:sectPr></w:pPr><w:r><w:t>last</w:t></w:r></w:p>"#;
    let ftr = story_xml("ftr", "<w:p/>");
    let mut doc = Document::from_bytes(package(&document_xml(body), &[("footer", "footer1.xml", &ftr)])).unwrap();
    assert_eq!(doc.append_paragraph("NEW").unwrap(), 2);
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:r><w:t>one</w:t></w:r></w:p><w:p><w:pPr></w:pPr><w:r><w:t>last</w:t></w:r></w:p><w:p><w:pPr><w:sectPr><w:footerReference w:type="first" r:id="rIdX0"/><w:pgSz w:w="11906"/></w:sectPr></w:pPr><w:r><w:t>NEW</w:t></w:r></w:p>"#
    );
    let re = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
    assert_eq!(texts(&re), ["one", "last", "NEW"]);
    assert_eq!(re.stories().nth(1).unwrap().sections().len(), 1, "the footer is still used by the (only) section");
}

#[test]
fn append_cannot_move_the_last_section_next_to_same_slot_alternate_content() {
    let body = format!(
        r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="w"><w:p/></mc:Choice><mc:Fallback><w:p/></mc:Fallback></mc:AlternateContent><w:p><w:pPr><w:sectPr><w:pgSz w:w="11906"/></w:sectPr></w:pPr><w:r><w:t>last</w:t></w:r></w:p>"#,
        ooxml_core::name::MC_NS,
    );
    let input = package(&document_xml(&body), &[]);
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    assert_matches!(
        doc.append_paragraph("new"),
        Err(Error::Core(CoreError::UnresolvedSibling(q))) if q == ooxml_core::QName::new(W_NS, "body")
    );
    assert_eq!(doc.to_bytes().unwrap(), input);
}

#[test]
fn insert_like_neighbour_refuses_paragraph_local_namespace() {
    let mut doc = open(r#"<w:p xmlns:x="urn:x"><w:pPr><w:jc w:val="left" x:a="1"/></w:pPr></w:p><w:p/>"#);
    assert_matches!(
        refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "new", &ParagraphSpec::LikeNeighbour)),
        Error::Core(CoreError::NamespaceNotInScope(ns)) if ns == "urn:x"
    );
}

#[test]
fn append_a2_refuses_paragraph_local_namespace_in_section_properties() {
    let mut doc = open(r#"<w:p xmlns:x="urn:x"><w:pPr><w:sectPr x:a="1"/></w:pPr></w:p>"#);
    assert_matches!(
        refused(&mut doc, |d| d.append_paragraph("new")),
        Error::Core(CoreError::NamespaceNotInScope(ns)) if ns == "urn:x"
    );
}

#[test]
fn insert_like_neighbour_a2_refuses_paragraph_local_namespace() {
    let mut doc = open(r#"<w:p xmlns:x="urn:x"><w:pPr><w:jc w:val="left" x:a="1"/><w:sectPr/></w:pPr></w:p>"#);
    assert_matches!(
        refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "new", &ParagraphSpec::LikeNeighbour)),
        Error::Core(CoreError::NamespaceNotInScope(ns)) if ns == "urn:x"
    );
}

#[test]
fn insert_after_a2_keeps_the_landscape_section() {
    let section = r#"<w:sectPr><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/></w:sectPr>"#;
    let num = r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr>"#;
    let body = format!(r#"<w:p/><w:p><w:pPr>{num}{section}</w:pPr><w:r><w:t>last</w:t></w:r></w:p>"#);
    let style = r#"<w:pStyle w:val="Quote"/>"#;
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/></w:style>"#);
    for (spec, properties) in [
        (ParagraphSpec::Plain, ""),
        (ParagraphSpec::LikeNeighbour, num),
        (ParagraphSpec::Style("Quote".into()), style),
    ] {
        let mut doc = Document::from_bytes(package(&document_xml(&body), &[("styles", "styles.xml", &styles)])).unwrap();
        let generation = doc.generation(p(1));
        assert_eq!(doc.insert_paragraph(Place::After(p(1)), "new", &spec).unwrap(), p(2));
        assert_ne!(doc.generation(p(1)), generation);
        assert_eq!(
            body_of(&doc),
            format!(r#"<w:p/><w:p><w:pPr>{num}</w:pPr><w:r><w:t>last</w:t></w:r></w:p><w:p><w:pPr>{properties}{section}</w:pPr><w:r><w:t>new</w:t></w:r></w:p>"#)
        );
    }
    for wrapped in [
        format!("<w:sdt><w:sdtContent><w:p><w:pPr>{section}</w:pPr></w:p></w:sdtContent></w:sdt>"),
        format!("<w:tbl><w:tr><w:tc><w:p><w:pPr>{section}</w:pPr></w:p></w:tc></w:tr></w:tbl>"),
    ] {
        let mut doc = open(&wrapped);
        assert_matches!(
            refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "new", &ParagraphSpec::Plain)),
            Error::SectionBreakAtEnd
        );
    }
}

#[test]
fn styled_a2_insertion_refuses_a_missing_wml_attribute_prefix() {
    let xml = format!(r#"<document xmlns="{W_NS}"><body><p><pPr><sectPr/></pPr></p></body></document>"#);
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/></w:style>"#);
    let mut doc = Document::from_bytes(package(&xml, &[("styles", "styles.xml", &styles)])).unwrap();
    assert_matches!(
        refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "x", &ParagraphSpec::Style("Quote".into()))),
        Error::Core(CoreError::NamespaceNotInScope(ns)) if ns == W_NS
    );
}

#[test]
fn a2_section_move_refuses_a_missing_wml_reference_type_prefix() {
    let xml = format!(r#"<document xmlns="{W_NS}" xmlns:r="{R_NS}"><body><p><pPr><sectPr><headerReference xmlns:w="{W_NS}" w:type="default" r:id="rIdX0"/></sectPr></pPr></p></body></document>"#);
    let header = story_xml("hdr", "<w:p/>");
    let mut doc = Document::from_bytes(package(&xml, &[("header", "header1.xml", &header)])).unwrap();
    assert_matches!(
        refused(&mut doc, |d| d.insert_paragraph(Place::After(p(0)), "x", &ParagraphSpec::Plain)),
        Error::Core(CoreError::NamespaceNotInScope(ns)) if ns == W_NS
    );
    assert_matches!(
        refused(&mut doc, |d| d.append_paragraph("x")),
        Error::Core(CoreError::NamespaceNotInScope(ns)) if ns == W_NS
    );
}

#[test]
fn empty_paragraph_inside_a_complex_field_refuses_structure_edits() {
    let body = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>HYPERLINK "https://example.com/"</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>first</w:t></w:r></w:p><w:p/><w:p><w:r><w:t>last</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p><w:sectPr/>"#;
    let mut doc = open(body);
    for place in [Place::Before(p(1)), Place::After(p(1))] {
        assert_matches!(
            refused(&mut doc, |d| d.insert_paragraph(place, "x", &ParagraphSpec::Plain)),
            Error::InsideField
        );
    }
    assert_matches!(
        refused(&mut doc, |d| d.insert_hyperlink(RunPosition::EndOf(p(1)), "x", &HyperlinkTarget::External("https://example.com/".into()))),
        Error::InsideField
    );
    assert_matches!(
        refused(&mut doc, |d| d.insert_section_break(p(1), SectionBreak::NextPage)),
        Error::InsideField
    );
}

#[test]
fn section_break_refuses_table_section_properties() {
    let mut doc = open(r#"<w:p/><w:tbl><w:tr><w:tc><w:p><w:pPr><w:sectPr><w:pgSz w:w="1"/></w:sectPr></w:pPr></w:p></w:tc></w:tr></w:tbl><w:p/><w:sectPr><w:pgSz w:w="2"/></w:sectPr>"#);
    assert_matches!(
        refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::NextPage)),
        Error::UnsupportedContext { ancestor: "a section break inside a table" }
    );
}

#[test]
fn section_break_refuses_when_relationship_prefix_is_out_of_scope() {
    let xml = format!(r#"<w:document xmlns:w="{W_NS}"><w:body><w:p/><w:p/><w:sectPr><w:headerReference xmlns:r="{R_NS}" w:type="default" r:id="rIdX0"/></w:sectPr></w:body></w:document>"#);
    let header = story_xml("hdr", "<w:p/>");
    let mut doc = Document::from_bytes(package(&xml, &[("header", "header1.xml", &header)])).unwrap();
    assert_matches!(
        refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::NextPage)),
        Error::Core(CoreError::NamespaceNotInScope(ns)) if ns == R_NS
    );
}

#[test]
fn append_refuses_unknown_section_relationship() {
    let mut doc = open(r#"<w:p><w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rId9"/></w:sectPr></w:pPr></w:p>"#);
    assert_matches!(
        refused(&mut doc, |d| d.append_paragraph("x")),
        Error::RelIdReferenced { id } if id == "rId9"
    );
}

#[test]
fn section_break_refuses_last_paragraph_of_final_section() {
    let mut doc = open(r#"<w:p/><w:sectPr><w:pgSz w:w="1"/></w:sectPr>"#);
    assert_matches!(
        refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::NextPage)),
        Error::AlreadySectionEnd
    );
}

#[test]
fn insertions_refuse_separator_notes() {
    for (note, ancestor) in [
        ("footnote", "w:footnote (separator)"),
        ("endnote", "w:endnote (separator)"),
    ] {
        for kind in ["separator", "continuationSeparator", "continuationNotice"] {
            let notes = story_xml(&format!("{note}s"), &format!(r#"<w:{note} w:type="{kind}" w:id="-1"><w:p/></w:{note}>"#));
            let part = format!("{note}s.xml");
            let mut doc = Document::from_bytes(package(&document_xml("<w:p/>"), &[(&format!("{note}s"), &part, &notes)])).unwrap();
            let at = ParaRef::new(doc.stories().nth(1).unwrap().index(), 0);
            assert_matches!(
                refused(&mut doc, |d| d.insert_paragraph(Place::Before(at), "x", &ParagraphSpec::Plain)),
                Error::UnsupportedContext { ancestor: a } if a == ancestor
            );
            assert_matches!(
                refused(&mut doc, |d| d.insert_hyperlink(RunPosition::EndOf(at), "x", &HyperlinkTarget::External("https://example.com/".into()))),
                Error::UnsupportedContext { ancestor: a } if a == ancestor
            );
        }
    }
}

#[test]
fn append_reports_the_tracked_paragraph_properties() {
    let mut doc = open(r#"<w:p><w:pPr><w:sectPr/><w:pPrChange w:id="1" w:author="a"><w:pPr/></w:pPrChange></w:pPr></w:p>"#);
    assert_matches!(
        refused(&mut doc, |d| d.append_paragraph("x")),
        Error::TrackedPropertyChange { element: "w:pPrChange" }
    );
}

#[test]
fn hyperlinks() {
    let styles = story_xml("styles", r#"<w:style w:type="character" w:styleId="a5"><w:name w:val="Hyperlink"/></w:style>"#);
    let body = r#"<w:p><w:r><w:t>see </w:t></w:r><w:r><w:t>end</w:t></w:r></w:p><w:p><w:bookmarkStart w:id="0" w:name="Target"/><w:bookmarkEnd w:id="0"/></w:p>"#;
    let input = package(&document_xml(body), &[("styles", "styles.xml", &styles)]);
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let r = doc.insert_hyperlink(RunPosition::After(RunRef::new(p(0), 0)), "ACME", &HyperlinkTarget::External("https://example.com/a b%20c".replace(' ', "%20"))).unwrap();
    assert_eq!(r, RunRef::new(p(0), 1));
    assert_eq!(doc.paragraph(0).unwrap().text(), "see ACMEend");
    doc.insert_hyperlink(RunPosition::EndOf(p(0)), "internal", &HyperlinkTarget::Bookmark("target".into())).unwrap();
    let b = body_of(&doc);
    assert!(
        b.starts_with(r#"<w:p><w:r><w:t>see </w:t></w:r><w:hyperlink r:id="rId1" w:history="1"><w:r><w:rPr><w:rStyle w:val="a5"/></w:rPr><w:t>ACME</w:t></w:r></w:hyperlink><w:r><w:t>end</w:t></w:r><w:hyperlink w:anchor="target" w:history="1"><w:r><w:rPr><w:rStyle w:val="a5"/></w:rPr><w:t>internal</w:t></w:r></w:hyperlink></w:p>"#),
        "{b}"
    );
    // T-OPC: the new relationship is external, unique, and resolves
    let rel = rels(&doc, "word/document.xml");
    assert!(rel.contains(r#"Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/a%20b%20c" TargetMode="External""#), "{rel}");
    let id = b.split(r#"r:id=""#).nth(1).unwrap().split('"').next().unwrap();
    assert!(rel.contains(&format!(r#"Id="{id}""#)));
    assert_eq!(rel.matches(&format!(r#"Id="{id}""#)).count(), 1);
    // only document.xml and its .rels changed (T3)
    let out = doc.to_bytes().unwrap();
    let changed: Vec<String> = entries(&out).into_iter().filter(|e| !entries(&input).contains(e)).map(|e| e.0).collect();
    assert!(changed.iter().all(|n| n == "word/_rels/document.xml.rels" || n == "word/document.xml"), "{changed:?}");
    // T5: docx-rs reads the hyperlink back
    let json = docx_rs::read_docx(&out).unwrap().json();
    assert!(json.contains("https://example.com/a%20b%20c") || json.contains("hyperlink"), "docx-rs sees the hyperlink");
}

#[test]
fn hyperlink_declares_r_only_when_needed_and_refusals() {
    // a document root without xmlns:r: the hyperlink declares it
    let xml = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W_NS}"><w:body><w:p><w:r><w:t>a</w:t></w:r></w:p></w:body></w:document>"#);
    let mut doc = Document::from_bytes(package(&xml, &[])).unwrap();
    doc.insert_hyperlink(RunPosition::EndOf(p(0)), "x", &HyperlinkTarget::External("mailto:a@example.com".into())).unwrap();
    let b = body_of(&doc);
    assert!(b.contains(&format!(r#"<w:hyperlink xmlns:r="{R_NS}" r:id="#)), "{b}");
    // refusals
    let mut doc = open(r#"<w:p><w:hyperlink w:anchor="x"><w:r><w:t>in</w:t></w:r></w:hyperlink></w:p>"#);
    assert_matches!(refused(&mut doc, |d| d.insert_hyperlink(RunPosition::After(RunRef::new(p(0), 0)), "x", &HyperlinkTarget::External("https://e/".into()))), Error::NestedHyperlink);
    assert_matches!(refused(&mut doc, |d| d.insert_hyperlink(RunPosition::EndOf(p(0)), "x", &HyperlinkTarget::External("example.com".into()))), Error::InvalidValue { .. });
    assert_matches!(refused(&mut doc, |d| d.insert_hyperlink(RunPosition::EndOf(p(0)), "x", &HyperlinkTarget::Bookmark("missing".into()))), Error::UnknownBookmark { .. });
    // a dangling r:id: the new id never equals it (review N4; core's
    // allocation already skips ids the source part's attributes use, PR #38
    // M7, and ooxml-docx's RelIdReferenced check is the safety net)
    let mut doc = open(r#"<w:p><w:r><w:object><v:imagedata xmlns:v="urn:schemas-microsoft-com:vml" r:id="rId1"/></w:object></w:r></w:p>"#);
    doc.insert_hyperlink(RunPosition::EndOf(p(0)), "x", &HyperlinkTarget::External("https://e/".into())).unwrap();
    assert!(body_of(&doc).contains(r#"<w:hyperlink r:id="rId2" w:history="1">"#), "{}", body_of(&doc));
    // core refuses a target with whitespace
    let mut doc = open("<w:p/>");
    assert_matches!(refused(&mut doc, |d| d.insert_hyperlink(RunPosition::EndOf(p(0)), "x", &HyperlinkTarget::External("https://e/a b".into()))), Error::Core(_));
}

/// The zip's entry names, for T3.
fn names(bytes: &[u8]) -> Vec<String> {
    part_names(bytes)
}

/// Fixture sweep: on every writable fixture, a paragraph after each of the
/// first 30 paragraphs of every story, a section break after the first
/// body paragraph that allows one, a hyperlink at the end of the first
/// paragraph that allows one, then append. Refusals change nothing; the
/// output reopens, keeps every original text in order, and only the main
/// story parts and the main part's relationships change.
#[test]
fn fixture_sweep() {
    let (mut ok, mut refusals) = (0, 0);
    for stem in writable() {
        let input = fixture(stem);
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        let before_names = names(&input);
        let stories: Vec<StoryIndex> = doc.stories().map(|s| s.index()).collect();
        let mut expected: Vec<Vec<String>> = doc.stories().map(|s| s.paragraphs().map(|p| p.text()).collect()).collect();
        for s in &stories {
            let n = doc.story_at(*s).unwrap().paragraph_count().min(30);
            // from the end, so earlier indices stay valid
            for i in (0..n).rev() {
                let snap = doc.to_bytes().unwrap();
                match doc.insert_paragraph(Place::After(ParaRef::new(*s, i)), "INSERTED", &ParagraphSpec::LikeNeighbour) {
                    Ok(_) => {
                        ok += 1;
                        expected[s.get()].insert(i + 1, "INSERTED".into());
                    }
                    Err(_) => {
                        refusals += 1;
                        assert_eq!(doc.to_bytes().unwrap(), snap, "{stem} Err ⇒ byte-identical");
                    }
                }
            }
        }
        for i in 0..doc.paragraph_count() {
            let snap = doc.to_bytes().unwrap();
            match doc.insert_section_break(p(i), SectionBreak::NextPage) {
                Ok(()) => {
                    ok += 1;
                    break;
                }
                Err(_) => assert_eq!(doc.to_bytes().unwrap(), snap, "{stem}"),
            }
        }
        for (i, t) in expected[0].iter_mut().enumerate() {
            let snap = doc.to_bytes().unwrap();
            match doc.insert_hyperlink(RunPosition::EndOf(p(i)), "LINK", &HyperlinkTarget::External("https://example.com/".into())) {
                Ok(_) => {
                    ok += 1;
                    t.push_str("LINK");
                    break;
                }
                Err(_) => assert_eq!(doc.to_bytes().unwrap(), snap, "{stem}"),
            }
        }
        if doc.append_paragraph("APPENDED").is_ok() {
            expected[0].push("APPENDED".into());
        }
        let out = doc.to_bytes().unwrap();
        let re = Document::from_bytes(out.clone()).unwrap();
        let got: Vec<Vec<String>> = re.stories().map(|s| s.paragraphs().map(|p| p.text()).collect()).collect();
        assert_eq!(got, expected, "{stem}");
        // no part added or removed; untouched parts byte-identical
        assert_eq!(names(&out).len(), before_names.len(), "{stem}");
        let story_parts: Vec<String> = doc.stories().map(|s| s.id().part().to_owned()).collect();
        for (a, b) in entries(&out).iter().zip(entries(&input)) {
            if a != &b {
                assert!(story_parts.contains(&a.0) || a.0 == "word/_rels/document.xml.rels" || a.0.ends_with(".rels"), "{stem}: {} changed", a.0);
            }
        }
    }
    eprintln!("structure sweep: {ok} writes, {refusals} refusals");
    assert!(ok > 100);
}

#[test]
fn paragraph_insertion_and_update_fields_refuse_same_slot_alternate_content() {
    let wrap = |member: &str| {
        format!(r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="w">{member}</mc:Choice></mc:AlternateContent>"#,
                ooxml_core::name::MC_NS)
    };
    let mut doc = open(&format!("<w:p/>{}", wrap("<w:p/>")));
    assert_matches!(
        refused(&mut doc, |doc| doc.insert_paragraph(Place::After(p(0)), "new", &ParagraphSpec::Plain)),
        Error::Core(CoreError::UnresolvedSibling(_))
    );

    let settings = story_xml("settings", &wrap("<w:updateFields/>"));
    let bytes = package(&document_xml("<w:p/>"), &[("settings", "settings.xml", &settings)]);
    let mut doc = Document::from_bytes(bytes).unwrap();
    assert_matches!(
        refused(&mut doc, Document::enable_update_fields_on_open),
        Error::Core(CoreError::UnresolvedSibling(_))
    );
}

#[test]
fn positioned_run_insertion_refuses_same_slot_alternate_content() {
    use ooxml_docx::{BookmarkRange, ControlSpec, FieldSpec, TextRange, WrapTarget};

    let ac = format!(r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="w"><w:r/></mc:Choice></mc:AlternateContent>"#,
                     ooxml_core::name::MC_NS);
    let mut doc = open(&format!("<w:p><w:r><w:t>anchor</w:t></w:r>{ac}</w:p>"));
    let anchor = RunRef::new(p(0), 0);
    let at = RunPosition::After(anchor);
    assert_matches!(
        refused(&mut doc, |doc| doc.insert_field(at, FieldSpec::Page)),
        Error::Core(CoreError::UnresolvedSibling(_))
    );
    assert_matches!(
        refused(&mut doc, |doc| doc.add_footnote(at, vec!["note".into()])),
        Error::Core(CoreError::UnresolvedSibling(_))
    );
    assert_matches!(
        refused(&mut doc, |doc| doc.add_bookmark("mark", BookmarkRange::Paragraphs { first: p(0), last: p(0) })),
        Error::Core(CoreError::UnresolvedSibling(_))
    );
    let matched = doc.find("cho", &ReplaceOptions::default()).unwrap().remove(0);
    assert_matches!(
        refused(&mut doc, |doc| doc.add_bookmark("partial", BookmarkRange::Match(&matched))),
        Error::Core(CoreError::UnresolvedSibling(_))
    );
    assert_matches!(
        refused(&mut doc, |doc| doc.wrap_in_control(WrapTarget::Inline(TextRange::new(anchor, anchor)), ControlSpec::default())),
        Error::Core(CoreError::UnresolvedSibling(_))
    );
}

#[test]
fn section_break_refuses_same_slot_alternate_content_in_paragraph_properties() {
    let wrap = |member: &str| format!(
        r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="w">{member}</mc:Choice></mc:AlternateContent>"#,
        ooxml_core::name::MC_NS
    );
    for properties in [
        wrap("<w:pPr/>"),
        format!("<w:pPr>{}</w:pPr>", wrap("<w:sectPr/>")),
    ] {
        let mut doc = open(&format!("<w:p>{properties}<w:r><w:t>anchor</w:t></w:r></w:p><w:p/><w:sectPr/>"));
        assert_matches!(
            refused(&mut doc, |doc| doc.insert_section_break(p(0), SectionBreak::Continuous)),
            Error::Core(CoreError::UnresolvedSibling(_))
        );
    }

    let mut doc = open(&format!("<w:p/><w:p/><w:sectPr>{}</w:sectPr>", wrap("<w:type w:val='continuous'/>")));
    assert_matches!(
        refused(&mut doc, |doc| doc.insert_section_break(p(0), SectionBreak::Continuous)),
        Error::Core(CoreError::NotDetachable { reason: ooxml_core::DetachRefusal::AlternateContent, .. })
    );
}

#[test]
fn block_wrap_refuses_same_slot_alternate_content() {
    let ac = format!(r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="w"><w:p/></mc:Choice></mc:AlternateContent>"#,
                     ooxml_core::name::MC_NS);
    let mut doc = open(&format!("<w:p><w:r><w:t>anchor</w:t></w:r></w:p>{ac}"));
    assert_matches!(
        refused(&mut doc, |doc| doc.wrap_in_control(
            ooxml_docx::WrapTarget::Paragraphs { first: p(0), last: p(0) }, ooxml_docx::ControlSpec::default()
        )),
        Error::Core(CoreError::UnresolvedSibling(_))
    );
}

#[test]
fn run_piece_replacement_refuses_same_slot_alternate_content() {
    let ac = format!(r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="w"><w:t>hidden</w:t></mc:Choice></mc:AlternateContent>"#,
                     ooxml_core::name::MC_NS);
    let mut doc = open(&format!("<w:p><w:r><w:t>anchor</w:t>{ac}</w:r></w:p>"));
    let before = doc.to_bytes().unwrap();
    let matches = doc.find("anchor", &ReplaceOptions::default()).unwrap();
    assert_eq!(matches.len(), 1);
    assert_matches!(
        doc.replace_at(&matches[0], "left\tright\nend", &ReplaceOptions::default()),
        Err(Error::ReplaceRefused { .. })
    );
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn section_break_destination_whitespace_refusal_is_atomic() {
    let mut doc = open(concat!(
        "<w:p xml:space='preserve'/><w:p/><w:sectPr>\n",
        "<w:pgSz w:w='12240' w:h='15840'/>\n</w:sectPr>"
    ));
    let generations = [doc.generation(p(0)), doc.generation(p(1))];
    assert_matches!(
        refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::Continuous)),
        Error::Core(CoreError::NotDetachable {
            reason: ooxml_core::DetachRefusal::InheritedXmlSpace,
            ..
        })
    );
    assert_eq!([doc.generation(p(0)), doc.generation(p(1))], generations);
}

#[test]
fn section_break_later_half_namespace_refusal_is_atomic() {
    let input = format!(r#"<document xmlns="{W_NS}"><body><p/><p/><sectPr/></body></document>"#);
    let mut doc = Document::from_bytes(package(&input, &[])).unwrap();
    let generations = [doc.generation(p(0)), doc.generation(p(1))];
    assert_matches!(
        refused(&mut doc, |d| d.insert_section_break(p(0), SectionBreak::Continuous)),
        Error::Core(CoreError::NamespaceNotInScope(ns)) if ns == W_NS
    );
    assert_eq!([doc.generation(p(0)), doc.generation(p(1))], generations);
}

#[test]
fn like_neighbour_copies_mark_formatting_to_its_inserted_text() {
    let mark = r#"<w:rPr><w:b/><w:sz w:val="2"/></w:rPr>"#;
    let original = format!("<w:p><w:pPr>{mark}</w:pPr></w:p>");
    let other = "<w:p><w:r><w:t>Other</w:t></w:r></w:p>";
    for section in ["", r#"<w:sectPr><w:pgSz w:w="11906"/></w:sectPr>"#] {
        let body = if section.is_empty() {
            format!("{original}{other}")
        } else {
            format!("{other}<w:p><w:pPr>{mark}{section}</w:pPr></w:p>")
        };
        let input = package(&document_xml(&body), &[]);
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        let anchor = p(usize::from(!section.is_empty()));
        let inserted = doc.insert_paragraph(Place::After(anchor), "New", &ParagraphSpec::LikeNeighbour).unwrap();
        let new = format!("<w:p><w:pPr>{mark}{section}</w:pPr><w:r>{mark}<w:t>New</w:t></w:r></w:p>");
        let expected = if section.is_empty() {
            format!("{original}{new}{other}")
        } else {
            format!("{other}{original}{new}")
        };
        assert_eq!(body_of(&doc), expected);
        let saved = doc.to_bytes().unwrap();
        let unchanged = |bytes: &[u8]| {
            entries(bytes).into_iter().filter(|(name, ..)| name != "word/document.xml").collect::<Vec<_>>()
        };
        assert_eq!(unchanged(&saved), unchanged(&input));
        let reopened = Document::from_bytes(saved).unwrap();
        assert_eq!(reopened.paragraph_at(inserted).unwrap().text(), "New");
    }
}

#[test]
fn copying_a_hidden_mark_refuses_only_when_creating_its_text_run() {
    let body = "<w:p><w:pPr><w:rPr><w:vanish/></w:rPr></w:pPr></w:p>";
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="Para"/>"#);
    let input = package(&document_xml(body), &[("styles", "styles.xml", &styles)]);
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let generation = doc.generation(p(0));
    assert_matches!(
        doc.insert_paragraph(Place::After(p(0)), "New", &ParagraphSpec::LikeNeighbour),
        Err(Error::MarkHidden)
    );
    assert_eq!(doc.generation(p(0)), generation);
    assert!(doc.to_bytes().unwrap() == input);
    for (spec, text, new) in [
        (ParagraphSpec::LikeNeighbour, "", body),
        (ParagraphSpec::Plain, "New", "<w:p><w:r><w:t>New</w:t></w:r></w:p>"),
        (
            ParagraphSpec::Style("Para".into()),
            "New",
            r#"<w:p><w:pPr><w:pStyle w:val="Para"/></w:pPr><w:r><w:t>New</w:t></w:r></w:p>"#,
        ),
    ] {
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        doc.insert_paragraph(Place::After(p(0)), text, &spec).unwrap();
        assert_eq!(body_of(&doc), format!("{body}{new}"));
    }
}

use ooxml_docx::{BreakKind, Color, NewParagraph, NewRun, RunPiece};

fn rich_paragraph() -> NewParagraph {
    let mut first = NewRun::default();
    first.format.bold = Prop::Set(true);
    first.format.caps = Prop::Set(true);
    first.format.color = Prop::Set(Color::Rgb(1, 2, 3));
    first.pieces = vec![
        RunPiece::Text(" A\tB\n".into()), RunPiece::Tab, RunPiece::Break(BreakKind::Line),
        RunPiece::Break(BreakKind::Page), RunPiece::Break(BreakKind::Column),
    ];
    let second = NewRun { pieces: vec![RunPiece::Text("end".into())], ..Default::default() };
    let mut paragraph = NewParagraph::default();
    paragraph.format.widow_control = Prop::Set(true);
    paragraph.runs = vec![first, second];
    paragraph
}

#[test]
fn rich_stories_and_section() {
    let hdr = story_xml("hdr", "<w:p/>");
    let notes = story_xml("footnotes", r#"<w:footnote w:id="1"><w:p/></w:footnote>"#);
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="P"/><w:style w:type="character" w:styleId="C"/>"#);
    let body = "<w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p><w:pPr><w:sectPr/></w:pPr></w:p>";
    let input = package(&document_xml(body), &[
        ("header", "header1.xml", &hdr), ("footnotes", "footnotes.xml", &notes), ("styles", "styles.xml", &styles),
    ]);
    let build = || {
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        let mut spec = rich_paragraph();
        spec.style = Some("P".into());
        spec.runs[0].style = Some("C".into());
        let mut anchors = vec![p(1), p(0)];
        anchors.extend(doc.stories().skip(1).map(|s| ParaRef::new(s.index(), 0)));
        assert_eq!(anchors.len(), 4);
        for anchor in anchors {
            doc.insert_paragraph_with(Place::After(anchor), &spec).unwrap();
        }
        doc.to_bytes().unwrap()
    };
    let bytes = build();
    assert_eq!(build(), bytes);
    let doc = Document::from_bytes(bytes).unwrap();
    assert!(body_of(&doc).contains("</w:tbl><w:p><w:pPr></w:pPr></w:p><w:p><w:pPr>"));
    assert!(body_of(&doc).contains("<w:sectPr/></w:pPr><w:r>"));
    for story in doc.stories() {
        for para in story.paragraphs().skip(1).step_by(2) {
            assert_eq!(para.run_count(), 2);
            assert_eq!(para.text(), " A\tB\n\t\n\n\nend");
            let w = |name| ooxml_core::QName::new(W_NS, name);
            let props = para.raw().elements().next().unwrap();
            for name in ["pStyle", "widowControl"] {
                assert!(props.elements().any(|e| e.is(w(name))));
            }
            let run = para.run(0).unwrap().raw();
            let rpr = run.elements().next().unwrap();
            for name in ["rStyle", "b", "caps", "color"] {
                assert!(rpr.elements().any(|e| e.is(w(name))));
            }
            assert_eq!(run.elements().filter(|e| e.is(w("br"))).map(|e| e.attr(w("type"))).collect::<Vec<_>>(),
                [None, None, Some("page"), Some("column")]);
        }
    }
}

#[test]
fn after_run_ignores_unlisted_children() {
    let prefix = r#"<w:p xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x="urn:ext" mc:Ignorable="x"><x:meta id="1"/>"#;
    let mut doc = open(&format!("{prefix}<w:r><w:t>A</w:t></w:r><w:r><w:t>B</w:t></w:r></w:p>"));
    let run = NewRun { pieces: vec![RunPiece::Text("X".into())], ..Default::default() };
    let inserted = doc.insert_runs(RunPosition::After(RunRef::new(p(0), 0)), &[run]).unwrap();
    assert_eq!(doc.paragraph_at(inserted.para()).unwrap().run(inserted.index()).unwrap().text(), "X");
    assert_eq!(texts(&doc), ["AXB"]);
    assert!(body_of(&doc).starts_with(prefix));
}

#[test]
fn rich_runs_order_and_locality() {
    use ooxml_docx::ImageSize;
    let mut doc = open("<w:p/><!--left--><w:p><w:r><w:t>A</w:t></w:r></w:p><!--right--><w:p/>");
    let end = RunPosition::EndOf(p(1));
    let link = doc.insert_hyperlink(end, "link", &HyperlinkTarget::External("https://example.org".into())).unwrap();
    let runs = rich_paragraph().runs;
    assert_matches!(refused(&mut doc, |d| d.insert_runs(RunPosition::After(link), &runs)), Error::NestedHyperlink);
    assert_eq!(doc.insert_runs(end, &runs).unwrap(), RunRef::new(p(1), 2));
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x04\0\0\0\x02\x08\x06\0\0\0\0\0\0\0\0\0\0\0IEND\xaeB`\x82";
    doc.insert_image(end, png, ImageSize::Auto, "").unwrap();
    doc.insert_runs(end, &runs[1..]).unwrap();
    assert_eq!(doc.insert_runs(RunPosition::After(RunRef::new(p(1), 0)), &runs).unwrap(), RunRef::new(p(1), 1));
    let xml = body_of(&doc);
    assert!(xml.starts_with("<w:p/><!--left--><w:p><w:r><w:t>A</w:t></w:r>"));
    assert!(xml.contains("<w:t>end</w:t></w:r><w:hyperlink"));
    assert!(xml.contains("</w:hyperlink><w:r><w:rPr>"));
    assert!(xml.ends_with("</w:drawing></w:r><w:r><w:t>end</w:t></w:r></w:p><!--right--><w:p/>"));
}

#[test]
fn rich_refusals() {
    let mut doc = open("<w:p/>");
    let at = RunPosition::EndOf(p(0));
    assert_matches!(refused(&mut doc, |d| d.insert_runs(at, &[])), Error::InvalidValue { .. });
    let mut spec = rich_paragraph();
    for pieces in [vec![], vec![RunPiece::Text(String::new())]] {
        spec.runs[1].pieces = pieces;
        assert_matches!(refused(&mut doc, |d| d.insert_runs(at, &spec.runs)), Error::InvalidValue { .. });
        assert_matches!(refused(&mut doc, |d| d.insert_paragraph_with(Place::Before(p(0)), &spec)), Error::InvalidValue { .. });
    }
    spec.runs[1].pieces = vec![RunPiece::Text("\0".into())];
    assert_matches!(refused(&mut doc, |d| d.insert_runs(at, &spec.runs)), Error::InvalidXmlChar { .. });
    let mut spec = rich_paragraph();
    spec.runs[1].style = Some("Missing".into());
    assert_matches!(refused(&mut doc, |d| d.insert_runs(at, &spec.runs)), Error::UnknownStyle { .. });
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="Missing"/>"#);
    let mut doc = Document::from_bytes(package(&document_xml("<w:p/>"), &[("styles", "styles.xml", &styles)])).unwrap();
    assert_matches!(refused(&mut doc, |d| d.insert_runs(at, &spec.runs)), Error::StyleTypeMismatch { .. });
    let xml = format!(r#"<document xmlns="{W_NS}"><body><p/></body></document>"#);
    let mut doc = Document::from_bytes(package(&xml, &[])).unwrap();
    let br = NewRun { pieces: vec![RunPiece::Break(BreakKind::Page)], ..Default::default() };
    assert_matches!(refused(&mut doc, |d| d.insert_runs(at, &[br])), Error::Core(CoreError::NamespaceNotInScope(_)));
    let mut doc = open(&format!("{}<w:p/>{}", "<w:tbl><w:tr><w:tc>".repeat(84), "</w:tc></w:tr></w:tbl>".repeat(84)));
    assert_matches!(refused(&mut doc, |d| d.insert_runs(at, &rich_paragraph().runs)), Error::Core(CoreError::TooDeep { .. }));
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph_with(Place::Before(p(0)), &rich_paragraph())), Error::Core(CoreError::TooDeep { .. }));
}

#[test]
fn rich_gates() {
    let mut doc = open(r#"<w:p/><w:p><w:fldSimple w:instr="SEQ Example"/></w:p>"#);
    let at = RunPosition::EndOf(p(0));
    for kind in [BreakKind::Page, BreakKind::Column] {
        let run = NewRun { pieces: vec![RunPiece::Break(kind)], ..Default::default() };
        assert_matches!(refused(&mut doc, |d| d.insert_runs(at, &[run])), Error::StaleFieldRisk { .. });
    }
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph_with(Place::Before(p(0)), &NewParagraph::default())), Error::StaleFieldRisk { .. });
    doc.insert_runs(at, &[NewRun { pieces: vec![RunPiece::Break(BreakKind::Line)], ..Default::default() }]).unwrap();
}

#[test]
fn rich_empty_and_clear() {
    let mut doc = open("<w:p/><!--after--><w:p/>");
    let mut spec = NewParagraph::default();
    spec.format.widow_control = Prop::Clear;
    doc.insert_paragraph_with(Place::Before(p(1)), &spec).unwrap();
    assert_eq!(body_of(&doc), "<w:p/><!--after--><w:p/><w:p/>");
    let mut run = NewRun::default();
    run.format.caps = Prop::Clear;
    run.pieces.push(RunPiece::Text("a".into()));
    doc.insert_runs(RunPosition::EndOf(p(1)), &[run]).unwrap();
    assert_eq!(body_of(&doc), "<w:p/><!--after--><w:p><w:r><w:t>a</w:t></w:r></w:p><w:p/>");
}

#[test]
fn rich_attribute_prefix_only_when_needed() {
    let xml = format!(r#"<document xmlns="{W_NS}"><body><p/></body></document>"#);
    let mut doc = Document::from_bytes(package(&xml, &[])).unwrap();
    let mut spec = rich_paragraph();
    spec.runs[0].pieces.truncate(1);
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph_with(Place::Before(p(0)), &spec)),
        Error::Core(CoreError::NamespaceNotInScope(_)));
    spec.runs[0].format.color = Prop::Keep;
    doc.insert_paragraph_with(Place::Before(p(0)), &spec).unwrap();
    assert_eq!(doc.paragraph(0).unwrap().text(), " A\tB\nend");
}

use ooxml_docx::{Orientation, PageMargins, PageSize, Prop, SectionFormat};

fn section_format() -> SectionFormat {
    SectionFormat {
        page_size: Prop::Set(PageSize { width: 9000, height: 12000, orientation: Some(Orientation::Landscape) }),
        margins: Prop::Set(PageMargins {
            top: i32::MIN, right: 2, bottom: -3, left: 4, header: 5, footer: 6, gutter: u32::MAX,
        }),
        kind: Prop::Set(SectionBreak::EvenPage),
        title_page: Prop::Set(true),
        ..Default::default()
    }
}

#[test]
fn section_format_twips_preserve_integer_spelling() {
    let mut doc = open(concat!(
        r#"<w:p/><w:sectPr><w:pgSz w:w=" 09000 " w:h="012000"/>"#,
        r#"<w:pgMar w:top=" -0 " w:right="02" w:bottom="-03" w:left="04" "#,
        r#"w:header="05" w:footer="06" w:gutter="04294967295"/></w:sectPr>"#,
    ));
    let bytes = doc.to_bytes().unwrap();
    let mut format = SectionFormat {
        page_size: Prop::Set(PageSize { width: 9000, height: 12000, orientation: None }),
        margins: Prop::Set(PageMargins {
            top: 0, right: 2, bottom: -3, left: 4, header: 5, footer: 6, gutter: u32::MAX,
        }),
        ..Default::default()
    };
    doc.format_section(0, &format).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), bytes);

    let mut escaped = open(&body_of(&doc).replace(" 09000 ", "&#x9;09000&#xD;&#xA;"));
    let original = escaped.to_bytes().unwrap();
    escaped.format_section(0, &format).unwrap();
    assert_eq!(escaped.to_bytes().unwrap(), original);

    format.page_size = Prop::Set(PageSize { width: 9000, height: 12001, orientation: None });
    format.margins = section_format().margins;
    let expected = body_of(&doc).replace("012000", "12001").replace(" -0 \"", "-2147483648\"");
    doc.format_section(0, &format).unwrap();
    assert_eq!(body_of(&doc), expected);
}

#[test]
fn section_format_locality() {
    for count in [1, 3] {
        let mut doc = open("<w:p/><w:p/><w:p/><w:sectPr><w:docGrid/></w:sectPr>");
        for i in 0..count - 1 {
            doc.insert_section_break(p(i), SectionBreak::Continuous).unwrap();
        }
        assert_eq!(doc.section_count(), count);
        assert!(doc.section(count).is_none());
        for i in 0..count {
            let section = doc.section(i).unwrap();
            assert_eq!(section.index(), i);
            assert!(section.raw().is(ooxml_core::QName::new(W_NS, "sectPr")));
            for f in [section_format(), SectionFormat {
                kind: Prop::Clear, title_page: Prop::Clear, margins: Prop::Clear, page_size: Prop::Clear,
                ..Default::default()
            }] {
                let old = body_of(&doc);
                let start = old.match_indices("<w:sectPr").nth(i).unwrap().0;
                let end = start + old[start..].find("</w:sectPr>").unwrap();
                doc.format_section(i, &f).unwrap();
                let new = body_of(&doc);
                let (a, b, _) = diff_range(old.as_bytes(), new.as_bytes()).unwrap();
                assert!(start <= a && b <= end);
                let span = new[start..].split("</w:sectPr>").next().unwrap();
                if f.kind == Prop::Clear {
                    assert_eq!(span, "<w:sectPr><w:docGrid/>");
                } else {
                    for attr in ["evenPage", "landscape", "w:w=\"9000\"", "w:h=\"12000\"", "w:titlePg",
                        "w:top=\"-2147483648\"", "w:bottom=\"-3\"", "w:gutter=\"4294967295\""] {
                        assert!(span.contains(attr), "{span}");
                    }
                }
                let bytes = doc.to_bytes().unwrap();
                doc = Document::from_bytes(bytes.clone()).unwrap();
                doc.format_section(i, &f).unwrap();
                assert_eq!(doc.to_bytes().unwrap(), bytes);
            }
        }
    }
}

#[test]
fn section_format_preserves_extensions() {
    let refs = r#"<w:headerReference w:type="default" r:id="rId1"/><w:headerReference w:type="first" r:id="rId2"/>"#;
    let ext = r#"<w:docGrid/><x:a xmlns:x="urn:test" attr='a'/>"#;
    let mut doc = open(&format!(r#"<w:p/><w:sectPr>{refs}<w:pgSz w:code='42' w:orient="portrait"/>{ext}</w:sectPr>"#));
    doc.format_section(0, &section_format()).unwrap();
    doc.format_section(0, &SectionFormat {
        page_size: Prop::Set(PageSize { width: 1, height: 2, orientation: None }),
        title_page: Prop::Set(false),
        ..Default::default()
    }).unwrap();
    let body = body_of(&doc);
    assert!(!body.contains("orient"));
    for kept in [refs, ext, "w:code=\"42\"", "evenPage", "w:pgMar", "w:titlePg w:val=\"0\""] {
        assert!(body.contains(kept), "{body}");
    }
}

fn edit_section(d: &mut Document) -> Result<(), Error> {
    d.format_section(0, &section_format())
}

#[test]
fn section_format_bad_index() {
    let mut doc = open("<w:p/><w:sectPr/>");
    assert_matches!(refused(&mut doc, |d| d.format_section(1, &section_format())), Error::NoSuchSection(1));
}

#[test]
fn section_format_missing() {
    let mut doc = open("<w:p><w:pPr><w:sectPr/></w:pPr></w:p><w:p/>");
    assert_eq!(doc.section_count(), 1);
    assert_matches!(refused(&mut doc, |d| d.format_section(1, &section_format())), Error::NoSectionProperties);
}

#[test]
fn section_format_nested() {
    for (a, b) in [
        ("<w:tbl><w:tr><w:tc>", "</w:tc></w:tr></w:tbl>"),
        ("<w:sdt><w:sdtContent>", "</w:sdtContent></w:sdt>"),
    ] {
        let mut doc = open(&format!("{a}<w:p><w:pPr><w:sectPr/></w:pPr></w:p>{b}<w:sectPr/>"));
        assert_eq!(doc.section_count(), 0);
        assert!(doc.section(0).is_none());
        assert_matches!(refused(&mut doc, edit_section), Error::UnsupportedContext { .. });
    }
}

#[test]
fn section_format_tracked() {
    let mut doc = open("<w:p/><w:sectPr><w:sectPrChange/></w:sectPr>");
    assert_matches!(refused(&mut doc, edit_section), Error::TrackedPropertyChange { .. });
}

#[test]
fn section_format_duplicate() {
    for name in ["type", "pgMar", "pgSz", "titlePg", "docGrid"] {
        let mut doc = open(&format!("<w:p/><w:sectPr><w:{name}/><w:{name}/></w:sectPr>"));
        assert_matches!(refused(&mut doc, edit_section), Error::DuplicateProperty { .. });
    }
}

#[test]
fn section_format_namespace() {
    let xml = format!(r#"<document xmlns="{W_NS}"><body><p/><sectPr/></body></document>"#);
    let mut doc = Document::from_bytes(package(&xml, &[])).unwrap();
    assert_matches!(refused(&mut doc, edit_section), Error::Core(CoreError::NamespaceNotInScope(_)));
}

#[test]
fn section_format_gate() {
    let mut doc = open(r#"<w:p><w:fldSimple w:instr="SEQ x"/></w:p><w:sectPr/>"#);
    assert_matches!(refused(&mut doc, edit_section), Error::StaleFieldRisk { .. });
}

use ooxml_docx::{Column, Columns, NumberFormat, PageNumbering};

fn equal_columns() -> Columns {
    Columns { count: 2, space: Some(720), separator: true, equal_width: true, widths: vec![] }
}

#[test]
fn section_format_columns_and_restart() {
    let build = || {
        let mut doc = open(r#"<w:p/><w:p/><w:sectPr><w:pgNumType w:start="9"/><w:docGrid/></w:sectPr>"#);
        doc.insert_section_break(p(0), SectionBreak::Continuous).unwrap();
        let before = body_of(&doc);
        assert_eq!(before.matches("w:start=").count(), 1);
        let start = before.rfind("<w:sectPr").unwrap();
        let end = before.rfind("</w:sectPr>").unwrap();
        let mut f = SectionFormat {
            columns: Prop::Set(equal_columns()),
            page_numbering: PageNumbering { start: Prop::Set(0), format: Prop::Set(NumberFormat::UpperRoman) },
            ..Default::default()
        };
        doc.format_section(1, &f).unwrap();
        let after = body_of(&doc);
        let (a, b, _) = diff_range(before.as_bytes(), after.as_bytes()).unwrap();
        assert!(start <= a && b <= end);
        assert!(after[start..].contains(r#"<w:pgNumType w:start="0" w:fmt="upperRoman"/><w:cols w:num="2" w:space="720" w:sep="1" w:equalWidth="1"/><w:docGrid/>"#), "{after}");
        f.columns = Prop::Set(Columns {
            count: 3, space: None, separator: false, equal_width: false,
            widths: (1..=3).map(|width| Column { width, space: (width == 1).then_some(20) }).collect(),
        });
        doc.format_section(1, &f).unwrap();
        let bytes = doc.to_bytes().unwrap();
        let mut doc = Document::from_bytes(bytes.clone()).unwrap();
        let xml = body_of(&doc);
        assert!(xml.contains(r#"<w:cols w:num="3" w:equalWidth="0"><w:col w:w="1" w:space="20"/><w:col w:w="2"/><w:col w:w="3"/></w:cols>"#), "{xml}");
        doc.format_section(1, &f).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), bytes);
        f.columns = Prop::Clear;
        f.page_numbering = PageNumbering { start: Prop::Clear, format: Prop::Clear };
        doc.format_section(1, &f).unwrap();
        let xml = body_of(&doc);
        assert!(!xml[start..].contains("pgNumType"));
        assert!(!xml.contains("w:cols"));
        bytes
    };
    assert_eq!(build(), build());
}

#[test]
fn section_format_equal_columns_attribute_changes() {
    // M1: equal-width cols have no w:col children, so only the attribute comparison sees these changes.
    let mut doc = open("<w:p/><w:sectPr/>");
    let set = |doc: &mut Document, columns| {
        doc.format_section(0, &SectionFormat { columns: Prop::Set(columns), ..Default::default() }).unwrap();
        body_of(doc)
    };
    assert!(set(&mut doc, equal_columns()).contains(r#"<w:cols w:num="2" w:space="720" w:sep="1" w:equalWidth="1"/>"#));
    for (columns, want) in [
        (Columns { count: 3, ..equal_columns() }, r#"<w:cols w:num="3" w:space="720" w:sep="1" w:equalWidth="1"/>"#),
        (Columns { count: 3, separator: false, ..equal_columns() }, r#"<w:cols w:num="3" w:space="720" w:equalWidth="1"/>"#),
        (Columns { count: 3, separator: false, space: Some(360), ..equal_columns() }, r#"<w:cols w:num="3" w:space="360" w:equalWidth="1"/>"#),
    ] {
        let xml = set(&mut doc, columns);
        assert!(xml.contains(want), "{xml}");
        assert_eq!(xml.matches("<w:cols").count(), 1);
    }
}

#[test]
fn section_format_same_start_with_whitespace_is_noop() {
    // m1: an existing w:start=" 9" already means 9, so Set(9) leaves the bytes alone.
    let mut doc = open(r#"<w:p/><w:sectPr><w:pgNumType w:start=" 9"/></w:sectPr>"#);
    let before = doc.to_bytes().unwrap();
    let f = SectionFormat { page_numbering: PageNumbering { start: Prop::Set(9), format: Prop::Keep }, ..Default::default() };
    doc.format_section(0, &f).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn section_format_number_attributes() {
    use Prop::{Clear, Keep, Set};
    for extra in ["", r#" w:chapStyle="3""#] {
        let mut doc = open(&format!("<w:p/><w:sectPr><w:pgNumType{extra}/></w:sectPr>"));
        for (start, format, number, style) in [
            (Set(i32::MAX as u32), Keep, true, false),
            (Keep, Set(NumberFormat::LowerRoman), true, true),
            (Clear, Keep, false, true),
            (Set(i32::MAX as u32), Keep, true, true),
            (Keep, Clear, true, false),
            (Clear, Keep, false, false),
        ] {
            let f = SectionFormat { page_numbering: PageNumbering { start, format }, ..Default::default() };
            doc.format_section(0, &f).unwrap();
            let xml = body_of(&doc);
            assert_eq!(xml.contains("w:pgNumType"), number || style || !extra.is_empty());
            assert_eq!(xml.contains(r#"w:start="2147483647""#), number);
            assert_eq!(xml.contains(r#"w:fmt="lowerRoman""#), style);
            assert!(xml.contains(extra));
        }
    }
}

#[test]
fn section_format_invalid_columns_and_start() {
    let col = Column { width: 1, space: None };
    for columns in [
        Columns { count: 0, ..equal_columns() },
        Columns { equal_width: false, widths: vec![col], ..equal_columns() },
        Columns { widths: vec![col; 2], ..equal_columns() },
        Columns { count: 46, equal_width: false, widths: vec![col; 46], ..equal_columns() },
    ] {
        let mut doc = open("<w:p/><w:sectPr/>");
        let f = SectionFormat { columns: Prop::Set(columns), ..section_format() };
        assert_matches!(refused(&mut doc, |d| d.format_section(0, &f)), Error::InvalidValue { .. });
    }
    let mut doc = open("<w:p/><w:sectPr/>");
    let mut f = section_format();
    f.page_numbering.start = Prop::Set(i32::MAX as u32 + 1);
    assert_matches!(refused(&mut doc, |d| d.format_section(0, &f)), Error::InvalidValue { .. });
}

#[test]
fn section_format_column_limits_and_number_content() {
    let mut doc = open(r#"<w:p/><w:sectPr><w:pgNumType w:start="1"><x:a xmlns:x="urn:test"/></w:pgNumType></w:sectPr>"#);
    for columns in [
        Columns { count: 45, equal_width: false, widths: vec![Column { width: 10, space: None }; 45], ..equal_columns() },
        Columns { count: u16::MAX, ..equal_columns() },
    ] {
        let f = SectionFormat {
            columns: Prop::Set(columns),
            page_numbering: PageNumbering { start: Prop::Clear, format: Prop::Keep },
            ..Default::default()
        };
        doc.format_section(0, &f).unwrap();
        let xml = body_of(&doc);
        assert!(xml.contains(r#"<w:pgNumType><x:a xmlns:x="urn:test"/></w:pgNumType>"#), "{xml}");
        let bytes = doc.to_bytes().unwrap();
        doc.format_section(0, &f).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), bytes);
    }
    let xml = body_of(&doc);
    assert!(xml.contains(r#"w:num="65535""#));
    assert!(!xml.contains("<w:col "));
}

/// #859: the batch writes what append_paragraph + set_paragraph_style + format_paragraph +
/// insert_runs write, one paragraph at a time.
#[test]
fn append_paragraphs_matches_one_by_one() {
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/></w:style>"#);
    let pkg = package(&document_xml("<w:p><w:r><w:t>old</w:t></w:r></w:p>"), &[("styles", "styles.xml", &styles)]);
    let mut items = vec![NewParagraph::default(), rich_paragraph(), rich_paragraph()];
    items[1].style = Some("Quote".into());
    items[2].format.keep_next = Prop::Set(true);
    let mut batch = Document::from_bytes(pkg.clone()).unwrap();
    assert_eq!(batch.append_paragraphs(&items).unwrap(), 1);
    let mut single = Document::from_bytes(pkg).unwrap();
    for item in &items {
        let i = single.append_paragraph("").unwrap();
        let para = single.paragraph(i).unwrap().para_ref();
        single.set_paragraph_style(para, item.style.as_deref()).unwrap();
        single.format_paragraph(para, &item.format).unwrap();
        if !item.runs.is_empty() {
            single.insert_runs(RunPosition::EndOf(para), &item.runs).unwrap();
        }
    }
    assert_eq!(body_of(&batch), body_of(&single));
    assert_eq!(batch.paragraph_count(), 4);
}

#[test]
fn append_paragraphs_refusal_is_byte_identical() {
    let mut doc = open("<w:p><w:r><w:t>old</w:t></w:r></w:p>");
    let bad = NewParagraph { style: Some("NoSuchStyle".into()), ..Default::default() };
    assert_matches!(refused(&mut doc, |d| d.append_paragraphs(&[NewParagraph::default(), bad])), Error::UnknownStyle { .. });
    let empty_run = NewParagraph { runs: vec![NewRun::default()], ..Default::default() };
    assert_matches!(refused(&mut doc, |d| d.append_paragraphs(&[NewParagraph::default(), empty_run])), Error::InvalidValue { .. });
}

const AC_BODY: &str = r#"<w:p/><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="w"><w:p/></mc:Choice><mc:Fallback><w:p/></mc:Fallback></mc:AlternateContent>"#;

/// B1 (PR #863): a body with alternate content cannot be batched. The refusal comes before
/// the first write (it used to write one paragraph, then fail), and one at a time still works.
#[test]
fn append_paragraphs_in_a_body_with_alternate_content_writes_nothing() {
    let mut doc = open(AC_BODY);
    assert!(!doc.can_append_paragraphs());
    let items = [NewParagraph::default(), NewParagraph::default(), NewParagraph::default()];
    assert_matches!(refused(&mut doc, |d| d.append_paragraphs(&items)), Error::Core(CoreError::UnresolvedSibling(_)));
    let e = doc.append_paragraphs_at(&items).unwrap_err();
    assert_eq!((e.index, e.step), (0, BatchStep::Append));
    for _ in &items {
        doc.append_paragraph("").unwrap();
    }
}

/// m1 (PR #863): the structural refusals of the batch leave the package as it was.
#[test]
fn append_paragraphs_refuses_deep_bodies_and_a_closing_section_break() {
    // check_new_content: a page break needs `w:` bound in the body, a default namespace is no binding.
    let xml = format!(r#"<document xmlns="{W_NS}"><body><p/></body></document>"#);
    let mut doc = Document::from_bytes(package(&xml, &[])).unwrap();
    let br = NewRun { pieces: vec![RunPiece::Break(BreakKind::Page)], ..Default::default() };
    let item = NewParagraph { runs: vec![br], ..Default::default() };
    assert_matches!(refused(&mut doc, |d| d.append_paragraphs(&[NewParagraph::default(), item])), Error::Core(CoreError::NamespaceNotInScope(_)));
    let mut doc = open("<w:p><w:pPr><w:sectPr/></w:pPr></w:p>");
    assert!(!doc.can_append_paragraphs());
    assert_matches!(refused(&mut doc, |d| d.append_paragraphs(&[NewParagraph::default()])), Error::SectionBreakAtEnd);
}

/// The step and item of a refusal are those of the one-by-one sequence.
#[test]
fn append_paragraphs_at_names_the_item_and_the_step() {
    let mut doc = open("<w:p/>");
    let ok = NewParagraph::default();
    let styled = NewParagraph { style: Some("NoSuchStyle".into()), ..Default::default() };
    let empty_run = NewParagraph { runs: vec![NewRun::default()], ..Default::default() };
    let e = doc.append_paragraphs_at(&[ok.clone(), ok.clone(), styled]).unwrap_err();
    assert_eq!((e.index, e.step), (2, BatchStep::Style));
    let e = doc.append_paragraphs_at(&[ok.clone(), empty_run]).unwrap_err();
    assert_eq!((e.index, e.step), (1, BatchStep::Runs));
    let mut bad_format = ok.clone();
    bad_format.format.tabs = Prop::Set(vec![]);
    let e = doc.append_paragraphs_at(&[ok.clone(), ok, bad_format]).unwrap_err();
    assert_eq!((e.index, e.step), (2, BatchStep::Format));
}

/// m2 (PR #863): a gate is looked at only by an item that needs it. A SEQ field makes a
/// structural edit stale-prone but not an append, a format or a text run.
#[test]
fn append_paragraphs_checks_only_the_gates_it_needs() {
    let seq = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> SEQ Figure </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let mut doc = open(seq);
    let text = NewParagraph { runs: vec![NewRun { pieces: vec![RunPiece::Text("a".into())], ..Default::default() }], ..Default::default() };
    let page = NewParagraph { runs: vec![NewRun { pieces: vec![RunPiece::Break(BreakKind::Page)], ..Default::default() }], ..Default::default() };
    assert_matches!(doc.write_gate_for(Operation::Structure), Err(Error::StaleFieldRisk { .. }));
    assert_eq!(doc.append_paragraphs(&[NewParagraph::default(), text.clone()]).unwrap(), 1);
    let e = refused(&mut doc, |d| d.append_paragraphs(&[text, page]));
    assert_matches!(e, Error::StaleFieldRisk { .. });
}

fn list_doc(body: &str) -> (Document, u32) {
    let mut doc = open(body);
    let level = |level| ooxml_docx::LevelSpec { level, format: NumberFormat::Decimal, text: format!("%{}.", level + 1), start: None, alignment: None, suffix: None, is_legal: false, paragraph: Default::default(), run: Default::default() };
    let abs = doc.add_abstract_numbering(&[level(0), level(1)]).unwrap();
    let num = doc.add_numbering_instance(abs, &[]).unwrap();
    (doc, num)
}

/// dg15: a numbered item writes what append + style + format + runs + apply_list write.
#[test]
fn append_paragraphs_with_a_list_matches_one_by_one() {
    let (mut batch, num) = list_doc("<w:p><w:r><w:t>old</w:t></w:r></w:p>");
    let mut single = Document::from_bytes(batch.to_bytes().unwrap()).unwrap();
    let mut items = vec![NewParagraph::default(), rich_paragraph(), rich_paragraph()];
    items[0].list = Some((num, 0));
    items[1].list = Some((num, 1));
    items[2].format.keep_next = Prop::Set(true);
    items[2].list = Some((num, 0));
    batch.append_paragraphs(&items).unwrap();
    for item in &items {
        let i = single.append_paragraph("").unwrap();
        let para = single.paragraph(i).unwrap().para_ref();
        single.format_paragraph(para, &item.format).unwrap();
        if !item.runs.is_empty() {
            single.insert_runs(RunPosition::EndOf(para), &item.runs).unwrap();
        }
        if let Some((n, l)) = item.list {
            single.apply_list(para, n, l).unwrap();
        }
    }
    assert_eq!(batch.to_bytes().unwrap(), single.to_bytes().unwrap());
    assert!(body_of(&batch).contains("<w:numPr>"));
}

#[test]
fn append_paragraphs_list_refusals_name_the_item_and_write_nothing() {
    let (mut doc, num) = list_doc("<w:p/>");
    let with = |list| NewParagraph { list: Some(list), ..Default::default() };
    let ok = with((num, 0));
    for (bad, want) in [(with((num + 99, 0)), "unknown"), (with((num, 9)), "level")] {
        let e = doc.append_paragraphs_at(&[ok.clone(), bad.clone()]).unwrap_err();
        assert_eq!((e.index, e.step), (1, BatchStep::List), "{want}");
        refused(&mut doc, |d| d.append_paragraphs(&[ok.clone(), bad]));
    }
    // The Structure gate is looked at only by an item with a list.
    let seq = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> SEQ Figure </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let numbering = story_xml("numbering", r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#);
    let mut doc = Document::from_bytes(package(&document_xml(seq), &[("numbering", "numbering.xml", &numbering)])).unwrap();
    doc.append_paragraphs(&[NewParagraph::default()]).unwrap();
    let e = doc.append_paragraphs_at(&[NewParagraph::default(), with((1, 0))]).unwrap_err();
    assert_matches!(e.error, Error::StaleFieldRisk { .. });
    assert_eq!((e.index, e.step), (1, BatchStep::List));
    // `w:` is not bound in the body (a default namespace is no binding).
    let numbering = story_xml("numbering", r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#);
    let xml = format!(r#"<document xmlns="{W_NS}"><body><p/></body></document>"#);
    let mut doc = Document::from_bytes(package(&xml, &[("numbering", "numbering.xml", &numbering)])).unwrap();
    let e = doc.append_paragraphs_at(&[with((1, 0))]).unwrap_err();
    assert_matches!(e.error, Error::Core(CoreError::NamespaceNotInScope(_)));
    assert_eq!(e.step, BatchStep::List);
    // No numbering part at all.
    let mut doc = open("<w:p/>");
    let e = doc.append_paragraphs_at(&[with((1, 0))]).unwrap_err();
    assert_matches!(e.error, Error::UnknownNumId { .. });
}

/// dg15 round 1 M1: a body ending in an open revision range refuses like `apply_list`.
#[test]
fn append_paragraphs_list_refuses_inside_an_open_revision_range() {
    for marker in ["customXmlInsRangeStart", "moveToRangeStart", "moveFromRangeStart"] {
        let (mut doc, num) = list_doc(&format!(r#"<w:p/><w:{marker} w:id="9"/>"#));
        let plain = NewParagraph::default();
        let item = NewParagraph { list: Some((num, 0)), ..Default::default() };
        let before = doc.to_bytes().unwrap();
        let e = doc.append_paragraphs_at(&[plain.clone(), item]).unwrap_err();
        assert_matches!(e.error, Error::InsideRevision { .. }, "{marker}");
        assert_eq!((e.index, e.step), (1, BatchStep::List), "{marker}");
        assert_eq!(doc.to_bytes().unwrap(), before, "{marker}");
        // Without a list the same body is fine.
        doc.append_paragraphs(&[plain]).unwrap();
    }
}

/// dg15 round 1 M2: the other APIs taking a `NewParagraph` do not drop `list` silently.
#[test]
fn list_is_refused_outside_append_paragraphs() {
    let (mut doc, num) = list_doc("<w:p><w:r><w:t>x</w:t></w:r></w:p>");
    let item = NewParagraph { list: Some((num, 0)), ..Default::default() };
    assert_matches!(refused(&mut doc, |d| d.insert_paragraph_with(Place::After(p(0)), &item)), Error::InvalidValue { what: "list", .. });
    assert_matches!(refused(&mut doc, |d| d.add_footnote_blocks(RunPosition::EndOf(p(0)), std::slice::from_ref(&item))), Error::InvalidValue { what: "list", .. });
    assert_matches!(refused(&mut doc, |d| d.add_endnote_blocks(RunPosition::EndOf(p(0)), std::slice::from_ref(&item))), Error::InvalidValue { what: "list", .. });
}
