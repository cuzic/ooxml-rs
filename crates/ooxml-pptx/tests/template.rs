#[path = "template/manual_case.rs"]
mod manual_case;

use ooxml_core::{Package, PartNameRequest, QName, RegistryPlan, Target};
use ooxml_pptx::Error;
use ooxml_pptx::template::{Data, SlideData, Value};
use ooxml_pptx::template::{Field, FieldType, Problem, ProblemCode, Severity, Template};
use ooxml_pptx::{Presentation, Rect};

const SLIDE: &str = "ppt/slides/slide1.xml";
const SLIDE_RELS: &str = "ppt/slides/_rels/slide1.xml.rels";
const MAIN: &str = "ppt/presentation.xml";
const NOTES: &str = "ppt/notesSlides/notesSlide1.xml";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

fn deck(slides: &[&[&str]]) -> Presentation {
    let mut deck = Presentation::new().unwrap();
    let layout = deck
        .layouts()
        .unwrap()
        .into_iter()
        .find(|l| l.layout_type.as_deref() == Some("blank"))
        .unwrap();
    for boxes in slides {
        let mut slide = deck.add_slide(&layout, None).unwrap();
        for &text in *boxes {
            slide
                .add_text_box(
                    Rect {
                        x: 0,
                        y: 0,
                        cx: 300_000,
                        cy: 300_000,
                    },
                    text,
                )
                .unwrap();
        }
    }
    deck
}

fn with_notes(boxes: &[&str], notes: &str) -> Presentation {
    let mut p = deck(&[boxes]);
    p.notes_mut_or_create(0)
        .unwrap()
        .body_mut()
        .unwrap()
        .set_text(notes)
        .unwrap();
    p
}

fn xml(pkg: &Package, part: &str) -> String {
    String::from_utf8(pkg.read_part(part).unwrap()).unwrap()
}

fn patch(pkg: &mut Package, part: &str, from: &str, to: &str) {
    let xml = xml(pkg, part);
    assert!(xml.contains(from), "missing {from:?} in {part}: {xml}");
    pkg.set_part(part, xml.replacen(from, to, 1).into_bytes())
        .unwrap();
}

fn pkg(deck: Presentation) -> Package {
    Package::from_bytes(deck.to_bytes().unwrap()).unwrap()
}

fn analyze(p: Presentation) -> Template {
    Template::analyze(&p.to_bytes().unwrap()).unwrap()
}

fn analyze_pkg(pkg: &Package) -> Template {
    let pptx = pkg.to_bytes().unwrap();
    let before = pptx.clone();
    let info = Template::analyze(&pptx).unwrap();
    assert_eq!(pptx, before);
    info
}

fn schema(fields: &[Field]) -> String {
    fields
        .iter()
        .map(|f| {
            let ty = match &f.ty {
                FieldType::Text => "Text".into(),
                FieldType::Bool => "Bool".into(),
                FieldType::TextList => "TextList".into(),
                FieldType::ObjectList(children) => format!("ObjectList{{{}}}", schema(children)),
            };
            format!("{}:{ty}", f.name)
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn check(text: &str, expected: &str) {
    let t = analyze(deck(&[&[text]]));
    assert!(t.problems().is_empty(), "{:?}", t.problems());
    assert_eq!(schema(&t.layouts()[0].fields), expected);
}

fn error_at(template: &Template, code: ProblemCode, paragraph: usize) -> &Problem {
    let problem = template
        .problems()
        .iter()
        .find(|p| p.code == code && p.paragraph == Some(paragraph))
        .unwrap_or_else(|| {
            panic!(
                "missing {code:?} in paragraph {paragraph}: {:?}",
                template.problems()
            )
        });
    assert_eq!(problem.severity, Severity::Error);
    assert_eq!(problem.slide, 0);
    assert!(problem.shape.is_some_and(|id| id > 0), "{problem:?}");
    problem
}

#[test]
fn scope_row_01_literal_section() {
    check("{{#vip}}（重要）{{/vip}}", "vip:Bool");
}

#[test]
fn scope_row_02_outer_name_in_condition() {
    check(
        "{{title}} … {{#vip}}（重要）{{title}}{{/vip}}",
        "title:Text,vip:Bool",
    );
}

#[test]
fn scope_row_03_object_list_and_bool_hint() {
    let text = "{{#has_date}}日付: {{date}}{{/has_date}}";
    check(text, "has_date:ObjectList{date:Text}");
    let t = analyze(with_notes(&[text], "has_date (bool): show the date"));
    assert!(t.problems().is_empty(), "{:?}", t.problems());
    assert_eq!(schema(&t.layouts()[0].fields), "has_date:Bool,date:Text");
}

#[test]
fn scope_row_04_inverted_has_no_scope() {
    check("{{^x}}{{msg}}{{/x}}", "x:Bool,msg:Text");
}

#[test]
fn scope_row_05_text_list_with_inverted() {
    check(
        "{{#items}}{{.}}{{/items}} … {{^items}}該当なし{{/items}}",
        "items:TextList",
    );
}

#[test]
fn scope_row_06_properties_from_multiple_sections() {
    let t = analyze(deck(&[&["{{#a}}{{x}}{{/a}}", "{{#a}}{{y}}{{/a}}"]]));
    assert!(t.problems().is_empty(), "{:?}", t.problems());
    assert_eq!(
        schema(&t.layouts()[0].fields),
        "a:ObjectList{x:Text,y:Text}"
    );
}

#[test]
fn scope_row_07_outer_item_property() {
    check(
        "{{#a}}{{x}}{{#b}}{{x}}{{/b}}{{/a}}",
        "a:ObjectList{x:Text,b:Bool}",
    );
}

#[test]
fn scope_row_08_section_resolves_to_top() {
    check(
        "{{#a}}{{#b}}{{.}}{{/b}}{{/a}} … {{#b}}{{.}}{{/b}}",
        "a:Bool,b:TextList",
    );
}

#[test]
fn scope_row_09_section_and_value_conflict() {
    let t = analyze(deck(&[&["{{#x}}{{x}}{{/x}}"]]));
    error_at(&t, ProblemCode::ValueSectionConflict, 0);
}

#[test]
fn scope_row_10_recursive_section() {
    let t = analyze(deck(&[&["{{#a}}…{{#a}}…{{/a}}…{{/a}}"]]));
    error_at(&t, ProblemCode::RecursiveSection, 0);
}

#[test]
fn scope_shared_direct_uses_forward() {
    check(
        "{{#a}}{{x}}{{/a}} … {{#a}}{{#b}}{{x}}{{/b}}{{/a}}",
        "a:ObjectList{x:Text,b:Bool}",
    );
}

#[test]
fn scope_shared_direct_uses_reverse() {
    check(
        "{{#a}}{{#b}}{{x}}{{/b}}{{/a}} … {{#a}}{{x}}{{/a}}",
        "a:ObjectList{b:Bool,x:Text}",
    );
}

#[test]
fn scope_runtime_shadowing() {
    let t = analyze(deck(&[&[
        "{{#tags}}{{name}}{{/tags}}",
        "{{#chapters}}{{name}}: {{#tags}}{{name}}{{/tags}}{{/chapters}}",
    ]]));
    error_at(&t, ProblemCode::ShadowedName, 0);
}

#[test]
fn scope_list_conflicts_and_reserved_top_level() {
    let t = analyze(deck(&[&[
        "{{.}}\n{{#items}}{{.}} {{item}}{{/items}}\n{{layout}}",
    ]]));
    error_at(&t, ProblemCode::CurrentItemOutsideList, 0);
    error_at(&t, ProblemCode::ListTypeConflict, 1);
    error_at(&t, ProblemCode::ReservedName, 2);
    check("{{#a}}{{layout}}{{/a}}", "a:ObjectList{layout:Text}");
}

#[test]
fn reports_all_lexical_errors_with_locations() {
    let t = analyze(deck(&[&[
        "{{ x }}\n{{a.b}} {{x|y}} {{@x}} {{-x}} {{:x}}\n{{\n}}\n{{length}} {{123}}\n{{#a}}\n{{/b}}\n{{#z}}",
    ]]));
    assert!(
        error_at(&t, ProblemCode::TagWhitespace, 0)
            .message
            .contains("{{x}}")
    );
    error_at(&t, ProblemCode::InvalidTag, 1);
    assert_eq!(
        t.problems()
            .iter()
            .filter(|p| p.code == ProblemCode::InvalidTag)
            .count(),
        5
    );
    error_at(&t, ProblemCode::UnclosedTag, 2);
    error_at(&t, ProblemCode::UnopenedTag, 3);
    error_at(&t, ProblemCode::ReservedName, 4);
    error_at(&t, ProblemCode::MismatchedSection, 6);
    error_at(&t, ProblemCode::UnclosedSection, 7);
}

#[test]
fn paragraph_sections_nest_and_stay_in_one_text_body() {
    check(
        "{{#points}}\n{{head}}\n{{#details}}\n{{.}}\n{{/}}\n{{/points}}",
        "points:ObjectList{head:Text,details:TextList}",
    );
    let t = analyze(deck(&[&["text {{#a}}\n{{/a}}", "{{#b}}", "{{/b}}"]]));
    error_at(&t, ProblemCode::SectionPlacement, 0);
    error_at(&t, ProblemCode::UnclosedSection, 0);
    error_at(&t, ProblemCode::UnopenedSection, 0);
}

#[test]
fn notes_directives_and_fields_share_the_slide() {
    let t = analyze(with_notes(
        &["{{見出し}}\n{{#points}}{{head}}{{/points}}"],
        "layout: 提案\ndescription：案内\npoints（objects）：箇条書き\npoints.head　：要点\n{{見出し}}\nURL: https://example.com\n10:00 開始",
    ));
    assert!(t.problems().is_empty(), "{:?}", t.problems());
    let layout = &t.layouts()[0];
    assert_eq!(layout.name, "提案");
    assert_eq!(layout.description.as_deref(), Some("案内"));
    assert_eq!(
        layout.slide_layout.as_ref().unwrap().layout_type.as_deref(),
        Some("blank")
    );
    assert_eq!(
        schema(&layout.fields),
        "見出し:Text,points:ObjectList{head:Text}"
    );
    assert_eq!(layout.fields[1].description.as_deref(), Some("箇条書き"));
    let FieldType::ObjectList(item) = &layout.fields[1].ty else {
        panic!("expected object list");
    };
    assert_eq!(item[0].description.as_deref(), Some("要点"));
    let title = &layout.fields[0];
    assert_eq!(title.occurrences.len(), 2);
    assert!(
        title
            .occurrences
            .iter()
            .any(|o| o.notes && o.paragraph == 4)
    );
    assert!(
        title
            .occurrences
            .iter()
            .any(|o| !o.notes && o.paragraph == 0)
    );
}

#[test]
fn notes_near_misses_warnings_and_invalid_definitions() {
    let t = analyze(with_notes(
        &["{{title}} {{#points}}{{head}}{{/points}}"],
        "title(bool):\ntitle :\npoints (text): invalid\nhead.points: unresolved\nlayout: {{title}}\nURL: https://example.com\n10:00 開始",
    ));
    let warnings: Vec<_> = t
        .problems()
        .iter()
        .filter(|p| p.severity == Severity::Warning)
        .collect();
    assert_eq!(
        warnings.iter().map(|p| p.paragraph).collect::<Vec<_>>(),
        [Some(0), Some(1)]
    );
    assert!(
        warnings
            .iter()
            .all(|p| p.code == ProblemCode::DirectiveLike && p.shape.is_some())
    );
    error_at(&t, ProblemCode::ConflictingHint, 2);
    error_at(&t, ProblemCode::UnresolvedDirective, 3);
    error_at(&t, ProblemCode::InvalidDirective, 4);
}

#[test]
fn duplicate_layout_names_are_an_error() {
    let mut p = deck(&[&[], &[]]);
    for index in 0..2 {
        p.notes_mut_or_create(index)
            .unwrap()
            .body_mut()
            .unwrap()
            .set_text("layout: shared")
            .unwrap();
    }
    let t = analyze(p);
    assert!(
        t.problems().iter().any(|p| p.slide == 1
            && p.code == ProblemCode::DuplicateLayout
            && p.paragraph == Some(0))
    );
}

#[test]
fn tags_split_over_runs_and_proofing_attributes() {
    let mut p = pkg(deck(&[&["{{title}}\n{{見出し}}"]]));
    patch(
        &mut p,
        SLIDE,
        "<a:t>{{title}}</a:t>",
        "<a:t>{{</a:t></a:r><a:r><a:t>title</a:t></a:r><a:r><a:t>}}</a:t>",
    );
    patch(
        &mut p,
        SLIDE,
        "<a:t>{{見出し}}</a:t>",
        "<a:rPr lang=\"en-US\"/><a:t>{{</a:t></a:r><a:r><a:rPr lang=\"ja-JP\" altLang=\"en-US\"/><a:t>見出し</a:t></a:r><a:r><a:rPr dirty=\"0\"/><a:t>}}</a:t>",
    );
    let t = analyze_pkg(&p);
    assert!(t.problems().is_empty(), "{:?}", t.problems());
    assert_eq!(schema(&t.layouts()[0].fields), "title:Text,見出し:Text");
    for field in &t.layouts()[0].fields {
        assert!(!field.single_line);
    }
}

#[test]
fn single_line_uses_replace_rule_five() {
    let mut p = pkg(deck(&[&[
        "{{link}} trailing\n{{format}}\n{{plain}}\n{{#items}}{{.}} trailing{{/items}}",
    ]]));
    patch(
        &mut p,
        SLIDE,
        "<a:t>{{link}}",
        "<a:rPr><a:hlinkClick action=\"ppaction://hlinkshowjump?jump=endshow\"/></a:rPr><a:t>{{link}}",
    );
    patch(
        &mut p,
        SLIDE,
        "<a:t>{{format}}",
        "<a:rPr smtId=\"123\"/><a:t>{{format}}",
    );
    let t = analyze_pkg(&p);
    assert!(t.problems().is_empty(), "{:?}", t.problems());
    let single_line = |name| {
        t.layouts()[0]
            .fields
            .iter()
            .find(|f| f.name == name)
            .unwrap()
            .single_line
    };
    assert!(single_line("link"));
    assert!(single_line("format"));
    assert!(!single_line("plain"));
}

#[test]
fn tags_and_sections_refuse_fields_and_breaks_at_their_positions() {
    let mut p = pkg(with_notes(
        &[
            "{{one}}\n{{two}}\n{{safe}} tail\n{{#inline}}part{{/inline}}\n{{#loop}}\ncopy\n{{/loop}}",
        ],
        "layout: cover",
    ));
    patch(
        &mut p,
        SLIDE,
        "<a:r><a:t>{{one}}</a:t></a:r>",
        "<a:fld id=\"{1}\"><a:t>{{one}}</a:t></a:fld>",
    );
    patch(
        &mut p,
        SLIDE,
        "{{two}}",
        "{{tw</a:t></a:r><a:br/><a:r><a:t>o}}",
    );
    patch(
        &mut p,
        SLIDE,
        "{{safe}} tail",
        "{{safe}}</a:t></a:r><a:fld id=\"{2}\"><a:t> tail</a:t></a:fld><a:r><a:t>",
    );
    patch(
        &mut p,
        SLIDE,
        "part{{/inline}}",
        "</a:t></a:r><a:fld id=\"{3}\"><a:t>part</a:t></a:fld><a:r><a:t>{{/inline}}",
    );
    patch(
        &mut p,
        SLIDE,
        "<a:r><a:t>copy</a:t></a:r>",
        "<a:fld id=\"{4}\"><a:t>copy</a:t></a:fld>",
    );
    patch(
        &mut p,
        SLIDE,
        "{{#loop}}</a:t></a:r>",
        "{{#loop}}</a:t></a:r><a:fld id=\"{5}\"><a:t/></a:fld>",
    );
    patch(
        &mut p,
        NOTES,
        "layout: cover</a:t></a:r>",
        "layout: cover</a:t></a:r><a:fld id=\"{6}\"><a:t/></a:fld>",
    );
    let t = analyze_pkg(&p);
    error_at(&t, ProblemCode::FieldInTag, 0);
    error_at(&t, ProblemCode::BreakInTag, 1);
    error_at(&t, ProblemCode::SectionCopy, 3);
    error_at(&t, ProblemCode::FieldInTag, 4);
    error_at(&t, ProblemCode::SectionCopy, 5);
    assert!(
        !t.problems().iter().any(|p| p.paragraph == Some(2)),
        "{:?}",
        t.problems()
    );
    assert_eq!(
        t.problems()
            .iter()
            .filter(|p| p.code == ProblemCode::FieldInTag && p.paragraph == Some(0))
            .count(),
        2
    );
}

#[test]
fn animated_text_and_unsupported_paragraphs_are_located() {
    let mut p = pkg(deck(&[&["{{value}}", "{{#loop}}copy{{/loop}}", "{{bad}}"]]));
    patch(
        &mut p,
        SLIDE,
        "</p:sld>",
        "<p:timing><p:bldLst><p:bldP spid=\"3\" build=\"p\"/></p:bldLst><p:tnLst><p:spTgt spid=\"2\"><p:txEl><p:charRg/></p:txEl></p:spTgt></p:tnLst></p:timing></p:sld>",
    );
    patch(
        &mut p,
        SLIDE,
        "<a:p><a:r><a:t>{{bad}}",
        "<a:p><a:unexpected/><a:r><a:t>{{bad}}",
    );
    let t = analyze_pkg(&p);
    assert_eq!(error_at(&t, ProblemCode::LockedText, 0).shape, Some(2));
    assert_eq!(error_at(&t, ProblemCode::SectionCopy, 0).shape, Some(3));
    assert_eq!(
        error_at(&t, ProblemCode::UnsupportedParagraph, 0).shape,
        Some(4)
    );
}

#[test]
fn alternate_content_checks_choice_as_well_as_fallback() {
    let mut p = pkg(deck(&[&["{{value}}"]]));
    let slide = xml(&p, SLIDE);
    let start = slide.find("<p:sp>").unwrap();
    let end = slide.find("</p:sp>").unwrap() + "</p:sp>".len();
    let full = &slide[start..end];
    let fallback = full.replace("{{value}}", "plain");
    let wrapped = format!(
        "<mc:AlternateContent xmlns:mc=\"{MC}\"><mc:Choice Requires=\"a\">{full}</mc:Choice><mc:Fallback>{fallback}</mc:Fallback></mc:AlternateContent>"
    );
    patch(&mut p, SLIDE, full, &wrapped);
    error_at(&analyze_pkg(&p), ProblemCode::LockedText, 0);
}

#[test]
fn slide_jump_custom_show_and_zooms_are_errors() {
    let mut p = pkg(deck(&[&[], &[]]));
    let rels = p.relationships(MAIN).unwrap();
    let slide_type = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
    let rid = rels.by_type(slide_type).next().unwrap().id.clone();
    patch(
        &mut p,
        MAIN,
        "</p:presentation>",
        &format!(
            "<p:custShowLst><p:custShow name=\"custom\" id=\"0\"><p:sldLst><p:sld r:id=\"{rid}\"/></p:sldLst></p:custShow></p:custShowLst></p:presentation>"
        ),
    );
    patch(
        &mut p,
        SLIDE_RELS,
        "</Relationships>",
        &format!(
            "<Relationship Id=\"rId42\" Type=\"{slide_type}\" Target=\"slide2.xml\"/></Relationships>"
        ),
    );
    patch(
        &mut p,
        SLIDE,
        "</p:spTree>",
        "<z:sldZmObj xmlns:z=\"http://schemas.microsoft.com/office/powerpoint/2016/slidezoom\" sldId=\"256\"/><z:sectionZm xmlns:z=\"http://schemas.microsoft.com/office/powerpoint/2016/sectionzoom\"/><z:summaryZm xmlns:z=\"http://schemas.microsoft.com/office/powerpoint/2016/summaryzoom\"/></p:spTree>",
    );
    let t = analyze_pkg(&p);
    for code in [
        ProblemCode::SlideLink,
        ProblemCode::SlideDelete,
        ProblemCode::SlideZoom,
    ] {
        assert!(
            t.problems()
                .iter()
                .any(|p| p.code == code && p.severity == Severity::Error),
            "missing {code:?} in {:?}",
            t.problems()
        );
    }
    assert_eq!(
        t.problems()
            .iter()
            .filter(|p| p.code == ProblemCode::SlideZoom)
            .count(),
        3
    );
}

#[test]
fn hidden_slide_sections_and_show_range_are_allowed() {
    let mut p = pkg(deck(&[&["{{title}}"]]));
    patch(&mut p, SLIDE, "<p:sld ", "<p:sld show=\"0\" ");
    patch(
        &mut p,
        MAIN,
        "</p:presentation>",
        "<p:extLst><p:ext uri=\"{521415D9-36F7-43E2-AB2F-B90AF26B5E84}\"><p14:sectionLst xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\"><p14:section name=\"A\" id=\"{A5D10CBC-8775-4521-AE02-8332358EF15D}\"><p14:sldIdLst><p14:sldId id=\"256\"/></p14:sldIdLst></p14:section></p14:sectionLst></p:ext></p:extLst></p:presentation>",
    );
    let props = "ppt/presProps.xml";
    patch(
        &mut p,
        props,
        "/>",
        "><p:showPr><p:sldRg st=\"1\" end=\"1\"/></p:showPr></p:presentationPr>",
    );
    let t = analyze_pkg(&p);
    assert!(t.problems().is_empty(), "{:?}", t.problems());
    assert_eq!(t.layouts()[0].name, "slide1");
}

#[test]
fn unreadable_package_errors_but_other_slides_are_still_analysed() {
    assert!(Template::analyze(b"invalid zip").is_err());
    let mut p = pkg(deck(&[&[], &["{{survivor}}"]]));
    p.set_part(SLIDE, b"<broken".to_vec()).unwrap();
    let t = analyze_pkg(&p);
    assert!(
        t.problems()
            .iter()
            .any(|entry| entry.slide == 0 && entry.code == ProblemCode::SlideRead)
    );
    assert_eq!(schema(&t.layouts()[1].fields), "survivor:Text");
}

#[test]
fn inline_and_paragraph_copies_refuse_unclonable_formats() {
    let mut p = pkg(deck(&[&[
        "{{#inline}}copy_here{{/inline}}\n{{#paragraph}}\ncopy_paragraph\n{{/paragraph}}",
    ]]));
    patch(
        &mut p,
        SLIDE,
        "{{#inline}}copy_here{{/inline}}",
        "{{#inline}}</a:t></a:r><a:r><a:rPr smtId=\"123\"/><a:t>copy_here</a:t></a:r><a:r><a:t>{{/inline}}",
    );
    patch(
        &mut p,
        SLIDE,
        "<a:t>copy_paragraph",
        "<a:rPr smtId=\"123\"/><a:t>copy_paragraph",
    );
    let t = analyze_pkg(&p);
    error_at(&t, ProblemCode::SectionCopy, 0);
    error_at(&t, ProblemCode::SectionCopy, 2);
}

#[test]
fn markup_compatibility_in_copied_content_is_refused() {
    let mut p = pkg(deck(&[&[
        "{{#inline}}copy_here{{/inline}}\n{{#paragraph}}\ncopy_paragraph\n{{/paragraph}}",
    ]]));
    let ac = format!(
        "<mc:AlternateContent xmlns:mc=\"{MC}\"><mc:Fallback><a:r><a:t>fallback</a:t></a:r></mc:Fallback></mc:AlternateContent>"
    );
    patch(
        &mut p,
        SLIDE,
        "{{#inline}}copy_here{{/inline}}",
        &format!("{{{{#inline}}}}</a:t></a:r>{ac}<a:r><a:t>{{{{/inline}}}}"),
    );
    patch(&mut p, SLIDE, "<a:r><a:t>copy_paragraph</a:t></a:r>", &ac);
    let t = analyze_pkg(&p);
    error_at(&t, ProblemCode::SectionCopy, 0);
    error_at(&t, ProblemCode::SectionCopy, 2);
}

#[test]
fn paragraph_range_targets_refuse_section_copies() {
    let mut p = pkg(deck(&[&["{{#loop}}\ncopy\n{{/loop}}"]]));
    patch(
        &mut p,
        SLIDE,
        "</p:sld>",
        "<p:timing><p:tnLst><p:spTgt spid=\"2\"><p:txEl><p:pRg st=\"0\" end=\"2\"/></p:txEl></p:spTgt></p:tnLst></p:timing></p:sld>",
    );
    let t = analyze_pkg(&p);
    error_at(&t, ProblemCode::SectionCopy, 0);
    error_at(&t, ProblemCode::SectionCopy, 1);
}

#[test]
fn comment_anchors_lock_tags() {
    let mut p = pkg(deck(&[&["{{locked}}", "{{free}}"]]));
    p.add_related_part(
        Some(SLIDE),
        "http://schemas.microsoft.com/office/2018/10/relationships/comments",
        ooxml_core::PartNameRequest::Exact("ppt/comments/modernComment1.xml".into()),
        "application/vnd.ms-powerpoint.comments+xml",
        br#"<p188:cmLst xmlns:p188="http://schemas.microsoft.com/office/powerpoint/2018/8/main" xmlns:ac="http://schemas.microsoft.com/office/drawing/2013/main/command"><p188:cm><ac:txMkLst><ac:spMk id="2"/><ac:txMk cp="0" len="2"/></ac:txMkLst></p188:cm></p188:cmLst>"#.to_vec(),
    ).unwrap();
    let t = analyze_pkg(&p);
    let problem = error_at(&t, ProblemCode::LockedText, 0);
    assert_eq!(problem.shape, Some(2));
    assert!(problem.message.contains("comment"), "{problem:?}");
    assert!(
        !t.problems().iter().any(|p| p.shape == Some(3)),
        "{:?}",
        t.problems()
    );
}

#[test]
fn table_cells_are_separate_bodies_and_merged_cells_are_locked() {
    let mut p = pkg(deck(&[&[]]));
    patch(
        &mut p,
        SLIDE,
        "</p:spTree>",
        r#"
        <p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
          <p:xfrm><a:off x="0" y="0"/><a:ext cx="200" cy="100"/></p:xfrm>
          <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl>
            <a:tblPr/><a:tblGrid><a:gridCol w="100"/><a:gridCol w="100"/></a:tblGrid>
            <a:tr h="100">
              <a:tc gridSpan="2"><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{{#loop}}</a:t></a:r><a:r><a:t>{{first}}</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>
              <a:tc hMerge="1"><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{{/loop}}</a:t></a:r><a:r><a:t>{{second}}</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>
            </a:tr>
          </a:tbl></a:graphicData></a:graphic>
        </p:graphicFrame></p:spTree>"#,
    );
    let t = analyze_pkg(&p);
    assert_eq!(error_at(&t, ProblemCode::LockedText, 0).shape, Some(2));
    error_at(&t, ProblemCode::UnclosedSection, 0);
    error_at(&t, ProblemCode::UnopenedSection, 0);
    let fields = &t.layouts()[0].fields;
    assert_eq!(
        fields
            .iter()
            .find(|field| field.name == "first")
            .unwrap()
            .occurrences[0]
            .cell,
        Some((0, 0))
    );
    assert_eq!(
        fields
            .iter()
            .find(|field| field.name == "second")
            .unwrap()
            .occurrences[0]
            .cell,
        Some((0, 1))
    );
}

#[test]
fn empty_cached_fields_still_participate_in_tag_and_copy_checks() {
    let mut p = pkg(deck(&[&["{{tag}}\n{{#loop}}{{/loop}}"]]));
    patch(
        &mut p,
        SLIDE,
        "{{tag}}",
        "{{ta</a:t></a:r><a:fld id=\"{1}\"><a:t/></a:fld><a:r><a:t>g}}",
    );
    patch(
        &mut p,
        SLIDE,
        "{{#loop}}{{/loop}}",
        "{{#loop}}</a:t></a:r><a:fld id=\"{2}\"><a:t/></a:fld><a:r><a:t>{{/loop}}",
    );
    let t = analyze_pkg(&p);
    error_at(&t, ProblemCode::FieldInTag, 0);
    error_at(&t, ProblemCode::SectionCopy, 1);
}

#[test]
fn duplicate_directives_point_to_each_repeated_paragraph() {
    let t = analyze(with_notes(
        &["{{#list}}{{text}}{{/list}}"],
        "layout: first\ndescription: original\nlist.text: initial\nlayout：second\nlist.text (text): ignored\ndescription: later\nlist.text: third",
    ));
    assert_eq!(t.problems().len(), 4, "{:?}", t.problems());
    for paragraph in [3, 4, 5, 6] {
        error_at(&t, ProblemCode::DuplicateDirective, paragraph);
    }
    let layout = &t.layouts()[0];
    assert_eq!(layout.name, "first");
    assert_eq!(layout.description.as_deref(), Some("original"));
    let FieldType::ObjectList(fields) = &layout.fields[0].ty else {
        panic!("expected object list");
    };
    assert_eq!(fields[0].description.as_deref(), Some("initial"));
}

#[test]
fn fields_and_item_properties_follow_first_tag_occurrence() {
    let t = analyze(with_notes(
        &[
            "{{zulu}} {{beta}}\n{{#items}}{{zeta}}{{/items}}",
            "{{alpha}} {{#items}}{{aardvark}}{{zeta}}{{/items}}",
        ],
        "{{alpha_notes}} {{beta}}",
    ));
    assert!(t.problems().is_empty(), "{:?}", t.problems());
    assert_eq!(
        schema(&t.layouts()[0].fields),
        "zulu:Text,beta:Text,items:ObjectList{zeta:Text,aardvark:Text},alpha:Text,alpha_notes:Text"
    );
}

mod data_validation {
    use super::*;
    use ooxml_pptx::template::{Data, DataError, DataErrorCode as Code, SlideData, Value};

    fn slide(layout: &str, values: Vec<(String, Value)>) -> SlideData {
        SlideData {
            layout: layout.into(),
            values,
        }
    }

    fn text(key: &str, value: &str) -> (String, Value) {
        (key.into(), Value::Text(value.into()))
    }

    fn codes(errors: &[DataError]) -> Vec<(&str, Code)> {
        errors.iter().map(|e| (e.path.as_str(), e.code)).collect()
    }

    fn points() -> Template {
        analyze(with_notes(
            &[
                "{{title}}",
                "{{#vip}}VIP{{/vip}}",
                "{{#points}}\n{{head}}\n{{#details}}{{.}}{{/details}}\n{{/points}}",
            ],
            "layout: points\ndescription: <layout description>\ntitle: <field description>",
        ))
    }

    #[test]
    fn validates_every_path_including_nested_duplicates() {
        let t = points();
        assert!(t.problems().is_empty(), "{:?}", t.problems());
        let valid = || {
            slide(
                "points",
                vec![
                    text("title", "Agenda"),
                    ("vip".into(), Value::Bool(false)),
                    (
                        "points".into(),
                        Value::List(vec![Value::Object(vec![
                            text("head", ""),
                            ("details".into(), Value::List(vec![])),
                        ])]),
                    ),
                ],
            )
        };
        assert!(
            t.validate(&Data {
                slides: vec![valid()]
            })
            .is_empty()
        );

        let bad = slide(
            "points",
            vec![
                text("title", "bad\u{B}"),
                text("title", "also bad\u{FFFE}"),
                text("a~/b", "extra"),
                (
                    "points".into(),
                    Value::List(vec![
                        Value::Bool(true),
                        Value::Object(vec![
                            ("head".into(), Value::Bool(false)),
                            text("head", "Duplicate"),
                            (
                                "details".into(),
                                Value::List(vec![Value::Text(String::new())]),
                            ),
                        ]),
                    ]),
                ),
            ],
        );
        let errors = t.validate(&Data {
            slides: vec![valid(), slide("Points", vec![]), valid(), bad],
        });
        assert_eq!(
            codes(&errors),
            [
                ("/slides/1/layout", Code::UnknownLayout),
                ("/slides/3/title", Code::DuplicateKey),
                ("/slides/3/points/1/head", Code::DuplicateKey),
                ("/slides/3/vip", Code::MissingKey),
                ("/slides/3/title", Code::InvalidChar),
                ("/slides/3/title", Code::InvalidChar),
                ("/slides/3/a~0~1b", Code::UnknownKey),
                ("/slides/3/points/0", Code::WrongType),
                ("/slides/3/points/1/head", Code::WrongType),
                ("/slides/3/points/1/details/0", Code::EmptyListItem),
            ]
        );
        assert_eq!(
            codes(&t.validate(&Data { slides: vec![] })),
            [("/slides", Code::NoSlides)]
        );
    }

    #[test]
    fn single_line_checks_all_line_endings() {
        let mut p = pkg(deck(&[&["{{link}} trailing\n{{plain}}"]]));
        patch(
            &mut p,
            SLIDE,
            "<a:t>{{link}}",
            "<a:rPr><a:hlinkClick action=\"ppaction://hlinkshowjump?jump=endshow\"/></a:rPr><a:t>{{link}}",
        );
        let t = analyze_pkg(&p);
        for value in ["a\nb", "a\r\nb", "a\rb"] {
            let data = Data {
                slides: vec![slide(
                    "slide1",
                    vec![text("link", value), text("plain", value)],
                )],
            };
            assert_eq!(
                codes(&t.validate(&data)),
                [("/slides/0/link", Code::LineBreakInSingleLine)],
            );
        }
        #[cfg(feature = "json")]
        {
            let schema: serde_json::Value = serde_json::from_str(&t.json_schema()).unwrap();
            let fields = &schema["properties"]["slides"]["items"]["anyOf"][0]["properties"];
            assert_eq!(fields["link"]["description"], "Use a single line.");
            assert!(fields["plain"].get("description").is_none());
            assert_eq!(
                codes(&t.validate_json(
                    r#"{"slides":[{"layout":"slide1","link":"a\u0001\n","plain":"b"}]}"#
                )),
                [
                    ("/slides/0/link", Code::InvalidChar),
                    ("/slides/0/link", Code::LineBreakInSingleLine),
                ]
            );
        }
    }

    #[test]
    fn zero_slides_is_a_template_problem() {
        let template = analyze(deck(&[]));
        assert!(template.layouts().is_empty());
        let [problem] = template.problems() else {
            panic!("{:?}", template.problems())
        };
        assert_eq!(
            (problem.code, problem.severity, problem.slide),
            (ProblemCode::NoLayouts, Severity::Error, 0)
        );
        assert_eq!(
            codes(&template.validate(&Data { slides: vec![] })),
            [("", Code::TemplateProblem), ("/slides", Code::NoSlides),]
        );
        #[cfg(feature = "json")]
        {
            let schema: serde_json::Value = serde_json::from_str(&template.json_schema()).unwrap();
            assert_eq!(
                schema["properties"]["slides"],
                serde_json::json!({
                    "type": "array",
                    "description": "The template has no layouts; no data is valid.",
                })
            );
            let rebuilt = Template::from_info_json(&template.info_json()).unwrap();
            assert_eq!(
                rebuilt.validate(&Data { slides: vec![] }),
                template.validate(&Data { slides: vec![] })
            );
        }
    }

    #[cfg(feature = "json")]
    mod json_api {
        use super::*;
        use serde_json::{Value as Json, json};

        #[test]
        fn parses_objects_in_input_order() {
            let t = analyze(deck(&[&["{{見出し}}\n{{補足}}"]]));
            let data = Data::from_json(
                r#"{"slides":[{"layout":"slide1","補足":"notes","見出し":"title"}]}"#,
            )
            .unwrap();
            assert_eq!(
                data.slides[0].values,
                [text("補足", "notes"), text("見出し", "title")]
            );
            assert!(t.validate(&data).is_empty());
            let schema: Json = serde_json::from_str(&t.json_schema()).unwrap();
            let layout = &schema["properties"]["slides"]["items"]["anyOf"][0];
            assert_eq!(layout["required"], json!(["layout", "見出し", "補足"]));
            assert_eq!(
                layout["properties"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                ["layout", "見出し", "補足"],
            );
            check_keywords(&schema);
        }

        #[test]
        fn parses_all_json_errors_with_pointers() {
            assert_eq!(
                codes(&Data::from_json("{").unwrap_err()),
                [("", Code::InvalidJson)]
            );
            assert_eq!(
                codes(&Data::from_json("{}").unwrap_err()),
                [("/slides", Code::MissingKey)]
            );
            let errors = Data::from_json(
                r#"{
                "slides": [
                    {"layout":"points","layout":"points","title":1,"title":null,
                     "points":[{"~/":true,"~\u002f":false}]},
                    {"title":0},
                    false,
                    {"layout":null}
                ],
                "extra":{}
            }"#,
            )
            .unwrap_err();
            assert_eq!(
                codes(&errors),
                [
                    ("/slides/0/layout", Code::DuplicateKey),
                    ("/slides/0/title", Code::DuplicateKey),
                    ("/slides/0/points/0/~0~1", Code::DuplicateKey),
                    ("/slides/0/title", Code::WrongType),
                    ("/slides/0/title", Code::WrongType),
                    ("/slides/1/title", Code::WrongType),
                    ("/slides/1/layout", Code::MissingKey),
                    ("/slides/2", Code::WrongType),
                    ("/slides/3/layout", Code::WrongType),
                    ("/extra", Code::UnknownKey),
                ]
            );
        }

        #[test]
        fn validates_json_shape_and_fields_together() {
            let t = analyze(with_notes(&["{{title}}\n{{subtitle}}"], "layout: cover"));
            for (source, expected) in [
                (
                    r#"{"slides":[{"layout":"cover","title":1,"subtitle":"b"}]}"#,
                    vec![("/slides/0/title", Code::WrongType)],
                ),
                (
                    r#"{"slides":[{"layout":"cover","title":"a","extra":1}]}"#,
                    vec![
                        ("/slides/0/extra", Code::UnknownKey),
                        ("/slides/0/subtitle", Code::MissingKey),
                    ],
                ),
                (
                    r#"{"slides":[{"layout":"cover","title":"a"}]}"#,
                    vec![("/slides/0/subtitle", Code::MissingKey)],
                ),
                (
                    r#"{"slides":[null,{"layout":"cover","title":"a"},{"layout":null},{}]}"#,
                    vec![
                        ("/slides/0", Code::WrongType),
                        ("/slides/2/layout", Code::WrongType),
                        ("/slides/3/layout", Code::MissingKey),
                        ("/slides/1/subtitle", Code::MissingKey),
                    ],
                ),
                (
                    r#"{"slides":[{"layout":"cover","title":1,"title":null,"subtitle":"b"}]}"#,
                    vec![("/slides/0/title", Code::DuplicateKey)],
                ),
                ("{", vec![("", Code::InvalidJson)]),
            ] {
                assert_eq!(codes(&t.validate_json(source)), expected, "{source}");
            }
        }

        #[test]
        fn json_validation_preserves_all_template_problems() {
            let t = analyze(deck(&[&["{{a"], &["{{b"]]));
            let source = r#"{"slides":[{"layout":"slide1"}]}"#;
            let expected = t.validate(&Data::from_json(source).unwrap());
            assert_eq!(codes(&expected), [("", Code::TemplateProblem); 2]);
            assert_eq!(t.validate_json(source), expected);

            let errors = t.validate_json("[]");
            assert_eq!(errors[0].code, Code::WrongType);
            assert_eq!(errors[0].path, "");
            assert_eq!(&errors[1..], expected.as_slice());
        }

        #[test]
        fn json_validation_reports_only_the_unknown_key_for_unsupported_descendants() {
            let t = points();
            for (source, path) in [
                (
                    r#"{"slides":[{"layout":"points","title":"a","vip":false,"points":[],
                                  "extra":{"a":null,"b":[1]}}]}"#,
                    "/slides/0/extra",
                ),
                (
                    r#"{"slides":[{"layout":"points","title":"a","vip":false,
                                  "points":[{"head":"a","details":[],"extra/~":{"q":null}}]}]}"#,
                    "/slides/0/points/0/extra~1~0",
                ),
            ] {
                assert_eq!(codes(&t.validate_json(source)), [(path, Code::UnknownKey)]);
            }
        }

        #[test]
        fn validates_json_list_items_at_their_original_indices() {
            let t = points();
            let errors = t.validate_json(
                r#"{"slides":[{"layout":"points","title":"a","points":[null,{}],"vip":false},
                              {"layout":"points","title":"b","vip":false}]}"#,
            );
            assert_eq!(
                codes(&errors),
                [
                    ("/slides/0/points/0", Code::WrongType),
                    ("/slides/0/points/1/head", Code::MissingKey),
                    ("/slides/0/points/1/details", Code::MissingKey),
                    ("/slides/1/points", Code::MissingKey),
                ]
            );
        }

        fn check_keywords(schema: &Json) {
            for (key, value) in schema.as_object().unwrap() {
                match key.as_str() {
                    "type" | "required" | "enum" | "description" => {}
                    "additionalProperties" => assert_eq!(*value, json!(false)),
                    "properties" => {
                        for value in value.as_object().unwrap().values() {
                            check_keywords(value);
                        }
                    }
                    "items" => check_keywords(value),
                    "anyOf" => {
                        for value in value.as_array().unwrap() {
                            check_keywords(value);
                        }
                    }
                    _ => panic!("Unexpected keyword {key}"),
                }
            }
        }

        #[test]
        fn schema_matches_adr_and_info_roundtrips() {
            let t = points();
            let schema: Json = serde_json::from_str(&t.json_schema()).unwrap();
            check_keywords(&schema);
            let expected: Json = serde_json::from_str(r#"{
              "type": "object", "required": ["slides"], "additionalProperties": false,
              "properties": { "slides": { "type": "array", "items": { "anyOf": [
                { "type": "object", "description": "<layout description>",
                  "required": ["layout", "title", "vip", "points"], "additionalProperties": false,
                  "properties": {
                    "layout": { "type": "string", "enum": ["points"] },
                    "title": { "type": "string", "description": "<field description>" },
                    "vip": { "type": "boolean" },
                    "points": { "type": "array", "items": {
                      "type": "object", "required": ["head", "details"], "additionalProperties": false,
                      "properties": {
                        "head": { "type": "string" },
                        "details": { "type": "array", "items": { "type": "string", "description": "non-empty" } }
                      } } }
                  } }
              ] } } }
            }"#).unwrap();
            assert_eq!(schema, expected);

            let info = t.info_json();
            let json: Json = serde_json::from_str(&info).unwrap();
            assert_eq!(json["schema"], expected);
            assert_eq!(
                json["layouts"][0]["fields"],
                json!([
                    {"name":"title","type":"text","description":"<field description>","singleLine":false},
                    {"name":"vip","type":"bool","singleLine":false},
                    {"name":"points","type":"objectList","singleLine":false,"properties":[
                        {"name":"head","type":"text","singleLine":false},
                        {"name":"details","type":"textList","singleLine":false}
                    ]}
                ])
            );
            assert_eq!(json["layouts"][0]["slideLayout"]["type"], "blank");
            assert_eq!(json["problems"], json!([]));
            let rebuilt = Template::from_info_json(&info).unwrap();
            assert_eq!(rebuilt.info_json(), info);
            for (source, valid) in [
                (
                    r#"{"slides":[{"layout":"points","title":"Agenda","vip":true,"points":[{"head":"A","details":["B"]}]}]}"#,
                    true,
                ),
                (
                    r#"{"slides":[{"layout":"points","title":"Agenda","vip":"yes","points":[{"details":[""]}]}]}"#,
                    false,
                ),
            ] {
                let data = Data::from_json(source).unwrap();
                let expected = t.validate(&data);
                assert_eq!(expected.is_empty(), valid);
                assert_eq!(rebuilt.validate(&data), expected);
            }
            assert!(Template::from_info_json("{}").is_err());
        }

        fn assert_invalid_info(info: &Json, reason: &str) {
            let error = Template::from_info_json(&info.to_string()).unwrap_err();
            std::assert_matches!(error, ooxml_pptx::Error::InvalidTemplateInfo(message)
                if message.contains(reason));
        }

        #[test]
        fn info_rejects_unknown_members() {
            let t = analyze(with_notes(
                &["{{broken", "{{#points}}{{head}}{{/points}}"],
                "layout: points",
            ));
            let info: Json = serde_json::from_str(&t.info_json()).unwrap();
            for path in [
                "",
                "/layouts/0",
                "/layouts/0/slideLayout",
                "/layouts/0/fields/0",
                "/layouts/0/fields/0/properties/0",
                "/problems/0",
            ] {
                let mut bad = info.clone();
                bad.pointer_mut(path).unwrap()["bogus"] = json!(true);
                assert_invalid_info(&bad, "unknown field `bogus`");
            }
        }

        #[test]
        fn info_rejects_duplicate_layouts_and_fields_in_the_same_scope() {
            let t = points();
            let info: Json = serde_json::from_str(&t.info_json()).unwrap();
            for (path, reason) in [
                ("/layouts", "duplicate layout"),
                ("/layouts/0/fields", "duplicate field"),
                ("/layouts/0/fields/2/properties", "duplicate field"),
            ] {
                let mut bad = info.clone();
                let items = bad.pointer_mut(path).unwrap().as_array_mut().unwrap();
                items.push(items[0].clone());
                assert_invalid_info(&bad, reason);
            }
            let mut distinct_scopes = info.clone();
            distinct_scopes["layouts"][0]["fields"][2]["properties"][0]["name"] = json!("title");
            assert!(Template::from_info_json(&distinct_scopes.to_string()).is_ok());
        }

        #[test]
        fn info_requires_schema_object_and_matching_field_properties() {
            let mut info: Json = serde_json::from_str(&points().info_json()).unwrap();
            for malformed in [Json::Null, json!([]), json!("schema")] {
                let mut bad = info.clone();
                bad["schema"] = malformed;
                assert_invalid_info(&bad, "expected a map");
            }
            info["layouts"][0]["fields"][2]
                .as_object_mut()
                .unwrap()
                .remove("properties");
            assert_invalid_info(&info, "must have properties");
        }

        #[test]
        fn schema_keeps_layout_enum_when_a_field_uses_the_reserved_name() {
            let t = analyze(deck(&[&["{{layout}} {{b}}"]]));
            assert!(
                t.problems()
                    .iter()
                    .any(|p| p.code == ProblemCode::ReservedName)
            );
            let schema: Json = serde_json::from_str(&t.json_schema()).unwrap();
            let layout = &schema["properties"]["slides"]["items"]["anyOf"][0];
            assert_eq!(
                layout["properties"]["layout"],
                json!({
                    "type": "string", "enum": ["slide1"],
                })
            );
            assert_eq!(layout["required"], json!(["layout", "b"]));
        }

        #[test]
        fn info_preserves_problem_locations_and_severity() {
            let t = analyze(with_notes(&["{{broken", "{{title}}"], "title(bool):"));
            let info = t.info_json();
            let json: Json = serde_json::from_str(&info).unwrap();
            let problems = json["problems"].as_array().unwrap();
            assert!(
                problems.iter().any(|p| p["severity"] == "error"
                    && p["shape"].is_u64()
                    && p["paragraph"] == 0)
            );
            assert!(problems.iter().any(|p| p["severity"] == "warning"));
            let rebuilt = Template::from_info_json(&info).unwrap();
            assert_eq!(rebuilt.problems(), t.problems());
        }
    }
}

fn slide_data(layout: &str, values: &[(&str, Value)]) -> SlideData {
    SlideData {
        layout: layout.into(),
        values: values
            .iter()
            .map(|(key, value)| ((*key).into(), value.clone()))
            .collect(),
    }
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn render_package(pkg: &Package, slides: Vec<SlideData>) -> Vec<u8> {
    let bytes = pkg.to_bytes().unwrap();
    let template = Template::analyze(&bytes).unwrap();
    assert!(
        template
            .problems()
            .iter()
            .all(|problem| problem.severity == Severity::Warning),
        "{:?}",
        template.problems()
    );
    template.render(&bytes, &Data { slides }).unwrap()
}

#[test]
fn render_uses_analyzed_positions_and_keeps_literal_values() {
    let pkg = pkg(with_notes(
        &["{{title}} / {{subtitle}} / {{third}}"],
        "layout: story\nSpeaker notes\n{{note}}",
    ));
    let bytes = render_package(
        &pkg,
        vec![slide_data(
            "story",
            &[
                ("title", text("{{subtitle}}")),
                ("subtitle", text("{{/points}}")),
                ("third", text("{{#x}}")),
                ("note", text("layout: x")),
            ],
        )],
    );
    let mut out = Presentation::from_bytes(bytes).unwrap();
    let slide = out.slide(0).unwrap();
    assert_eq!(
        slide.shapes()[0].text_body().unwrap().text(),
        "{{subtitle}} / {{/points}} / {{#x}}"
    );
    assert_eq!(
        out.notes(0).unwrap().unwrap().body().unwrap().text(),
        "Speaker notes\nlayout: x"
    );
}

#[test]
fn render_split_tag_keeps_first_format_and_encodes_line_breaks_and_empty_values() {
    let mut pkg = pkg(deck(&[&["{{title}}\n{{other}}{{empty}}suffix\n{{alone}}"]]));
    patch(
        &mut pkg,
        SLIDE,
        "<a:t>{{title}}</a:t>",
        r#"<a:rPr lang="en-US" b="1"/><a:t>{{</a:t></a:r><a:r><a:rPr lang="ja-JP" altLang="en-US" b="1"/><a:t>title</a:t></a:r><a:r><a:rPr dirty="0" b="1"/><a:t>}}!</a:t>"#,
    );
    // Give the empty slot its own run so we can inspect it next to other runs.
    patch(
        &mut pkg,
        SLIDE,
        "{{other}}{{empty}}suffix",
        "{{other}}</a:t></a:r><a:r><a:t>{{empty}}</a:t></a:r><a:r><a:t>suffix",
    );
    let bytes = render_package(
        &pkg,
        vec![slide_data(
            "slide1",
            &[
                ("title", text("first\r\nsecond\rthird\nfourth")),
                ("other", text("other")),
                ("empty", text("")),
                ("alone", text("")),
            ],
        )],
    );
    let mut out = Presentation::from_bytes(bytes).unwrap();
    let slide = out.slide(0).unwrap();
    let shapes = slide.shapes();
    let paragraphs = shapes[0].text_body().unwrap().paragraphs();
    assert_eq!(
        paragraphs[0].text(),
        "first\u{b}second\u{b}third\u{b}fourth!"
    );
    let runs = paragraphs[0].runs();
    assert_eq!(
        runs[0]
            .raw()
            .elements()
            .next()
            .unwrap()
            .attr(QName::new("", "lang")),
        Some("en-US")
    );
    assert_eq!(
        runs[0]
            .raw()
            .elements()
            .next()
            .unwrap()
            .attr(QName::new("", "b")),
        Some("1")
    );
    assert_eq!(runs[4].text(), "!");
    assert_eq!(
        paragraphs[1]
            .runs()
            .iter()
            .map(|r| r.text())
            .collect::<Vec<_>>(),
        ["other", "", "suffix"]
    );
    assert_eq!(paragraphs[2].runs().len(), 1);
    assert_eq!(paragraphs[2].text(), "");
}

#[test]
fn render_nested_paragraph_sections_and_keep_first_empty_paragraph() {
    let mut src = pkg(deck(&[&[
        "{{#points}}\n{{head}}\n{{#details}}\n{{.}}\n{{/details}}\n{{/points}}",
    ]]));
    patch(
        &mut src,
        SLIDE,
        "<a:p><a:r><a:t>{{.}}",
        r#"<a:p><a:pPr lvl="1"/><a:r><a:t>{{.}}"#,
    );
    patch(
        &mut src,
        SLIDE,
        "<a:p><a:r><a:t>{{#points}}",
        r#"<a:p><a:pPr lvl="2"/><a:r><a:t>{{#points}}"#,
    );
    patch(
        &mut src,
        SLIDE,
        "{{#points}}</a:t></a:r></a:p>",
        r#"{{#points}}</a:t></a:r><a:endParaRPr lang="ja-JP"/></a:p>"#,
    );
    let points = Value::List(vec![
        Value::Object(vec![
            ("head".into(), text("A")),
            ("details".into(), Value::List(vec![text("a1"), text("a2")])),
        ]),
        Value::Object(vec![
            ("head".into(), text("B")),
            ("details".into(), Value::List(vec![])),
        ]),
    ]);
    let bytes = render_package(
        &src,
        vec![
            slide_data("slide1", &[("points", points)]),
            slide_data("slide1", &[("points", Value::List(vec![]))]),
        ],
    );
    let mut out = Presentation::from_bytes(bytes).unwrap();
    for (slide_index, want) in [
        vec![
            ("A", None),
            ("a1", Some("1")),
            ("a2", Some("1")),
            ("B", None),
        ],
        vec![("", Some("2"))],
    ]
    .into_iter()
    .enumerate()
    {
        let slide = out.slide(slide_index).unwrap();
        let shapes = slide.shapes();
        let paragraphs = shapes[0].text_body().unwrap().paragraphs();
        assert_eq!(paragraphs.len(), want.len());
        for (p, (content, level)) in paragraphs.iter().zip(want) {
            assert_eq!(p.text(), content);
            let properties = p
                .raw()
                .elements()
                .find(|child| child.name().local() == "pPr");
            assert_eq!(
                properties.and_then(|pr| pr.attr(QName::new("", "lvl"))),
                level
            );
        }
        if slide_index == 1 {
            assert!(paragraphs[0].runs().is_empty());
            assert_eq!(
                paragraphs[0]
                    .raw()
                    .elements()
                    .last()
                    .unwrap()
                    .name()
                    .local(),
                "endParaRPr"
            );
        }
    }
}

#[test]
fn render_inline_sections_and_inverted_sections() {
    let src = pkg(deck(&[&[
        "前{{#tags}}[{{.}}]、{{/tags}}{{^tags}}なし{{/tags}}{{#vip}}（重要）{{/vip}}{{^vip}}（通常）{{/vip}}後",
    ]]));
    let bytes = render_package(
        &src,
        vec![
            slide_data(
                "slide1",
                &[
                    ("tags", Value::List(vec![text("一"), text("二")])),
                    ("vip", Value::Bool(true)),
                ],
            ),
            slide_data(
                "slide1",
                &[("tags", Value::List(vec![])), ("vip", Value::Bool(false))],
            ),
        ],
    );
    let mut out = Presentation::from_bytes(bytes).unwrap();
    for (index, want) in ["前[一]、[二]、（重要）後", "前なし（通常）後"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            out.slide(index).unwrap().shapes()[0]
                .text_body()
                .unwrap()
                .text(),
            want
        );
    }
}

#[test]
fn render_leaves_one_empty_notes_paragraph_when_all_directives_are_removed() {
    let src = pkg(with_notes(&[], "layout: story\ndescription: just a name"));
    let bytes = render_package(&src, vec![slide_data("story", &[])]);
    let mut out = Presentation::from_bytes(bytes).unwrap();
    let notes = out.notes(0).unwrap().unwrap();
    let paragraphs = notes.body().unwrap().paragraphs();
    assert_eq!(paragraphs.len(), 1);
    assert!(paragraphs[0].runs().is_empty());
}

const VIEW: &str = "ppt/viewProps.xml";
const VIEW_RELS: &str = "ppt/_rels/viewProps.xml.rels";

fn add_view_relationship(pkg: &mut Package, outline: bool) -> String {
    let prefix = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let (ty, target) = if outline {
        (format!("{prefix}/slide"), Target::Part(SLIDE.into()))
    } else {
        (
            format!("{prefix}/hyperlink"),
            Target::External("https://example.invalid/".into()),
        )
    };
    let mut plan = RegistryPlan::new(pkg);
    let id = plan.add_relationship(pkg, Some(VIEW), &ty, target).unwrap();
    pkg.apply(plan).unwrap();
    id
}

#[test]
fn render_view_props_matches_delete_slide_when_it_references_a_template() {
    let mut src = pkg(deck(&[&[]]));
    let id = add_view_relationship(&mut src, true);
    patch(
        &mut src,
        VIEW,
        "<p:gridSpacing",
        &format!(
            r#"<p:outlineViewPr><p:cViewPr><p:scale><a:sx n="1" d="1"/><a:sy n="1" d="1"/></p:scale><p:origin x="0" y="0"/></p:cViewPr><p:sldLst><p:sld r:id="{id}" collapse="1"/></p:sldLst></p:outlineViewPr><p:gridSpacing"#
        ),
    );
    let mut reference = Presentation::from_bytes(src.to_bytes().unwrap()).unwrap();
    reference.delete_slide(0).unwrap();
    let reference = pkg(reference);
    let result =
        Package::from_bytes(render_package(&src, vec![slide_data("slide1", &[])])).unwrap();
    for part in [VIEW, VIEW_RELS] {
        assert_ne!(
            src.read_part(part).unwrap(),
            reference.read_part(part).unwrap()
        );
        assert_eq!(
            result.read_part(part).unwrap(),
            reference.read_part(part).unwrap()
        );
    }
}

#[test]
fn render_view_props_is_byte_identical_without_outline_references() {
    let mut src = pkg(deck(&[&[]]));
    add_view_relationship(&mut src, false);
    let result =
        Package::from_bytes(render_package(&src, vec![slide_data("slide1", &[])])).unwrap();
    for part in [VIEW, VIEW_RELS] {
        assert_eq!(
            src.read_part(part).unwrap(),
            result.read_part(part).unwrap()
        );
    }
}

#[test]
fn render_rejects_invalid_data_and_different_input_bytes_without_changes() {
    let input = deck(&[&["{{title}}"]]).to_bytes().unwrap();
    let before = input.clone();
    let template = Template::analyze(&input).unwrap();
    let invalid = Data {
        slides: vec![slide_data("slide1", &[])],
    };
    std::assert_matches!(
        template.render(&input, &invalid),
        Err(Error::InvalidData(errors)) if errors == template.validate(&invalid)
    );
    assert_eq!(input, before);
    let valid = Data {
        slides: vec![slide_data("slide1", &[("title", text("done"))])],
    };
    let different = deck(&[&["{{title}}!"]]).to_bytes().unwrap();
    let different_before = different.clone();
    std::assert_matches!(
        template.render(&different, &valid),
        Err(Error::TemplateMismatch)
    );
    assert_eq!(different, different_before);
    #[cfg(feature = "json")]
    {
        let reconstructed = Template::from_info_json(&template.info_json()).unwrap();
        std::assert_matches!(
            reconstructed.render(&input, &valid),
            Err(Error::TemplateMismatch)
        );
        assert_eq!(input, before);
    }
}

#[test]
fn render_assembles_visible_copies_and_preserves_unrelated_parts() {
    let mut src = pkg(deck(&[&["{{title}}"], &["second layout"]]));
    patch(&mut src, SLIDE, "<p:sld ", "<p:sld show=\"0\" ");
    patch(
        &mut src,
        "docProps/app.xml",
        "<HiddenSlides>0",
        "<HiddenSlides>9",
    );
    patch(
        &mut src,
        MAIN,
        "</p:presentation>",
        r#"<p:extLst><p:ext uri="{521415D9-36F7-43E2-AB2F-B90AF26B5E84}"><p14:sectionLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main"><p14:section name="A" id="{A5D10CBC-8775-4521-AE02-8332358EF15D}"><p14:sldIdLst><p14:sldId id="256"/><p14:sldId id="257"/></p14:sldIdLst></p14:section></p14:sectionLst></p:ext></p:extLst></p:presentation>"#,
    );
    let props = "ppt/presProps.xml";
    patch(
        &mut src,
        props,
        "/>",
        r#"><p:showPr loop="1"><p:sldRg st="1" end="2"/></p:showPr></p:presentationPr>"#,
    );

    // This image relationship is shared with the copies of slide1.
    let mut plan = RegistryPlan::new(&src);
    let image = plan
        .add_part(
            &src,
            PartNameRequest::Exact("ppt/media/image1.png".into()),
            "image/png",
            b"opaque image bytes".as_slice(),
        )
        .unwrap();
    let layout_type =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout";
    let rels = src.relationships(SLIDE).unwrap();
    let layout_target = rels
        .by_type(layout_type)
        .find_map(|r| rels.resolve(r))
        .unwrap();
    plan.add_relationship(
        &src,
        Some(SLIDE),
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
        Target::Part(image.clone()),
    )
    .unwrap();
    src.apply(plan).unwrap();

    let bytes = render_package(
        &src,
        vec![
            slide_data("slide1", &[("title", text("first"))]),
            slide_data("slide2", &[]),
            slide_data("slide1", &[("title", text("third"))]),
        ],
    );
    let mut deck = Presentation::from_bytes(bytes.clone()).unwrap();
    assert_eq!(deck.slide_count(), 3);
    for (index, expected) in ["first", "second layout", "third"].into_iter().enumerate() {
        let slide = deck.slide(index).unwrap();
        assert_eq!(slide.document().root().attr(QName::new("", "show")), None);
        assert_eq!(slide.shapes()[0].text_body().unwrap().text(), expected);
    }
    let result = Package::from_bytes(bytes).unwrap();
    assert!(!result.contains(SLIDE));
    assert!(!result.contains("ppt/slides/slide2.xml"));
    for name in ["ppt/slides/slide3.xml", "ppt/slides/slide5.xml"] {
        let rels = result.relationships(name).unwrap();
        assert_eq!(
            rels.by_type(layout_type)
                .find_map(|r| rels.resolve(r))
                .as_deref(),
            Some(layout_target.as_str())
        );
    }
    assert!(xml(&result, "docProps/app.xml").contains("<HiddenSlides>0</HiddenSlides>"));
    assert!(!xml(&result, MAIN).contains("extLst"));
    assert!(!xml(&result, props).contains("sldRg"));
    assert!(xml(&result, props).contains("loop=\"1\""));

    for part in src.part_names() {
        if part.starts_with("ppt/slides/")
            || matches!(
                part,
                MAIN | "[Content_Types].xml"
                    | "ppt/_rels/presentation.xml.rels"
                    | "ppt/presProps.xml"
                    | "docProps/app.xml"
            )
        {
            continue;
        }
        assert_eq!(
            result.read_part(part).unwrap(),
            src.read_part(part).unwrap(),
            "{part}"
        );
    }
    assert_eq!(result.read_part(&image).unwrap(), b"opaque image bytes");
}

#[test]
fn render_nested_inline_sections_can_read_an_outer_item_after_a_repeat() {
    let source = pkg(deck(&[&[
        "{{#points}}{{head}}:{{#details}}{{.}}({{head}}){{/details}};{{/points}}",
    ]]));
    let point = |head, details| {
        Value::Object(vec![
            ("head".into(), text(head)),
            ("details".into(), Value::List(details)),
        ])
    };
    let bytes = render_package(
        &source,
        vec![slide_data(
            "slide1",
            &[(
                "points",
                Value::List(vec![
                    point("A", vec![text("a1"), text("a2")]),
                    point("B", vec![text("b")]),
                ]),
            )],
        )],
    );
    let mut out = Presentation::from_bytes(bytes).unwrap();
    assert_eq!(
        out.slide(0).unwrap().shapes()[0]
            .text_body()
            .unwrap()
            .text(),
        "A:a1(A)a2(A);B:b(B);"
    );
}

#[test]
fn render_empty_inline_section_keeps_its_containing_link_in_one_run() {
    let mut source = pkg(deck(&[&["pre{{#flag}}{{/flag}}post"]]));
    let mut plan = RegistryPlan::new(&source);
    let link = plan
        .add_relationship(
            &source,
            Some(SLIDE),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
            Target::External("https://example.invalid/".into()),
        )
        .unwrap();
    source.apply(plan).unwrap();
    patch(
        &mut source,
        SLIDE,
        "<a:t>pre",
        &format!(r#"<a:rPr><a:hlinkClick r:id="{link}"/></a:rPr><a:t>pre"#),
    );
    let bytes = render_package(
        &source,
        vec![slide_data("slide1", &[("flag", Value::Bool(true))])],
    );
    let mut out = Presentation::from_bytes(bytes).unwrap();
    let slide = out.slide(0).unwrap();
    let shapes = slide.shapes();
    let paragraphs = shapes[0].text_body().unwrap().paragraphs();
    let runs = paragraphs[0].runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].text(), "prepost");
    assert_eq!(
        runs[0]
            .raw()
            .elements()
            .next()
            .unwrap()
            .elements()
            .next()
            .unwrap()
            .name()
            .local(),
        "hlinkClick"
    );
}

#[test]
fn powerpoint_probe_renders_proofing_split_tags() {
    let bytes = manual_case::PROBE;
    let mut input = Presentation::from_bytes(bytes.to_vec()).unwrap();
    let slide = input.slide(1).unwrap();
    let shapes = slide.shapes();
    let proofing = |paragraph: ooxml_pptx::ParagraphRef<'_>| {
        paragraph
            .runs()
            .iter()
            .map(|run| {
                let props = run.raw().elements().next().unwrap();
                let attr = |name| props.attr(QName::new("", name)).map(str::to_owned);
                (
                    run.text().into_owned(),
                    attr("lang"),
                    attr("altLang"),
                    attr("dirty"),
                )
            })
            .collect::<Vec<_>>()
    };
    let expected = |text: &str, lang: &str, alt: Option<&str>, dirty: Option<&str>| {
        (
            text.into(),
            Some(lang.into()),
            alt.map(str::to_owned),
            dirty.map(str::to_owned),
        )
    };
    assert_eq!(
        proofing(shapes[0].text_body().unwrap().paragraphs()[0]),
        [
            expected("提案：", "ja-JP", Some("en-US"), None),
            expected("{{", "en-US", Some("ja-JP"), None),
            expected("タイトル", "ja-JP", Some("en-US"), None),
            expected("}}", "en-US", Some("ja-JP"), None),
        ]
    );
    assert_eq!(
        proofing(shapes[1].text_body().unwrap().paragraphs()[0]),
        [
            expected("{{#", "en-US", None, None),
            expected("bull", "en-US", Some("ja-JP"), None),
            expected("ets", "en-US", None, None),
            expected("}}", "en-US", None, Some("0")),
        ]
    );

    let bullets = shapes[1].text_body().unwrap().paragraphs();
    for (paragraph, tag) in bullets[1..3].iter().zip(["{{.}}", "{{/bullets}}"]) {
        assert_eq!(
            proofing(*paragraph),
            [expected(tag, "en-US", Some("ja-JP"), None)]
        );
    }

    let template = Template::analyze(bytes).unwrap();
    assert!(template.problems().is_empty(), "{:?}", template.problems());
    let layouts = template.layouts();
    assert_eq!(layouts.len(), 2);
    assert_eq!(layouts[0].name, "cover");
    assert_eq!(layouts[1].name, "points");
    assert_eq!(schema(&layouts[1].fields), "タイトル:Text,bullets:TextList");
    assert_eq!(
        layouts[1].fields[0].description.as_deref(),
        Some("20字以内の見出し")
    );

    let data = Data {
        slides: vec![
            slide_data(
                "cover",
                &[("title", text("計画")), ("subtitle", text("2026"))],
            ),
            slide_data(
                "points",
                &[
                    ("タイトル", text("次の一手")),
                    ("bullets", Value::List(vec![text("調査"), text("検証")])),
                ],
            ),
        ],
    };
    let mut filled = Presentation::from_bytes(template.render(bytes, &data).unwrap()).unwrap();
    assert_eq!(filled.slide_count(), 2);
    let cover = filled.slide(0).unwrap().shapes();
    assert_eq!(cover[0].text_body().unwrap().text(), "計画");
    assert_eq!(cover[1].text_body().unwrap().text(), "2026");
    let points = filled.slide(1).unwrap().shapes();
    let title = points[0].text_body().unwrap();
    assert_eq!(title.text(), "提案：次の一手");
    assert_eq!(
        proofing(title.paragraphs()[0]),
        [
            expected("提案：", "ja-JP", Some("en-US"), None),
            expected("次の一手", "en-US", Some("ja-JP"), None),
        ]
    );
    assert_eq!(
        points[1].text_body().unwrap().text(),
        "調査\n検証\n固定の行"
    );
    let bullets = points[1].text_body().unwrap().paragraphs();
    for (paragraph, value) in bullets.iter().zip(["調査", "検証"]) {
        assert_eq!(
            proofing(*paragraph),
            [expected(value, "en-US", Some("ja-JP"), None)]
        );
    }
    for index in 0..2 {
        let notes = filled.notes(index).unwrap().unwrap();
        assert!(notes.text().is_empty());
        assert!(notes.shapes().iter().filter_map(|shape| shape.text_body()).any(|body| {
            body.paragraphs().iter().flat_map(|paragraph| paragraph.items()).any(|item| {
                matches!(item, ooxml_pptx::TextItem::Field(field) if field.field_type() == Some("slidenum"))
            })
        }));
    }
}

#[test]
fn powerpoint_probe_uses_generic_creator_metadata() {
    let package = Package::from_bytes(manual_case::PROBE.to_vec()).unwrap();
    let xml = package.read_part("docProps/core.xml").unwrap();
    let document = ooxml_core::XmlDocument::parse(&xml).unwrap();
    for property in [
        QName::new("http://purl.org/dc/elements/1.1/", "creator"),
        QName::new(
            "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
            "lastModifiedBy",
        ),
    ] {
        let values = document
            .root()
            .elements()
            .filter(|node| node.is(property))
            .map(ooxml_core::RawNode::text);
        assert!(
            values.eq(["ooxml-rs"]),
            "expected one generic core property value for {}",
            property.local
        );
    }
}
