//! `Document.load` on the Rust side (ADR-0038 §4, acceptance criterion 12, Conformance (a)(b)(d)).
//! The bases are generated here from the blank document; a Word-made fixture is owner work.
use std::{collections::BTreeMap, io::Read, io::Write};

use ooxml_docx_wasm::{build, inspect};
use serde_json::{Value, json};

const CREATED: &str = "2024-02-29T23:59:59Z";
const BLANK: &[u8] = include_bytes!("../blank/blank.docx");
const SECT: &str = r#"<w:pgSz w:w="11906" w:h="16838" w:orient="portrait"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/><w:docGrid w:linePitch="360"/>"#;
const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const HEADER_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:hdr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:p><w:r><w:t>H1</w:t></w:r></w:p></w:hdr>";

fn read_all(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            (f.name().unwrap().into_owned(), data)
        })
        .collect()
}

fn part(bytes: &[u8], name: &str) -> String {
    String::from_utf8(read_all(bytes).remove(name).unwrap_or_else(|| panic!("no part {name}"))).unwrap()
}

/// The blank base with `edit(part name, text)` applied to every text part, and `extra` parts added.
fn package(edit: impl Fn(&str, String) -> String, extra: &[(&str, &str)]) -> Vec<u8> {
    let mut parts = read_all(BLANK);
    for (name, data) in &mut parts {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            *data = edit(name, String::from_utf8(std::mem::take(data)).unwrap()).into_bytes();
        }
    }
    for (name, xml) in extra {
        parts.insert((*name).into(), xml.as_bytes().to_vec());
    }
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in parts {
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// The blank base with this body (sectPr included) and, when `header`, a header part that `rId20` names.
fn base(body: &str, header: bool) -> Vec<u8> {
    package(
        |name, xml| match name {
            "word/document.xml" => {
                let start = xml.find("<w:body>").unwrap();
                format!("{}<w:body>{body}</w:body></w:document>", &xml[..start])
            }
            "[Content_Types].xml" if header => xml.replace(
                "</Types>",
                "<Override ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\" PartName=\"/word/header1.xml\"/></Types>",
            ),
            "word/_rels/document.xml.rels" if header => xml.replace(
                "</Relationships>",
                "<Relationship Id=\"rId20\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header1.xml\"/></Relationships>",
            ),
            _ => xml,
        },
        if header { &[("word/header1.xml", HEADER_XML)] } else { &[] },
    )
}

fn with_part(bytes: &[u8], target: &str, edit: impl Fn(String) -> String) -> Vec<u8> {
    let mut parts = read_all(bytes);
    let data = parts.get_mut(target).unwrap();
    *data = edit(String::from_utf8(std::mem::take(data)).unwrap()).into_bytes();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in parts {
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

fn p(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

fn body_sect(inner: &str) -> String {
    format!("<w:sectPr>{inner}{SECT}</w:sectPr>")
}

fn plan_para(text: &str) -> Value {
    json!({"kind":"paragraph","inlines":[{"kind":"run","text":text}]})
}

fn plan(base: &[u8], sections: Value) -> Value {
    json!({"version":1,"base":{"sha256":inspect(base).unwrap().sha256},"created":CREATED,"sections":sections})
}

fn one(base: &[u8], blocks: Value) -> Value {
    plan(base, json!([{"blocks":blocks}]))
}

#[track_caller]
fn load(base: &[u8], plan: &Value) -> Vec<u8> {
    build(Some(base), &plan.to_string()).unwrap_or_else(|e| panic!("{} at {}: {}", e.code, e.path, e.message))
}

/// Criterion 3 and test (d): the refusal has the code and path, returns no bytes, and leaves the base as it was.
#[track_caller]
fn refused(base: &[u8], plan: &Value, code: &str, path: &str) {
    // `build` takes the base by shared reference and returns no bytes on `Err`, so there is nothing to compare;
    // the byte-level "base is unchanged" checks are the e2e tests' (they hand over a buffer and re-read it).
    let e = build(Some(base), &plan.to_string()).err().unwrap_or_else(|| panic!("expected {code}, got bytes"));
    assert_eq!((e.code, e.path.as_str()), (code, path), "{}", e.message);
}

fn body(bytes: &[u8]) -> String {
    let xml = part(bytes, "word/document.xml");
    xml[xml.find("<w:body>").unwrap()..].to_owned()
}

/// Every `<w:sectPr ...>...</w:sectPr>` of a body, in document order.
fn sect_prs(body: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = body[at..].find("<w:sectPr") {
        let start = at + i;
        let end = start + body[start..].find("</w:sectPr>").unwrap() + "</w:sectPr>".len();
        out.push(&body[start..end]);
        at = end;
    }
    out
}

fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

/// The word-processing paragraphs of the body: the number of `<w:p>` and `<w:p ` starts.
fn paragraphs(body: &str) -> usize {
    count(body, "<w:p>") + count(body, "<w:p ") + count(body, "<w:p/>")
}

const TABLE: &str = "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"3000\"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w=\"3000\" w:type=\"dxa\"/></w:tcPr><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>";

// ---- write gates -------------------------------------------------------------------------------

#[test]
fn write_gates_refuse_and_inspect_reports_them() {
    let plain = base(&format!("{}{}", p("a"), body_sect("")), false);
    assert!(inspect(&plain).unwrap().write_gate.ok);

    let tracked = with_part(&plain, "word/settings.xml", |x| x.replace("<w:defaultTabStop", "<w:trackRevisions/><w:defaultTabStop"));
    let protected = with_part(&plain, "word/settings.xml", |x| {
        x.replace("<w:defaultTabStop", "<w:documentProtection w:edit=\"readOnly\" w:enforcement=\"1\"/><w:defaultTabStop")
    });
    let toc = "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> TOC \\o \"1-3\" </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>toc</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>";
    let stale = base(&format!("{toc}{}{}", p("a"), body_sect("")), false);
    for (bytes, code) in [(&tracked, "TrackRevisionsOn"), (&protected, "DocumentProtected"), (&stale, "StaleFieldRisk")] {
        let info = inspect(bytes).unwrap();
        assert!(!info.write_gate.ok, "{code}");
        assert_eq!(info.write_gate.errors[0].code, code);
        refused(bytes, &one(bytes, json!([plan_para("x")])), code, "/base");
    }

    // `features.updateFields` (plan `settings.updateFields`) opts in: the setting is written, then the edits pass.
    let mut opted = one(&stale, json!([plan_para("x")]));
    opted["settings"] = json!({"updateFields": true});
    let out = load(&stale, &opted);
    assert!(part(&out, "word/settings.xml").contains("<w:updateFields w:val=\"true\"/>") || part(&out, "word/settings.xml").contains("<w:updateFields/>"));
    assert_eq!(part(&out, "word/document.xml").matches("TOC \\o").count(), 1, "the base's TOC is kept");
    // the tracked and protected bases stay refused even with the opt-in (it answers the stale-field gate only)
    for (bytes, code) in [(&tracked, "TrackRevisionsOn"), (&protected, "DocumentProtected")] {
        let mut opted = one(bytes, json!([plan_para("x")]));
        opted["settings"] = json!({"updateFields": true});
        refused(bytes, &opted, code, "/base");
    }
}

// ---- the base and the plan ---------------------------------------------------------------------

#[test]
fn a_plan_made_for_another_base_is_refused() {
    let a = base(&format!("{}{}", p("a"), body_sect("")), false);
    let b = base(&format!("{}{}", p("b"), body_sect("")), false);
    refused(&a, &one(&b, json!([plan_para("x")])), "BaseMismatch", "/base");
    // and a blank plan does not fit a loaded base
    let mut blank = one(&a, json!([plan_para("x")]));
    blank["base"] = Value::Null;
    refused(&a, &blank, "BaseMismatch", "/base");
}

#[test]
fn a_base_without_a_body_section_is_refused() {
    let no_sect = base(&format!("{}{}", p("a"), p("b")), false);
    refused(&no_sect, &one(&no_sect, json!([plan_para("x")])), "NO_SECTION_PROPERTIES", "/base");
    let ends_in_break = base(&format!("<w:p><w:pPr>{}</w:pPr></w:p>", body_sect("")), false);
    refused(&ends_in_break, &one(&ends_in_break, json!([plan_para("x")])), "NO_SECTION_PROPERTIES", "/base");
}

// ---- section appends (§4 rules 1-2) ------------------------------------------------------------

#[test]
fn a_base_ending_in_a_paragraph_keeps_its_section_in_that_paragraph() {
    let bytes = base(&format!("{}{}{}", p("first"), p("last"), body_sect("")), false);
    let out = load(&bytes, &one(&bytes, json!([plan_para("new")])));
    let body = body(&out);
    // no carrier: 2 base paragraphs + 1 appended
    assert_eq!(paragraphs(&body), 3, "{body}");
    assert!(body.contains(&format!("<w:p><w:pPr><w:sectPr>{SECT}</w:sectPr></w:pPr><w:r><w:t>last</w:t></w:r></w:p>")), "{body}");
    assert!(body.ends_with(&format!("<w:p><w:r><w:t>new</w:t></w:r></w:p>{}</w:body></w:document>", {
        let s = sect_prs(&body);
        s[1]
    })), "{body}");
    assert_eq!(sect_prs(&body).len(), 2);
    assert!(sect_prs(&body)[1].contains("<w:type w:val=\"nextPage\"/>"), "the appended section starts on a new page");
    assert!(!sect_prs(&body)[0].contains("<w:type"), "the base's section keeps its own type");
}

#[test]
fn a_base_ending_in_a_table_gets_one_empty_paragraph_to_carry_the_break() {
    let bytes = base(&format!("{}{TABLE}{}", p("first"), body_sect("")), false);
    let out = load(&bytes, &one(&bytes, json!([plan_para("new")])));
    let body = body(&out);
    assert!(body.contains(&format!("</w:tbl><w:p><w:pPr><w:sectPr>{SECT}</w:sectPr></w:pPr></w:p>")), "{body}");
    assert_eq!(paragraphs(&body), 4, "first, the cell, the carrier and the appended one: {body}");
    assert_eq!(sect_prs(&body).len(), 2);
}

#[test]
fn a_base_ending_in_a_content_control_gets_a_carrier() {
    let sdt = format!("<w:sdt><w:sdtPr/><w:sdtContent>{}</w:sdtContent></w:sdt>", p("inside"));
    let bytes = base(&format!("{}{sdt}{}", p("first"), body_sect("")), false);
    let out = load(&bytes, &one(&bytes, json!([plan_para("new")])));
    let body = body(&out);
    assert!(body.contains(&format!("</w:sdt><w:p><w:pPr><w:sectPr>{SECT}</w:sectPr></w:pPr></w:p>")), "{body}");
    assert!(body.contains("<w:t>inside</w:t>"), "the control's paragraph stays where it was");
}

#[test]
fn a_base_whose_last_paragraph_ends_a_section_gets_a_carrier() {
    // the last section (the body's) has no content of its own
    let bytes = base(&format!("{}<w:p><w:pPr><w:sectPr><w:type w:val=\"continuous\"/>{SECT}</w:sectPr></w:pPr><w:r><w:t>end</w:t></w:r></w:p>{}", p("first"), body_sect("")), false);
    let out = load(&bytes, &one(&bytes, json!([plan_para("new")])));
    let body = body(&out);
    let sects = sect_prs(&body);
    assert_eq!(sects.len(), 3, "{body}");
    assert!(sects[0].contains("continuous"), "the base's own break is untouched");
    assert_eq!(paragraphs(&body), 4, "{body}");
}

const ALT_CHUNK: &str = "<w:altChunk xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId77\"/>";
const ALT_CONTENT: &str = "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice Requires=\"w14\"><w:p><w:r><w:t>choice</w:t></w:r></w:p></mc:Choice><mc:Fallback><w:p><w:r><w:t>fallback</w:t></w:r></w:p></mc:Fallback></mc:AlternateContent>";

/// PR #978 M1: a non-paragraph last block keeps everything before it in the base's section.
#[track_caller]
fn assert_carried_after(last: &str) {
    let prefix = format!("{}{}{last}", p("first"), p("last"));
    let bytes = base(&format!("{prefix}{}", body_sect("")), false);
    let out = load(&bytes, &one(&bytes, json!([plan_para("new")])));
    let body = body(&out);
    // the base's paragraphs and the last block are byte-identical and no section break precedes the block
    assert!(body.starts_with(&format!("<w:body>{prefix}<w:p><w:pPr><w:sectPr>{SECT}</w:sectPr></w:pPr></w:p>")), "{body}");
    assert_eq!(sect_prs(&body).len(), 2, "{body}");
}

#[test]
fn a_base_ending_in_an_alt_chunk_gets_a_carrier_after_it() {
    assert_carried_after(ALT_CHUNK);
}

#[test]
fn a_base_ending_in_alternate_content_gets_a_carrier_after_it() {
    assert_carried_after(ALT_CONTENT);
}

#[test]
fn a_range_marker_after_the_last_paragraph_does_not_force_a_carrier() {
    let bytes = base(&format!("{}<w:bookmarkEnd w:id=\"1\"/>{}", p("last"), body_sect("")), false);
    let body = body(&load(&bytes, &one(&bytes, json!([plan_para("new")]))));
    assert_eq!(paragraphs(&body), 2, "{body}");
}

/// #981 n2: a marker name in another namespace is not a range marker, so the break cannot go into the paragraph before it.
#[test]
fn a_foreign_element_named_like_a_marker_forces_a_carrier() {
    for name in ["bookmarkEnd", "proofErr"] {
        let tail = format!("<x:{name} xmlns:x=\"urn:other\"/>");
        assert_carried_after(&tail);
    }
}

/// PR #978 m1: a last paragraph that cannot take the break is not a refusal; an empty paragraph carries it.
#[test]
fn a_last_paragraph_with_a_field_or_a_tracked_change_gets_a_carrier() {
    let field = "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> DATE </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>today</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>";
    let ins = "<w:p><w:pPr><w:rPr><w:ins w:id=\"90\" w:author=\"a\" w:date=\"2024-01-01T00:00:00Z\"/></w:rPr></w:pPr><w:r><w:t>tracked</w:t></w:r></w:p>";
    let change = "<w:p><w:pPr><w:jc w:val=\"center\"/><w:pPrChange w:id=\"91\" w:author=\"a\" w:date=\"2024-01-01T00:00:00Z\"><w:pPr/></w:pPrChange></w:pPr><w:r><w:t>changed</w:t></w:r></w:p>";
    for last in [field, ins, change] {
        let bytes = base(&format!("{}{last}{}", p("first"), body_sect("")), false);
        let body = body(&load(&bytes, &one(&bytes, json!([plan_para("new")]))));
        assert!(body.starts_with(&format!("<w:body>{}{last}<w:p><w:pPr><w:sectPr>{SECT}</w:sectPr></w:pPr></w:p>", p("first"))), "{body}");
        assert_eq!(sect_prs(&body).len(), 2, "{body}");
    }
}

#[test]
fn an_empty_base_body_gets_a_carrier() {
    let bytes = base(&body_sect(""), false);
    let out = load(&bytes, &one(&bytes, json!([plan_para("new")])));
    let body = body(&out);
    assert_eq!(paragraphs(&body), 2, "{body}");
    assert_eq!(sect_prs(&body).len(), 2);
}

#[test]
fn appended_sections_that_end_in_a_table_or_are_empty_get_a_paragraph() {
    let bytes = base(&format!("{}{}", p("first"), body_sect("")), false);
    let table = json!({"kind":"table","columnWidths":[3000],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"blocks":[plan_para("cell")]}]}]});
    let out = load(&bytes, &plan(&bytes, json!([{"blocks":[plan_para("a"), table]}, {"blocks":[]}])));
    let body = body(&out);
    // base break, the break after the table's section, and the body's
    assert_eq!(sect_prs(&body).len(), 3, "{body}");
    assert!(body.contains("</w:tbl><w:p><w:pPr><w:sectPr>"), "the section that ends in a table gets an empty paragraph: {body}");
    // the last appended section is empty, so it holds one empty paragraph: first, a, the cell, the table's closer, that one
    assert_eq!(paragraphs(&body), 5, "{body}");
    assert!(body.contains("</w:sectPr></w:pPr></w:p><w:p/><w:sectPr>"), "{body}");
}

#[test]
fn an_appended_section_without_blocks_holds_one_empty_paragraph() {
    let bytes = base(&format!("{}{}", p("first"), body_sect("")), false);
    let out = load(&bytes, &plan(&bytes, json!([{"blocks":[]}])));
    let body = body(&out);
    assert_eq!(paragraphs(&body), 2, "the base's paragraph and one empty one: {body}");
    assert_eq!(sect_prs(&body).len(), 2);
}

// ---- restarts are not inherited (§4 rule 3) ----------------------------------------------------

#[test]
fn restarts_are_dropped_or_kept_as_insert_section_break_does() {
    let sect = "<w:footnotePr><w:numRestart w:val=\"eachSect\"/></w:footnotePr><w:lnNumType w:countBy=\"1\" w:restart=\"newSection\"/><w:pgNumType w:start=\"5\"/>";
    // child order of w:sectPr: footnotePr, pgSz, pgMar, lnNumType, pgNumType, docGrid
    let body_xml = format!(
        "{}<w:sectPr><w:footnotePr><w:numRestart w:val=\"eachSect\"/></w:footnotePr>{}<w:lnNumType w:countBy=\"1\" w:restart=\"newSection\"/><w:pgNumType w:start=\"5\"/><w:docGrid w:linePitch=\"360\"/></w:sectPr>",
        p("a"),
        SECT.replace("<w:docGrid w:linePitch=\"360\"/>", "")
    );
    let _ = sect;
    let bytes = base(&body_xml, false);
    let out = load(&bytes, &one(&bytes, json!([plan_para("new")])));
    let body = body(&out);
    let sects = sect_prs(&body);
    assert_eq!(sects.len(), 2, "{body}");
    // the base's last section, now in a paragraph, is the earlier half: restarts kept
    assert!(sects[0].contains("w:start=\"5\"") && sects[0].contains("w:restart=\"newSection\""), "{}", sects[0]);
    // the appended section: page numbers continue, the line restart is continuous, footnote restarts stay
    assert!(!sects[1].contains("w:start="), "{}", sects[1]);
    assert!(sects[1].contains("<w:lnNumType") && sects[1].contains("w:restart=\"continuous\"") && !sects[1].contains("newSection"), "{}", sects[1]);
    assert!(sects[0].contains("eachSect") && sects[1].contains("eachSect"), "{body}");
    // a given start is written
    let mut given = one(&bytes, json!([plan_para("new")]));
    given["sections"][0]["pageNumbers"] = json!({"start": 1});
    let body = self::body(&load(&bytes, &given));
    assert!(sect_prs(&body)[1].contains("w:start=\"1\""), "{body}");
}

// ---- headers and footers (§4 rule 4) -----------------------------------------------------------

#[test]
fn inherited_and_given_header_kinds() {
    let header_ref = "<w:headerReference w:type=\"default\" r:id=\"rId20\"/>";
    let bytes = base(&format!("{}{}", p("a"), body_sect(header_ref)), true);
    // inherited: the appended section writes no reference of its own and no part is added
    let out = load(&bytes, &one(&bytes, json!([plan_para("new")])));
    let parts: Vec<_> = read_all(&out).into_keys().filter(|n| n.starts_with("word/header")).collect();
    assert_eq!(parts, ["word/header1.xml"]);
    let body_xml = body(&out);
    assert_eq!(count(sect_prs(&body_xml)[1], "<w:headerReference"), count(sect_prs(&body_xml)[0], "<w:headerReference"));

    // given: a new part and a reference in the appended section; the base's section keeps the old one
    let mut given = one(&bytes, json!([plan_para("new")]));
    given["sections"][0]["headers"] = json!({"default": {"blocks": [plan_para("H2")]}});
    given["sections"][0]["footers"] = json!({"first": {"blocks": [plan_para("F")]}});
    let out = load(&bytes, &given);
    let names: Vec<_> = read_all(&out).into_keys().filter(|n| n.starts_with("word/header") || n.starts_with("word/footer")).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    let body_xml = body(&out);
    let sects = sect_prs(&body_xml);
    assert!(sects[0].contains("r:id=\"rId20\""), "{}", sects[0]);
    assert!(sects[1].contains("<w:headerReference") && !sects[1].contains("r:id=\"rId20\""), "{}", sects[1]);
    assert!(sects[1].contains("<w:footerReference w:type=\"first\""), "{}", sects[1]);
    assert_eq!(part(&out, "word/header1.xml"), HEADER_XML, "the base's header is byte-identical");
}

#[test]
fn an_even_story_needs_the_base_to_have_even_and_odd_headers() {
    let bytes = base(&format!("{}{}", p("a"), body_sect("")), false);
    let mut even = one(&bytes, json!([plan_para("new")]));
    even["sections"][0]["headers"] = json!({"even": {"blocks": [plan_para("E")]}});
    refused(&bytes, &even, "EVEN_HEADERS_OFF", "/sections/0/headers/even");
    let mut footer = one(&bytes, json!([plan_para("new")]));
    footer["sections"][0]["footers"] = json!({"even": {"blocks": [plan_para("E")]}});
    refused(&bytes, &footer, "EVEN_HEADERS_OFF", "/sections/0/footers/even");
    // the base already has w:evenAndOddHeaders
    let on = with_part(&bytes, "word/settings.xml", |x| x.replace("<w:evenAndOddHeaders w:val=\"false\"/>", "<w:evenAndOddHeaders/>"));
    let mut even = one(&on, json!([plan_para("new")]));
    even["sections"][0]["headers"] = json!({"even": {"blocks": [plan_para("E")]}});
    let out = load(&on, &even);
    assert!(body(&out).contains("w:type=\"even\""));
    // turning them on is not a load option
    let mut turn_on = one(&bytes, json!([plan_para("new")]));
    turn_on["settings"] = json!({"evenAndOddHeaders": true});
    refused(&bytes, &turn_on, "UnsupportedInUnit", "/settings/evenAndOddHeaders");
}

// ---- styles (§4 "Styles") ----------------------------------------------------------------------

/// A Japanese Word base: Normal's id is `a`, and `List Paragraph` is only in `w:latentStyles`.
fn japanese() -> Vec<u8> {
    let plain = base(&format!("{}{}", p("a"), body_sect("")), false);
    with_part(&plain, "word/styles.xml", |x| {
        let x = x.replace("w:styleId=\"Normal\"", "w:styleId=\"a\"").replace("<w:basedOn w:val=\"Normal\"/>", "<w:basedOn w:val=\"a\"/>").replace("<w:next w:val=\"Normal\"/>", "<w:next w:val=\"a\"/>");
        let start = x.find("<w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\">").unwrap();
        let end = start + x[start..].find("</w:style>").unwrap() + "</w:style>".len();
        let x = format!("{}{}", &x[..start], &x[end..]);
        x.replace("</w:docDefaults>", "</w:docDefaults><w:latentStyles w:defLockedState=\"0\" w:count=\"1\"><w:lsdException w:name=\"List Paragraph\" w:uiPriority=\"34\" w:qFormat=\"1\"/></w:latentStyles>")
    })
}

fn style_entry(id: &str, name: &str, extra: Value) -> Value {
    let mut s = json!({"id":id,"name":name,"type":"paragraph"});
    s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    s
}

#[test]
fn a_missing_builtin_style_is_added_by_name_in_a_japanese_word_base() {
    let bytes = japanese();
    let info = inspect(&bytes).unwrap();
    assert!(info.styles.iter().any(|s| s.id == "a" && s.name.as_deref() == Some("Normal")));
    assert!(!info.styles.iter().any(|s| s.name.as_deref() == Some("List Paragraph")), "latent only");

    let mut p1 = one(&bytes, json!([{"kind":"paragraph","style":"ListParagraph","inlines":[{"kind":"run","text":"item"}]}]));
    p1["styles"] = json!({"add": [style_entry("ListParagraph", "List Paragraph", json!({"basedOn":"a","quickFormat":true,"builtin":true}))]});
    let out = load(&bytes, &p1);
    let styles = part(&out, "word/styles.xml");
    let at = styles.find("w:styleId=\"ListParagraph\"").expect("added");
    let style = &styles[at..at + styles[at..].find("</w:style>").unwrap()];
    assert!(!styles[at - 40..at].contains("customStyle") && !style.contains("customStyle"), "{style}");
    assert!(style.contains("<w:name w:val=\"List Paragraph\"/>") && style.contains("<w:basedOn w:val=\"a\"/>"), "{style}");
    assert!(body(&out).contains("<w:pStyle w:val=\"ListParagraph\"/>"));
    // the base's Normal (id `a`) is untouched
    assert!(styles.contains("w:styleId=\"a\" w:default=\"1\""));
}

#[test]
fn a_caller_style_the_base_has_is_refused_and_references_must_resolve() {
    let bytes = japanese();
    let add = |entry: Value| {
        let mut p = one(&bytes, json!([plan_para("x")]));
        p["styles"] = json!({"add": [entry]});
        p
    };
    // the id exists
    refused(&bytes, &add(style_entry("Heading1", "My heading", json!({}))), "STYLE_EXISTS", "/styles/add/0");
    // the name exists under another id (names compare ignoring case)
    refused(&bytes, &add(style_entry("Mine", "HEADING 1", json!({}))), "STYLE_EXISTS", "/styles/add/0");
    // Normal is `a` here, so `Normal` resolves to nothing
    refused(&bytes, &add(style_entry("Mine", "Mine", json!({"basedOn":"Normal"}))), "UNKNOWN_STYLE", "/styles/add/0");
    // a new style; `next` points at the base's `a`, `basedOn` at another new style
    let mut two = one(&bytes, json!([plan_para("x")]));
    two["styles"] = json!({"add": [style_entry("Mine", "Mine", json!({"basedOn":"Other","next":"a"})), style_entry("Other", "Other", json!({}))]});
    let out = load(&bytes, &two);
    let styles = part(&out, "word/styles.xml");
    assert!(styles.contains("w:styleId=\"Mine\"") && styles.contains("<w:basedOn w:val=\"Other\"/>"), "{styles}");
    assert!(styles.contains("w:customStyle=\"1\"") && styles.contains("w:styleId=\"Mine\""), "a caller style is a custom style");
    // replacing, removing and document defaults are for a blank document
    for (field, value, path) in [
        ("replace", json!([style_entry("a", "Normal", json!({}))]), "/styles/replace"),
        ("remove", json!(["TOC1"]), "/styles/remove"),
        ("docDefaults", json!({}), "/styles/docDefaults"),
    ] {
        let mut p = one(&bytes, json!([plan_para("x")]));
        p["styles"] = json!({ field: value });
        refused(&bytes, &p, "UnsupportedInUnit", path);
    }
}

#[test]
fn builtin_is_for_a_loaded_base() {
    let mut blank = json!({"version":1,"base":null,"created":CREATED,"sections":[{"blocks":[]}]});
    blank["styles"] = json!({"add": [style_entry("X", "X", json!({"builtin":true}))]});
    let e = build(None, &blank.to_string()).expect_err("refused");
    assert_eq!((e.code, e.path.as_str()), ("InvalidPlan", "/styles/add/0/builtin"));
}

#[test]
fn an_ambiguous_base_style_name_is_refused_by_ooxml_docx() {
    // two styles named Hyperlink: the note/link path resolves by name and refuses (JS maps this to STYLE_AMBIGUOUS)
    let plain = base(&format!("{}{}", p("a"), body_sect("")), false);
    let two = with_part(&plain, "word/styles.xml", |x| {
        let start = x.find("<w:style w:type=\"character\" w:styleId=\"Hyperlink\">").unwrap();
        let end = start + x[start..].find("</w:style>").unwrap() + "</w:style>".len();
        format!("{}{}{}", &x[..end], x[start..end].replace("w:styleId=\"Hyperlink\"", "w:styleId=\"Hyperlink2\""), &x[end..])
    });
    let link = json!({"kind":"paragraph","inlines":[{"kind":"hyperlink","url":"https://example.com/","inlines":[{"kind":"run","text":"l"}]}]});
    let e = build(Some(&two), &one(&two, json!([link])).to_string()).expect_err("refused");
    assert_eq!(e.code, "AmbiguousStyle");
}

// ---- ids, bookmarks, properties ------------------------------------------------------------------

#[test]
fn a_bookmark_the_base_has_is_refused() {
    let bytes = base(&format!("<w:p><w:bookmarkStart w:id=\"7\" w:name=\"Here\"/><w:r><w:t>a</w:t></w:r><w:bookmarkEnd w:id=\"7\"/></w:p>{}", body_sect("")), false);
    let bm = |name: &str| json!({"kind":"paragraph","inlines":[{"kind":"bookmark","name":name,"inlines":[{"kind":"run","text":"x"}]}]});
    let e = build(Some(&bytes), &one(&bytes, json!([bm("HERE")])).to_string()).expect_err("refused");
    assert_eq!(e.code, "BookmarkExists");
    // a new name takes an id above the base's maximum
    let out = load(&bytes, &one(&bytes, json!([bm("There")])));
    let body = body(&out);
    let at = body.find("w:name=\"There\"").unwrap();
    let id: i64 = body[..at].rsplit("<w:bookmarkStart w:id=\"").next().unwrap().split('"').next().unwrap().parse().unwrap();
    assert!(id > 7, "{body}");
}

#[test]
fn document_properties_are_written_only_when_assigned() {
    let bytes = base(&format!("{}{}", p("a"), body_sect("")), false);
    let untouched = load(&bytes, &one(&bytes, json!([plan_para("x")])));
    assert_eq!(part(&untouched, "docProps/core.xml"), part(&bytes, "docProps/core.xml"));

    let mut titled = one(&bytes, json!([plan_para("x")]));
    titled["props"] = json!({"title": "T"});
    let out = load(&bytes, &titled);
    let core = part(&out, "docProps/core.xml");
    assert!(core.contains(">T</dc:title>"), "{core}");
    assert!(core.contains(&format!(">{CREATED}</dcterms:modified>")), "{core}");
    // dcterms:created is the base's
    let created = |x: &str| x.split("dcterms:created").nth(1).map(str::to_owned);
    assert_eq!(created(&core), created(&part(&bytes, "docProps/core.xml")));
}

#[test]
fn numbering_and_note_ids_start_above_the_bases() {
    let numbering = "<w:abstractNum w:abstractNumId=\"7\"><w:multiLevelType w:val=\"hybridMultilevel\"/><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"%1.\"/></w:lvl></w:abstractNum><w:num w:numId=\"9\"><w:abstractNumId w:val=\"7\"/></w:num>";
    let plain = base(&format!("{}{}", p("a"), body_sect("")), false);
    let bytes = with_part(&plain, "word/numbering.xml", |x| {
        if x.contains("<w:abstractNum ") {
            let start = x.find("<w:abstractNum ").unwrap();
            let end = x.rfind("</w:num>").unwrap() + "</w:num>".len();
            format!("{}{numbering}{}", &x[..start], &x[end..])
        } else {
            x.replace("</w:numbering>", &format!("{numbering}</w:numbering>"))
        }
    });
    let mut p1 = one(&bytes, json!([{"kind":"paragraph","pPr":{"numbering":{"num":0,"ilvl":0}},"inlines":[{"kind":"run","text":"x"}]}]));
    p1["abstractNums"] = json!([{"ref":"r","levels":[{"ilvl":0,"fmt":"decimal","text":"%1.","start":1,"jc":"left"}]}]);
    p1["nums"] = json!([{"abstract":0,"startOverrides":[[0,1]]}]);
    let out = load(&bytes, &p1);
    let xml = part(&out, "word/numbering.xml");
    assert!(xml.contains("w:abstractNumId=\"7\"") && xml.contains("w:numId=\"9\""), "the base's list stays");
    let ids: Vec<i64> = xml.split("<w:abstractNum w:abstractNumId=\"").skip(1).map(|s| s.split('"').next().unwrap().parse().unwrap()).collect();
    assert!(ids.iter().any(|&i| i > 7), "{ids:?}");
    let body = body(&out);
    let num: i64 = body.split("<w:numId w:val=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap();
    assert!(num > 9, "{body}");
}

/// PR #978 m3: note ids of appended notes are above the base's.
#[test]
fn footnote_and_endnote_ids_start_above_the_bases() {
    let bytes = base(&format!("{}{}", p("a"), body_sect("")), false);
    let bytes = with_part(&bytes, "word/footnotes.xml", |x| x.replace("</w:footnotes>", "<w:footnote w:id=\"40\"><w:p><w:r><w:t>old</w:t></w:r></w:p></w:footnote></w:footnotes>"));
    let bytes = with_part(&bytes, "word/endnotes.xml", |x| x.replace("</w:endnotes>", "<w:endnote w:id=\"30\"><w:p><w:r><w:t>old</w:t></w:r></w:p></w:endnote></w:endnotes>"));
    let mut pl = one(&bytes, json!([{"kind":"paragraph","inlines":[{"kind":"footnoteRef","key":"f"},{"kind":"endnoteRef","key":"e"}]}]));
    pl["footnotes"] = json!([{"key":"f","blocks":[plan_para("new foot")]}]);
    pl["endnotes"] = json!([{"key":"e","blocks":[plan_para("new end")]}]);
    let out = load(&bytes, &pl);
    let id_after = |xml: &str, tag: &str| -> i64 { xml.split(tag).nth(1).unwrap().split('"').next().unwrap().parse().unwrap() };
    let b = body(&out);
    assert!(id_after(&b, "<w:footnoteReference w:id=\"") > 40, "{b}");
    assert!(id_after(&b, "<w:endnoteReference w:id=\"") > 30, "{b}");
    assert!(part(&out, "word/footnotes.xml").contains("w:id=\"40\""));
    assert!(part(&out, "word/endnotes.xml").contains("w:id=\"30\""));
}

/// PR #978 m3: an appended image's `wp:docPr` id differs from the drawings the base already has.
#[test]
fn image_doc_pr_ids_are_unique_against_a_base_with_drawings() {
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01,
        0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41,
        0x54, 0x78, 0x9c, 0x63, 0x60, 0x60, 0x60, 0x00, 0x00, 0x00, 0x04, 0x00, 0x01, 0xf6, 0x17, 0x38, 0x55, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let drawing = |id: u32| format!("<w:r><w:drawing><wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"><wp:extent cx=\"1\" cy=\"1\"/><wp:docPr id=\"{id}\" name=\"old\"/></wp:inline></w:drawing></w:r>");
    let bytes = base(&format!("<w:p>{}</w:p>{}", drawing(5), body_sect("")), true);
    let bytes = with_part(&bytes, "word/header1.xml", |x| x.replacen("<w:r>", &format!("{}<w:r>", drawing(11)), 1));
    let mut pl = one(&bytes, json!([{"kind":"paragraph","inlines":[{"kind":"image","media":0,"type":"png","cx":1905000,"cy":952500}]}]));
    pl["media"] = json!([{"len": PNG.len()}]);
    let out = ooxml_docx_wasm::build_media(Some(&bytes), &pl.to_string(), PNG).unwrap_or_else(|e| panic!("{e:?}"));
    let mut ids = Vec::new();
    for name in ["word/document.xml", "word/header1.xml"] {
        ids.extend(part(&out, name).split("<wp:docPr id=\"").skip(1).map(|s| s.split('"').next().unwrap().to_owned()));
    }
    let unique: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!((ids.len(), unique.len()), (3, 3), "{ids:?}");
}

// ---- out-of-range base values (PR #857 review n2) ------------------------------------------------

#[test]
fn a_base_outside_the_plan_ranges_loads_when_no_section_setting_is_given() {
    let odd = "<w:sectPr><w:pgSz w:w=\"0\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/><w:cols w:num=\"2\" w:space=\"720\"/><w:docGrid w:linePitch=\"360\"/></w:sectPr>";
    let bytes = base(&format!("{}{odd}", p("a")), false);
    let info = inspect(&bytes).unwrap();
    assert_eq!(info.section.as_ref().unwrap().page.as_ref().unwrap().w, Some(0), "inspect reports the base as it is");
    let out = load(&bytes, &one(&bytes, json!([plan_para("new")])));
    let sects = sect_prs(&body(&out)).into_iter().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(sects.len(), 2);
    // both halves keep the base's values: nothing was copied through the plan
    for s in &sects {
        assert!(s.contains("<w:pgSz w:w=\"0\" w:h=\"16838\"/>") && s.contains("<w:cols w:num=\"2\" w:space=\"720\"/>"), "{s}");
    }
    // a field the caller gives replaces that field only
    let mut given = one(&bytes, json!([plan_para("new")]));
    given["sections"][0]["titlePage"] = json!(true);
    let sects = sect_prs(&body(&load(&bytes, &given))).into_iter().map(str::to_owned).collect::<Vec<_>>();
    assert!(sects[1].contains("<w:titlePg/>") && sects[1].contains("w:w=\"0\""), "{}", sects[1]);
    assert!(!sects[0].contains("titlePg"), "the base's own section is not changed");
}

#[test]
fn title_page_false_removes_the_inherited_title_page() {
    let title = SECT.replace("<w:docGrid", "<w:titlePg/><w:docGrid");
    let bytes = base(&format!("{}<w:sectPr>{title}</w:sectPr>", p("a")), false);
    let mut off = one(&bytes, json!([plan_para("new")]));
    off["sections"][0]["titlePage"] = json!(false);
    let sects = sect_prs(&body(&load(&bytes, &off))).into_iter().map(str::to_owned).collect::<Vec<_>>();
    // ooxml-docx writes the explicit off form (`w:val="0"`), which has the same effect as no element
    assert!(sects[0].contains("<w:titlePg/>") && sects[1].contains("<w:titlePg w:val=\"0\"/>"), "{sects:?}");
    // omitted: inherited
    let sects = sect_prs(&body(&load(&bytes, &one(&bytes, json!([plan_para("new")]))))).into_iter().map(str::to_owned).collect::<Vec<_>>();
    assert!(sects[0].contains("titlePg") && sects[1].contains("titlePg"), "{sects:?}");
}

// ---- locality (Conformance (a)) and python-docx-independent read-back (b) --------------------------

#[test]
fn only_the_listed_parts_and_spans_change() {
    let header_ref = "<w:headerReference w:type=\"default\" r:id=\"rId20\"/>";
    let base_body = format!("{}{}{}", p("first"), p("last"), body_sect(header_ref));
    let bytes = base(&base_body, true);
    let mut p1 = one(&bytes, json!([plan_para("new"), {"kind":"paragraph","style":"Heading1","inlines":[{"kind":"run","text":"h"}]}]));
    p1["props"] = json!({"title": "T"});
    let out = load(&bytes, &p1);

    let (before, after) = (read_all(&bytes), read_all(&out));
    let changed: Vec<_> = after.iter().filter(|(n, d)| before.get(*n) != Some(*d)).map(|(n, _)| n.as_str()).collect();
    // registries and the body only (§4 Locality): no header, footer, theme, font table or styles part
    for name in &changed {
        assert!(matches!(*name, "word/document.xml" | "docProps/core.xml"), "unexpected change: {name}");
    }
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>(), "no part is added without a header or note");

    // document.xml: the prefix up to the base's last paragraph, its own runs, and everything else is new
    let (b, a) = (String::from_utf8(before["word/document.xml"].clone()).unwrap(), String::from_utf8(after["word/document.xml"].clone()).unwrap());
    let last = b.find("<w:p><w:r><w:t>last</w:t>").unwrap();
    assert!(a.starts_with(&b[..last + "<w:p>".len()]), "everything before the base's last paragraph is byte-identical");
    let rest = &a[last + "<w:p>".len()..];
    let ppr_end = rest.find("</w:pPr>").unwrap() + "</w:pPr>".len();
    assert!(rest.starts_with("<w:pPr><w:sectPr>"), "{rest}");
    assert!(rest[ppr_end..].starts_with("<w:r><w:t>last</w:t></w:r></w:p>"), "the last paragraph's content is untouched");
    // the copy is the base's own section, reference included
    assert!(rest[..ppr_end].contains(header_ref));
}

#[test]
fn the_same_plan_twice_is_byte_identical() {
    let bytes = base(&format!("{}{TABLE}{}", p("a"), body_sect("")), false);
    let p1 = plan(&bytes, json!([{"blocks":[plan_para("x")], "pageNumbers": {"start": 3}}, {"blocks":[plan_para("y")]}]));
    assert_eq!(load(&bytes, &p1), load(&bytes, &p1));
}

#[test]
fn a_refused_plan_leaves_no_bytes_and_the_base_unchanged() {
    let bytes = base(&format!("{}{}", p("a"), body_sect("")), false);
    // a reference to a style the base lacks is refused at the paragraph, after other work was planned
    let missing = one(&bytes, json!([plan_para("ok"), {"kind":"paragraph","style":"NoSuchStyle","inlines":[]}]));
    let e = build(Some(&bytes), &missing.to_string()).expect_err("refused");
    assert_eq!(e.path, "/sections/0/blocks/1/style");
    let _ = WORD_NS;
    // an unknown field of the plan
    let mut unknown = one(&bytes, json!([plan_para("x")]));
    unknown["sections"][0]["nope"] = json!(1);
    refused(&bytes, &unknown, "UnsupportedInUnit", "/sections/0/nope");
}
