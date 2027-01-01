mod common;

use ooxml_docx::{Document, Error, Operation, Place, TabLeader, TocContent, TocEntry, TocSpec, TocSwitches};
use std::assert_matches;

const MAIN: &str = "word/document.xml";
const STYLE: &str = "<w:style w:type='paragraph' w:styleId='Local'><w:name w:val='toc 1'/></w:style>";
const LINK: &str = "<w:style w:type='character' w:styleId='IndexLink'/>";
const CUSTOM: &str = "<w:style w:type='paragraph' w:styleId='Custom'/>";

fn source(extra: &str) -> Vec<u8> {
    common::package(
        &common::document_xml("<w:p/><!--keep--><w:sectPr/>"),
        &[("styles", "styles.xml", &common::story_xml("styles", &format!("{STYLE}{extra}")))],
    )
}

fn spec(content: TocContent) -> TocSpec {
    TocSpec {
        alias: "Contents".into(),
        switches: TocSwitches::default(),
        begin_dirty: None,
        tab_leader: TabLeader::Dot,
        content,
    }
}

fn entry() -> TocEntry {
    TocEntry { title: "A & B".into(), level: 1, page: Some(23), href: Some("Target_1".into()) }
}

fn compare(a: roxmltree::Node<'_, '_>, b: roxmltree::Node<'_, '_>) {
    assert_eq!(a.tag_name(), b.tag_name());
    assert_eq!(a.attributes().len(), b.attributes().len(), "{a:?}");
    for attr in b.attributes() {
        let name = roxmltree::ExpandedName::from((attr.namespace().unwrap(), attr.name()));
        assert_eq!(a.attribute(name), Some(attr.value()));
    }
    assert_eq!(a.text(), b.text());
    let mut actual = a.children().filter(|n| n.is_element());
    for child in b.children().filter(|n| n.is_element()) {
        compare(actual.next().unwrap(), child);
    }
    assert_eq!(actual.count(), 0);
}

#[test]
fn upstream_shapes_and_locality() {
    // docx 9.21.0 table-of-contents.spec.ts:11-43,53-64,66-334,335-357,
    // 358-606,607-652,673-691,692ff. Empty cache follows table-of-contents.ts:123,157-177.
    for size in [None, Some(0), Some(1), Some(3)] {
        let many = size == Some(3);
        let bytes = source(&if many { format!("{CUSTOM}{LINK}") } else { String::new() });
        let mut doc = Document::from_bytes(bytes.clone()).unwrap();
        let mut entries = vec![entry(); size.unwrap_or(0)];
        if many {
            entries[1].level = 2;
            entries[1].href = None;
            entries[1].page = None;
        }
        let mut s = spec(if size.is_some() { TocContent::Cached(entries) } else { TocContent::Empty });
        s.switches.hyperlink = true;
        if many {
            s.switches.styles_with_levels.push(("Custom".into(), 2));
        }
        if size.is_none() {
            s.alias.clear();
        }
        doc.insert_table_of_contents(Place::After(doc.paragraph(0).unwrap().para_ref()), &s).unwrap();
        let saved = doc.to_bytes().unwrap();
        let others = |data: &[u8]| common::entries(data).into_iter().filter(|e| e.0 != MAIN).collect::<Vec<_>>();
        assert_eq!(others(&bytes), others(&saved));
        let xml = String::from_utf8(common::part(&saved, MAIN)).unwrap();
        let actual = roxmltree::Document::parse(&xml).unwrap();
        let sdt = actual.descendants().find(|n| n.has_tag_name("sdt")).unwrap();
        let original = String::from_utf8(common::part(&bytes, MAIN)).unwrap();
        let mut outside = xml.clone();
        outside.replace_range(sdt.range(), "");
        assert_eq!(outside, original);
        assert_eq!(sdt.next_sibling_element().unwrap().tag_name().name(), "sectPr");

        let alias = if size.is_none() { "" } else { "<w:alias w:val='Contents'/>" };
        let t = if many { r#" \t "Custom,2""# } else { "" };
        let begin = format!("<w:r><w:fldChar w:fldCharType='begin' w:dirty='true'/><w:instrText xml:space='preserve'>TOC \\h{t}</w:instrText><w:fldChar w:fldCharType='separate'/></w:r>");
        let end = "<w:r><w:fldChar w:fldCharType='end'/></w:r>";
        let props = |id, pos| format!("<w:pPr><w:pStyle w:val='{id}'/><w:tabs><w:tab w:val='clear' w:pos='{pos}'/><w:tab w:val='right' w:pos='9025' w:leader='dot'/></w:tabs></w:pPr>");
        let first = props("Local", 9026);
        let second = props("Custom", 8786);
        let style = if many { "<w:rPr><w:rStyle w:val='IndexLink'/></w:rPr>" } else { "" };
        let text = "<w:t xml:space='default'>A &amp; B</w:t><w:tab/>";
        let linked = format!("<w:hyperlink w:anchor='Target_1' w:history='1'><w:r>{style}{text}<w:t xml:space='default'>23</w:t></w:r></w:hyperlink>");
        let ps = match size {
            Some(3) => format!("<w:p>{first}{begin}{linked}</w:p><w:p>{second}<w:r>{text}<w:t xml:space='default'/></w:r></w:p><w:p>{first}{linked}{end}</w:p>"),
            Some(1) => format!("<w:p>{first}{begin}{linked}</w:p><w:p>{end}</w:p>"),
            _ => format!("<w:p>{begin}</w:p><w:p>{end}</w:p>"),
        };
        let expected = common::story_xml("sdt", &format!("<w:sdtPr>{alias}<w:docPartObj><w:docPartGallery w:val='Table of Contents'/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>{ps}</w:sdtContent>"));
        compare(sdt, roxmltree::Document::parse(&expected).unwrap().root_element());
        let reopened = Document::from_bytes(saved).unwrap();
        assert_matches!(reopened.write_gate_for(Operation::Structure), Err(Error::StaleFieldRisk { codes }) if codes == ["TOC"]);
    }
}

#[test]
fn all_switches_and_clean_begin() {
    // field-instruction.ts:52-104 and table-of-contents.spec.ts:653-672
    let mut s = spec(TocContent::Empty);
    s.begin_dirty = Some(false);
    s.switches = TocSwitches {
        caption_label: Some("A".into()),
        entries_from_bookmark: Some("B".into()),
        caption_label_including_numbers: Some("C".into()),
        sequence_and_page_numbers_separator: Some("-".into()),
        tc_field_identifier: Some("F".into()),
        hyperlink: true,
        tc_field_level_range: Some((1, 9)),
        page_numbers_entry_levels_range: Some((3, 3)),
        heading_style_range: Some((1, 4)),
        entry_and_page_number_separator: Some(" / ".into()),
        seq_field_identifier_for_prefix: Some("S".into()),
        styles_with_levels: vec![("One".into(), 1), ("Two".into(), 2)],
        use_applied_paragraph_outline_level: true,
        preserve_tab_in_entries: true,
        preserve_new_line_in_entries: true,
        hide_tab_and_page_numbers_in_web_view: true,
    };
    let switches = [
        r#"\a "A""#, r#"\b "B""#, r#"\c "C""#, r#"\d "-""#, r#"\f "F""#, r"\h",
        r#"\l "1-9""#, r#"\n "3-3""#, r#"\o "1-4""#, r#"\p " / ""#, r#"\s "S""#,
        r#"\t "One,1,Two,2""#, r"\u", r"\w", r"\x", r"\z",
    ];
    let mut doc = Document::from_bytes(common::docx("<w:p/>", Some(""), None)).unwrap();
    doc.enable_update_fields_on_open().unwrap();
    doc.insert_table_of_contents(Place::Before(doc.paragraph(0).unwrap().para_ref()), &s).unwrap();
    let xml = String::from_utf8(common::part(&doc.to_bytes().unwrap(), MAIN)).unwrap();
    let tree = roxmltree::Document::parse(&xml).unwrap();
    let find = |name| tree.descendants().find(|n| n.has_tag_name(name)).unwrap();
    assert_eq!(find("instrText").text().unwrap(), format!("TOC {}", switches.join(" ")));
    assert_eq!(find("fldChar").attribute((common::W_NS, "dirty")), Some("false"));
    assert_eq!(find("sdt").next_sibling_element().unwrap().tag_name().name(), "p");
}

fn refuse(bytes: Vec<u8>, s: &TocSpec) -> Error {
    let mut doc = Document::from_bytes(bytes.clone()).unwrap();
    let p = doc.paragraph(0).unwrap().para_ref();
    let err = doc.insert_table_of_contents(Place::Before(p), s).unwrap_err();
    assert_eq!(doc.to_bytes().unwrap(), bytes);
    err
}

#[test]
fn gates_and_context() {
    let mut s = spec(TocContent::Empty);
    let base = |body, settings| common::docx(body, Some(settings), None);
    assert_matches!(refuse(base("<w:p/>", "<w:trackRevisions/>"), &s), Error::TrackRevisionsOn);
    assert_matches!(refuse(base("<w:p/>", "<w:documentProtection w:edit='readOnly' w:enforcement='1'/>"), &s), Error::DocumentProtected { .. });
    assert_matches!(refuse(base("<w:p><w:fldSimple w:instr=' TOC '/></w:p>", ""), &s), Error::StaleFieldRisk { .. });
    for body in [
        "<w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>",
        "<w:sdt><w:sdtContent><w:p/></w:sdtContent></w:sdt>",
    ] {
        assert_matches!(refuse(base(body, ""), &s), Error::UnsupportedContext { .. });
    }
    s.begin_dirty = Some(false);
    for settings in ["", "<w:updateFields w:val='true'/>"] {
        assert_matches!(refuse(base("<w:p/>", settings), &s), Error::StaleFieldRisk { .. });
    }
}

/// #1017: a whole field in the neighbour is no reason to refuse; a boundary inside a field still is.
#[test]
fn neighbour_with_a_whole_field_is_fine_but_not_a_boundary_inside_one() {
    let s = spec(TocContent::Empty);
    let whole = "<w:p><w:r><w:fldChar w:fldCharType='begin'/><w:instrText> PAGE </w:instrText><w:fldChar w:fldCharType='separate'/><w:t>1</w:t><w:fldChar w:fldCharType='end'/></w:r></w:p>";
    for place in [false, true] {
        let mut doc = Document::from_bytes(common::docx(whole, None, None)).unwrap();
        let p = doc.paragraph(0).unwrap().para_ref();
        doc.insert_table_of_contents(if place { Place::After(p) } else { Place::Before(p) }, &s).unwrap();
    }
    let open = "<w:p><w:r><w:fldChar w:fldCharType='begin'/><w:instrText>PAGE</w:instrText></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType='end'/></w:r></w:p>";
    for (index, place) in [(1, false), (0, true)] {
        let bytes = common::docx(open, None, None);
        let mut doc = Document::from_bytes(bytes.clone()).unwrap();
        let p = doc.paragraph(index).unwrap().para_ref();
        let place = if place { Place::After(p) } else { Place::Before(p) };
        assert_matches!(doc.insert_table_of_contents(place, &s).unwrap_err(), Error::InsideField);
        assert_eq!(doc.to_bytes().unwrap(), bytes);
    }
}

#[test]
fn after_final_section_paragraph_is_refused() {
    // M1 (PR #814): the last paragraph holds the final sectPr, so After(last) would leave the TOC outside every section.
    let s = spec(TocContent::Empty);
    let bytes = common::package(&common::document_xml("<w:p/><w:p><w:pPr><w:sectPr/></w:pPr></w:p>"),
        &[("styles", "styles.xml", &common::story_xml("styles", STYLE))]);
    let mut doc = Document::from_bytes(bytes.clone()).unwrap();
    let last = doc.paragraph(1).unwrap().para_ref();
    assert_matches!(doc.insert_table_of_contents(Place::After(last), &s), Err(Error::SectionBreakAtEnd));
    assert_eq!(doc.to_bytes().unwrap(), bytes);
    doc.insert_table_of_contents(Place::Before(last), &s).unwrap();
}

#[test]
fn rejects_missing_or_empty_toc_style_id() {
    let s = spec(TocContent::Cached(vec![TocEntry { level: 2, ..entry() }]));
    for attr in ["", " w:styleId=''"] {
        let style = format!("<w:style w:type='paragraph'{attr}><w:name w:val='toc 2'/></w:style>");
        assert_matches!(refuse(source(&style), &s), Error::InvalidValue { what: "style id", .. });
    }
}

#[test]
fn invalid_arguments() {
    let empty = spec(TocContent::Empty);
    let invalid = |s: &TocSpec| assert_matches!(refuse(source(""), s), Error::InvalidValue { .. });
    for arg in ["", " ", "a\"b", "a\\b", "a\nb"] {
        let mut s = empty.clone();
        s.switches.caption_label = Some(arg.into());
        invalid(&s);
        let mut s = empty.clone();
        s.switches.entry_and_page_number_separator = Some(arg.into());
        invalid(&s);
    }
    for range in [(0, 1), (1, 10), (4, 2)] {
        for i in 0..3 {
            let mut s = empty.clone();
            let sw = &mut s.switches;
            *[&mut sw.tc_field_level_range, &mut sw.page_numbers_entry_levels_range, &mut sw.heading_style_range][i] = Some(range);
            invalid(&s);
        }
    }
    for (name, level) in [("a,b", 1), ("a", 0), ("a", 10), ("", 1), ("a\\b", 1)] {
        let mut s = empty.clone();
        s.switches.styles_with_levels.push((name.into(), level));
        invalid(&s);
    }
    let cached = |e| spec(TocContent::Cached(vec![e]));
    for level in [0, 10] {
        invalid(&cached(TocEntry { level, ..entry() }));
    }
    for name in ["", "1bad", "_bad!", "_a b", "_1\u{2603}", "bad!", &"a".repeat(41)] {
        invalid(&cached(TocEntry { href: Some(name.into()), ..entry() }));
    }
    // #935: a leading `_` (Word's `_Toc…` links) is accepted.
    for name in ["_Toc001", "_bad", "_"] {
        let mut doc = Document::from_bytes(source("")).unwrap();
        let p = doc.paragraph(0).unwrap().para_ref();
        doc.insert_table_of_contents(Place::Before(p), &cached(TocEntry { href: Some(name.into()), ..entry() })).unwrap();
    }
    assert_matches!(refuse(source(""), &cached(TocEntry { title: "\0".into(), ..entry() })), Error::InvalidXmlChar { .. });
    assert_matches!(refuse(source(""), &cached(TocEntry { level: 2, ..entry() })), Error::UnknownStyle { .. });
    assert_matches!(refuse(source(&STYLE.replace("Local", "Other")), &cached(entry())), Error::AmbiguousStyle { .. });
    let mut s = cached(entry());
    s.switches.styles_with_levels.push(("Missing".into(), 1));
    assert_matches!(refuse(source(""), &s), Error::UnknownStyle { .. });
}

#[test]
fn header_and_invalid_xml() {
    let bytes = common::docx("<w:p/>", Some(""), Some("<w:p/>"));
    let mut doc = Document::from_bytes(bytes.clone()).unwrap();
    let header = doc.stories().nth(1).unwrap().paragraph(0).unwrap().para_ref();
    let mut s = spec(TocContent::Empty);
    assert_matches!(doc.insert_table_of_contents(Place::After(header), &s), Err(Error::UnsupportedContext { .. }));
    assert_eq!(doc.to_bytes().unwrap(), bytes);

    s.alias = "\0".into();
    assert_matches!(refuse(source(""), &s), Error::InvalidXmlChar { .. });
    s.alias.clear();
    s.switches.tc_field_identifier = Some("\u{ffff}".into());
    assert_matches!(refuse(source(""), &s), Error::InvalidXmlChar { .. });
}

#[test]
fn footnote_has_the_same_parent_depth_as_body() {
    let notes = common::story_xml("footnotes", "<w:footnote w:id='1'><w:p/></w:footnote>");
    let bytes = common::package(&common::document_xml("<w:p/>"), &[("footnotes", "footnotes.xml", &notes)]);
    let mut doc = Document::from_bytes(bytes.clone()).unwrap();
    let p = doc.stories().nth(1).unwrap().paragraph(0).unwrap().para_ref();
    let result = doc.insert_table_of_contents(Place::Before(p), &spec(TocContent::Empty));
    assert_matches!(result, Err(Error::UnsupportedContext { .. }));
    assert_eq!(doc.to_bytes().unwrap(), bytes);
}

fn headings(body: &str) -> Vec<u8> {
    let styles = format!("{STYLE}<w:style w:styleId='目次2'><w:name w:val='toc 2'/></w:style>
        <w:style w:styleId='見出し1'><w:name w:val='heading 1'/></w:style>
        <w:style w:styleId='Derived'><w:name w:val='Chapter'/><w:basedOn w:val='Base'/></w:style>
        <w:style w:styleId='Base'><w:pPr><w:outlineLvl w:val='1'/></w:pPr></w:style>");
    common::package(&common::document_xml(&format!("<w:p/>{body}")),
        &[("styles", "styles.xml", &common::story_xml("styles", &styles))])
}

fn heading(id: &str, text: &str) -> String {
    format!("<w:p><w:pPr><w:pStyle w:val='{id}'/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

fn fill(bytes: Vec<u8>, s: &TocSpec) -> String {
    let mut doc = Document::from_bytes(bytes).unwrap();
    doc.insert_table_of_contents(Place::After(doc.paragraph(0).unwrap().para_ref()), s).unwrap();
    String::from_utf8(common::part(&doc.to_bytes().unwrap(), MAIN)).unwrap()
}

#[test]
fn heading_links_and_locality() {
    // heading-entries.spec.ts:86-160,185-202,532-634
    let original = heading("見出し1", "題名");
    let other = "<w:p><w:bookmarkStart w:id='42' w:name='_Toc1'/><w:bookmarkEnd w:id='42'/></w:p>";
    let bytes = headings(&format!("{other}<w:tbl><w:tr><w:tc><w:customXml><w:sdt><w:sdtContent>{original}</w:sdtContent></w:sdt></w:customXml></w:tc></w:tr></w:tbl>
        <w:sectPr><w:pgSz w:w='16000' w:h='12000' w:orient='landscape'/><w:pgMar w:left='1000' w:right='900' w:gutter='100'/><w:cols w:num='2' w:space='800'/></w:sectPr>"));
    let mut doc = Document::from_bytes(bytes.clone()).unwrap();
    let mut s = spec(TocContent::FromHeadings);
    s.switches.hyperlink = true;
    let anchor = doc.paragraph(0).unwrap().para_ref();
    for _ in 0..2 {
        doc.insert_table_of_contents(Place::After(anchor), &s).unwrap();
    }
    let saved = doc.to_bytes().unwrap();
    let others = |data: &[u8]| common::entries(data).into_iter().filter(|e| e.0 != MAIN).collect::<Vec<_>>();
    assert_eq!(others(&bytes), others(&saved));
    let mut reopened = Document::from_bytes(saved).unwrap();
    assert_matches!(reopened.remove_bookmark("_Toc2"), Err(Error::BookmarkReferenced { .. }));
    let xml = String::from_utf8(common::part(&reopened.to_bytes().unwrap(), MAIN)).unwrap();
    assert!(xml.contains(other));
    let tree = roxmltree::Document::parse(&xml).unwrap();
    let mark = tree.descendants().find(|n| n.has_tag_name("bookmarkStart") && xml[n.range()].contains("_Toc2")).unwrap();
    let p = mark.parent().unwrap();
    let end = p.last_element_child().unwrap();
    assert!(end.has_tag_name("bookmarkEnd"));
    assert!(xml[mark.range()].contains("w:id=\"43\""));
    assert_eq!(xml[p.range()].replace(&xml[mark.range()], "").replace(&xml[end.range()], ""), original);
    assert_eq!(xml.matches("bookmarkStart").count(), 2);
    for fragment in ["w:anchor=\"_Toc2\"", "w:history=\"1\"", "w:pos=\"6600\"", "w:val=\"Local\"", "PAGEREF _Toc2 \\h"] {
        assert_eq!(xml.matches(fragment).count(), 2, "{fragment}");
    }
    assert_eq!(tree.descendants().filter(|n| n.has_tag_name("instrText")
        && ooxml_docx::fields::field_key(n.text().unwrap()) == "PAGEREF").count(), 2);
}

#[test]
fn heading_selection() {
    // heading-entries.spec.ts:161-184,203-360,470-513
    let bytes = headings(&format!("{}<w:p><w:bookmarkStart w:id='3' w:name='Scope'/></w:p>{}{}{}<w:p><w:bookmarkEnd w:id='3'/></w:p>{}",
        heading("Heading1", "Outside"), heading("Heading2", "Second"), heading("Derived", "Inherited"),
        heading("Heading1", "   "), heading("Heading1", "Later")));
    let mut s = spec(TocContent::FromHeadings);
    s.switches.entries_from_bookmark = Some("Scope".into());
    s.switches.heading_style_range = Some((2, 2));
    s.switches.page_numbers_entry_levels_range = Some((2, 2));
    s.switches.styles_with_levels.push(("CHAPTER".into(), 1));
    s.switches.entry_and_page_number_separator = Some("...".into());
    let xml = fill(bytes.clone(), &s);
    assert!(xml.contains("PAGEREF _Toc2"));
    assert!(!xml.contains("PAGEREF _Toc1"));
    assert!(xml.contains(">...</w:t>"));
    assert!(!xml.contains("<w:hyperlink"));
    s.switches.styles_with_levels.clear();
    s.switches.use_applied_paragraph_outline_level = true;
    let xml = fill(bytes.clone(), &s);
    assert_eq!(xml.matches("w:val=\"目次2\"").count(), 2);
    assert!(!xml.contains("PAGEREF"));
    s.switches.heading_style_range = Some((1, 1));
    let xml = fill(bytes, &s);
    assert!(!xml.contains("_Toc"));
    assert_eq!(xml.matches("<w:fldChar ").count(), 3);
}

#[test]
fn heading_field_text() {
    // heading-entries.spec.ts:361-446
    let bytes = headings(&heading("Heading1", "A</w:t><w:tab/><w:t>B</w:t><w:br/><w:br w:type='page'/><w:fldChar w:fldCharType='begin'/><w:instrText>PAGE</w:instrText><w:t>hidden</w:t><w:fldChar w:fldCharType='separate'/><w:t>result</w:t><w:fldChar w:fldCharType='end'/><w:noBreakHyphen/><w:t>C"));
    let mut s = spec(TocContent::FromHeadings);
    let xml = fill(bytes.clone(), &s);
    assert!(xml.contains(">A B result-C</w:t>"), "{xml}");
    s.switches.preserve_tab_in_entries = true;
    s.switches.preserve_new_line_in_entries = true;
    let xml = fill(bytes, &s);
    let toc = xml.split("</w:sdt>").next().unwrap();
    assert!(toc.contains("<w:tab/>") && toc.contains("<w:br/>") && toc.contains(">result-C</w:t>"));
}

#[test]
fn headings_refuse_atomically() {
    let s = spec(TocContent::FromHeadings);
    let h = heading("Heading1", "Title");
    let bad = h.replace("</w:pPr>", "<w:rPr><w:ins w:id='4'/></w:rPr></w:pPr>");
    assert_matches!(refuse(headings(&format!("{h}{bad}")), &s), Error::InsideRevision { .. });
    let field = format!("{h}<w:p><w:r><w:fldChar w:fldCharType='begin'/><w:instrText>PAGE</w:instrText><w:fldChar w:fldCharType='separate'/></w:r></w:p>{h}<w:p><w:r><w:fldChar w:fldCharType='end'/></w:r></w:p>");
    assert_matches!(refuse(headings(&field), &s), Error::InsideField);
    let full = format!("{h}<w:p><w:bookmarkStart w:id='2147483647' w:name='Full'/><w:bookmarkEnd w:id='2147483647'/></w:p>");
    assert_matches!(refuse(headings(&full), &s), Error::AnnotationIdsExhausted);
    assert_matches!(refuse(headings(&heading("Heading3", "Missing")), &s), Error::UnknownStyle { .. });
}

#[test]
fn heading_style_id_and_prior_toc() {
    // heading-entries.spec.ts:185-254,308-337,612-650
    let bytes = headings(&format!("{}{}", heading("Derived", "Selected"), heading("Heading1", "Ignored")));
    let mut doc = Document::from_bytes(bytes).unwrap();
    let anchor = doc.paragraph(0).unwrap().para_ref();
    doc.insert_table_of_contents(Place::After(anchor), &spec(TocContent::Cached(vec![entry()]))).unwrap();
    let mut s = spec(TocContent::FromHeadings);
    s.switches.styles_with_levels = vec![("derived".into(), 1), ("Local".into(), 2)];
    doc.insert_table_of_contents(Place::After(anchor), &s).unwrap();
    let xml = String::from_utf8(common::part(&doc.to_bytes().unwrap(), MAIN)).unwrap();
    assert_eq!(xml.matches("bookmarkStart").count(), 1);
    assert_eq!(xml.matches(">Selected</w:t>").count(), 2);
    assert_eq!(xml.matches(">Ignored</w:t>").count(), 1);
    assert!(xml.contains("w:pos=\"9026\""));
}

#[test]
fn heading_names_and_ids_include_header() {
    let header = common::story_xml("hdr",
        "<w:p><w:bookmarkStart w:id='99' w:name='_Toc1'/><w:bookmarkEnd w:id='99'/></w:p>");
    let styles = common::story_xml("styles", STYLE);
    let bytes = common::package(&common::document_xml(&heading("Heading1", "Main")), &[
        ("header", "header1.xml", &header),
        ("styles", "styles.xml", &styles),
    ]);
    let xml = fill(bytes, &spec(TocContent::FromHeadings));
    assert!(xml.contains("PAGEREF _Toc2"));
    assert_eq!(xml.matches("w:id=\"100\"").count(), 2);
}
