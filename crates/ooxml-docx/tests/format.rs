//! ADR-0007 §4 (direct formatting), §5 (styles by id), §6.3 (the
//! `updateFields` opt-in): unit documents and fixture sweeps (T2, T4, T5,
//! T6, T8, T9). Every refused call leaves `to_bytes()` identical.

mod common;

use std::assert_matches;

use common::*;
use ooxml_core::{Content, ElementSpec, Error as CoreError, RawNode};
use ooxml_docx::{
    Alignment, Color, Document, Error, FirstLine, HalfPoints, Highlight, LineSpacing, Operation, ParaRef,
    ParagraphFormat, Prop, ReplaceOptions, RunFormat, RunRef, StoryIndex, Underline, VertAlign,
};
use ooxml_schema::wml;
use serde_json::Value;

fn p(i: usize) -> ParaRef {
    ParaRef::new(StoryIndex::MAIN, i)
}
fn r(para: usize, run: usize) -> RunRef {
    RunRef::new(p(para), run)
}

const STYLES_REL: (&str, &str) = ("styles", "styles.xml");

/// A package with a body and, optionally, `styles.xml` / `settings.xml` inner XML.
fn open_with(body: &str, styles: Option<&str>, settings: Option<&str>) -> Document {
    let styles = styles.map(|s| story_xml("styles", s));
    let settings = settings.map(|s| story_xml("settings", s));
    let mut rel = Vec::new();
    if let Some(s) = &styles {
        rel.push((STYLES_REL.0, STYLES_REL.1, s.as_str()));
    }
    if let Some(s) = &settings {
        rel.push(("settings", "settings.xml", s.as_str()));
    }
    Document::from_bytes(package(&document_xml(body), &rel)).unwrap()
}

fn open(body: &str) -> Document {
    open_with(body, None, None)
}

fn body_of(doc: &Document) -> String {
    let s = String::from_utf8(doc.package().read_part("word/document.xml").unwrap()).unwrap();
    let a = s.find("<w:body>").unwrap() + 8;
    let b = s.rfind("</w:body>").unwrap();
    s[a..b].to_owned()
}

/// Asserts the call failed and changed nothing.
fn refused<T: std::fmt::Debug>(doc: &mut Document, f: impl FnOnce(&mut Document) -> Result<T, Error>) -> Error {
    let before = doc.to_bytes().unwrap();
    let e = f(doc).unwrap_err();
    assert_eq!(doc.to_bytes().unwrap(), before, "Err ⇒ byte-identical");
    e
}

fn bold() -> RunFormat {
    RunFormat { bold: Prop::Set(true), ..RunFormat::default() }
}

#[test]
fn run_properties_are_written_in_slot_order() {
    let mut doc = open("<w:p><w:r><w:t>a</w:t></w:r></w:p>");
    let f = RunFormat {
        bold: Prop::Set(true),
        italic_cs: Prop::Set(false),
        underline: Prop::Set(Underline::Double),
        color: Prop::Set(Color::Rgb(0xC0, 0, 0x1A)),
        size: Prop::Set(HalfPoints::new(24).unwrap()),
        highlight: Prop::Set(Highlight::Yellow),
        vert_align: Prop::Set(VertAlign::Superscript),
        fonts: ooxml_docx::FontSlots { ascii: Prop::Set("Arial".into()), ..Default::default() },
        ..RunFormat::default()
    };
    doc.format_run(r(0, 0), &f).unwrap();
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:b/><w:iCs w:val="0"/><w:color w:val="C0001A"/><w:sz w:val="24"/><w:highlight w:val="yellow"/><w:u w:val="double"/><w:vertAlign w:val="superscript"/></w:rPr><w:t>a</w:t></w:r></w:p>"#
    );
    // the same again is a no-op
    let before = doc.to_bytes().unwrap();
    doc.format_run(r(0, 0), &f).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), before);
    assert_eq!(doc.generation(p(0)), 1);
    // Clear removes; true replaces val="0" by the bare form
    doc.format_run(r(0, 0), &RunFormat { italic_cs: Prop::Set(true), size: Prop::Clear, ..RunFormat::default() }).unwrap();
    assert!(body_of(&doc).contains(r#"<w:b/><w:iCs/><w:color w:val="C0001A"/><w:highlight"#), "{}", body_of(&doc));
}

#[test]
fn clearing_last_run_property_removes_rpr() {
    let mut doc = open("<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>a</w:t></w:r></w:p>");
    let f = RunFormat { bold: Prop::Clear, ..RunFormat::default() };
    doc.format_run(r(0, 0), &f).unwrap();
    assert_eq!(body_of(&doc), "<w:p><w:r><w:t>a</w:t></w:r></w:p>");
}

#[test]
fn property_edits_refuse_alternate_content_siblings() {
    let ac = r#"<compat:AlternateContent xmlns:compat="http://schemas.openxmlformats.org/markup-compatibility/2006"><compat:Fallback/></compat:AlternateContent>"#;
    let mut doc = open(&format!("<w:p><w:pPr><w:keepNext/>{ac}</w:pPr><w:r><w:rPr><w:b/>{ac}</w:rPr><w:t>a</w:t></w:r></w:p>"));
    for prop in [Prop::Set(false), Prop::Clear] {
        let run = RunFormat { bold: prop.clone(), ..RunFormat::default() };
        let para = ParagraphFormat { keep_next: prop, ..ParagraphFormat::default() };
        assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 0), &run)), Error::Core(CoreError::UnresolvedSibling(_)));
        assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(0), &para)), Error::Core(CoreError::UnresolvedSibling(_)));
    }
}

#[test]
fn superseding_attributes_are_removed() {
    // the complex-script slot's theme attribute is spelled `w:cstheme` (review m3)
    let mut doc = open(r#"<w:p><w:r><w:rPr><w:rFonts w:cs="Arial" w:cstheme="minorBidi"/></w:rPr><w:t>a</w:t></w:r></w:p>"#);
    let f = RunFormat { fonts: ooxml_docx::FontSlots { cs: Prop::Set("Times New Roman".into()), ..Default::default() }, ..RunFormat::default() };
    doc.format_run(r(0, 0), &f).unwrap();
    assert!(body_of(&doc).contains(r#"<w:rFonts w:cs="Times New Roman"/>"#), "{}", body_of(&doc));
    let mut doc = open(
        r#"<w:p><w:r><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi" w:hint="eastAsia"/><w:color w:val="1F3864" w:themeColor="accent1" w:themeShade="80"/></w:rPr><w:t>a</w:t></w:r></w:p>"#,
    );
    let f = RunFormat {
        color: Prop::Set(Color::Auto),
        fonts: ooxml_docx::FontSlots { ascii: Prop::Set("Calibri".into()), ..Default::default() },
        ..RunFormat::default()
    };
    doc.format_run(r(0, 0), &f).unwrap();
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:r><w:rPr><w:rFonts w:hAnsiTheme="minorHAnsi" w:hint="eastAsia" w:ascii="Calibri"/><w:color w:val="auto"/></w:rPr><w:t>a</w:t></w:r></w:p>"#
    );
    // an equal colour under a theme colour still removes the theme attributes
    let mut doc = open(r#"<w:p><w:r><w:rPr><w:color w:val="1F3864" w:themeColor="accent1"/></w:rPr><w:t>a</w:t></w:r></w:p>"#);
    doc.format_run(r(0, 0), &RunFormat { color: Prop::Set(Color::Rgb(0x1F, 0x38, 0x64)), ..RunFormat::default() }).unwrap();
    assert!(body_of(&doc).contains(r#"<w:color w:val="1F3864"/>"#));
}

#[test]
fn paragraph_properties_and_inherited_superseding_attributes() {
    let mut doc = open(r#"<w:p><w:pPr><w:ind w:leftChars="200" w:left="420" w:firstLineChars="100"/></w:pPr><w:r><w:t>a</w:t></w:r></w:p>"#);
    let f = ParagraphFormat {
        alignment: Prop::Set(Alignment::Center),
        space_after: Prop::Set(120),
        line_spacing: Prop::Set(LineSpacing::Auto(276)),
        indent_left: Prop::Set(720),
        first_line: Prop::Set(FirstLine::Hanging(360)),
        keep_next: Prop::Set(true),
        ..ParagraphFormat::default()
    };
    doc.format_paragraph(p(0), &f).unwrap();
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:pPr><w:keepNext/><w:spacing w:after="120" w:line="276" w:lineRule="auto"/><w:ind w:left="720" w:hanging="360"/><w:jc w:val="center"/></w:pPr><w:r><w:t>a</w:t></w:r></w:p>"#
    );
    // a style-level firstLineChars is cancelled with 0 on the direct element (review m3)
    let styles = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:ind w:firstLineChars="200"/><w:spacing w:beforeAutospacing="1"/></w:pPr></w:style>"#;
    let mut doc = open_with("<w:p><w:r><w:t>a</w:t></w:r></w:p>", Some(styles), None);
    let f = ParagraphFormat { first_line: Prop::Set(FirstLine::Indent(420)), space_before: Prop::Set(0), ..ParagraphFormat::default() };
    doc.format_paragraph(p(0), &f).unwrap();
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:pPr><w:spacing w:before="0" w:beforeAutospacing="0"/><w:ind w:firstLine="420" w:firstLineChars="0"/></w:pPr><w:r><w:t>a</w:t></w:r></w:p>"#
    );
    // Clear returns to the inherited value: the attribute, the superseding ones and
    // the earlier "0" cancellation go, and an element left empty goes too (review m2)
    doc.format_paragraph(p(0), &ParagraphFormat { first_line: Prop::Clear, ..ParagraphFormat::default() }).unwrap();
    assert_eq!(body_of(&doc), r#"<w:p><w:pPr><w:spacing w:before="0" w:beforeAutospacing="0"/></w:pPr><w:r><w:t>a</w:t></w:r></w:p>"#);
    doc.format_paragraph(p(0), &ParagraphFormat { space_before: Prop::Clear, ..ParagraphFormat::default() }).unwrap();
    assert_eq!(body_of(&doc), r#"<w:p><w:r><w:t>a</w:t></w:r></w:p>"#, "the emptied pPr goes too (n1)");
    // review m2's case: direct *Chars/*Lines are cleared with their twips value
    let mut doc = open(r#"<w:p><w:pPr><w:spacing w:before="100" w:beforeLines="50"/><w:ind w:left="720" w:leftChars="200" w:firstLine="100" w:firstLineChars="50"/></w:pPr></w:p>"#);
    let f = ParagraphFormat { space_before: Prop::Clear, indent_left: Prop::Clear, first_line: Prop::Clear, ..ParagraphFormat::default() };
    doc.format_paragraph(p(0), &f).unwrap();
    assert_eq!(body_of(&doc), r#"<w:p></w:p>"#);
    // m1: an undefined pStyle falls back to the default paragraph style
    let mut doc = open_with(r#"<w:p><w:pPr><w:pStyle w:val="Missing"/></w:pPr></w:p>"#, Some(styles), None);
    doc.format_paragraph(p(0), &ParagraphFormat { first_line: Prop::Set(FirstLine::Indent(10)), ..ParagraphFormat::default() }).unwrap();
    assert!(body_of(&doc).contains(r#"<w:ind w:firstLine="10" w:firstLineChars="0"/>"#), "{}", body_of(&doc));
    // n2: Auto line spacing on an element without lineRule (auto by default) is a no-op
    let mut doc = open(r#"<w:p><w:pPr><w:spacing w:line="276"/></w:pPr></w:p>"#);
    let before = doc.to_bytes().unwrap();
    doc.format_paragraph(p(0), &ParagraphFormat { line_spacing: Prop::Set(LineSpacing::Auto(276)), ..ParagraphFormat::default() }).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), before);
    // a style chain that loops
    let looped = r#"<w:style w:type="paragraph" w:styleId="A"><w:basedOn w:val="B"/></w:style><w:style w:type="paragraph" w:styleId="B"><w:basedOn w:val="A"/></w:style>"#;
    let mut doc = open_with(r#"<w:p><w:pPr><w:pStyle w:val="A"/></w:pPr></w:p>"#, Some(looped), None);
    let e = refused(&mut doc, |d| d.format_paragraph(p(0), &ParagraphFormat { indent_left: Prop::Set(1), ..ParagraphFormat::default() }));
    assert_matches!(e, Error::StyleChainTooDeep);
}

#[test]
fn refusals_before_any_write() {
    // M1: references out of range are errors, not panics, also for no-op style writes
    let mut doc = open_with("<w:p><w:r><w:t>a</w:t></w:r></w:p>", Some(STYLES), None);
    assert_matches!(refused(&mut doc, |d| d.set_paragraph_style(p(5), Some("Rubrik1"))), Error::NoSuchParagraph(5));
    assert_matches!(refused(&mut doc, |d| d.set_paragraph_style(p(5), None)), Error::NoSuchParagraph(5));
    assert_matches!(refused(&mut doc, |d| d.set_run_style(r(0, 3), Some("Rubrik1Char"))), Error::NoSuchRun { .. });
    assert_matches!(refused(&mut doc, |d| d.set_run_style(r(4, 0), None)), Error::NoSuchParagraph(4) | Error::NoSuchRun { .. });
    assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 9), &bold())), Error::NoSuchRun { .. });
    // M2: an invalid XML character in a font name refuses before any run is written
    let mut doc = open("<w:p><w:r><w:t>a</w:t></w:r><w:r><w:t>b</w:t></w:r></w:p>");
    let f = RunFormat { bold: Prop::Set(true), fonts: ooxml_docx::FontSlots { ascii: Prop::Set("A\u{1}".into()), ..Default::default() }, ..RunFormat::default() };
    assert_matches!(refused(&mut doc, |d| d.format_paragraph_runs(p(0), &f)), Error::InvalidXmlChar { ch: '\u{1}' });
    // n3: two styles relationships refuse the style setters
    let st = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="A"><w:name w:val="A"/></w:style>"#);
    let mut doc = Document::from_bytes(package(&document_xml("<w:p/>"), &[("styles", "styles.xml", &st), ("styles", "styles2.xml", &st)])).unwrap();
    assert_matches!(refused(&mut doc, |d| d.set_paragraph_style(p(0), Some("A"))), Error::AmbiguousStylesPart);
    // M2: a producer's out-of-order pPr (docxtemplater's shape) refuses before the first write
    let mut doc = open(r#"<w:p><w:pPr><w:sectPr/><w:pStyle w:val="x"/><w:bidi/><w:jc w:val="left"/><w:rPr/></w:pPr><w:r><w:t>a</w:t></w:r></w:p>"#);
    let f = ParagraphFormat { keep_next: Prop::Set(true), keep_lines: Prop::Set(true), ..ParagraphFormat::default() };
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(0), &f)), Error::Core(CoreError::UnresolvedSibling(_)));
    // a run holding mc:AlternateContent: inserting rPr is refused (and the first run is not written either)
    let mut doc = open(r#"<w:p><w:r><w:t>a</w:t></w:r><w:r><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"/></w:r></w:p>"#);
    assert_matches!(refused(&mut doc, |d| d.format_paragraph_runs(p(0), &bold())), Error::Core(CoreError::UnresolvedSibling(_)));
    // a duplicated property
    let mut doc = open(r#"<w:p><w:r><w:rPr><w:sz w:val="20"/><w:sz w:val="22"/></w:rPr><w:t>a</w:t></w:r></w:p>"#);
    let f = RunFormat { size: Prop::Set(HalfPoints::new(24).unwrap()), ..RunFormat::default() };
    assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 0), &f)), Error::DuplicateProperty { name } if name == "w:sz");
    // n4: WML declared only as the default namespace
    let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><document xmlns="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><body><p><r><t>a</t></r></p></body></document>"#;
    let mut doc = Document::from_bytes(package(xml, &[])).unwrap();
    let e = refused(&mut doc, |d| d.format_run(r(0, 0), &RunFormat { size: Prop::Set(HalfPoints::new(24).unwrap()), ..RunFormat::default() }));
    assert_matches!(e, Error::Core(CoreError::NamespaceNotInScope(_)));
    // …but a new on/off element needs no attribute, so `<b/>` works there
    doc.format_run(r(0, 0), &bold()).unwrap();
    // targets
    let fld = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let mut doc = open(fld);
    assert_matches!(refused(&mut doc, |d| d.set_paragraph_style(p(0), None)), Error::InsideField);
    assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 3), &bold())), Error::InsideField);
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(0), &ParagraphFormat { keep_next: Prop::Set(true), ..Default::default() })), Error::InsideField);
    let mut doc = open(r#"<w:p><w:r><w:rPr><w:rPrChange w:id="1" w:author="a"><w:rPr/></w:rPrChange></w:rPr><w:t>a</w:t></w:r></w:p>"#);
    assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 0), &bold())), Error::TrackedPropertyChange { element: "w:rPrChange" });
    let mut doc = open(r#"<w:p><w:pPr><w:pPrChange w:id="1" w:author="a"><w:pPr/></w:pPrChange></w:pPr></w:p><w:p><w:pPr><w:rPr><w:ins w:id="2" w:author="a"/></w:rPr></w:pPr></w:p><w:sdt><w:sdtContent><w:p/></w:sdtContent></w:sdt>"#);
    let f = ParagraphFormat { keep_next: Prop::Set(true), ..ParagraphFormat::default() };
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(0), &f)), Error::TrackedPropertyChange { element: "w:pPrChange" });
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(1), &f)), Error::InsideRevision { .. });
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(2), &f)), Error::UnsupportedContext { ancestor: "w:sdt" });
    // R4 is not required: a run holding a tab and a page break can be formatted
    let mut doc = open(r#"<w:p><w:r><w:tab/><w:br w:type="page"/></w:r></w:p>"#);
    doc.format_run(r(0, 0), &bold()).unwrap();
    // atomic over the runs of a paragraph
    let mut doc = open(r#"<w:p><w:r><w:t>a</w:t></w:r><w:ins w:id="1" w:author="x"><w:r><w:t>b</w:t></w:r></w:ins></w:p>"#);
    assert_matches!(refused(&mut doc, |d| d.format_paragraph_runs(p(0), &bold())), Error::InsideRevision { .. });
    // an empty font name
    let mut doc = open("<w:p><w:r><w:t>a</w:t></w:r></w:p>");
    let f = RunFormat { fonts: ooxml_docx::FontSlots { cs: Prop::Set(String::new()), ..Default::default() }, ..RunFormat::default() };
    assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 0), &f)), Error::InvalidValue { .. });
    assert!(HalfPoints::new(0).is_none() && HalfPoints::new(3277).is_none() && HalfPoints::new(3276).is_some());
}

/// Review m3: formatting the run holding a ruby inserts its `w:rPr` before
/// the `w:ruby`, which shifts the paths of the ruby base runs; the story is
/// re-walked, so later edits find their runs.
#[test]
fn ruby_runs_after_an_rpr_insert() {
    let body = r#"<w:p><w:r><w:ruby><w:rubyPr/><w:rt><w:r><w:t>かん</w:t></w:r></w:rt><w:rubyBase><w:r><w:t>漢</w:t></w:r></w:rubyBase></w:ruby></w:r><w:r><w:t>字</w:t></w:r></w:p>"#;
    let mut doc = open(body);
    let n = doc.paragraph(0).unwrap().run_count();
    assert_eq!(n, 3);
    doc.format_run(r(0, 0), &bold()).unwrap();
    assert_matches!(doc.format_run(r(0, 1), &bold()), Err(Error::UnsupportedContext { ancestor: "w:ruby" }));
    doc.format_run(r(0, 2), &bold()).unwrap();
    doc.format_paragraph(p(0), &ParagraphFormat { keep_next: Prop::Set(true), ..ParagraphFormat::default() }).unwrap();
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:pPr><w:keepNext/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:ruby><w:rubyPr/><w:rt><w:r><w:t>かん</w:t></w:r></w:rt><w:rubyBase><w:r><w:t>漢</w:t></w:r></w:rubyBase></w:ruby></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>字</w:t></w:r></w:p>"#
    );
}

#[test]
fn formatting_uses_the_format_column_and_styles_the_document_wide_w2() {
    let fld = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>NUMWORDS</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>9</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p><w:p><w:r><w:t>a</w:t></w:r></w:p>"#;
    let styles = r#"<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>"#;
    let mut doc = open_with(fld, Some(styles), None);
    doc.format_run(r(1, 0), &bold()).unwrap();
    assert_matches!(refused(&mut doc, |d| d.set_paragraph_style(p(1), Some("Heading1"))), Error::StaleFieldRisk { .. });
    assert_matches!(refused(&mut doc, |d| d.replace("a", "b", &ReplaceOptions::default())), Error::StaleFieldRisk { .. });
    // the opt-in lifts W2 for every operation
    let mut doc = open_with(fld, Some(styles), Some(r#"<w:zoom w:percent="100"/>"#));
    doc.enable_update_fields_on_open().unwrap();
    doc.set_paragraph_style(p(1), Some("Heading1")).unwrap();
    doc.replace("a", "b", &ReplaceOptions::default()).unwrap();
    assert!(doc.write_gates().is_empty());
}

const STYLES: &str = r#"<w:latentStyles><w:lsdException w:name="heading 2"/></w:latentStyles>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Rubrik1"><w:name w:val="heading 1"/><w:link w:val="Rubrik1Char"/></w:style>
<w:style w:type="character" w:styleId="Rubrik1Char"><w:name w:val="Rubrik 1 Char"/><w:link w:val="Rubrik1"/></w:style>
<w:style w:styleId="NoType"><w:name w:val="Ünïcode NAME"/></w:style>
<w:style w:type="paragraph" w:styleId="dup"/><w:style w:type="paragraph" w:styleId="DUP"/>"#;

#[test]
fn styles_by_id() {
    let mut doc = open_with(r#"<w:p><w:r><w:t>a</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Rubrik1"/></w:pPr></w:p>"#, Some(STYLES), None);
    let ids: Vec<&str> = doc.styles().map(|s| s.id).collect();
    assert_eq!(ids, ["Normal", "Rubrik1", "Rubrik1Char", "NoType", "dup", "DUP"]);
    assert_eq!(doc.style_ids_by_name("Heading 1"), ["Rubrik1"]);
    assert_eq!(doc.style_ids_by_name("ünïcode name"), ["NoType"]);
    doc.set_paragraph_style(p(0), Some("Rubrik1")).unwrap();
    doc.set_paragraph_style(p(0), Some("NoType")).unwrap(); // absent type = paragraph
    doc.set_run_style(r(0, 0), Some("Rubrik1Char")).unwrap();
    assert_eq!(
        body_of(&doc),
        r#"<w:p><w:pPr><w:pStyle w:val="NoType"/></w:pPr><w:r><w:rPr><w:rStyle w:val="Rubrik1Char"/></w:rPr><w:t>a</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Rubrik1"/></w:pPr></w:p>"#
    );
    // the same again: no-op; None removes
    let before = doc.to_bytes().unwrap();
    doc.set_paragraph_style(p(1), Some("Rubrik1")).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), before);
    doc.set_paragraph_style(p(1), None).unwrap();
    assert!(body_of(&doc).ends_with("<w:p></w:p>"), "the emptied pPr goes (n1): {}", body_of(&doc));
    // refusals
    assert_matches!(refused(&mut doc, |d| d.set_paragraph_style(p(0), Some("Heading2"))), Error::UnknownStyle { latent_only: true, .. });
    assert_matches!(refused(&mut doc, |d| d.set_paragraph_style(p(0), Some("rubrik1x"))), Error::UnknownStyle { latent_only: false, .. });
    assert_matches!(
        refused(&mut doc, |d| d.set_run_style(r(0, 0), Some("Rubrik1"))),
        Error::StyleTypeMismatch { expected: "character", found, linked: Some(l), .. } if found == "paragraph" && l == "Rubrik1Char"
    );
    assert_matches!(refused(&mut doc, |d| d.set_paragraph_style(p(0), Some("dup"))), Error::AmbiguousStyle { .. });
    let mut doc = open("<w:p/>");
    assert_matches!(refused(&mut doc, |d| d.set_paragraph_style(p(0), Some("Normal"))), Error::UnknownStyle { latent_only: false, .. });
    assert!(doc.styles().next().is_none());
}

#[test]
fn style_id_refusals() {
    let styles = r#"<w:latentStyles><w:lsdException w:name="heading 1"/></w:latentStyles><w:style w:styleId="Heading1"/><w:style/>"#;
    let mut doc = open_with("<w:p><w:r><w:t>a</w:t></w:r></w:p>", Some(styles), None);
    assert_matches!(
        refused(&mut doc, |d| d.set_paragraph_style(p(0), Some(""))),
        Error::InvalidValue { what: "style id", value } if value.is_empty()
    );
    assert_matches!(
        refused(&mut doc, |d| d.set_paragraph_style(p(0), Some("heading1"))),
        Error::UnknownStyle { id, latent_only: false } if id == "heading1"
    );

    let styles = r#"<w:style w:type="character"/>"#;
    let mut doc = open_with("<w:p><w:r><w:t>a</w:t></w:r></w:p>", Some(styles), None);
    assert_matches!(
        refused(&mut doc, |d| d.set_run_style(r(0, 0), Some(""))),
        Error::InvalidValue { what: "style id", value } if value.is_empty()
    );
}

#[test]
fn update_fields_opt_in() {
    // inserted in slot order (after zoom, before compat), value true
    let mut doc = open_with("<w:p/>", None, Some(r#"<w:zoom w:percent="100"/><w:compat/>"#));
    doc.enable_update_fields_on_open().unwrap();
    let s = String::from_utf8(doc.package().read_part("word/settings.xml").unwrap()).unwrap();
    assert!(s.contains(r#"<w:zoom w:percent="100"/><w:updateFields w:val="true"/><w:compat/>"#), "{s}");
    let before = doc.to_bytes().unwrap();
    doc.enable_update_fields_on_open().unwrap();
    assert_eq!(doc.to_bytes().unwrap(), before);
    assert!(doc.update_fields_opted_in());
    // already on: byte-identical; off: set to true
    let mut doc = open_with("<w:p/>", None, Some(r#"<w:updateFields w:val="on"/>"#));
    let before = doc.to_bytes().unwrap();
    doc.enable_update_fields_on_open().unwrap();
    assert_eq!(doc.to_bytes().unwrap(), before);
    let mut doc = open_with("<w:p/>", None, Some(r#"<w:updateFields w:val="0"/>"#));
    doc.enable_update_fields_on_open().unwrap();
    assert!(String::from_utf8(doc.package().read_part("word/settings.xml").unwrap()).unwrap().contains(r#"<w:updateFields w:val="true"/>"#));
    // refusals
    assert_matches!(refused(&mut open("<w:p/>"), |d| d.enable_update_fields_on_open()), Error::NoSettingsPart);
    let mut doc = open_with("<w:p/>", None, Some(r#"<w:updateFields/><w:updateFields w:val="0"/>"#));
    assert_matches!(refused(&mut doc, |d| d.enable_update_fields_on_open()), Error::DuplicateSetting { .. });
    // LibreOffice's out-of-order settings (hyphenationZone after compat)
    let mut doc = open_with("<w:p/>", None, Some(r#"<w:compat/><w:hyphenationZone w:val="357"/>"#));
    assert_matches!(refused(&mut doc, |d| d.enable_update_fields_on_open()), Error::Core(CoreError::UnresolvedSibling(_)));
    assert!(!doc.update_fields_opted_in());
    // n4: settings.xml binding WML only as the default namespace refuses before inserting
    let settings = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><settings xmlns="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><zoom/></settings>"#;
    let mut doc = Document::from_bytes(package(&document_xml("<w:p/>"), &[("settings", "settings.xml", settings)])).unwrap();
    assert_matches!(refused(&mut doc, |d| d.enable_update_fields_on_open()), Error::Core(CoreError::NamespaceNotInScope(_)));
    let mut doc = open_with("<w:p/>", None, Some(r#"<w:trackRevisions/>"#));
    assert_matches!(refused(&mut doc, |d| d.enable_update_fields_on_open()), Error::TrackRevisionsOn);
    let two = package(
        &document_xml("<w:p/>"),
        &[("settings", "settings.xml", &story_xml("settings", "")), ("settings", "settings2.xml", &story_xml("settings", ""))],
    );
    assert_matches!(refused(&mut Document::from_bytes(two).unwrap(), |d| d.enable_update_fields_on_open()), Error::AmbiguousSettings);
}

#[test]
fn t9_fixtures_after_the_opt_in() {
    for stem in ["sdk-TOC2", "sdk-complex2010"] {
        let input = fixture(stem);
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        assert!(doc.write_gate().is_err());
        doc.enable_update_fields_on_open().unwrap();
        for op in [Operation::Text, Operation::Append, Operation::Format, Operation::Style] {
            assert!(doc.write_gate_for(op).is_ok(), "{stem} {op:?}");
        }
        let out = doc.to_bytes().unwrap();
        // only settings.xml changed, and it has the element once
        let changed: Vec<String> = entries(&out).into_iter().zip(entries(&input)).filter(|(a, b)| a != b).map(|(a, _)| a.0).collect();
        assert_eq!(changed, ["word/settings.xml"], "{stem}");
        let s = String::from_utf8(part(&out, "word/settings.xml")).unwrap();
        assert_eq!(s.matches("updateFields").count(), 1, "{stem}");
        // the opt-in does not survive into a reopened Document: it is per Document
        assert!(Document::from_bytes(out).unwrap().write_gate().is_err(), "{stem}");
    }
}

/// T6: element children in `E`'s slot order.
fn in_slot_order<E: ElementSpec>(node: &RawNode) -> bool {
    let Content::Slots(slots) = E::CONTENT else { return true };
    let mut cur = 0;
    for c in node.elements() {
        let ranks: Vec<usize> = slots.iter().enumerate().filter(|(_, s)| s.names.iter().any(|q| c.is(*q))).map(|(i, _)| i).collect();
        if ranks.is_empty() {
            continue;
        }
        match ranks.into_iter().find(|&r| r >= cur) {
            Some(r) => cur = r,
            None => return false,
        }
    }
    true
}

fn every_run_format() -> Vec<RunFormat> {
    let fonts = |p: Prop<String>| ooxml_docx::FontSlots { ascii: p.clone(), h_ansi: p.clone(), east_asia: p.clone(), cs: p };
    vec![
        RunFormat {
            bold: Prop::Set(true),
            bold_cs: Prop::Set(false),
            italic: Prop::Set(true),
            italic_cs: Prop::Set(true),
            strike: Prop::Set(false),
            underline: Prop::Set(Underline::Single),
            color: Prop::Set(Color::Rgb(0x12, 0x34, 0x56)),
            size: Prop::Set(HalfPoints::new(28).unwrap()),
            size_cs: Prop::Set(HalfPoints::new(30).unwrap()),
            highlight: Prop::Set(Highlight::Green),
            vert_align: Prop::Set(VertAlign::Subscript),
            fonts: fonts(Prop::Set("Courier New".into())),
            ..Default::default()
        },
        RunFormat {
            bold: Prop::Clear,
            bold_cs: Prop::Clear,
            italic: Prop::Clear,
            italic_cs: Prop::Clear,
            strike: Prop::Clear,
            underline: Prop::Clear,
            color: Prop::Clear,
            size: Prop::Clear,
            size_cs: Prop::Clear,
            highlight: Prop::Clear,
            vert_align: Prop::Clear,
            fonts: fonts(Prop::Clear),
            ..Default::default()
        },
    ]
}

/// T2 + T6 + T4 over the fixtures: every setter (all Set, then all Clear)
/// on every formattable run of every story (up to 200 per fixture), and the
/// paragraph setters on every formattable paragraph. Each edit changes the
/// story part only inside that run's or paragraph's span, children stay in
/// slot order, a repeated Set is byte-identical, and a refusal changes
/// nothing. Finally the package reopens with the same texts.
#[test]
fn t2_t6_setters_over_the_fixtures() {
    let pf = ParagraphFormat {
        alignment: Prop::Set(Alignment::Right),
        space_before: Prop::Set(60),
        space_after: Prop::Set(60),
        line_spacing: Prop::Set(LineSpacing::Exact(300)),
        indent_left: Prop::Set(100),
        indent_right: Prop::Set(-100),
        first_line: Prop::Set(FirstLine::Indent(200)),
        keep_next: Prop::Set(true),
        keep_lines: Prop::Set(false),
        ..Default::default()
    };
    let (mut ok, mut refusals) = (0usize, 0usize);
    for stem in writable() {
        let input = fixture(stem);
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        let texts: Vec<Vec<String>> = doc.stories().map(|s| s.paragraphs().map(|p| p.text()).collect()).collect();
        let runs: Vec<(RunRef, String)> = doc
            .stories()
            .flat_map(|s| {
                let part = s.id().part().to_owned();
                s.paragraphs().flat_map(move |p| p.runs().map(|r| (r.run_ref(), part.clone())).collect::<Vec<_>>()).collect::<Vec<_>>()
            })
            .take(200)
            .collect();
        for (at, part) in runs {
            for f in every_run_format() {
                let before = doc.package().read_part(&part).unwrap();
                match doc.format_run(at, &f) {
                    Ok(()) => {
                        ok += 1;
                        let after = doc.package().read_part(&part).unwrap();
                        if let Some((s, e, _)) = diff_range(&before, &after) {
                            let (lo, hi) = locate(&before, &doc, at);
                            assert!(s >= lo && e <= hi, "{stem} {at:?} T2: {s}..{e} outside {lo}..{hi}");
                        }
                        let run = doc.run_at(at).unwrap();
                        assert!(in_slot_order::<wml::Run>(run.raw()), "{stem} T6 run");
                        if let Some(rpr) = run.raw().elements().find(|e| e.name().local() == "rPr") {
                            assert!(in_slot_order::<wml::RunProperties>(rpr), "{stem} T6 rPr");
                        }
                        let again = doc.package().read_part(&part).unwrap();
                        doc.format_run(at, &f).unwrap();
                        assert_eq!(doc.package().read_part(&part).unwrap(), again, "{stem} {at:?} repeated Set is a no-op");
                    }
                    Err(_) => {
                        refusals += 1;
                        assert_eq!(doc.package().read_part(&part).unwrap(), before, "{stem} Err ⇒ byte-identical");
                    }
                }
            }
        }
        let paras: Vec<ParaRef> = doc.stories().flat_map(|s| s.paragraphs().map(|p| p.para_ref()).collect::<Vec<_>>()).take(200).collect();
        for at in paras {
            let part = doc.story_at(at.story()).unwrap().id().part().to_owned();
            let before = doc.package().read_part(&part).unwrap();
            match doc.format_paragraph(at, &pf) {
                Ok(()) => {
                    ok += 1;
                    let para = doc.paragraph_at(at).unwrap();
                    assert!(in_slot_order::<wml::Paragraph>(para.raw()), "{stem} T6 p");
                    if let Some(ppr) = para.raw().elements().find(|e| e.name().local() == "pPr") {
                        assert!(in_slot_order::<wml::ParagraphProperties>(ppr), "{stem} T6 pPr");
                    }
                }
                Err(_) => {
                    refusals += 1;
                    assert_eq!(doc.package().read_part(&part).unwrap(), before, "{stem} Err ⇒ byte-identical");
                }
            }
        }
        let re = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
        let after: Vec<Vec<String>> = re.stories().map(|s| s.paragraphs().map(|p| p.text()).collect()).collect();
        assert_eq!(after, texts, "{stem}: texts unchanged");
        // styles.xml is never written
        if let Some(name) = entries(&input).iter().map(|e| e.0.clone()).find(|n| n.ends_with("styles.xml")) {
            assert_eq!(part(&doc.to_bytes().unwrap(), &name), part(&input, &name), "{stem}");
        }
    }
    eprintln!("T2/T6 setters: {ok} writes, {refusals} refusals");
    assert!(ok > 1000);
}

/// The byte range of a run in the current serialization `bytes` of its
/// part: located through its text and properties is fragile, so the run's
/// ordinal among the part's `w:r` start tags is used.
fn locate(bytes: &[u8], doc: &Document, at: RunRef) -> (usize, usize) {
    let root = doc.story_at(at.para().story()).unwrap().raw();
    let target = doc.run_at(at).unwrap().raw() as *const RawNode;
    let mut stack = vec![root];
    let mut ord = 0usize;
    let mut found = None;
    while let Some(n) = stack.pop() {
        if n.name().local() == "r" && n.name().ns() == W_NS {
            if std::ptr::eq(n, target) {
                found = Some(ord);
                break;
            }
            ord += 1;
        }
        let kids: Vec<&RawNode> = n.elements().collect();
        stack.extend(kids.into_iter().rev());
    }
    let ord = found.expect("run in part");
    let s = std::str::from_utf8(bytes).unwrap();
    let doc = roxmltree::Document::parse(s).unwrap();
    let node = doc.descendants().filter(|n| n.is_element() && n.tag_name().namespace() == Some(W_NS) && n.tag_name().name() == "r").nth(ord).unwrap();
    (node.range().start, node.range().end)
}

/// T5: docx-rs reads the written formatting and styles back.
#[test]
fn t5_docx_rs_reads_formatting_back() {
    let styles = r#"<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/></w:style><w:style w:type="character" w:styleId="Strong"><w:name w:val="Strong"/></w:style>"#;
    let mut doc = open_with("<w:p><w:r><w:t>a</w:t></w:r></w:p>", Some(styles), None);
    doc.format_run(r(0, 0), &every_run_format()[0]).unwrap();
    doc.set_run_style(r(0, 0), Some("Strong")).unwrap();
    doc.set_paragraph_style(p(0), Some("Title")).unwrap();
    doc.format_paragraph(p(0), &ParagraphFormat { alignment: Prop::Set(Alignment::Center), indent_left: Prop::Set(240), ..Default::default() }).unwrap();
    let json = docx_rs::read_docx(&doc.to_bytes().unwrap()).unwrap().json();
    let v: Value = serde_json::from_str(&json).unwrap();
    let para = &v["document"]["children"][0]["data"];
    let rp = &para["children"][0]["data"]["runProperty"];
    assert_eq!(rp["bold"], true);
    assert_eq!(rp["italic"], true);
    assert_eq!(rp["sz"], 28);
    assert_eq!(rp["color"], "123456");
    assert_eq!(rp["highlight"], "green");
    assert_eq!(rp["underline"], "single");
    assert_eq!(rp["style"], "Strong");
    let pp = &para["property"];
    assert_eq!(pp["style"], "Title");
    assert_eq!(pp["alignment"], "center");
    assert_eq!(pp["indent"]["start"], 240, "{pp}");
}

#[test]
fn property_creation_refuses_same_slot_alternate_content() {
    let ac = |member: &str| format!(
        r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="w">{member}</mc:Choice></mc:AlternateContent>"#,
        ooxml_core::name::MC_NS
    );
    let mut doc = open(&format!("<w:p><w:r>{}<w:t>anchor</w:t></w:r></w:p>", ac("<w:rPr/>")));
    assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 0), &bold())), Error::Core(CoreError::UnresolvedSibling(_)));
    let mut doc = open(&format!("<w:p>{}<w:r><w:t>anchor</w:t></w:r></w:p>", ac("<w:pPr/>")));
    let para = ParagraphFormat { keep_next: Prop::Set(true), ..ParagraphFormat::default() };
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(0), &para)), Error::Core(CoreError::UnresolvedSibling(_)));
    let mut doc = open(&format!("<w:p><w:r><w:rPr>{}</w:rPr><w:t>anchor</w:t></w:r></w:p>", ac("<w:b/>")));
    assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 0), &bold())), Error::Core(CoreError::UnresolvedSibling(_)));
}

fn alternate_content(choice: &str, fallback: &str) -> String {
    format!(
        r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="w">{choice}</mc:Choice><mc:Fallback>{fallback}</mc:Fallback></mc:AlternateContent>"#,
        ooxml_core::name::MC_NS
    )
}

#[test]
fn drawing_runs_accept_direct_formatting_without_changing_the_drawing() {
    use ooxml_core::name::MC_ALTERNATE_CONTENT;

    for stem in ["sdk-complex2010", "poi-shapes-with-text"] {
        let mut doc = Document::from_bytes(fixture(stem)).unwrap();
        if stem == "sdk-complex2010" {
            doc.enable_update_fields_on_open().unwrap();
        }
        let before = doc.to_bytes().unwrap();
        let at = doc.paragraphs().flat_map(|p| p.runs().collect::<Vec<_>>())
            .find(|run| run.raw().elements().any(|e| e.is(MC_ALTERNATE_CONTENT)))
            .unwrap_or_else(|| panic!("{stem}: missing drawing run")).run_ref();

        doc.format_run(at, &bold()).unwrap_or_else(|e| panic!("{stem}: {e}"));
        let after = doc.to_bytes().unwrap();
        let reopened = Document::from_bytes(after.clone()).unwrap();
        let main = reopened.main_part_name();
        let node = reopened.run_at(at).unwrap().raw();
        let bold = node.elements().find(|n| n.is(wml::RunProperties::QNAME)).unwrap()
            .elements().find(|n| n.is(wml::Bold::QNAME)).unwrap();
        let span = bold.span().unwrap();
        let mut xml = part(&after, main);
        assert_eq!(&xml[span.start..span.end()], b"<w:b/>", "{stem}");
        xml.drain(span.start..span.end());
        assert_eq!(xml, part(&before, main), "{stem}");
        let unaffected = |bytes: &[u8]| entries(bytes).into_iter().filter(|entry| entry.0 != main).collect::<Vec<_>>();
        assert_eq!(unaffected(&before), unaffected(&after), "{stem}");
    }
}

#[test]
fn new_properties_can_be_inserted_next_to_alternate_content() {
    let drawing = alternate_content("<w:drawing/>", "<w:pict/>");
    let other_run_prop = alternate_content("<w:i/>", "<w:i/>");
    let other_para_prop = alternate_content("<w:keepLines/>", "<w:keepLines/>");
    let body = format!("<w:p><w:pPr>{other_para_prop}</w:pPr><w:r>{drawing}</w:r><w:r><w:rPr>{other_run_prop}</w:rPr><w:t>text</w:t></w:r></w:p>");
    let mut doc = open(&body);
    doc.format_run(r(0, 0), &bold()).unwrap();
    doc.format_run(r(0, 1), &bold()).unwrap();
    let para = ParagraphFormat { keep_next: Prop::Set(true), ..ParagraphFormat::default() };
    doc.format_paragraph(p(0), &para).unwrap();

    let actual = body_of(&doc);
    assert!(actual.contains(&format!("<w:r><w:rPr><w:b/></w:rPr>{drawing}</w:r>")), "{actual}");
    assert_eq!(actual.replace("<w:rPr><w:b/></w:rPr>", "").replace("<w:b/>", "").replace("<w:keepNext/>", ""), body);
    let reopened = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
    assert_eq!(body_of(&reopened), actual);
}

#[test]
fn property_changes_refuse_a_value_supplied_by_any_branch() {
    let bold_branch = alternate_content("<w:i/>", "<w:b w:val=\"0\"/>");
    let spacing_branch = alternate_content("<w:spacing w:before=\"40\"/>", "<w:spacing w:before=\"50\"/>");
    let mut doc = open(&format!("<w:p><w:pPr>{spacing_branch}</w:pPr><w:r><w:rPr>{bold_branch}</w:rPr><w:t>text</w:t></w:r></w:p>"));
    for prop in [Prop::Clear, Prop::Set(true)] {
        let run = RunFormat { bold: prop, ..RunFormat::default() };
        assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 0), &run)), Error::Core(CoreError::UnresolvedSibling(q)) if q == wml::RunProperties::QNAME);
    }
    let para = ParagraphFormat { space_before: Prop::Clear, ..ParagraphFormat::default() };
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(0), &para)), Error::Core(CoreError::UnresolvedSibling(q)) if q == wml::ParagraphProperties::QNAME);
}

#[test]
fn paragraph_properties_supplied_by_alternate_content_refuse_clears() {
    let chosen = r#"<w:pPr><w:pStyle w:val="Heading1"/><w:spacing w:before="120"/><w:jc w:val="right"/></w:pPr>"#;
    let clear_alignment = ParagraphFormat { alignment: Prop::Clear, ..ParagraphFormat::default() };
    let clear_spacing = ParagraphFormat { space_before: Prop::Clear, ..ParagraphFormat::default() };
    for ac in [
        alternate_content(chosen, ""),
        alternate_content("", chosen),
        alternate_content(chosen, chosen),
        alternate_content("", &alternate_content(chosen, "")),
    ] {
        let mut doc = open(&format!("<w:p>{ac}<w:r><w:t>text</w:t></w:r></w:p>"));
        for format in [&clear_alignment, &clear_spacing, &ParagraphFormat::default()] {
            assert_matches!(
                refused(&mut doc, |d| d.format_paragraph(p(0), format)),
                Error::Core(CoreError::UnresolvedSibling(q)) if q == wml::Paragraph::QNAME
            );
        }
        assert_matches!(
            refused(&mut doc, |d| d.set_paragraph_style(p(0), None)),
            Error::Core(CoreError::UnresolvedSibling(q)) if q == wml::Paragraph::QNAME
        );
    }
}

#[test]
fn paragraph_properties_can_change_beside_alternate_content_without_ppr() {
    let ac = alternate_content("<w:r/>", "<w:r/>");
    let body = format!("<w:p><w:pPr><w:keepNext/></w:pPr>{ac}<w:r><w:t>text</w:t></w:r></w:p>");
    let mut doc = open(&body);
    let set = ParagraphFormat { alignment: Prop::Set(Alignment::Center), ..ParagraphFormat::default() };
    doc.format_paragraph(p(0), &set).unwrap();
    assert_eq!(body_of(&doc), body.replace("<w:keepNext/>", r#"<w:keepNext/><w:jc w:val="center"/>"#));
    let clear = ParagraphFormat { alignment: Prop::Clear, ..ParagraphFormat::default() };
    doc.format_paragraph(p(0), &clear).unwrap();
    assert_eq!(body_of(&doc), body);
}

fn nested_table_paragraph(para: &str, tables: usize) -> String {
    (0..tables).fold(para.to_owned(), |body, _| {
        format!(
            "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w='1000'/></w:tblGrid><w:tr><w:tc>{body}<w:p/></w:tc></w:tr></w:tbl>"
        )
    })
}

#[test]
fn paragraph_format_depth_refusal_leaves_no_new_properties() {
    let styles = story_xml("styles", r#"<w:style w:type="paragraph" w:styleId="Para"/>"#);
    let input = package(
        &document_xml(&nested_table_paragraph("<w:p/>", 84)),
        &[("styles", "styles.xml", &styles)],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let generation = doc.generation(p(0));
    let error = doc
        .format_paragraph(p(0), &ParagraphFormat {
            alignment: Prop::Set(Alignment::Center),
            ..Default::default()
        })
        .unwrap_err();
    assert_matches!(error, Error::Core(CoreError::TooDeep { .. }));
    assert_eq!(doc.generation(p(0)), generation);
    assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");
    assert_matches!(doc.set_paragraph_style(p(0), Some("Para")), Err(Error::Core(CoreError::TooDeep { .. })));
    assert_eq!(doc.generation(p(0)), generation);
    assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");
}

#[test]
fn run_format_depth_refusal_leaves_no_new_properties() {
    let header = story_xml("hdr", &nested_table_paragraph("<w:p><w:r><w:t>Text</w:t></w:r></w:p>", 84));
    let styles = story_xml("styles", r#"<w:style w:type="character" w:styleId="Char"/>"#);
    let input = package(
        &document_xml(r#"<w:p/><w:sectPr><w:headerReference w:type="default" r:id="rIdX0"/></w:sectPr>"#),
        &[("header", "header1.xml", &header), ("styles", "styles.xml", &styles)],
    );
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let para = doc.stories().nth(1).unwrap().paragraphs().next().unwrap().para_ref();
    // The property fits at depth 256 but its children would be at 257.
    let (_, extended) = extended_formats(false);
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(para, &extended)), Error::Core(CoreError::TooDeep { .. }));
    let generation = doc.generation(para);
    let error = doc
        .format_run(RunRef::new(para, 0), &RunFormat {
            bold: Prop::Set(true),
            ..Default::default()
        })
        .unwrap_err();
    assert_matches!(error, Error::Core(CoreError::TooDeep { .. }));
    assert_eq!(doc.generation(para), generation);
    assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");

    assert_matches!(doc.set_run_style(RunRef::new(para, 0), Some("Char")), Err(Error::Core(CoreError::TooDeep { .. })));
    assert_eq!(doc.generation(para), generation);
    assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");

    // The paragraph sits one level above the run, so its first property
    // fits at the limit. The package must still open with that property.
    doc.format_paragraph(para, &ParagraphFormat {
        alignment: Prop::Set(Alignment::Center),
        ..Default::default()
    }).unwrap();
    let saved = doc.to_bytes().unwrap();
    assert_eq!(part(&saved, "word/document.xml"), part(&input, "word/document.xml"));
    let reopened = Document::from_bytes(saved).unwrap();
    let para = reopened.paragraph_at(para).unwrap();
    assert_eq!(para.text(), "Text");
    let ppr = para.raw().elements().find(|node| node.is(wml::ParagraphProperties::QNAME)).unwrap();
    let jc = ppr.elements().find(|node| node.is(wml::Justification::QNAME)).unwrap();
    assert_eq!(jc.attr(wml::Justification::ATTR_W_VAL), Some("center"));
}

#[test]
fn paragraph_run_format_preflights_all_run_depths() {
    // At depth 252, the three runs are at depths 253, 254 and 255.
    let body = nested_table_paragraph(concat!(
        "<w:p><w:r><w:t>First</w:t></w:r>",
        "<w:hyperlink><w:r><w:t>Second</w:t></w:r>",
        "<w:hyperlink><w:r><w:t>Third</w:t></w:r></w:hyperlink>",
        "</w:hyperlink></w:p>"
    ), 83);
    let input = package(&document_xml(&body), &[]);
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let bold = RunFormat { bold: Prop::Set(true), ..Default::default() };
    let generation = doc.generation(p(0));
    assert_matches!(
        doc.format_paragraph_runs(p(0), &bold),
        Err(Error::Core(CoreError::TooDeep { .. }))
    );
    assert_eq!(doc.generation(p(0)), generation);
    assert!(doc.to_bytes().unwrap() == input, "Err ⇒ byte-identical");

    doc.format_run(r(0, 1), &bold).unwrap();
    let reopened = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
    assert_eq!(reopened.paragraph_at(p(0)).unwrap().text(), "FirstSecondThird");
    let run = reopened.run_at(r(0, 1)).unwrap();
    let rpr = run.raw().elements().find(|node| node.is(wml::RunProperties::QNAME)).unwrap();
    assert!(rpr.elements().any(|node| node.is(wml::Bold::QNAME)));
}

fn assert_formatting_clear_xml(input_body: &str, expected_body: &str, edit: impl FnOnce(&mut Document) -> Result<(), Error>) {
    let document = |body| {
        document_xml(body).replace("<w:document ", concat!(
            r#"<w:document xmlns:x="urn:vendor" "#,
            r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="x" "#,
        ))
    };
    let input = package(&document(input_body), &[]);
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    edit(&mut doc).unwrap();
    let output = doc.to_bytes().unwrap();
    let expected = document(expected_body);
    assert_eq!(String::from_utf8(part(&output, "word/document.xml")).unwrap(), expected);
    let untouched = |bytes: &[u8]| entries(bytes).into_iter().filter(|entry| entry.0 != "word/document.xml").collect::<Vec<_>>();
    assert_eq!(untouched(&output), untouched(&input));
    let reopened = Document::from_bytes(output.clone()).unwrap();
    assert_eq!(reopened.paragraph(0).unwrap().text(), "text");
    assert_eq!(reopened.to_bytes().unwrap(), output);
}

fn assert_run_formatting_clear_xml(input_properties: &str, expected_properties: &str, format: &RunFormat) {
    let wrap = |props| format!("<w:p><w:r>{props}<w:t>text</w:t></w:r></w:p>");
    assert_formatting_clear_xml(&wrap(input_properties), &wrap(expected_properties), |doc| {
        doc.format_run(r(0, 0), format)
    });
}

#[test]
fn clearing_run_properties_preserves_raw_children() {
    let format = RunFormat { bold: Prop::Clear, ..Default::default() };
    for remaining in [
        "<!-- kept -->",
        "<?vendor bookmark?>",
        "<![CDATA[ ]]>\n",
        "<x:extension/>",
        "<!-- kept --><w:i/>",
    ] {
        assert_run_formatting_clear_xml(
            &format!("<w:rPr>{remaining}<w:b/></w:rPr>"),
            &format!("<w:rPr>{remaining}</w:rPr>"),
            &format,
        );
    }
    assert_run_formatting_clear_xml("<w:rPr> \n<w:b/>\n </w:rPr>", "", &format);
}

#[test]
fn clearing_font_attributes_preserves_raw_children() {
    let format = RunFormat {
        fonts: ooxml_docx::FontSlots { ascii: Prop::Clear, ..Default::default() },
        ..Default::default()
    };
    for remaining in [
        "<!-- kept -->",
        "<?vendor bookmark?>",
        "<![CDATA[ ]]>",
        "<x:extension/>",
    ] {
        assert_run_formatting_clear_xml(
            &format!(r#"<w:rPr><w:rFonts w:ascii="Arial">{remaining}</w:rFonts></w:rPr>"#),
            &format!("<w:rPr><w:rFonts>{remaining}</w:rFonts></w:rPr>"),
            &format,
        );
    }
    assert_run_formatting_clear_xml(
        r#"<w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Calibri"><!-- kept --></w:rFonts></w:rPr>"#,
        r#"<w:rPr><w:rFonts w:hAnsi="Calibri"><!-- kept --></w:rFonts></w:rPr>"#,
        &format,
    );
    assert_run_formatting_clear_xml(
        "<w:rPr><w:rFonts w:ascii=\"Arial\"> \n</w:rFonts></w:rPr>",
        "",
        &format,
    );
}

#[test]
fn clearing_paragraph_formatting_preserves_raw_children() {
    let wrap = |props| format!("<w:p><w:pPr>{props}</w:pPr><w:r><w:t>text</w:t></w:r></w:p>");
    assert_formatting_clear_xml(
        &wrap("<?vendor bookmark?><w:keepNext/>"),
        &wrap("<?vendor bookmark?>"),
        |doc| doc.format_paragraph(p(0), &ParagraphFormat { keep_next: Prop::Clear, ..Default::default() }),
    );
    assert_formatting_clear_xml(
        &wrap(r#"<w:spacing w:before="80"><!-- kept --></w:spacing>"#),
        &wrap("<w:spacing><!-- kept --></w:spacing>"),
        |doc| doc.format_paragraph(p(0), &ParagraphFormat { space_before: Prop::Clear, ..Default::default() }),
    );
}

#[test]
fn effective_numbering_accepts_xml_space_in_each_decimal_lookup() {
    let body =
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="2"/><w:numId w:val="1"/></w:numPr></w:pPr></w:p>"#;
    let numbering = story_xml(
        "numbering",
        concat!(
            r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="2"><w:pPr><w:ind w:left="2160"/></w:pPr></w:lvl></w:abstractNum>"#,
            r#"<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#,
        ),
    );
    let document = document_xml(body);
    let input = package(&document, &[("numbering", "numbering.xml", &numbering)]);
    assert_numbering_indent(&input, Some("2160"));
    for (part_name, original, element, padded) in [
        (
            "word/document.xml",
            document.as_str(),
            r#"<w:numId w:val="1"/>"#,
            r#"<w:numId w:val=" &#x9;1 "/>"#,
        ),
        (
            "word/document.xml",
            document.as_str(),
            r#"<w:ilvl w:val="2"/>"#,
            r#"<w:ilvl w:val=" 2 "/>"#,
        ),
        (
            "word/numbering.xml",
            numbering.as_str(),
            r#"<w:num w:numId="1">"#,
            r#"<w:num w:numId=" 1 ">"#,
        ),
        (
            "word/numbering.xml",
            numbering.as_str(),
            r#"<w:abstractNumId w:val="0"/>"#,
            r#"<w:abstractNumId w:val=" 0 "/>"#,
        ),
        (
            "word/numbering.xml",
            numbering.as_str(),
            r#"<w:abstractNum w:abstractNumId="0">"#,
            r#"<w:abstractNum w:abstractNumId=" 0 ">"#,
        ),
        (
            "word/numbering.xml",
            numbering.as_str(),
            r#"<w:lvl w:ilvl="2">"#,
            r#"<w:lvl w:ilvl=" 2 ">"#,
        ),
    ] {
        let altered = original.replace(element, padded);
        assert_ne!(altered, original);
        let changed = with_part(&input, part_name, altered.as_bytes());
        assert_numbering_indent(&changed, Some("2160"));
    }
    for value in [" 0 ", "-1", "4294967296", "&#xA0;1", " 1 2 "] {
        let altered = document.replace(
            r#"<w:numId w:val="1"/>"#,
            &format!(r#"<w:numId w:val="{value}"/>"#),
        );
        let changed = with_part(&input, "word/document.xml", altered.as_bytes());
        assert_numbering_indent(&changed, None);
    }
}

#[test]
fn effective_numbering_accepts_xml_space_in_override_and_linked_style() {
    let body = r#"<w:p><w:pPr><w:pStyle w:val="Para"/><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:p>"#;
    for (linked_id, style_level, override_level) in [
        ("2", "2", "2"),
        (" 2 ", "2", "2"),
        ("2", " 2 ", "2"),
        ("2", "2", " 2 "),
    ] {
        let styles = story_xml(
            "styles",
            &format!(
                concat!(
                    r#"<w:style w:type="paragraph" w:styleId="Para"/>"#,
                    r#"<w:style w:type="numbering" w:styleId="Linked"><w:pPr><w:numPr><w:numId w:val="{}"/></w:numPr></w:pPr></w:style>"#,
                ),
                linked_id
            ),
        );
        let numbering = story_xml(
            "numbering",
            &format!(
                concat!(
                    r#"<w:abstractNum w:abstractNumId="0"><w:numStyleLink w:val="Linked"/></w:abstractNum>"#,
                    r#"<w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="{}"><w:pStyle w:val="Para"/><w:pPr><w:ind w:left="2160"/></w:pPr></w:lvl></w:abstractNum>"#,
                    r#"<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#,
                    r#"<w:num w:numId="2"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="{}"><w:lvl w:ilvl="2">"#,
                    r#"<w:pPr><w:ind w:left="3000"/></w:pPr></w:lvl></w:lvlOverride></w:num>"#,
                ),
                style_level, override_level
            ),
        );
        let input = package(
            &document_xml(body),
            &[
                ("numbering", "numbering.xml", &numbering),
                ("styles", "styles.xml", &styles),
            ],
        );
        assert_numbering_indent(&input, Some("3000"));
    }
}

fn assert_numbering_indent(bytes: &[u8], expected: Option<&str>) {
    let doc = Document::from_bytes(bytes).unwrap();
    let format = doc.paragraph(0).unwrap().effective().unwrap();
    let value = format.properties.attribute("ind", "left");
    assert_eq!(
        value.map(|indent| (indent.value.as_str(), indent.provenance)),
        expected.map(|indent| (indent, ooxml_docx::Provenance::Numbering))
    );
    assert_eq!(doc.to_bytes().unwrap(), bytes);
}

fn extended_formats(second: bool) -> (RunFormat, ParagraphFormat) {
    use ooxml_docx::{Border, BorderStyle, Lang, ParagraphBorders, Shading, ShadingPattern, TabKind, TabLeader, TabStop};
    use Prop::Set;
    let border = Border {
        style: if second { BorderStyle::DoubleWave } else { BorderStyle::Single },
        size: 8, space: 3, color: Color::Rgb(1, 2, 3),
    };
    let shading = Shading {
        pattern: if second { ShadingPattern::Pct37 } else { ShadingPattern::Clear },
        color: Color::Auto, fill: Color::Rgb(255, 0, 0),
    };
    let run = RunFormat {
        caps: Set(second), small_caps: Set(!second), double_strike: Set(second),
        char_spacing: Set(if second { -42 } else { 13 }),
        kern: Set(HalfPoints::new(if second { 21 } else { 11 }).unwrap()),
        lang: Set(Lang {
            val: Some(if second { "fr" } else { "en" }.into()),
            east_asia: (!second).then(|| "ja".into()), bidi: (!second).then(|| "ar".into()),
        }),
        border: Set(border), shading: Set(shading), ..Default::default()
    };
    let stop = TabStop { kind: TabKind::Decimal, position: -720, leader: Some(TabLeader::Dot) };
    let para = ParagraphFormat {
        page_break_before: Set(second), widow_control: Set(!second), bidi: Set(second),
        outline_level: Set(if second { 255 } else { 2 }),
        borders: Set(ParagraphBorders { top: Some(border), bar: (!second).then_some(border), ..Default::default() }),
        shading: Set(shading),
        tabs: Set(if second { vec![stop] } else {
            vec![stop, TabStop { kind: TabKind::Right, position: 900, leader: None }]
        }),
        ..Default::default()
    };
    (run, para)
}

#[test]
fn extended_format_round_trip() {
    use Prop::Clear;
    let original = "<w:p/><w:p><w:r><w:t>X</w:t></w:r></w:p><w:p/>";
    let mut doc = open(original);
    for second in [false, true] {
        let (run, para) = extended_formats(second);
        let before = body_of(&doc);
        doc.format_paragraph_runs(p(1), &run).unwrap();
        let mid = body_of(&doc);
        let (lo, hi, _) = diff_range(before.as_bytes(), mid.as_bytes()).unwrap();
        assert!(lo >= before.find("<w:r>").unwrap() && hi <= before.find("</w:r>").unwrap());
        doc.format_paragraph(p(1), &para).unwrap();
        let xml = body_of(&doc);
        let (lo, hi, _) = diff_range(mid.as_bytes(), xml.as_bytes()).unwrap();
        assert!(lo >= mid.find("<w:p>").unwrap() && hi <= mid.find("</w:p>").unwrap());
        let rpr = doc.run_at(r(1, 0)).unwrap().raw().elements().next().unwrap();
        let ppr = doc.paragraph_at(p(1)).unwrap().raw().elements().next().unwrap();
        assert!(in_slot_order::<wml::RunProperties>(rpr));
        assert!(in_slot_order::<wml::ParagraphProperties>(ppr));
        for (tag, on) in [("caps", second), ("smallCaps", !second), ("dstrike", second),
            ("pageBreakBefore", second), ("widowControl", !second), ("bidi", second)] {
            let attr = if on { "" } else { " w:val=\"0\"" };
            assert!(xml.contains(&format!("<w:{tag}{attr}/>")), "{xml}");
        }
        let (spacing, kern, lang, level, style, pattern) = if second {
            (-42, 21, "fr", 255, "doubleWave", "pct37")
        } else {
            (13, 11, "en", 2, "single", "clear")
        };
        for (tag, value) in [("spacing", spacing), ("kern", kern), ("outlineLvl", level)] {
            assert!(xml.contains(&format!("<w:{tag} w:val=\"{value}\"/>")), "{xml}");
        }
        assert!(xml.contains(&format!("<w:lang w:val=\"{lang}\"")));
        assert_eq!(xml.contains("w:eastAsia=\"ja\" w:bidi=\"ar\""), !second);
        for tag in ["bdr", "top"] {
            assert!(xml.contains(&format!("<w:{tag} w:val=\"{style}\" w:sz=\"8\" w:space=\"3\" w:color=\"010203\"/>")));
        }
        assert_eq!(xml.matches(&format!("<w:shd w:val=\"{pattern}\" w:color=\"auto\" w:fill=\"FF0000\"/>")).count(), 2);
        assert_eq!(xml.contains("<w:bar "), !second);
        assert!(xml.contains("<w:tab w:val=\"decimal\" w:pos=\"-720\" w:leader=\"dot\"/>"));
        assert_eq!(xml.contains("<w:tab w:val=\"right\" w:pos=\"900\"/>"), !second);
        let bytes = doc.to_bytes().unwrap();
        doc = Document::from_bytes(bytes.clone()).unwrap();
        doc.format_run(r(1, 0), &run).unwrap();
        doc.format_paragraph(p(1), &para).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), bytes);
    }
    doc.format_run(r(1, 0), &RunFormat {
        caps: Clear, small_caps: Clear, double_strike: Clear, char_spacing: Clear,
        kern: Clear, lang: Clear, border: Clear, shading: Clear, ..Default::default()
    }).unwrap();
    doc.format_paragraph(p(1), &ParagraphFormat {
        page_break_before: Clear, widow_control: Clear, bidi: Clear, outline_level: Clear,
        borders: Clear, shading: Clear, tabs: Clear, ..Default::default()
    }).unwrap();
    assert_eq!(body_of(&doc), original);
}

#[test]
fn extended_format_refusals() {
    let (mut run, mut para) = extended_formats(false);
    let mut doc = open("<w:p><w:r/></w:p>");
    para.tabs = Prop::Set(vec![]);
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(0), &para)), Error::InvalidValue { .. });
    run.lang = Prop::Set(ooxml_docx::Lang { bidi: Some("x\0".into()), ..Default::default() });
    assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 0), &run)), Error::InvalidXmlChar { .. });
    let (run, para) = extended_formats(false);
    let mut doc = open("<w:p><w:pPr><w:tabs/><w:tabs/></w:pPr><w:r><w:rPr><w:lang/><w:lang/></w:rPr></w:r></w:p>");
    assert_matches!(refused(&mut doc, |d| d.format_paragraph(p(0), &para)), Error::DuplicateProperty { .. });
    assert_matches!(refused(&mut doc, |d| d.format_run(r(0, 0), &run)), Error::DuplicateProperty { .. });
}

#[test]
fn extended_format_style_and_theme_cleanup() {
    use ooxml_docx::{StyleKind, StyleSpec};
    let mut doc = open_with("<w:p><w:pPr><w:shd w:themeFill='accent1'/></w:pPr><w:r><w:rPr><w:bdr w:themeColor='accent2'/><w:shd w:themeFillTint='FF'/></w:rPr></w:r></w:p>", Some(""), None);
    let (run, paragraph) = extended_formats(true);
    doc.format_run(r(0, 0), &run).unwrap();
    doc.format_paragraph(p(0), &paragraph).unwrap();
    assert!(!body_of(&doc).contains("theme"));
    doc.add_style(&StyleSpec {
        link: None,
        ui_priority: None,
        semi_hidden: None,
        unhide_when_used: None,
        quick_format: Some(true),
        kind: StyleKind::Paragraph, name: "Extended", id: None, based_on: None, next: None, run, paragraph,
    }).unwrap();
    let xml = String::from_utf8(doc.package().read_part("word/styles.xml").unwrap()).unwrap();
    let body = body_of(&doc);
    for name in ["pPr", "rPr"] {
        let start = body.find(&format!("<w:{name}>")).unwrap();
        let end = body.find(&format!("</w:{name}>")).unwrap();
        assert!(xml.contains(&body[start..end]), "{xml}");
    }
}

#[test]
fn extended_format_equivalent_values_preserve_bytes() {
    let mut doc = open(concat!(
        "<w:p><w:pPr><w:pBdr><w:top w:val='doubleWave' w:sz='08' w:space='03' w:color='010203'/></w:pBdr>",
        "<w:shd w:val='pct37' w:color='auto' w:fill='ff0000'/>",
        "<w:tabs><w:tab w:val='decimal' w:pos='-0720' w:leader='dot'/></w:tabs>",
        "<w:outlineLvl w:val='0255'/></w:pPr><w:r><w:rPr>",
        "<w:spacing w:val='-042'/><w:kern w:val='+021'/>",
        "<w:bdr w:val='doubleWave' w:sz='08' w:space='03' w:color='010203'/>",
        "<w:shd w:val='pct37' w:color='auto' w:fill='ff0000'/></w:rPr></w:r></w:p>"
    ));
    let bytes = doc.to_bytes().unwrap();
    let (run, para) = extended_formats(true);
    doc.format_run(r(0, 0), &RunFormat {
        char_spacing: run.char_spacing, kern: run.kern, border: run.border, shading: run.shading,
        ..Default::default()
    }).unwrap();
    doc.format_paragraph(p(0), &ParagraphFormat {
        borders: para.borders, shading: para.shading, tabs: para.tabs, outline_level: para.outline_level,
        ..Default::default()
    }).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), bytes);
}

#[test]
fn extended_format_child_markup_preserves_bytes() {
    let mut doc = open(concat!(
        "<w:p><w:pPr><w:pBdr><w:top w:val='doubleWave' w:sz='8' w:space='3' w:color='010203'>",
        "<?keep border?></w:top></w:pBdr>",
        "<w:tabs><w:tab w:val='decimal' w:pos='-720' w:leader='dot'><!--keep--></w:tab></w:tabs>",
        "</w:pPr></w:p>"
    ));
    let bytes = doc.to_bytes().unwrap();
    let (_, para) = extended_formats(true);
    doc.format_paragraph(p(0), &ParagraphFormat {
        borders: para.borders, tabs: para.tabs, ..Default::default()
    }).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), bytes);
}

#[test]
fn extended_format_rgb_xml_whitespace_preserves_bytes() {
    let mut doc = open(concat!(
        "<w:p><w:pPr><w:pBdr><w:top w:val='doubleWave' w:sz='8' w:space='3' ",
        "w:color=' 010203 '><!--keep--></w:top></w:pBdr>",
        "<w:shd w:val='pct37' w:color='auto' w:fill='&#x9;ff0000&#xD;'/></w:pPr>",
        "<w:r><w:rPr><w:bdr w:val='doubleWave' w:sz='8' w:space='3' w:color='&#xA;010203 '/>",
        "<w:shd w:val='pct37' w:color='auto' w:fill=' ff0000 '/></w:rPr></w:r></w:p>"
    ));
    let bytes = doc.to_bytes().unwrap();
    let (run, para) = extended_formats(true);
    doc.format_paragraph(p(0), &ParagraphFormat {
        borders: para.borders, shading: para.shading, ..Default::default()
    }).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), bytes);
    doc.format_run(r(0, 0), &RunFormat {
        border: run.border, shading: run.shading, ..Default::default()
    }).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), bytes);
}

#[test]
fn extended_format_replacement_and_defaults() {
    use ooxml_docx::{StyleKind, StyleSpec};

    let mut doc = open_with("<w:p/>", Some("<w:style w:styleId='A'/>"), None);
    for second in [false, true] {
        let (run, paragraph) = extended_formats(second);
        doc.replace_doc_defaults(&run, &paragraph).unwrap();
        doc.replace_style("A", &StyleSpec {
            kind: StyleKind::Paragraph, name: "A", id: Some("A"), based_on: None, next: None,
            link: None, ui_priority: None, semi_hidden: None, unhide_when_used: None,
            quick_format: None, run, paragraph,
        }).unwrap();
        let xml = String::from_utf8(doc.package().read_part("word/styles.xml").unwrap()).unwrap();
        let (defaults, style) = xml.split_once("</w:docDefaults>").unwrap();
        for (container, fields) in [
            ("rPr", &["caps", "smallCaps", "dstrike", "spacing", "kern", "lang", "bdr", "shd"][..]),
            ("pPr", &["pageBreakBefore", "widowControl", "bidi", "outlineLvl", "pBdr", "shd", "tabs"][..]),
        ] {
            let contents = |s: &str| s.split_once(&format!("<w:{container}>")).unwrap().1
                .split_once(&format!("</w:{container}>")).unwrap().0.to_owned();
            let props = contents(defaults);
            assert_eq!(props, contents(style));
            for field in fields {
                assert!(props.contains(&format!("<w:{field}")), "{field}: {props}");
            }
        }
    }
    doc.replace_doc_defaults(&RunFormat { caps: Prop::Clear, ..Default::default() }, &Default::default()).unwrap();
    let xml = String::from_utf8(doc.package().read_part("word/styles.xml").unwrap()).unwrap();
    assert!(xml.contains(concat!(
        "<w:docDefaults><w:rPrDefault/>",
        "<w:pPrDefault/></w:docDefaults>",
    )), "{xml}");
}

#[test]
fn settings_header_locality() {
    for (old, read) in [
        ("", None),
        ("<w:evenAndOddHeaders/>", Some(true)),
        ("<w:evenAndOddHeaders w:val='1'/>", Some(true)),
        ("<w:evenAndOddHeaders w:val='true'/>", Some(true)),
        ("<w:evenAndOddHeaders w:val='on'/>", Some(true)),
        ("<w:evenAndOddHeaders w:val='0'/>", Some(false)),
        ("<w:evenAndOddHeaders w:val='false'/>", Some(false)),
        ("<w:evenAndOddHeaders w:val='off'/>", Some(false)),
    ] {
        for on in [true, false] {
            let inner = |flag: &str| format!("<w:defaultTabStop w:val='720'/>{flag}<w:compat />");
            let mut doc = open_with("<w:p/>", None, Some(&inner(old)));
            assert_eq!(doc.even_and_odd_headers(), read);
            let before = doc.to_bytes().unwrap();
            doc.set_even_and_odd_headers(on).unwrap();
            assert_eq!(doc.even_and_odd_headers(), Some(on));
            let out = doc.to_bytes().unwrap();
            if read == Some(on) {
                assert_eq!(out, before);
            } else {
                let flag = if on { "<w:evenAndOddHeaders/>" } else { r#"<w:evenAndOddHeaders w:val="false"/>"# };
                assert_eq!(part(&out, "word/settings.xml"), story_xml("settings", &inner(flag)).as_bytes());
            }
            assert_eq!(Document::from_bytes(out).unwrap().even_and_odd_headers(), Some(on));
        }
    }
}

#[test]
fn settings_tab_stop() {
    let mut doc = open_with("<w:p/>", None, Some("<w:evenAndOddHeaders />"));
    assert_eq!(doc.default_tab_stop(), None);
    for n in [720, 0, u32::MAX] {
        doc.set_default_tab_stop(n).unwrap();
        let out = doc.to_bytes().unwrap();
        let inner = format!(r#"<w:defaultTabStop w:val="{n}"/><w:evenAndOddHeaders />"#);
        assert_eq!(part(&out, "word/settings.xml"), story_xml("settings", &inner).as_bytes());
        doc = Document::from_bytes(out).unwrap();
        assert_eq!(doc.default_tab_stop(), Some(n));
    }
    let mut doc = open_with("<w:p/>", None, Some("<w:defaultTabStop w:val='0720'/>"));
    let before = doc.to_bytes().unwrap();
    doc.set_default_tab_stop(720).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn settings_displayed() {
    let body = r#"<w:p/><w:sectPr><w:headerReference w:type="even" r:id="rIdX0"/></w:sectPr>"#;
    let mut doc = Document::from_bytes(package(&document_xml(body), &[
        ("header", "header1.xml", &story_xml("hdr", "<w:p/>")),
        ("settings", "settings.xml", &story_xml("settings", "")),
    ])).unwrap();
    let displayed = |d: &Document| d.stories().nth(1).unwrap().sections()[0].displayed;
    assert!(!displayed(&doc));
    for on in [true, false] {
        doc.set_even_and_odd_headers(on).unwrap();
        assert_eq!(displayed(&doc), on);
        // M1 (PR #801): adding a header/footer recomputes every story's sections from the stored flag.
        doc.add_footer(0, ooxml_docx::HeaderFooterType::Default).unwrap();
        assert_eq!(displayed(&doc), on);
    }
}

#[test]
fn settings_refusals() {
    for header in [true, false] {
        let write = |d: &mut Document| if header { d.set_even_and_odd_headers(true) } else { d.set_default_tab_stop(720) };
        let check = |s: &str| refused(&mut open_with("<w:p/>", None, Some(s)), write);
        assert_matches!(refused(&mut open("<w:p/>"), write), Error::NoSettingsPart);
        let two = package(&document_xml("<w:p/>"), &[
            ("settings", "settings.xml", &story_xml("settings", "")),
            ("settings", "settings2.xml", &story_xml("settings", "")),
        ]);
        assert_matches!(refused(&mut Document::from_bytes(two).unwrap(), write), Error::AmbiguousSettings);
        let default_ns = format!(r#"<settings xmlns="{W_NS}"><zoom/></settings>"#);
        let bytes = package(&document_xml("<w:p/>"), &[("settings", "settings.xml", &default_ns)]);
        assert_matches!(refused(&mut Document::from_bytes(bytes).unwrap(), write), Error::Core(CoreError::NamespaceNotInScope(_)));
        let tag = if header { "evenAndOddHeaders" } else { "defaultTabStop" };
        assert_matches!(check(&format!("<w:{tag}/><w:{tag}/>")), Error::DuplicateSetting { .. });
        assert_matches!(check("<w:compat/><w:hyphenationZone/>"), Error::Core(CoreError::UnresolvedSibling(_)));
        assert_matches!(check("<w:trackRevisions/>"), Error::TrackRevisionsOn);
        assert_matches!(check("<w:documentProtection w:edit='forms' w:enforcement='1'/>"), Error::DocumentProtected { .. });
        let mut doc = open_with("<w:p><w:fldSimple w:instr='PAGEREF bm'/></w:p>", None, Some(""));
        assert_matches!(refused(&mut doc, write), Error::StaleFieldRisk { .. });
        doc.enable_update_fields_on_open().unwrap();
        write(&mut doc).unwrap();
    }
}

#[test]
fn hex_colour_constructor_is_the_only_way_and_validates() {
    use ooxml_docx::Color;
    for bad in ["#ff0000", "fff", "GGGGGG", "ff00\0f", "é1234", "ff0000 ", ""] {
        assert!(Color::hex(bad).is_none(), "{bad:?}");
    }
    let Some(Color::Hex(h)) = Color::hex("aB12cD") else { panic!("valid colour refused") };
    assert_eq!(h.as_str(), "aB12cD");
    assert_ne!(Color::hex("ff0000"), Color::hex("FF0000"));
    assert_ne!(Color::hex("ff0000"), Some(Color::Rgb(255, 0, 0)));
}
