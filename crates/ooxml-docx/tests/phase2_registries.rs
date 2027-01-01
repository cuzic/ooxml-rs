//! ADR-0011 part 3: registry allocation, byte locality and rejection.

mod common;

use std::assert_matches;

use common::*;
use ooxml_docx::{
    Alignment, BookmarkRange, Document, Error, Highlight, LevelSpec, LevelSuffix, ListTemplate, NumberFormat, ParaRef, ParagraphFormat, Prop, ReplaceOptions, RunFormat,
    StoryIndex, StyleKind, StyleSpec,
};

const MAIN: &str = "word/document.xml";

fn p(index: usize) -> ParaRef {
    ParaRef::new(StoryIndex::MAIN, index)
}

fn whole(index: usize) -> BookmarkRange<'static> {
    BookmarkRange::Paragraphs {
        first: p(index),
        last: p(index),
    }
}

fn open(body: &str, related: &[(&str, &str, &str)]) -> Document {
    Document::from_bytes(package(&document_xml(body), related)).unwrap()
}

fn xml(doc: &Document, part: &str) -> String {
    String::from_utf8(doc.package().read_part(part).unwrap()).unwrap()
}

fn refusals<T: std::fmt::Debug>(doc: &mut Document, f: impl FnOnce(&mut Document) -> Result<T, Error>) -> Error {
    let before = doc.to_bytes().unwrap();
    let error = f(doc).unwrap_err();
    assert_eq!(doc.to_bytes().unwrap(), before, "{error}: Err must preserve the entire ZIP");
    error
}

fn unchanged_parts(doc: &Document, before: &[u8], except: &[&str]) {
    let output = entries(&doc.to_bytes().unwrap());
    for old in entries(before).iter().filter(|e| !except.contains(&e.0.as_str())) {
        assert_eq!(output.iter().find(|new| new.0 == old.0), Some(old), "{}", old.0);
    }
}

fn style(name: &str) -> StyleSpec<'_> {
    StyleSpec {
        kind: StyleKind::Paragraph,
        name,
        id: None,
        based_on: None,
        next: None,
        link: None,
        ui_priority: None,
        semi_hidden: None,
        unhide_when_used: None,
        quick_format: Some(true),
        run: RunFormat::default(),
        paragraph: ParagraphFormat::default(),
    }
}

#[test]
fn bookmark_split_id_and_removal() {
    let right = r#"<w:p><w:r w:rsidR='000000AB'><w:t>untouched</w:t></w:r></w:p>"#;
    let body = format!(r#"<w:p><w:r w:rsidR="00000001"><w:rPr><w:b/></w:rPr><w:t>左中央右</w:t></w:r></w:p>{right}"#);
    let header = story_xml("hdr", r#"<w:p><w:permEnd w:id="12"/></w:p>"#);
    let mut doc = open(&body, &[("header", "header.xml", &header)]);
    let before = doc.to_bytes().unwrap();
    let m = doc.find("中央", &ReplaceOptions::default()).unwrap().remove(0);
    assert_eq!(doc.add_bookmark("日本語_1", BookmarkRange::Match(&m)).unwrap(), 13);
    let written = xml(&doc, MAIN);
    assert!(written.contains(right));
    assert!(written.contains(r#"<w:r w:rsidR="00000001"><w:rPr><w:b/></w:rPr><w:t>左</w:t></w:r><w:bookmarkStart w:id="13" w:name="日本語_1"/><w:r><w:rPr><w:b/></w:rPr><w:t>中央</w:t></w:r><w:bookmarkEnd w:id="13"/><w:r><w:rPr><w:b/></w:rPr><w:t>右</w:t></w:r>"#), "{written}");
    assert_eq!(doc.paragraph(0).unwrap().text(), "左中央右");
    unchanged_parts(&doc, &before, &[MAIN]);
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("日本語_1", whole(1))),
        Error::DuplicateBookmarkName { .. }
    );
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("New", BookmarkRange::Match(&m))),
        Error::StaleMatch
    );
    doc.remove_bookmark("日本語_1").unwrap();
    assert!(!xml(&doc, MAIN).contains("bookmarkStart"));
    assert!(!xml(&doc, MAIN).contains("bookmarkEnd"));
    assert_eq!(
        doc.add_bookmark("Again", BookmarkRange::Paragraphs { first: p(0), last: p(1) })
            .unwrap(),
        14
    );
    assert_matches!(refusals(&mut doc, |d| d.remove_bookmark("missing")), Error::UnknownBookmark { .. });
    let re = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
    assert_eq!(re.paragraph(0).unwrap().text(), "左中央右");
    assert_eq!(re.paragraph(1).unwrap().text(), "untouched");
}

#[test]
fn remove_bookmark_refuses_to_edit_either_marker_inside_alternate_content() {
    let start = r#"<w:bookmarkStart w:id="1" w:name="Mark"/>"#;
    let end = r#"<w:bookmarkEnd w:id="1"/>"#;
    let direct = |markers: &str| format!("<w:p>{markers}</w:p>");
    let ac = |choice: &str, fallback: &str| {
        format!(
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="w">{choice}</mc:Choice><mc:Fallback>{fallback}</mc:Fallback></mc:AlternateContent>"#
        )
    };
    let pair = direct(&format!("{start}{end}"));
    let unrelated = r#"<w:p><w:bookmarkStart w:id="2" w:name="Direct"/><w:bookmarkEnd w:id="2"/></w:p>"#;
    let nested = ac(&pair, "<w:p/>");
    let cases = [
        ac(&pair, "<w:p/>"),
        ac("<w:p/>", &pair),
        format!("{}{}", direct(start), ac(&direct(end), "<w:p/>")),
        format!("{}{}", ac("<w:p/>", &direct(start)), direct(end)),
        ac(&nested, "<w:p/>"),
    ];
    for body in cases {
        let mut doc = open(&format!("{body}{unrelated}"), &[]);
        assert_matches!(
            refusals(&mut doc, |d| d.remove_bookmark("Mark")),
            Error::UnsupportedContext { ancestor: "mc:AlternateContent" }
        );
        doc.remove_bookmark("Direct").unwrap();
        assert!(xml(&doc, MAIN).contains(&body));
        assert!(!xml(&doc, MAIN).contains(r#"w:name="Direct""#));
    }

    let mut duplicate = open(&ac(&pair, &pair), &[]);
    assert_matches!(refusals(&mut duplicate, |d| d.remove_bookmark("Mark")), Error::DuplicateBookmarkName { .. });
    let anchor = r#"<w:p><w:hyperlink w:anchor="Mark"/></w:p>"#;
    let mut referenced = open(&format!("{nested}{anchor}"), &[]);
    assert_matches!(refusals(&mut referenced, |d| d.remove_bookmark("Mark")), Error::BookmarkReferenced { .. });
    let mut unpaired = open(&ac(&direct(start), "<w:p/>"), &[]);
    assert_matches!(refusals(&mut unpaired, |d| d.remove_bookmark("Mark")), Error::InvalidBookmark { .. });
}

#[test]
fn remove_bookmark_preserves_the_existing_alternate_content_choice() {
    let input = fixture("sdk-HelloO14");
    let source = String::from_utf8(part(&input, MAIN)).unwrap();
    let start = r#"<w:bookmarkStart w:id="0" w:name="_GoBack"/>"#;
    let end = r#"<w:bookmarkEnd w:id="0"/>"#;
    assert_eq!(source.matches(start).count(), 1);
    assert_eq!(source.matches(end).count(), 1);

    let without_markers = source.replace(start, "").replace(end, "");
    let mut normal = Document::from_bytes(input.clone()).unwrap();
    normal.remove_bookmark("_GoBack").unwrap();
    assert_eq!(xml(&normal, MAIN), without_markers);

    let choice_tag = r#"<mc:Choice Requires="wpc">"#;
    let (prefix, rest) = without_markers.split_once(choice_tag).unwrap();
    let (choice, suffix) = rest.split_once("</mc:Choice>").unwrap();
    assert_eq!(choice.matches("<w:p/>").count(), 1);
    let choice = choice.replacen("<w:p/>", &format!("<w:p>{start}{end}</w:p>"), 1);
    let branch = format!("{prefix}{choice_tag}{choice}</mc:Choice>{suffix}");
    let mut wrapped = Document::from_bytes(with_part(&input, MAIN, branch.as_bytes())).unwrap();
    assert_matches!(
        refusals(&mut wrapped, |d| d.remove_bookmark("_GoBack")),
        Error::UnsupportedContext { ancestor: "mc:AlternateContent" }
    );
}

#[test]
fn bookmark_refusals_cover_dangling_and_live_references() {
    let target = r#"<w:p><w:bookmarkStart w:id="1" w:name="Mark"/><w:bookmarkEnd w:id="1"/></w:p>"#;
    let ref_field = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGEREF "ma</w:instrText></w:r><w:r><w:instrText>RK" \h</w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let simple_ref = r#"<w:p><w:fldSimple w:instr="HYPERLINK &quot;https://example.test&quot; \L &quot;MARK&quot;"/></w:p>"#;
    let anchor = r#"<w:p><w:hyperlink w:anchor="mArK"/></w:p>"#;
    for reference in [ref_field, simple_ref, anchor] {
        let mut doc = open(&format!("{target}{reference}"), &[]);
        assert_matches!(refusals(&mut doc, |d| d.remove_bookmark("mark")), Error::BookmarkReferenced { .. });
        let mut doc = open(&format!("<w:p/>{reference}"), &[]);
        assert_matches!(
            refusals(&mut doc, |d| d.add_bookmark("Mark", whole(0))),
            Error::NameReferencedByField { .. } | Error::BookmarkReferenced { .. }
        );
    }
    let mut doc = open(&format!("{target}{target}"), &[]);
    assert_matches!(
        refusals(&mut doc, |d| d.remove_bookmark("mark")),
        Error::DuplicateBookmarkName { .. }
    );
    let mut doc = open(r#"<w:p><w:bookmarkStart w:id="1" w:name="Mark"/></w:p>"#, &[]);
    assert_matches!(refusals(&mut doc, |d| d.remove_bookmark("mark")), Error::InvalidBookmark { .. });
    let mut doc = open("<w:p/><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>", &[]);
    assert_matches!(
        refusals(&mut doc, |d| d
            .add_bookmark("Mark", BookmarkRange::Paragraphs { first: p(0), last: p(1) })),
        Error::BookmarkSpansContainers
    );
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("_Mark", whole(0))),
        Error::InvalidValue { .. }
    );
    let mut doc = open(r#"<w:p><w:permEnd w:id="2147483647"/></w:p>"#, &[]);
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("Mark", whole(0))),
        Error::AnnotationIdsExhausted
    );
}

#[test]
fn bookmark_run_and_container_refusals() {
    let body = r#"<w:p><w:r><w:rPr><w:rPrChange w:id="2"/></w:rPr><w:t>prefix target suffix</w:t></w:r></w:p>"#;
    let mut doc = open(body, &[]);
    let m = doc.find("target", &ReplaceOptions::default()).unwrap().remove(0);
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("Mark", BookmarkRange::Match(&m))),
        Error::TrackedPropertyChange { .. }
    );
    let mut doc = open(r#"<w:p><w:r><w:t>prefix&#13;target</w:t></w:r></w:p>"#, &[]);
    let m = doc.find("target", &ReplaceOptions::default()).unwrap().remove(0);
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("Mark", BookmarkRange::Match(&m))),
        Error::RunNotTextOnly { .. }
    );
    let mut doc = open(
        r#"<w:p><w:hyperlink w:anchor="other"><w:r><w:t>target</w:t></w:r></w:hyperlink></w:p>"#,
        &[],
    );
    let m = doc.find("target", &ReplaceOptions::default()).unwrap().remove(0);
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("Mark", BookmarkRange::Match(&m))),
        Error::UnsupportedContext { .. }
    );
}

#[test]
fn list_creation_and_style_suppression() {
    let body =
        r#"<w:p><w:pPr><w:pStyle w:val="Child"/><w:keepNext/></w:pPr><w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>two</w:t></w:r></w:p>"#;
    let styles = story_xml(
        "styles",
        r#"<w:style w:styleId="Parent"><w:pPr><w:numPr><w:numId w:val="9"/></w:numPr></w:pPr></w:style><w:style w:styleId="Child"><w:basedOn w:val="Parent"/></w:style>"#,
    );
    let mut doc = open(body, &[("styles", "styles.xml", &styles)]);
    let before = doc.to_bytes().unwrap();
    let id = doc.create_list(ListTemplate::Bullet).unwrap();
    assert_eq!(id, 10, "skip the dangling id in a style");
    assert_eq!(xml(&doc, MAIN), document_xml(body));
    let pkg = doc.package();
    let rels = pkg.relationships(MAIN).unwrap();
    let numbering = rels.iter().find(|r| r.rel_type.ends_with("/numbering")).unwrap();
    let target = rels.resolve(numbering).unwrap();
    assert_eq!(target, "word/numbering.xml");
    assert_eq!(
        pkg.content_type(&target),
        Some("application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml")
    );
    let word_xml = xml(&doc, &target);
    let parsed = roxmltree::Document::parse(&word_xml).unwrap();
    assert_eq!(parsed.descendants().filter(|e| e.has_tag_name((W_NS, "lvl"))).count(), 9);
    assert!(word_xml.contains(r#"<w:numFmt w:val="bullet"/>"#));
    unchanged_parts(&doc, &before, &["[Content_Types].xml", "word/_rels/document.xml.rels"]);
    doc.apply_list(p(0), id, 3).unwrap();
    doc.apply_list(p(1), id, 5).unwrap();
    assert_eq!(doc.paragraph(1).unwrap().text(), "two");
    assert_eq!(doc.restart_list(p(1), 3).unwrap(), 11);
    let numbering_after_restart = xml(&doc, &target);
    assert!(xml(&doc, MAIN).contains(r#"<w:keepNext/><w:numPr><w:ilvl w:val="3"/><w:numId w:val="10"/></w:numPr>"#));
    doc.remove_from_list(p(0)).unwrap();
    assert!(xml(&doc, MAIN).contains(r#"<w:keepNext/><w:numPr><w:numId w:val="0"/></w:numPr>"#));
    doc.remove_from_list(p(1)).unwrap();
    assert_eq!(xml(&doc, MAIN).matches("<w:numPr>").count(), 1);
    assert_eq!(xml(&doc, &target), numbering_after_restart);
    assert_matches!(refusals(&mut doc, |d| d.apply_list(p(0), id, 9)), Error::InvalidValue { .. });
    assert_matches!(refusals(&mut doc, |d| d.apply_list(p(0), 99, 1)), Error::UnknownNumId { .. });
    assert_matches!(refusals(&mut doc, |d| d.restart_list(p(0), 1)), Error::InvalidNumbering);
}

#[test]
fn list_slots_and_restart_copy() {
    let old = r#"<w:num w:numId='3'><w:abstractNumId w:val='7'/><w:lvlOverride w:ilvl='0'><w:startOverride w:val='4'/><w:lvl w:ilvl='0'><w:numFmt w:val='upperRoman'/></w:lvl></w:lvlOverride><w:lvlOverride w:ilvl='1'><w:startOverride w:val='17'/></w:lvlOverride></w:num>"#;
    let cleanup = r#"<w:numIdMacAtCleanup w:val='21'/>"#;
    let numbering = story_xml("numbering", &format!("{old}{cleanup}"));
    let item = r#"<w:p><w:pPr><w:numPr><w:ilvl w:val='0'/><w:numId w:val='3'/></w:numPr></w:pPr></w:p>"#;
    let revision = item.replace("</w:pPr>", r#"<w:pPrChange w:id="1"><w:pPr/></w:pPrChange></w:pPr>"#);
    let mut doc = open(&format!("{item}{item}{revision}"), &[("numbering", "n.xml", &numbering)]);
    assert_matches!(refusals(&mut doc, |d| d.restart_list(p(1), 7)), Error::TrackedPropertyChange { .. });
    assert_matches!(
        refusals(&mut doc, |d| d.apply_list(p(2), 3, 0)),
        Error::TrackedPropertyChange { .. }
    );
    assert_matches!(
        refusals(&mut doc, |d| d.remove_from_list(p(2))),
        Error::TrackedPropertyChange { .. }
    );
    let mut doc = open(&format!("{item}{item}{item}"), &[("numbering", "n.xml", &numbering)]);
    assert_eq!(doc.create_list(ListTemplate::Decimal).unwrap(), 22);
    let output = xml(&doc, "word/n.xml");
    assert!(output.find(r#"<w:abstractNum w:abstractNumId="8">"#).unwrap() < output.find(old).unwrap());
    assert!(output.find(r#"<w:num w:numId="22">"#).unwrap() < output.find(cleanup).unwrap());
    let old_abstract = output.split("</w:abstractNum>").next().unwrap().to_owned();
    assert_eq!(doc.restart_list(p(1), 7).unwrap(), 23);
    let output = xml(&doc, "word/n.xml");
    assert!(output.contains(&old_abstract));
    assert!(output.contains(old));
    assert!(output.contains(cleanup));
    assert!(output.contains(r#"<w:num w:numId="23"><w:abstractNumId w:val="7"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="7"/><w:lvl w:ilvl="0"><w:numFmt w:val="upperRoman"/></w:lvl></w:lvlOverride><w:lvlOverride w:ilvl="1"><w:startOverride w:val="17"/></w:lvlOverride></w:num>"#), "{output}");
    let output = xml(&doc, MAIN);
    assert!(output.contains(item));
    assert_eq!(output.matches(r#"<w:numId w:val="23"/>"#).count(), 2, "{output}");
}

#[test]
fn restart_list_refuses_duplicate_level_overrides() {
    let body = r#"<w:p><w:pPr><w:numPr><w:numId w:val="3"/></w:numPr></w:pPr></w:p>"#;
    for (level, alias) in [("0", "00"), ("1", "01")] {
        let numbering = story_xml(
            "numbering",
            &format!(r#"<w:num w:numId="3"><w:abstractNumId w:val="7"/><w:lvlOverride w:ilvl="{level}"><w:startOverride w:val="4"/></w:lvlOverride><w:lvlOverride w:ilvl="{alias}"><w:startOverride w:val="9"/></w:lvlOverride></w:num>"#),
        );
        let mut doc = open(body, &[("numbering", "n.xml", &numbering)]);
        assert_matches!(refusals(&mut doc, |d| d.restart_list(p(0), 3)), Error::InvalidNumbering);
    }
}

#[test]
fn numbering_refuses_exhausted_and_ambiguous_inputs() {
    let body = r#"<w:p><w:pPr><w:numPr><w:numId w:val="2147483647"/></w:numPr></w:pPr></w:p>"#;
    let mut doc = open(body, &[]);
    assert_matches!(
        refusals(&mut doc, |d| d.create_list(ListTemplate::Decimal)),
        Error::NumberingIdsExhausted
    );
    let numbering = story_xml("numbering", r#"<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#);
    let mut doc = open(
        "<w:p/>",
        &[("numbering", "n.xml", &numbering), ("numbering", "other.xml", &numbering)],
    );
    assert_matches!(
        refusals(&mut doc, |d| d.create_list(ListTemplate::Decimal)),
        Error::InvalidNumbering
    );
    let body = r#"<w:p><w:pPr><w:numPr><w:numId w:val="1"/><w:numId w:val="2"/></w:numPr></w:pPr></w:p>"#;
    let mut doc = open(body, &[("numbering", "n.xml", &numbering)]);
    assert_matches!(refusals(&mut doc, |d| d.apply_list(p(0), 1, 0)), Error::InvalidNumbering);
    assert_matches!(refusals(&mut doc, |d| d.remove_from_list(p(0))), Error::InvalidNumbering);
}

#[test]
fn style_ids_references_and_locality() {
    let old = r#"<w:latentStyles><w:lsdException w:name='Heading 3'/></w:latentStyles><w:style w:styleId='Base'><w:name w:val='Base'/></w:style><w:style w:type='character' w:styleId='Emphasis'><w:name w:val='Emphasis'/></w:style>"#;
    let styles = story_xml("styles", old);
    let numbering = story_xml(
        "numbering",
        r#"<w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:pStyle w:val="a1"/></w:lvl></w:abstractNum>"#,
    );
    let body = r#"<w:p><w:pPr><w:pStyle w:val='A'/></w:pPr></w:p>"#;
    let mut doc = open(body, &[("styles", "styles.xml", &styles), ("numbering", "n.xml", &numbering)]);
    let before = doc.to_bytes().unwrap();
    let mut spec = style("日本語");
    spec.based_on = Some("Base");
    spec.next = Some("Base");
    spec.run.bold = Prop::Set(true);
    spec.run.highlight = Prop::Set(Highlight::Yellow);
    spec.paragraph.alignment = Prop::Set(Alignment::Center);
    assert_eq!(doc.add_style(&spec).unwrap(), "a0");
    let written = xml(&doc, "word/styles.xml");
    assert!(written.contains(old));
    assert!(written.contains(r#"<w:style w:styleId="a0" w:type="paragraph" w:customStyle="1"><w:name w:val="日本語"/><w:basedOn w:val="Base"/><w:next w:val="Base"/><w:qFormat/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:b/><w:highlight w:val="yellow"/></w:rPr></w:style>"#), "{written}");
    unchanged_parts(&doc, &before, &["word/styles.xml"]);
    assert_eq!(doc.add_style(&style("別名")).unwrap(), "a2");
    assert_matches!(refusals(&mut doc, |d| d.add_style(&spec)), Error::DuplicateStyleName { .. });
    assert_matches!(
        refusals(&mut doc, |d| d.add_style(&style("heading 3"))),
        Error::BuiltInStyleName { .. }
    );
    assert_matches!(
        refusals(&mut doc, |d| d.add_style(&StyleSpec {
            id: Some("a"),
            ..style("New")
        })),
        Error::StyleIdInUse { .. }
    );
    assert_matches!(
        refusals(&mut doc, |d| d.add_style(&StyleSpec {
            based_on: Some("Emphasis"),
            ..style("New")
        })),
        Error::StyleTypeMismatch { .. }
    );
    assert_matches!(
        refusals(&mut doc, |d| d.add_style(&StyleSpec {
            next: Some("missing"),
            ..style("New")
        })),
        Error::UnknownStyle { .. }
    );
    assert_eq!(
        doc.add_style(&StyleSpec {
            kind: StyleKind::Character,
            based_on: Some("Emphasis"),
            ..style("2号")
        })
        .unwrap(),
        "2"
    );
    let mut doc = open("<w:p/>", &[]);
    assert_matches!(refusals(&mut doc, |d| d.add_style(&style("Missing"))), Error::NoStylesPart);
}

#[test]
fn phase2_operation_gates() {
    let styles = story_xml("styles", "");
    let mut doc = open(
        r#"<w:p/><w:p><w:fldSimple w:instr="SEQ figure"/></w:p>"#,
        &[("styles", "styles.xml", &styles)],
    );
    doc.add_bookmark("First", whole(0)).unwrap();
    doc.add_style(&style("Example")).unwrap();
    assert_matches!(
        refusals(&mut doc, |d| d.create_list(ListTemplate::Decimal)),
        Error::StaleFieldRisk { .. }
    );
    assert_matches!(
        refusals(&mut doc, |d| d.add_abstract_numbering(&[level(0, NumberFormat::Decimal, "%1")])),
        Error::StaleFieldRisk { .. }
    );
    assert_matches!(refusals(&mut doc, |d| d.add_numbering_instance(0, &[])), Error::StaleFieldRisk { .. });
    assert_matches!(refusals(&mut doc, |d| d.apply_list(p(0), 1, 0)), Error::StaleFieldRisk { .. });
    assert_matches!(refusals(&mut doc, |d| d.restart_list(p(0), 1)), Error::StaleFieldRisk { .. });
    assert_matches!(refusals(&mut doc, |d| d.remove_from_list(p(0))), Error::StaleFieldRisk { .. });
    assert_matches!(refusals(&mut doc, |d| d.remove_bookmark("First")), Error::StaleFieldRisk { .. });
    let mut doc = open(
        r#"<w:p/><w:p><w:fldSimple w:instr="TOC"/></w:p>"#,
        &[("styles", "styles.xml", &styles)],
    );
    doc.add_style(&style("Example")).unwrap();
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("First", whole(0))),
        Error::StaleFieldRisk { .. }
    );
}

#[test]
fn numbering_name_fallback_and_opc_delta() {
    const TYPES: &str = "[Content_Types].xml";
    const RELS: &str = "word/_rels/document.xml.rels";
    let header = story_xml("hdr", "<w:p/>");
    let mut doc = open("<w:p/>", &[("header", "numbering.xml", &header)]);
    let before = doc.to_bytes().unwrap();
    let num = doc.create_list(ListTemplate::Decimal).unwrap();
    assert_eq!(num, 1);
    let after = doc.to_bytes().unwrap();
    let names = part_names(&after);
    assert_eq!(names.len(), names.iter().collect::<std::collections::BTreeSet<_>>().len());
    let new = "word/numbering1.xml";
    assert_eq!(entries(&after).last().unwrap().0, new);
    unchanged_parts(&doc, &before, &[TYPES, RELS]);

    // Independent checks for the two new OPC registry entries. Removing
    // either new element from the output restores the old part's bytes.
    for (part_name, tag, attribute, value) in [
        (TYPES, "Override", "PartName", "/word/numbering1.xml"),
        (RELS, "Relationship", "Target", "numbering1.xml"),
    ] {
        let output = xml(&doc, part_name);
        let tree = roxmltree::Document::parse(&output).unwrap();
        let mut added = tree
            .root_element()
            .children()
            .filter(|n| n.has_tag_name(tag) && n.attribute(attribute) == Some(value));
        let entry = added.next().unwrap();
        assert!(added.next().is_none());
        if part_name == TYPES {
            assert_eq!(
                entry.attribute("ContentType"),
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml")
            );
        } else {
            let id = entry.attribute("Id").unwrap();
            assert!(
                !tree
                    .root_element()
                    .children()
                    .any(|n| n != entry && n.attribute("Id").is_some_and(|other| other.eq_ignore_ascii_case(id)))
            );
            assert!(entry.attribute("Type").unwrap().ends_with("/numbering"));
        }
        let mut restored = output.clone();
        restored.replace_range(entry.range(), "");
        assert_eq!(restored.as_bytes(), part(&before, part_name));
    }
}

#[test]
fn bookmark_split_preserves_run_children_in_order() {
    let children = r#"<w:t>a</w:t><w:noBreakHyphen/><w:softHyphen /><w:cr/><w:lastRenderedPageBreak /><w:t>b</w:t><w:tab/><w:br /><w:t>c</w:t>"#;
    let mut doc = open(&format!("<w:p><w:r>{children}</w:r></w:p>"), &[]);
    let needle = "\u{2011}\u{AD}\nb\t\nc";
    let m = doc.find(needle, &ReplaceOptions::default()).unwrap().remove(0);
    doc.add_bookmark("Keep", BookmarkRange::Match(&m)).unwrap();
    let output = xml(&doc, MAIN);
    let parsed = roxmltree::Document::parse(&output).unwrap();
    let runs: Vec<_> = parsed.descendants().filter(|n| n.has_tag_name((W_NS, "r"))).collect();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].children().filter(roxmltree::Node::is_element).count(), 1);
    let joined: String = runs.iter().flat_map(|r| r.children().filter(roxmltree::Node::is_element))
        .map(|n| &output[n.range()]).collect();
    assert_eq!(joined, children);
    assert_eq!(doc.paragraph(0).unwrap().text(), format!("a{needle}"));
}

#[test]
fn bookmark_split_copies_run_xml_space() {
    for space in ["preserve", "default"] {
        let body = format!(r#"<w:p xml:space="preserve"><w:r xml:space="{space}"><w:t>ab</w:t><w:tab/><w:t>cd</w:t></w:r></w:p>"#);
        let mut doc = open(&body, &[]);
        let m = doc.find("cd", &ReplaceOptions::default()).unwrap().remove(0);
        doc.add_bookmark("Mark", BookmarkRange::Match(&m)).unwrap();
        let output = xml(&doc, MAIN);
        assert!(output.contains(&format!(r#"<w:r xml:space="{space}"><w:t>ab</w:t><w:tab/></w:r>"#)));
        assert!(output.contains(&format!(r#"<w:r xml:space="{space}"><w:t>cd</w:t></w:r>"#)));
    }
}

#[test]
fn bookmark_range_checks_fields_and_hyperlink_endpoints() {
    let field = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    let hyperlink = r#"<w:hyperlink w:anchor="other"><w:r><w:t>middle</w:t></w:r></w:hyperlink>"#;
    let properties = r#"<w:pPr><w:pPrChange w:id="2"><w:pPr/></w:pPrChange></w:pPr>"#;
    let body = format!("<w:p>{properties}<w:r><w:t>before</w:t></w:r>{field}<w:r><w:t>left</w:t></w:r>{hyperlink}<w:r><w:t>right</w:t></w:r></w:p>");
    let mut doc = open(&body, &[]);
    for needle in ["before1left", "1"] {
        let m = doc.find(needle, &ReplaceOptions::default()).unwrap().remove(0);
        assert_matches!(refusals(&mut doc, |d| d.add_bookmark("Mark", BookmarkRange::Match(&m))), Error::InsideField);
    }
    assert_matches!(refusals(&mut doc, |d| d.add_bookmark("Mark", whole(0))), Error::InsideField);
    for needle in ["leftmid", "dleright"] {
        let m = doc.find(needle, &ReplaceOptions::default()).unwrap().remove(0);
        assert_matches!(refusals(&mut doc, |d| d.add_bookmark("Mark", BookmarkRange::Match(&m))), Error::UnsupportedContext { .. });
    }
    let m = doc.find("leftmiddleright", &ReplaceOptions::default()).unwrap().remove(0);
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("Mark", BookmarkRange::Match(&m))),
        Error::InsideRevision { .. }
    );
    let mut doc = open(&body.replace(properties, ""), &[]);
    let m = doc.find("leftmiddleright", &ReplaceOptions::default()).unwrap().remove(0);
    let id = doc.add_bookmark("Mark", BookmarkRange::Match(&m)).unwrap();
    let output = xml(&doc, MAIN);
    assert!(output.contains(field));
    assert!(output.contains(&format!(r#"<w:bookmarkStart w:id="{id}" w:name="Mark"/><w:r><w:t>left</w:t></w:r>{hyperlink}<w:r><w:t>right</w:t></w:r><w:bookmarkEnd w:id="{id}"/>"#)));
}

#[test]
fn bookmark_split_refuses_to_move_a_child_out_of_its_namespace_scope() {
    let body = format!(r#"<w:p><w:r xmlns:alias="{W_NS}"><w:t>before</w:t><alias:t>target</alias:t></w:r></w:p>"#);
    let mut doc = open(&body, &[]);
    let m = doc.find("target", &ReplaceOptions::default()).unwrap().remove(0);
    assert_matches!(
        refusals(&mut doc, |d| d.add_bookmark("Mark", BookmarkRange::Match(&m))),
        Error::Core(ooxml_core::Error::NotMovable { .. })
    );
}

#[test]
fn glossary_only_contributes_to_annotation_high_water() {
    let gloss = story_xml("glossaryDocument", r#"<w:docParts><w:docPart><w:docPartBody><w:p><w:bookmarkStart w:id="41" w:name="Mark"/><w:hyperlink w:anchor="Mark"/><w:bookmarkEnd w:id="41"/></w:p></w:docPartBody></w:docPart></w:docParts>"#);
    let mut doc = open("<w:p/>", &[("glossaryDocument", "glossary/document.xml", &gloss)]);
    let before = doc.to_bytes().unwrap();
    assert_matches!(refusals(&mut doc, |d| d.remove_bookmark("Mark")), Error::UnknownBookmark { .. });
    assert_eq!(doc.add_bookmark("Mark", whole(0)).unwrap(), 42);
    doc.remove_bookmark("Mark").unwrap();
    unchanged_parts(&doc, &before, &[MAIN]);
    assert!(!xml(&doc, MAIN).contains("bookmark"));
}

#[test]
fn settings_references_reserve_style_ids() {
    let settings = story_xml("settings", r#"<w:clickAndTypeStyle w:val="ClickStyle"/><w:defaultTableStyle w:val="TableStyle"/>"#);
    let styles = story_xml("styles", "");
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles), ("settings", "settings.xml", &settings)]);
    for id in ["clickstyle", "TABLESTYLE"] {
        let mut spec = style("Custom");
        spec.id = Some(id);
        assert_matches!(refusals(&mut doc, |d| d.add_style(&spec)), Error::StyleIdInUse { .. });
    }
    let before = doc.to_bytes().unwrap();
    assert_eq!(doc.add_style(&style("Click Style")).unwrap(), "ClickStyle0");
    assert_eq!(doc.add_style(&style("Table Style")).unwrap(), "TableStyle0");
    unchanged_parts(&doc, &before, &["word/styles.xml"]);
}

#[derive(Default, Debug, PartialEq, Eq)]
struct FixtureRegistry {
    definitions: std::collections::BTreeMap<(&'static str, String), usize>,
    occupied: std::collections::BTreeSet<(&'static str, String)>,
}

impl FixtureRegistry {
    fn read(bytes: &[u8]) -> Self {
        let mut registry = Self::default();
        for name in part_names(bytes).iter().filter(|n| n.starts_with("word/") && n.ends_with(".xml")) {
            let content = part(bytes, name);
            let Ok(content) = std::str::from_utf8(&content) else { continue };
            // The independent parser has DTD support disabled.
            let Ok(xml) = roxmltree::Document::parse(content) else { continue };
            for node in xml.descendants().filter(|n| n.tag_name().namespace() == Some(W_NS)) {
                let (kind, attr, definition) = match node.tag_name().name() {
                    "num" => ("num", "numId", true),
                    "numId" | "numIdMacAtCleanup" => ("num", "val", false),
                    "abstractNum" => ("abstract", "abstractNumId", true),
                    "abstractNumId" => ("abstract", "val", false),
                    "nsid" if node.parent().is_some_and(|p| p.has_tag_name((W_NS, "abstractNum"))) => ("nsid", "val", true),
                    "style" => ("style", "styleId", true),
                    "pStyle" | "rStyle" | "tblStyle" | "basedOn" | "next" | "link" | "styleLink"
                    | "numStyleLink" | "clickAndTypeStyle" | "defaultTableStyle" => ("style", "val", false),
                    "bookmarkStart" => ("annotation", "id", true),
                    "bookmarkEnd" | "commentRangeStart" | "commentRangeEnd" | "commentReference" | "comment"
                    | "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange" | "pPrChange" | "sectPrChange"
                    | "tblPrChange" | "trPrChange" | "tcPrChange" | "tblGridChange" | "numberingChange"
                    | "cellIns" | "cellDel" | "cellMerge" | "moveFromRangeStart" | "moveFromRangeEnd"
                    | "moveToRangeStart" | "moveToRangeEnd" | "customXmlInsRangeStart" | "customXmlInsRangeEnd"
                    | "customXmlDelRangeStart" | "customXmlDelRangeEnd" | "customXmlMoveFromRangeStart"
                    | "customXmlMoveFromRangeEnd" | "customXmlMoveToRangeStart" | "customXmlMoveToRangeEnd"
                    | "permStart" | "permEnd" => ("annotation", "id", false),
                    _ => continue,
                };
                let Some(value) = node.attribute((W_NS, attr)) else { continue };
                let value = match kind {
                    "style" => value.to_lowercase(),
                    "nsid" => match u32::from_str_radix(value.trim(), 16) {
                        Ok(value) => value.to_string(),
                        Err(_) => continue,
                    },
                    _ => match value.trim().parse::<u64>() {
                        Ok(value) => value.to_string(),
                        Err(_) => continue,
                    },
                };
                let key = (kind, value);
                if definition {
                    *registry.definitions.entry(key.clone()).or_default() += 1;
                }
                registry.occupied.insert(key);
            }
        }
        registry
    }

    fn check_additions(&self, after: &Self, mut kinds: Vec<&str>, context: &str) {
        let mut added = Vec::new();
        for (key, count) in &after.definitions {
            if !self.definitions.contains_key(key) {
                assert!(!self.occupied.contains(key), "{context}: allocated a referenced id: {key:?}");
                assert_eq!(*count, 1, "{context}: duplicate new id: {key:?}");
                added.push(key.0);
            }
        }
        for (key, count) in &self.definitions {
            assert_eq!(after.definitions.get(key), Some(count), "{context}: {key:?}");
        }
        added.sort_unstable();
        kinds.sort_unstable();
        assert_eq!(added, kinds, "{context}: allocated id kinds");
    }
}

fn fixture_edit<T>(
    doc: &mut Document,
    allowed_parts: &[&str],
    edit: impl FnOnce(&mut Document) -> Result<T, Error>,
) -> Option<T> {
    let before = doc.to_bytes().unwrap();
    let result = edit(doc);
    let after = doc.to_bytes().unwrap();
    match result {
        Ok(value) => {
            unchanged_parts(doc, &before, allowed_parts);
            let old = part_names(&before);
            let new = part_names(&after);
            assert!(old.iter().all(|p| new.contains(p)));
            assert!(new.iter().all(|p| old.contains(p) || allowed_parts.contains(&p.as_str())));
            Some(value)
        }
        Err(err) => {
            assert_eq!(before, after, "{err}: fixture refusal changed ZIP bytes");
            None
        }
    }
}

fn related_part(doc: &Document, relationship: &str) -> Option<String> {
    let rels = doc.package().relationships(doc.main_part_name()).unwrap();
    let rel_type = format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{relationship}");
    rels.by_type(&rel_type).find_map(|r| rels.resolve(r))
}

#[test]
fn fixture_sweep() {
    let mut successes = [0; 7];
    let story_texts = |doc: &Document| {
        doc.stories().map(|s| s.paragraphs().map(|p| p.text()).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    for stem in writable() {
        let mut doc = Document::from_bytes(fixture(stem)).unwrap();
        let texts = story_texts(&doc);
        let main = doc.main_part_name().to_owned();
        let registry = |doc: &Document| FixtureRegistry::read(&doc.to_bytes().unwrap());
        let initial = registry(&doc);
        let existing_numbering = related_part(&doc, "numbering");
        let mut allowed: Vec<&str> = existing_numbering.iter().map(String::as_str).collect();
        let added_numbering;
        let relationships;
        if existing_numbering.is_none() {
            let (dir, file) = main.rsplit_once('/').unwrap();
            added_numbering = format!("{dir}/numbering.xml");
            relationships = format!("{dir}/_rels/{file}.rels");
            allowed.extend([added_numbering.as_str(), relationships.as_str(), "[Content_Types].xml"]);
        }
        if let Some(num) = fixture_edit(&mut doc, &allowed, |d| d.create_list(ListTemplate::Decimal)) {
            successes[0] += 1;
            let created = registry(&doc);
            initial.check_additions(&created, vec!["num", "abstract", "nsid"], stem);
            let numbering = related_part(&doc, "numbering").unwrap();
            for i in 0..texts[0].len() {
                if fixture_edit(&mut doc, &[&main], |d| d.apply_list(p(i), num, 0)).is_none() {
                    continue;
                }
                successes[1] += 1;
                created.check_additions(&registry(&doc), vec![], stem);
                let before = registry(&doc);
                if fixture_edit(&mut doc, &[&main, &numbering], |d| d.restart_list(p(i), 3)).is_some() {
                    successes[2] += 1;
                    before.check_additions(&registry(&doc), vec!["num"], stem);
                }
                let before = registry(&doc);
                if fixture_edit(&mut doc, &[&main], |d| d.remove_from_list(p(i))).is_some() {
                    successes[3] += 1;
                    before.check_additions(&registry(&doc), vec![], stem);
                }
                break;
            }
        }
        let before = registry(&doc);
        for i in 0..texts[0].len() {
            if fixture_edit(&mut doc, &[&main], |d| d.add_bookmark("RegistrySweepBookmark", whole(i))).is_some() {
                successes[4] += 1;
                before.check_additions(&registry(&doc), vec!["annotation"], stem);
                if fixture_edit(&mut doc, &[&main], |d| d.remove_bookmark("RegistrySweepBookmark")).is_some() {
                    successes[5] += 1;
                    before.check_additions(&registry(&doc), vec![], stem);
                }
                break;
            }
        }
        let before = registry(&doc);
        let styles_part = related_part(&doc, "styles");
        let allowed: Vec<_> = styles_part.as_deref().into_iter().collect();
        if fixture_edit(&mut doc, &allowed, |d| d.add_style(&style("Registry Sweep Style"))).is_some() {
            successes[6] += 1;
            before.check_additions(&registry(&doc), vec!["style"], stem);
        }
        let reopened = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
        assert_eq!(story_texts(&reopened), texts, "{stem}");
    }
    assert!(successes.iter().all(|&count| count > 0), "{successes:?}");
}

/// Fixed-seed LCG, using high bits for bounded choices. Random IDs returned
/// by the document do not participate in drawing the next operation.
fn registry_choice(state: &mut u64, upper: usize) -> usize {
    *state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    (*state >> 32) as usize % upper
}

#[test]
fn t_reg_random_operations_on_every_writable_fixture() {
    const SEED: u64 = 0x0011_7e69_5295_6be7;
    const STEPS: usize = 100;
    const OPERATIONS: [&str; 6] = [
        "create list",
        "apply list",
        "restart list",
        "remove from list",
        "add bookmark",
        "add style",
    ];

    let expected: Vec<_> = writable().collect();
    let mut checked = Vec::new();
    let mut successes = [0; OPERATIONS.len()];
    for (index, &stem) in ALL.iter().enumerate() {
        let input = fixture(stem);
        let mut doc = match Document::from_bytes(input) {
            Ok(doc) => doc,
            Err(error) => {
                assert!(UNOPENABLE.contains(&stem), "{stem}: {error}");
                continue;
            }
        };
        assert!(!UNOPENABLE.contains(&stem), "{stem}: unexpectedly opened");
        let gate = doc.write_gate();
        assert_eq!(gate.is_ok(), expected.contains(&stem), "{stem}: {gate:?}");
        if gate.is_err() {
            continue;
        }
        checked.push(stem);

        let paragraphs = doc.story_at(StoryIndex::MAIN).unwrap().paragraphs().count();
        let seed = SEED ^ (index as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut state = seed;
        let mut lists = Vec::new();
        let mut before = doc.to_bytes().unwrap();
        let mut registry = FixtureRegistry::read(&before);
        for step in 0..STEPS {
            let operation = registry_choice(&mut state, OPERATIONS.len());
            let para = registry_choice(&mut state, paragraphs.max(1));
            let list = registry_choice(&mut state, lists.len().max(1));
            let id = lists.get(list).copied().unwrap_or(0);
            let level = registry_choice(&mut state, 10) as u8;
            let name = format!("TregRandom{step}");
            let context = format!("{stem}, seed {seed:#x}, step {step}, {} (paragraph {para}, list {id}, level {level})", OPERATIONS[operation]);

            let (result, additions) = match operation {
                0 => (
                    doc.create_list(if level.is_multiple_of(2) { ListTemplate::Decimal } else { ListTemplate::Bullet })
                        .map(|id| lists.push(id)),
                    vec!["num", "abstract", "nsid"],
                ),
                1 => (doc.apply_list(p(para), id, level), vec![]),
                2 => (doc.restart_list(p(para), u32::from(level) + 1).map(|id| lists.push(id)), vec!["num"]),
                3 => (doc.remove_from_list(p(para)), vec![]),
                4 => (doc.add_bookmark(&name, whole(para)).map(drop), vec!["annotation"]),
                5 => (doc.add_style(&style(&name)).map(drop), vec!["style"]),
                _ => unreachable!(),
            };
            let after = doc.to_bytes().unwrap_or_else(|error| panic!("{context}: {error}"));
            match result {
                Ok(()) => {
                    successes[operation] += usize::from(after != before);
                    let actual = FixtureRegistry::read(&after);
                    registry.check_additions(&actual, additions, &context);
                    before = after;
                    registry = actual;
                }
                Err(error) => assert_eq!(after, before, "{context}: {error}: refusal changed ZIP bytes"),
            }
        }
        Document::from_bytes(before).unwrap_or_else(|error| panic!("{stem}, seed {seed:#x}: cannot reopen: {error}"));
    }
    assert_eq!(checked, expected);
    for (operation, count) in OPERATIONS.into_iter().zip(successes) {
        assert!(count > 0, "no {operation} changed the output for base seed {SEED:#x}");
    }
}

#[test]
fn numbering_restart_round_trips_through_docx_rs() {
    use docx_rs::{DocumentChild, IndentLevel, LevelOverride, LevelText, Numbering, NumberingId, NumberingProperty, Start};

    let mut doc = open(
        "<w:p><w:r><w:t>First</w:t></w:r></w:p><w:p><w:r><w:t>Restart</w:t></w:r></w:p><w:p><w:r><w:t>Continue</w:t></w:r></w:p>",
        &[],
    );
    let original = doc.create_list(ListTemplate::Bullet).unwrap();
    doc.apply_list(p(0), original, 2).unwrap();
    doc.apply_list(p(1), original, 5).unwrap();
    doc.apply_list(p(2), original, 5).unwrap();
    let restarted = doc.restart_list(p(1), 7).unwrap();

    let reopened = docx_rs::read_docx(&doc.to_bytes().unwrap()).expect("docx-rs reads the numbered document");
    let [abstract_numbering] = reopened.numberings.abstract_nums.as_slice() else {
        panic!("expected one abstract numbering: {:?}", reopened.numberings.abstract_nums);
    };
    assert_eq!(abstract_numbering.id, 0);
    assert_eq!(abstract_numbering.levels.len(), 9);
    for (index, level) in abstract_numbering.levels.iter().enumerate() {
        assert_eq!(level.level, index);
        assert_eq!(level.start, Start::new(1));
        assert_eq!(level.format.val, "bullet");
        assert_eq!(level.text, LevelText::new(["•", "○", "▪"][index % 3]));
    }

    let original = usize::try_from(original).unwrap();
    let restarted = usize::try_from(restarted).unwrap();
    assert_ne!(original, restarted);
    assert_eq!(
        reopened.numberings.numberings,
        [
            Numbering::new(original, abstract_numbering.id),
            Numbering::new(restarted, abstract_numbering.id).add_override(LevelOverride::new(5).start(7)),
        ],
    );
    let numbering: Vec<_> = reopened.document.children.iter().filter_map(|child| match child {
        DocumentChild::Paragraph(paragraph) => Some(paragraph.property.numbering_property.as_ref()),
        _ => None,
    }).collect();
    let expected = [
        NumberingProperty::new().add_num(NumberingId::new(original), IndentLevel::new(2)),
        NumberingProperty::new().add_num(NumberingId::new(restarted), IndentLevel::new(5)),
        NumberingProperty::new().add_num(NumberingId::new(restarted), IndentLevel::new(5)),
    ];
    assert_eq!(numbering, expected.iter().map(Some).collect::<Vec<_>>());
}

const GLOSSARY_FOOTNOTES: &str = "word/glossary/footnotes.xml";
const GLOSSARY_RELS: &str = "word/glossary/_rels/document.xml.rels";

fn glossary_bookmark_fixture(glossary_name: &str, main_owns: bool, glossary_owns: bool) -> Vec<u8> {
    use std::io::{Cursor, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

    const FOOTNOTE_REL: &str = r#"<Relationship Id="rIdX1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="glossary/footnotes.xml"/>"#;
    const DOCUMENT_RELS: &str = "word/_rels/document.xml.rels";
    const TYPES: &str = "[Content_Types].xml";
    let note_ref = r#"<w:r><w:footnoteReference w:id="1"/></w:r>"#;
    let main_note = if main_owns { note_ref } else { "" };
    let glossary_note = if glossary_owns { note_ref } else { "" };
    let main = document_xml(&format!(
        r#"<w:p><w:bookmarkStart w:id="7" w:name="MainBookmark"/><w:r><w:t>Main</w:t></w:r><w:bookmarkEnd w:id="7"/>{main_note}</w:p>"#
    ));
    let glossary = story_xml("glossaryDocument", &format!(
        r#"<w:docParts><w:docPart><w:docPartPr><w:name w:val="Stored"/></w:docPartPr><w:docPartBody><w:p><w:r><w:t>Stored</w:t></w:r>{glossary_note}</w:p></w:docPartBody></w:docPart></w:docParts>"#
    ));
    let footnotes = story_xml("footnotes", &format!(
        r#"<w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:bookmarkStart w:id="7" w:name="{glossary_name}"/><w:r><w:t>Glossary footnote</w:t></w:r><w:bookmarkEnd w:id="7"/><w:bookmarkStart w:id="55" w:name="AllocationFence"/><w:bookmarkEnd w:id="55"/></w:p></w:footnote>"#
    ));
    let input = package(&main, &[
        ("glossaryDocument", "glossary/document.xml", &glossary),
        ("footnotes", "glossary/footnotes.xml", &footnotes),
    ]);
    let overrides = String::from_utf8(part(&input, TYPES)).unwrap().replace(
        "</Types>",
        concat!(
            r#"<Override PartName="/word/glossary/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml"/>"#,
            r#"<Override PartName="/word/glossary/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/>"#,
            "</Types>",
        ),
    );
    let input = with_part(&input, TYPES, overrides.as_bytes());
    let input = if main_owns {
        input
    } else {
        let rels = String::from_utf8(part(&input, DOCUMENT_RELS)).unwrap().replace(FOOTNOTE_REL, "");
        with_part(&input, DOCUMENT_RELS, rels.as_bytes())
    };

    let mut archive = ZipArchive::new(Cursor::new(input)).unwrap();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        zip.raw_copy_file(archive.by_index_raw(i).unwrap()).unwrap();
    }
    if glossary_owns {
        zip.start_file(GLOSSARY_RELS, SimpleFileOptions::default()).unwrap();
        zip.write_all(br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/></Relationships>"#).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn glossary_only_bookmarks_are_outside_main_bookmark_scope() {
    let input = glossary_bookmark_fixture("StoredBookmark", false, true);
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    assert_matches!(
        refusals(&mut doc, |doc| doc.remove_bookmark("StoredBookmark")),
        Error::UnknownBookmark { .. }
    );

    let input = glossary_bookmark_fixture("MainBookmark", false, true);
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    doc.remove_bookmark("MainBookmark").unwrap();
    assert!(!xml(&doc, MAIN).contains("MainBookmark"));
    assert_eq!(doc.add_bookmark("MainBookmark", whole(0)).unwrap(), 56);
    unchanged_parts(&doc, &input, &[MAIN]);
    let reopened = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
    assert_eq!(reopened.paragraph(0).unwrap().text(), "Main");
}

#[test]
fn shared_and_orphan_bookmarks_keep_their_previous_scope() {
    for (main_owns, glossary_owns) in [(true, true), (false, false)] {
        let input = glossary_bookmark_fixture("StoredBookmark", main_owns, glossary_owns);
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        doc.remove_bookmark("StoredBookmark").unwrap();
        let footnotes = xml(&doc, GLOSSARY_FOOTNOTES);
        assert!(!footnotes.contains("StoredBookmark"));
        assert!(footnotes.contains("AllocationFence"));
        unchanged_parts(&doc, &input, &[GLOSSARY_FOOTNOTES]);
    }
}

#[test]
fn glossary_only_references_do_not_protect_a_main_bookmark() {
    let input = glossary_bookmark_fixture("StoredBookmark", false, true);
    let glossary = String::from_utf8(part(&input, GLOSSARY_FOOTNOTES)).unwrap();
    for reference in [
        r#"<w:fldSimple w:instr=" REF MainBookmark "><w:r><w:t>stored field</w:t></w:r></w:fldSimple>"#,
        r#"<w:hyperlink w:anchor="MainBookmark"><w:r><w:t>stored link</w:t></w:r></w:hyperlink>"#,
    ] {
        let glossary = glossary.replace("</w:footnote>", &format!("<w:p>{reference}</w:p></w:footnote>"));
        let input = with_part(&input, GLOSSARY_FOOTNOTES, glossary.as_bytes());
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        doc.remove_bookmark("MainBookmark").unwrap();
        assert_eq!(doc.add_bookmark("MainBookmark", whole(0)).unwrap(), 56);
        unchanged_parts(&doc, &input, &[MAIN]);
    }
}

#[test]
fn numbering_reads_and_edits_an_opc_equivalent_target() {
    let rels_name = "word/_rels/document.xml.rels";
    let numbering_name = "word/numbering.xml";
    let mut doc = open("<w:p/><w:p/>", &[]);
    let id = doc.create_list(ListTemplate::Decimal).unwrap();
    doc.apply_list(p(0), id, 2).unwrap();
    let initial = doc.to_bytes().unwrap();
    let expected = doc.paragraph(0).unwrap().effective().unwrap();
    let indent = expected.properties.attribute("ind", "left").unwrap();
    assert_eq!(indent.value, "2160");
    assert_eq!(indent.provenance, ooxml_docx::Provenance::Numbering);
    let rels = String::from_utf8(part(&initial, rels_name)).unwrap();
    for spelling in ["Numbering.xml", "%4Eumbering.xml"] {
        let altered = rels.replace("numbering.xml", spelling);
        assert_ne!(altered, rels);
        let input = with_part(&initial, rels_name, altered.as_bytes());
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        assert_eq!(doc.paragraph(0).unwrap().effective().unwrap(), expected);
        assert_eq!(doc.to_bytes().unwrap(), input);
        doc.apply_list(p(1), id, 2).unwrap();
        assert_eq!(doc.paragraph(1).unwrap().effective().unwrap(), expected);
        let restarted = doc.restart_list(p(1), 7).unwrap();
        assert_eq!(restarted, id + 1);
        assert_eq!(doc.create_list(ListTemplate::Bullet).unwrap(), restarted + 1);
        let saved = doc.to_bytes().unwrap();
        let unchanged = |bytes: &[u8]| {
            entries(bytes)
                .into_iter()
                .filter(|(name, ..)| name != MAIN && name != numbering_name)
                .collect::<Vec<_>>()
        };
        assert_eq!(unchanged(&saved), unchanged(&input));
        let numbering = String::from_utf8(part(&saved, numbering_name)).unwrap();
        assert!(numbering.contains(r#"<w:startOverride w:val="7"/>"#), "{numbering}");
        let reloaded = Document::from_bytes(saved).unwrap();
        assert_eq!(reloaded.paragraph(0).unwrap().effective().unwrap(), expected);
        assert_eq!(reloaded.paragraph(1).unwrap().effective().unwrap(), expected);
    }
}

#[test]
fn external_or_dangling_numbering_targets_still_refuse() {
    let rels_name = "word/_rels/document.xml.rels";
    let mut doc = open("<w:p/>", &[]);
    let id = doc.create_list(ListTemplate::Decimal).unwrap();
    doc.apply_list(p(0), id, 2).unwrap();
    let initial = doc.to_bytes().unwrap();
    let rels = String::from_utf8(part(&initial, rels_name)).unwrap();
    for replacement in [
        r#"Target="missing.xml""#,
        r#"Target="https://example.invalid/numbering.xml" TargetMode="External""#,
    ] {
        let altered = rels.replace(r#"Target="numbering.xml""#, replacement);
        assert_ne!(altered, rels);
        let input = with_part(&initial, rels_name, altered.as_bytes());
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        assert!(doc.paragraph(0).unwrap().effective().unwrap().properties.attribute("ind", "left").is_none());
        assert_matches!(doc.apply_list(p(0), id, 2), Err(Error::InvalidNumbering));
        assert_matches!(doc.restart_list(p(0), 7), Err(Error::InvalidNumbering));
        assert_matches!(doc.create_list(ListTemplate::Decimal), Err(Error::InvalidNumbering));
        assert_eq!(doc.to_bytes().unwrap(), input);
    }
}

#[test]
fn builtin_style_locality_and_options() {
    let old = concat!(
        "<w:latentStyles><w:lsdException w:name='List Paragraph'/><w:lsdException w:name='Subtitle'/></w:latentStyles>",
        "<w:style w:styleId='a'><w:name w:val='Normal'/></w:style>",
        "<w:style w:type='character' w:styleId='b'><w:name w:val='Emphasis'/></w:style>",
    );
    let styles = story_xml("styles", old);
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    let before = doc.to_bytes().unwrap();
    let spec = StyleSpec {
        based_on: Some("a"), next: Some("a"), link: Some("b"),
        ui_priority: Some(0), semi_hidden: Some(false), unhide_when_used: Some(true),
        quick_format: Some(false), ..style("List Paragraph")
    };
    assert_eq!(doc.add_builtin_style(&spec).unwrap(), "ListParagraph");
    let added = concat!(
        r#"<w:style w:styleId="ListParagraph" w:type="paragraph"><w:name w:val="List Paragraph"/>"#,
        r#"<w:basedOn w:val="a"/><w:next w:val="a"/><w:link w:val="b"/><w:uiPriority w:val="0"/>"#,
        r#"<w:semiHidden w:val="false"/><w:unhideWhenUsed/><w:qFormat w:val="false"/></w:style>"#,
    );
    assert_eq!(xml(&doc, "word/styles.xml"), story_xml("styles", &format!("{old}{added}")));
    unchanged_parts(&doc, &before, &["word/styles.xml"]);
    doc.add_builtin_style(&style("SUBTITLE")).unwrap();
    doc.add_builtin_style(&StyleSpec {
        kind: StyleKind::Character, link: Some("a"), quick_format: None, ..style("Footnote Reference")
    }).unwrap();
    assert!(xml(&doc, "word/styles.xml").contains(r#"<w:name w:val="Footnote Reference"/><w:link w:val="a"/></w:style>"#));
}

#[test]
fn builtin_style_refusals() {
    let styles = story_xml("styles", "<w:style w:styleId='a'><w:name w:val='Normal'/></w:style>");
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    let mut reject = |spec: StyleSpec<'_>| refusals(&mut doc, |d| d.add_builtin_style(&spec));
    assert_matches!(reject(style("toc 10")), Error::InvalidValue { what: "built-in style name", .. });
    assert_matches!(reject(style("NORMAL")), Error::DuplicateStyleName { .. });
    assert_matches!(reject(StyleSpec { id: Some("a"), ..style("Title") }), Error::StyleIdInUse { .. });
    assert_matches!(reject(StyleSpec { link: Some("a"), ..style("Title") }), Error::StyleTypeMismatch { .. });
    assert_matches!(reject(StyleSpec { link: Some("missing"), ..style("Title") }), Error::UnknownStyle { .. });
    let gated = |setting| {
        let settings = story_xml("settings", setting);
        let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles), ("settings", "settings.xml", &settings)]);
        refusals(&mut doc, |d| d.add_builtin_style(&style("Title")))
    };
    assert_matches!(gated("<w:trackRevisions/>"), Error::TrackRevisionsOn);
    assert_matches!(gated("<w:documentProtection w:edit='readOnly' w:enforcement='1'/>"), Error::DocumentProtected { .. });
    assert_matches!(refusals(&mut open("<w:p/>", &[]), |d| d.add_builtin_style(&style("Title"))), Error::NoStylesPart);
}

fn level(level: u8, format: NumberFormat, text: &str) -> LevelSpec {
    LevelSpec {
        level, format, text: text.into(), start: None, alignment: None, suffix: None, is_legal: false,
        paragraph: ParagraphFormat::default(),
        run: RunFormat::default(),
    }
}

#[test]
fn custom_numbering_round_trip() {
    let input = package(&document_xml("<w:p/><w:p/>"), &[]);
    let build = || {
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        let mut decimal = level(0, NumberFormat::Decimal, "%1.");
        decimal.start = Some(3);
        decimal.alignment = Some(Alignment::Right);
        decimal.suffix = Some(LevelSuffix::Space);
        decimal.is_legal = true;
        decimal.paragraph.indent_left = Prop::Set(720);
        decimal.run.fonts.ascii = Prop::Set("Arial".into());
        let mut bullet = level(2, NumberFormat::Bullet, "•");
        bullet.run.bold = Prop::Clear;
        bullet.paragraph.indent_left = Prop::Clear;
        let id = doc.add_abstract_numbering(&[bullet, decimal, level(1, NumberFormat::LowerLetter, "%2)")]).unwrap();
        assert_eq!(id, 0);
        let a = doc.add_numbering_instance(id, &[]).unwrap();
        let b = doc.add_numbering_instance(id, &[(1, 7), (0, 0)]).unwrap();
        assert_eq!((a, b), (1, 2));
        doc.apply_list(p(0), a, 2).unwrap();
        doc.apply_list(p(1), b, 1).unwrap();
        doc.to_bytes().unwrap()
    };
    let bytes = build();
    assert_eq!(bytes, build());
    let doc = Document::from_bytes(bytes).unwrap();
    let output = xml(&doc, "word/numbering.xml");
    roxmltree::Document::parse(&output).unwrap();
    assert!(output.contains(concat!(
        r#"<w:multiLevelType w:val="hybridMultilevel"/><w:lvl w:ilvl="0"><w:start w:val="3"/>"#,
        r#"<w:numFmt w:val="decimal"/><w:isLgl/><w:suff w:val="space"/><w:lvlText w:val="%1."/><w:lvlJc w:val="right"/>"#,
        r#"<w:pPr><w:ind w:left="720"/></w:pPr><w:rPr><w:rFonts w:ascii="Arial"/></w:rPr></w:lvl>"#,
        r#"<w:lvl w:ilvl="1"><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/></w:lvl>"#,
        r#"<w:lvl w:ilvl="2"><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/></w:lvl></w:abstractNum>"#,
        r#"<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="0"/>"#,
        r#"<w:lvlOverride w:ilvl="0"><w:startOverride w:val="0"/></w:lvlOverride>"#,
        r#"<w:lvlOverride w:ilvl="1"><w:startOverride w:val="7"/></w:lvlOverride></w:num>"#
    )), "{output}");
    let main = xml(&doc, MAIN);
    assert!(main.contains(r#"<w:ilvl w:val="2"/><w:numId w:val="1"/>"#));
    assert!(main.contains(r#"<w:ilvl w:val="1"/><w:numId w:val="2"/>"#));
}

#[test]
fn custom_numbering_preserves_loaded_definitions() {
    let old = "<w:abstractNum w:abstractNumId='4'> <w:nsid w:val='00000001'/></w:abstractNum>";
    let num = "<w:num w:numId='8'><w:abstractNumId w:val='4'/></w:num>";
    let source = story_xml("numbering", &format!("{old}{num}"));
    let mut doc = open("<w:p/>", &[("numbering", "n.xml", &source)]);
    let before = doc.to_bytes().unwrap();
    assert_eq!(doc.add_numbering_instance(4, &[(8, i32::MAX as u32)]).unwrap(), 9);
    assert_eq!(doc.add_abstract_numbering(&[level(8, NumberFormat::Decimal, "%9%")]).unwrap(), 5);
    let output = xml(&doc, "word/n.xml");
    assert!(output.contains(old) && output.contains(num));
    assert!(output.contains(r#"<w:nsid w:val="00000002"/>"#));
    assert!(output.contains(r#"<w:num w:numId="9"><w:abstractNumId w:val="4"/>"#));
    unchanged_parts(&doc, &before, &["word/n.xml"]);
}

#[test]
fn custom_numbering_refusals() {
    let mut doc = open("<w:p/>", &[]);
    let spec = |i, text| level(i, NumberFormat::Decimal, text);
    let mut large = spec(0, "%1");
    large.start = Some(1 << 31);
    for levels in [
        vec![], vec![spec(9, "")], vec![spec(1, ""), spec(1, "")], vec![large],
        vec![spec(0, "%1.%0")], vec![spec(0, "%10")],
    ] {
        assert_matches!(refusals(&mut doc, |d| d.add_abstract_numbering(&levels)), Error::InvalidValue { .. });
    }
    assert_matches!(refusals(&mut doc, |d| d.add_abstract_numbering(&[spec(0, "\0")])), Error::InvalidXmlChar { .. });
    assert_matches!(refusals(&mut doc, |d| d.add_numbering_instance(0, &[])), Error::InvalidNumbering);
    let source = story_xml("numbering", "<w:abstractNum w:abstractNumId='0'/>");
    let mut doc = open("<w:p/>", &[("numbering", "n.xml", &source)]);
    assert_matches!(refusals(&mut doc, |d| d.add_numbering_instance(1, &[])), Error::InvalidNumbering);
    for overrides in [vec![(9, 1)], vec![(0, 1 << 31)], vec![(0, 1), (0, 2)]] {
        assert_matches!(refusals(&mut doc, |d| d.add_numbering_instance(0, &overrides)), Error::InvalidValue { .. });
    }
    let duplicate = story_xml("numbering", "<w:abstractNum w:abstractNumId='0'/><w:abstractNum w:abstractNumId='00'/>");
    let mut doc = open("<w:p/>", &[("numbering", "n.xml", &duplicate)]);
    assert_matches!(refusals(&mut doc, |d| d.add_numbering_instance(0, &[])), Error::InvalidNumbering);
}

#[test]
fn replace_style_locality() {
    let normal = "<w:style w:styleId='Normal'><w:name w:val='Normal'/></w:style>";
    let old = concat!(
        "<w:style w:styleId='Heading1' w:type='paragraph' w:default='1' w:customStyle='0'>",
        "<w:name w:val='Old'/><w:aliases w:val='Alias'/><w:basedOn w:val='OldParent'/><w:next w:val='Normal'/>",
        "<w:semiHidden/><w:rsid w:val='12345678'/><w:pPr><w:bidi/></w:pPr><w:rPr><w:i/></w:rPr></w:style>",
    );
    let styles = story_xml("styles", &format!("{normal}{old}"));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    let before = doc.to_bytes().unwrap();
    let mut spec = style("New");
    spec.based_on = Some("Normal");
    spec.run.caps = Prop::Set(true);
    spec.paragraph.page_break_before = Prop::Set(true);
    doc.replace_style("Heading1", &spec).unwrap();
    let expected = concat!(
        "<w:style w:styleId='Heading1' w:type='paragraph' w:default='1' w:customStyle='0'>",
        r#"<w:name w:val="New"/><w:aliases w:val='Alias'/><w:basedOn w:val="Normal"/><w:qFormat/>"#,
        "<w:rsid w:val='12345678'/><w:pPr><w:pageBreakBefore/></w:pPr><w:rPr><w:caps/></w:rPr></w:style>",
    );
    assert_eq!(xml(&doc, "word/styles.xml"), styles.replace(old, expected));
    unchanged_parts(&doc, &before, &["word/styles.xml"]);
    doc.replace_style("Heading1", &style("New")).unwrap();
    assert!(!xml(&doc, "word/styles.xml").contains("w:rPr"));
}

#[test]
fn replace_style_inherits_from_doc_defaults_not_the_discarded_definition() {
    // dg7b P1: the old Normal overrides docDefaults' beforeAutospacing; the replacement has no basedOn,
    // so it must write the override against docDefaults, not against the definition it discards.
    let defaults = "<w:docDefaults><w:pPrDefault><w:pPr><w:spacing w:beforeAutospacing='1'/></w:pPr></w:pPrDefault></w:docDefaults>";
    let normal = "<w:style w:type='paragraph' w:default='1' w:styleId='Normal'><w:name w:val='Normal'/><w:pPr><w:spacing w:beforeAutospacing='0'/></w:pPr></w:style>";
    let styles = story_xml("styles", &format!("{defaults}{normal}"));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    let mut spec = style("Normal");
    spec.paragraph.space_before = Prop::Set(240);
    doc.replace_style("Normal", &spec).unwrap();
    let out = xml(&doc, "word/styles.xml");
    assert!(out.contains(r#"w:before="240""#), "{out}");
    assert!(out.contains(r#"w:beforeAutospacing="0""#), "{out}");
}

#[test]
fn remove_style_references() {
    let toc = "<w:style w:styleId='TOC1'/>";
    let styles = story_xml("styles", toc);
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    doc.remove_style("TOC1").unwrap();
    assert_eq!(xml(&doc, "word/styles.xml"), story_xml("styles", ""));
    let reference = "<w:p><w:pPr><w:pStyle w:val='TOC1'/></w:pPr></w:p>";
    for (body, extra, header) in [
        (reference, "", ""),
        ("<w:p/>", "<w:style w:styleId='Other'><w:basedOn w:val='TOC1'/></w:style>", ""),
        ("<w:p/>", "", reference),
    ] {
        let styles = story_xml("styles", &format!("{toc}{extra}"));
        let header = story_xml("hdr", header);
        let mut doc = open(body, &[("styles", "styles.xml", &styles), ("header", "header1.xml", &header)]);
        assert_matches!(refusals(&mut doc, |d| d.remove_style("TOC1")), Error::StyleInUse { .. });
    }
}

#[test]
fn replace_style_ambiguous_ancestor() {
    let styles = story_xml("styles", concat!(
        "<w:style w:styleId='A'/>",
        "<w:style w:styleId='B'><w:basedOn w:val='C'/></w:style>",
        "<w:style w:styleId='C'><w:basedOn w:val='A'/></w:style>",
        "<w:style w:styleId='c'><w:basedOn w:val='D'/></w:style>",
        "<w:style w:styleId='D'/>",
    ));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    let spec = StyleSpec { based_on: Some("B"), ..style("New") };
    assert_matches!(refusals(&mut doc, |d| d.replace_style("A", &spec)), Error::AmbiguousStyle { id } if id == "C");
}

#[test]
fn replace_style_alternate_ancestor() {
    let styles = story_xml("styles", concat!(
        "<w:style w:styleId='A'/><w:style w:styleId='B'>",
        "<mc:AlternateContent xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'>",
        "<mc:Choice Requires='w'><w:basedOn w:val='A'/></mc:Choice>",
        "<mc:Fallback><w:basedOn w:val='A'/></mc:Fallback>",
        "</mc:AlternateContent></w:style>",
        "<w:style w:styleId='C'><w:basedOn w:val='B'/></w:style>",
    ));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    for parent in ["B", "C"] {
        let spec = StyleSpec { based_on: Some(parent), ..style("New") };
        assert_matches!(refusals(&mut doc, |d| d.replace_style("A", &spec)), Error::InvalidValue { .. });
    }
    doc.replace_style("A", &style("New")).unwrap();
}

#[test]
fn replace_style_alternate_content() {
    let styles = story_xml("styles", concat!(
        "<w:style w:styleId='A'><w:name w:val='Old'/>",
        "<mc:AlternateContent xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'>",
        "<mc:Choice Requires='w'><w:rPr><w:b/></w:rPr></mc:Choice>",
        "<mc:Fallback><w:rPr><w:i/></w:rPr></mc:Fallback>",
        "</mc:AlternateContent></w:style>",
    ));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    assert_matches!(refusals(&mut doc, |d| d.replace_style("A", &style("New"))), Error::InvalidValue { .. });
}

#[test]
fn replace_style_branch_defined_ancestor() {
    let mc = "xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'";
    let branched = |choice: &str, fallback: &str| {
        story_xml("styles", &format!(
            "<w:style w:styleId='A'/><w:style w:styleId='B'><w:basedOn w:val='C'/></w:style>\
             <w:style w:styleId='D'/><mc:AlternateContent {mc}>\
             <mc:Choice Requires='w'>{choice}</mc:Choice><mc:Fallback>{fallback}</mc:Fallback>\
             </mc:AlternateContent>"
        ))
    };
    let both = "<w:style w:styleId='C'><w:basedOn w:val='A'/></w:style>";
    // Both branches define C on A: A -> B -> C -> A in every branch.
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &branched(both, both))]);
    let spec = StyleSpec { based_on: Some("B"), ..style("New") };
    assert_matches!(refusals(&mut doc, |d| d.replace_style("A", &spec)), Error::StyleCycle);
    // Branches disagree on C's parent: the chain cannot be followed.
    let other = "<w:style w:styleId='C'><w:basedOn w:val='D'/></w:style>";
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &branched(both, other))]);
    assert_matches!(refusals(&mut doc, |d| d.replace_style("A", &spec)), Error::AmbiguousStyle { .. });
    // Defined both directly and in a branch.
    let styles = story_xml("styles", &format!(
        "<w:style w:styleId='A'/><w:style w:styleId='B'><w:basedOn w:val='C'/></w:style>\
         <w:style w:styleId='C'><w:basedOn w:val='D'/></w:style><w:style w:styleId='D'/>\
         <mc:AlternateContent {mc}><mc:Choice Requires='w'>{both}</mc:Choice><mc:Fallback/></mc:AlternateContent>"
    ));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    assert_matches!(refusals(&mut doc, |d| d.replace_style("A", &spec)), Error::AmbiguousStyle { .. });
    // Agreeing branches without a cycle are followed, not refused.
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &branched(other, other))]);
    doc.replace_style("A", &spec).unwrap();
    let output = xml(&doc, "word/styles.xml");
    assert!(output.contains(r#"<w:style w:styleId="A"><w:name w:val="New"/><w:basedOn w:val="B"/>"#), "{output}");
}

#[test]
fn style_target_also_defined_in_branch_is_ambiguous() {
    let mc = "xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'";
    let styles = story_xml("styles", &format!(
        "<w:style w:styleId='A'/><mc:AlternateContent {mc}><mc:Choice Requires='w'>\
         <w:style w:styleId='a'/></mc:Choice><mc:Fallback/></mc:AlternateContent>"
    ));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    assert_matches!(refusals(&mut doc, |d| d.replace_style("A", &style("New"))), Error::AmbiguousStyle { .. });
    assert_matches!(refusals(&mut doc, |d| d.remove_style("A")), Error::AmbiguousStyle { .. });
}

#[test]
fn replace_style_branch_name_duplicate() {
    let mc = "xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'";
    // B's Choice and Fallback both carry the name: renaming A collides in both branches.
    let styles = story_xml("styles", &format!(
        "<w:style w:styleId='A'><w:name w:val='Old'/></w:style><w:style w:styleId='B'>\
         <mc:AlternateContent {mc}><mc:Choice Requires='w'><w:name w:val='New'/></mc:Choice>\
         <mc:Fallback><w:name w:val='NEW'/></mc:Fallback></mc:AlternateContent></w:style>"
    ));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    assert_matches!(refusals(&mut doc, |d| d.replace_style("A", &style("New"))), Error::DuplicateStyleName { .. });
    // The name of a branch-defined style collides too.
    let styles = story_xml("styles", &format!(
        "<w:style w:styleId='A'><w:name w:val='Old'/></w:style>\
         <mc:AlternateContent {mc}><mc:Choice Requires='w'>\
         <w:style w:styleId='C'><w:name w:val='New'/></w:style></mc:Choice><mc:Fallback/>\
         </mc:AlternateContent>"
    ));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    assert_matches!(refusals(&mut doc, |d| d.replace_style("A", &style("New"))), Error::DuplicateStyleName { .. });
    doc.replace_style("A", &style("Other")).unwrap();
}

#[test]
fn replace_doc_defaults_existing() {
    let old = "<w:docDefaults><w:rPrDefault><w:rPr><w:b/></w:rPr></w:rPrDefault></w:docDefaults>";
    let styles = story_xml("styles", &format!("<w:style w:styleId='A'/>{old}"));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    doc.replace_doc_defaults(
        &RunFormat { caps: Prop::Set(true), ..Default::default() },
        &ParagraphFormat::default(),
    )
    .unwrap();
    let output = xml(&doc, "word/styles.xml");
    assert!(!output.contains("<w:b"), "{output}");
    assert!(output.contains("<w:caps"), "{output}");
    // Clearing everything keeps the emptied containers, without an empty rPr/pPr inside (docx-js writes them bare).
    doc.replace_doc_defaults(&RunFormat::default(), &ParagraphFormat::default()).unwrap();
    let output = xml(&doc, "word/styles.xml");
    assert!(output.contains("<w:rPrDefault></w:rPrDefault>"), "{output}");
    assert!(output.contains("<w:pPrDefault/>"), "{output}");
}

#[test]
fn replace_style_refusals() {
    let styles = story_xml("styles", concat!(
        "<w:style w:styleId='A' w:default='on'><w:name w:val='First'/></w:style>",
        "<w:style w:styleId='B'><w:name w:val='Second'/><w:basedOn w:val='A'/></w:style>",
        "<w:style w:styleId='C'><w:basedOn w:val='B'/></w:style>",
        "<w:style w:styleId='T' w:type='table'/>",
    ));
    let mut doc = open("<w:p/>", &[("styles", "styles.xml", &styles)]);
    for (id, spec, kind) in [
        ("missing", style("New"), "UnknownStyle"),
        ("A", StyleSpec { kind: StyleKind::Character, ..style("New") }, "StyleTypeMismatch"),
        ("T", StyleSpec { kind: StyleKind::Table, ..style("New") }, "InvalidValue"),
        ("A", StyleSpec { id: Some("B"), ..style("New") }, "InvalidValue"),
        ("A", style("SECOND"), "DuplicateStyleName"),
        ("A", StyleSpec { based_on: Some("A"), ..style("New") }, "StyleCycle"),
        ("A", StyleSpec { based_on: Some("C"), ..style("New") }, "StyleCycle"),
    ] {
        assert_eq!(refusals(&mut doc, |d| d.replace_style(id, &spec)).kind(), kind);
    }
    assert_matches!(refusals(&mut doc, |d| d.remove_style("A")), Error::InvalidValue { .. });
    assert_matches!(refusals(&mut doc, |d| d.remove_style("missing")), Error::UnknownStyle { .. });
}

#[test]
fn replace_style_gates() {
    let styles = story_xml("styles", "<w:style w:styleId='A'/>");
    for (body, settings, kind) in [
        ("<w:p/>", "<w:trackRevisions/>", "TrackRevisionsOn"),
        ("<w:p><w:fldSimple w:instr='TOC'/></w:p>", "", "StaleFieldRisk"),
        ("<w:p/>", "<w:documentProtection w:edit='readOnly' w:enforcement='1'/>", "DocumentProtected"),
    ] {
        let settings = story_xml("settings", settings);
        let mut doc = open(body, &[("styles", "styles.xml", &styles), ("settings", "settings.xml", &settings)]);
        assert_eq!(refusals(&mut doc, |d| d.replace_style("A", &style("New"))).kind(), kind);
        assert_eq!(refusals(&mut doc, |d| d.remove_style("A")).kind(), kind);
        assert_eq!(refusals(&mut doc, |d| d.replace_doc_defaults(&Default::default(), &Default::default())).kind(), kind);
    }
}
