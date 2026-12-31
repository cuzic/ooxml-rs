use std::{collections::BTreeSet, io::Read};

use ooxml_docx_wasm::{build, inspect};
use serde_json::{Value, json};

const CREATED: &str = "2024-02-29T23:59:59Z";
const BLANK: &[u8] = include_bytes!("../blank/blank.docx");

fn empty() -> Value {
    json!({"version":1,"base":null,"created":CREATED,"sections":[{"blocks":[]}]})
}

fn with_blocks(blocks: Value) -> Value {
    let mut p = empty();
    p["sections"][0]["blocks"] = blocks;
    p
}

fn para(p_pr: Value, inlines: Value) -> Value {
    json!({"kind":"paragraph","pPr":p_pr,"inlines":inlines})
}

fn run(text: &str, r_pr: Value) -> Value {
    json!({"kind":"run","text":text,"rPr":r_pr})
}

fn make(plan: &Value) -> Vec<u8> {
    build(None, &plan.to_string()).unwrap_or_else(|e| panic!("{e:?}"))
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

fn names(bytes: &[u8]) -> BTreeSet<String> {
    zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().file_names().map(|n| n.unwrap().into_owned()).collect()
}

fn body(bytes: &[u8]) -> String {
    let xml = part(bytes, "word/document.xml");
    xml[xml.find("<w:body>").unwrap()..].to_owned()
}

/// A refusal has the code and path, returns no bytes, and leaves the base as it was.
#[track_caller]
fn refused(plan: &Value, code: &str, path: &str) {
    let text = plan.to_string();
    let (code_got, path_got) = match build(None, &text) {
        Ok(_) => panic!("expected {code} at {path}, got bytes"),
        Err(e) => (e.code, e.path),
    };
    assert_eq!((code_got, path_got.as_str()), (code, path), "blank base");
    let base = make(&empty());
    let before = base.clone();
    let mut plan = plan.clone();
    if plan.get("base").is_some() {
        plan["base"] = json!({"sha256": inspect(&base).unwrap().sha256});
    }
    let e = build(Some(&base), &plan.to_string()).expect_err("with a loaded base");
    assert_eq!((e.code, e.path.as_str()), (code, path), "loaded base");
    assert_eq!(base, before, "the base is untouched");
}

#[test]
fn empty_plan_has_the_blank_part_set() {
    let out = make(&empty());
    assert_eq!(names(&out), names(BLANK));
    assert!(!body(&out).contains("<w:p>") && !body(&out).contains("<w:p "));
}

#[test]
fn same_plan_twice_is_byte_identical() {
    let plan = with_blocks(json!([para(json!({"jc":"center"}), json!([run("a", json!({"b":true})), {"kind":"tab"}]))]));
    assert_eq!(make(&plan), make(&plan));
}

#[test]
fn paragraph_and_run_fields_reach_the_xml() {
    let plan = with_blocks(json!([
        para(
            json!({"jc":"both","spacing":{"before":120,"after":240,"line":360,"lineRule":"exact"},
                   "ind":{"left":720,"right":-10,"hanging":360},"keepNext":true,"keepLines":true,"pageBreakBefore":true}),
            json!([
                run("Hello", json!({"b":true,"i":true,"u":"double","strike":true,"color":"ff0000","sz":24,
                    "font":{"ascii":"Arial","eastAsia":"MS Gothic"},"highlight":"yellow"})),
                {"kind":"break","type":"page"}, {"kind":"tab"}, {"kind":"break","type":"line"},
                run("plain", json!(null)),
            ]),
        ),
        {"kind":"paragraph","style":"Heading1","inlines":[run("t", json!({"color":"auto"}))]},
    ]));
    let xml = body(&make(&plan));
    for needle in [
        r#"<w:jc w:val="both"/>"#, r#"w:before="120""#, r#"w:after="240""#, r#"w:line="360""#, r#"w:lineRule="exact""#,
        r#"w:left="720""#, r#"w:right="-10""#, r#"w:hanging="360""#, "<w:keepNext/>", "<w:keepLines/>", "<w:pageBreakBefore/>",
        "<w:b/>", "<w:i/>", r#"<w:u w:val="double"/>"#, "<w:strike/>", r#"<w:color w:val="FF0000"/>"#,
        r#"<w:sz w:val="24"/>"#, r#"w:ascii="Arial""#, r#"w:eastAsia="MS Gothic""#, r#"<w:highlight w:val="yellow"/>"#,
        r#"<w:br w:type="page"/>"#, "<w:tab/>", "<w:br/>", "<w:t>Hello</w:t>", "<w:t>plain</w:t>",
        r#"<w:pStyle w:val="Heading1"/>"#, r#"<w:color w:val="auto"/>"#,
    ] {
        assert!(xml.contains(needle), "missing {needle} in {xml}");
    }
}

#[test]
fn section_and_props_reach_the_xml() {
    let mut plan = empty();
    plan["props"] = json!({"title":"T","subject":"S","creator":"C","keywords":"K","description":"D","lastModifiedBy":"L"});
    plan["sections"][0] = json!({"type":"continuous","titlePage":true,"blocks":[],
        "page":{"w":16838,"h":11906,"orient":"landscape",
                "margin":{"top":1,"right":2,"bottom":3,"left":4,"header":5,"footer":6,"gutter":7}}});
    let out = make(&plan);
    let xml = body(&out);
    for needle in [r#"w:w="16838""#, r#"w:h="11906""#, r#"w:orient="landscape""#, r#"w:top="1""#, r#"w:gutter="7""#,
        r#"<w:type w:val="continuous"/>"#, "<w:titlePg/>"] {
        assert!(xml.contains(needle), "missing {needle} in {xml}");
    }
    let core = part(&out, "docProps/core.xml");
    for needle in ["<dc:title>T</dc:title>", "<dc:subject>S</dc:subject>", "<dc:creator>C</dc:creator>",
        "<cp:keywords>K</cp:keywords>", "<dc:description>D</dc:description>", "<cp:lastModifiedBy>L</cp:lastModifiedBy>"] {
        assert!(core.contains(needle), "missing {needle} in {core}");
    }
}

#[test]
fn created_is_both_dates() {
    let core = part(&make(&empty()), "docProps/core.xml");
    assert_eq!(core.matches(CREATED).count(), 2, "{core}");
    assert!(core.contains("<dcterms:created") && core.contains("<dcterms:modified"));
}

#[test]
fn loaded_base_only_gets_modified_for_assigned_props() {
    let base = make(&empty());
    let sha = inspect(&base).unwrap().sha256;
    let mut plan = empty();
    plan["base"] = json!({"sha256": sha});
    plan["created"] = json!("2030-01-01T00:00:00Z");
    let same = build(Some(&base), &plan.to_string()).unwrap();
    assert_eq!(part(&same, "docProps/core.xml"), part(&base, "docProps/core.xml"));
    plan["props"] = json!({"title":"X"});
    let core = part(&build(Some(&base), &plan.to_string()).unwrap(), "docProps/core.xml");
    assert!(core.contains("2030-01-01T00:00:00Z</dcterms:modified>") && core.contains("2024-02-29T23:59:59Z</dcterms:created>"), "{core}");
}

#[test]
fn inspect_reports_the_base() {
    let info = serde_json::to_value(inspect(BLANK).unwrap()).unwrap();
    assert_eq!(info["sha256"], "f3a2813aaf06c0b0fae536fd1af4bfdbac968c2a5f15599d0447c4919a5e903b");
    assert!(info["styles"].as_array().unwrap().iter().any(|s| s["id"] == "Heading1" && s["type"] == "paragraph" && s["name"] == "heading 1"));
    assert_eq!(info["numIds"], json!([1]));
    assert_eq!(info["footnoteCount"], 0);
    assert_eq!(info["bookmarks"], json!([]));
    assert_eq!(info["writeGate"]["ok"], true);
    assert_eq!(info["section"]["page"]["w"], 11906);
    assert_eq!(info["section"]["page"]["h"], 16838);
    assert_eq!(info["section"]["page"]["orient"], "portrait");
    assert_eq!(info["section"]["page"]["margin"]["top"], 1440);
    assert_eq!(info["section"]["headers"], json!([]));
}

#[test]
fn inspect_refuses_garbage_without_panicking() {
    let e = inspect(b"not a zip").unwrap_err();
    assert_eq!(e.path, "/base");
}

#[test]
fn refusals() {
    refused(&json!({"version":1,"base":null,"created":CREATED,"sections":[{"blocks":[]}],"extra":1}), "UnsupportedInUnit", "/extra");
    let mut p = empty();
    p["version"] = json!(2);
    refused(&p, "UnsupportedVersion", "/version");
    refused(&json!({"version":1,"created":CREATED,"sections":[{"blocks":[]}]}), "InvalidPlan", "/base");
    let mut p = empty();
    p["created"] = json!("2024-02-30T00:00:00Z");
    refused(&p, "InvalidPlan", "/created");
    refused(&json!({"version":1,"base":null,"created":CREATED,"sections":[]}), "InvalidPlan", "/sections");
    refused(&json!({"version":1,"base":null,"created":CREATED,"sections":[{"blocks":[]},{"blocks":[]}]}), "UnsupportedInUnit", "/sections/1");
    refused(&with_blocks(json!([{"kind":"table"}])), "UnsupportedInUnit", "/sections/0/blocks/0/kind");
    refused(&with_blocks(json!([{"kind":"nope","inlines":[]}])), "UnsupportedInUnit", "/sections/0/blocks/0/kind");
    refused(&with_blocks(json!([para(json!({"numbering":{"num":0,"ilvl":0}}), json!([]))])), "UnsupportedInUnit", "/sections/0/blocks/0/pPr/numbering");
    refused(&with_blocks(json!([para(json!({"jc":"middle"}), json!([]))])), "InvalidPlan", "/sections/0/blocks/0/pPr/jc");
    refused(&with_blocks(json!([para(json!({"jc":{"left":null}}), json!([]))])), "InvalidPlan", "/sections/0/blocks/0/pPr/jc");
    refused(&with_blocks(json!([para(json!(null), json!([{"kind":"hyperlink"}]))])), "UnsupportedInUnit", "/sections/0/blocks/0/inlines/0/kind");
    // du8: `image` is in the plan now, so an image without its fields is malformed
    refused(&with_blocks(json!([para(json!(null), json!([{"kind":"image"}]))])), "InvalidPlan", "/sections/0/blocks/0/inlines/0");
    refused(&with_blocks(json!([para(json!(null), json!([{"kind":"nope"}]))])), "UnsupportedInUnit", "/sections/0/blocks/0/inlines/0/kind");
    refused(&with_blocks(json!([para(json!(null), json!([run("a", json!({"color":"red"}))]))])), "InvalidPlan", "/sections/0/blocks/0/inlines/0/rPr/color");
    refused(&with_blocks(json!([para(json!(null), json!([run("", json!(null))]))])), "InvalidPlan", "/sections/0/blocks/0/inlines/0/text");
    refused(&with_blocks(json!([para(json!({"ind":{"firstLine":1,"hanging":1}}), json!([]))])), "InvalidPlan", "/sections/0/blocks/0/pPr/ind");
    refused(&with_blocks(json!([para(json!({"spacing":{"lineRule":"exact"}}), json!([]))])), "InvalidPlan", "/sections/0/blocks/0/pPr/spacing/lineRule");
    refused(&with_blocks(json!([{"kind":"paragraph","inlines":[],"pPr":[]}])), "InvalidPlan", "/sections/0/blocks/0/pPr");
    let mut p = empty();
    p["sections"][0]["page"] = json!({"w":100});
    refused(&p, "InvalidPlan", "/sections/0/page");
    refused(&with_blocks(json!([{"kind":"paragraph","style":"NoSuchStyle","inlines":[]}])), "UnknownStyle", "/sections/0/blocks/0/style");
}

#[test]
fn value_ranges_are_checked_on_both_sides() {
    let sz = |n: i64| with_blocks(json!([para(json!(null), json!([run("a", json!({"sz":n}))]))]));
    let at = "/sections/0/blocks/0/inlines/0/rPr/sz";
    refused(&sz(0), "ValueOutOfRange", at);
    refused(&sz(3277), "ValueOutOfRange", at);
    make(&sz(1));
    make(&sz(3276));
    let left = |n: i64| with_blocks(json!([para(json!({"ind":{"left":n}}), json!([]))]));
    let at = "/sections/0/blocks/0/pPr/ind/left";
    refused(&left(-31_681), "ValueOutOfRange", at);
    refused(&left(31_681), "ValueOutOfRange", at);
    make(&left(-31_680));
    make(&left(31_680));
    let before = |n: i64| with_blocks(json!([para(json!({"spacing":{"before":n}}), json!([]))]));
    refused(&before(-1), "ValueOutOfRange", "/sections/0/blocks/0/pPr/spacing/before");
    let width = |n: i64| {
        let mut p = empty();
        p["sections"][0]["page"] = json!({"w":n,"h":1000});
        p
    };
    refused(&width(0), "ValueOutOfRange", "/sections/0/page/w");
    refused(&width(31_681), "ValueOutOfRange", "/sections/0/page/w");
    make(&width(1));
    make(&width(31_680));
}

#[test]
fn invalid_xml_characters_are_refused_wherever_they_sit() {
    refused(&with_blocks(json!([para(json!(null), json!([run("a\u{0}b", json!(null))]))])), "InvalidXmlChar", "/sections/0/blocks/0/inlines/0/text");
    let mut p = empty();
    p["props"] = json!({"title":"\u{1}"});
    refused(&p, "InvalidXmlChar", "/props/title");
    refused(&with_blocks(json!([para(json!({"jc":"le\u{2}ft"}), json!([]))])), "InvalidXmlChar", "/sections/0/blocks/0/pPr/jc");
}

#[test]
fn oversize_plan_is_refused() {
    let big = format!("{{\"version\":1,\"base\":null,\"created\":\"{CREATED}\",\"sections\":[],\"pad\":\"{}\"}}", "x".repeat(17 * 1024 * 1024));
    assert_eq!(build(None, &big).unwrap_err().code, "PlanTooLarge");
}

#[test]
fn base_mismatch_is_refused_before_any_change() {
    let base = make(&empty());
    let before = base.clone();
    let mut p = empty();
    p["base"] = json!({"sha256": "0".repeat(64)});
    assert_eq!(build(Some(&base), &p.to_string()).unwrap_err().code, "BaseMismatch");
    // A plan for a base, applied to none, and the other way round.
    assert_eq!(build(None, &p.to_string()).unwrap_err().code, "BaseMismatch");
    assert_eq!(build(Some(&base), &empty().to_string()).unwrap_err().code, "BaseMismatch");
    assert_eq!(base, before);
}

#[test]
fn not_a_document_is_a_base_error() {
    let mut p = empty();
    p["base"] = json!({"sha256": "0".repeat(64)});
    let e = build(Some(b"junk"), &p.to_string()).unwrap_err();
    assert_eq!(e.code, "BaseMismatch");
}

#[test]
fn no_wall_clock_in_the_sources() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains(concat!("SystemTime", "::now")), "{path:?} reads the clock");
        assert!(!text.contains(concat!("Utc", "::now")) && !text.contains(concat!("Local", "::now")), "{path:?} reads the clock");
    }
}

#[test]
fn schema_accepts_null_base_and_requires_the_key() {
    let schema: Value = serde_json::from_str(include_str!("../plan.schema.json")).unwrap();
    assert!(schema["required"].as_array().unwrap().contains(&json!("base")));
    let kinds = schema["properties"]["base"]["anyOf"].to_string();
    assert!(kinds.contains(r#""type":"null""#), "{kinds}");
}

#[test]
fn later_unit_payloads_are_unsupported_not_malformed() {
    let mut p = empty();
    p["nums"] = json!([]);
    refused(&p, "UnsupportedInUnit", "/nums");
    let mut p = empty();
    p["footnotes"] = json!([]);
    refused(&p, "UnsupportedInUnit", "/footnotes");
    refused(
        &with_blocks(json!([{"kind":"table","rows":[{"cells":[]}]}])),
        "UnsupportedInUnit",
        "/sections/0/blocks/0/kind",
    );
}

#[test]
fn section_settings_on_a_multi_section_base_are_refused_without_change() {
    use std::io::Write;
    let mut src = zip::ZipArchive::new(std::io::Cursor::new(BLANK)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..src.len() {
        let mut f = src.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        if name == "word/document.xml" {
            let xml = String::from_utf8(data).unwrap();
            let at = xml.find("<w:body>").unwrap() + "<w:body>".len();
            data = format!("{}<w:p><w:pPr><w:sectPr/></w:pPr></w:p>{}", &xml[..at], &xml[at..]).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&data).unwrap();
    }
    let base = out.finish().unwrap().into_inner();
    let sha = inspect(&base).unwrap().sha256;
    let mut plan = json!({"version":1,"base":{"sha256":sha},"created":CREATED,"sections":[{"titlePage":true,"blocks":[]}]});
    let e = build(Some(&base), &plan.to_string()).unwrap_err();
    assert_eq!((e.code, e.path.as_str()), ("UnsupportedInUnit", "/sections/0"));
    plan["sections"][0] = json!({"blocks":[]});
    assert!(build(Some(&base), &plan.to_string()).is_ok());
}

/// The blank base with `edit(name, text)` applied to every part.
fn rewritten(edit: impl Fn(&str, String) -> String) -> Vec<u8> {
    use std::io::Write;
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(BLANK)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zin.len() {
        let mut f = zin.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut text = String::new();
        f.read_to_string(&mut text).unwrap();
        out.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(edit(&name, text).as_bytes()).unwrap();
    }
    out.finish().unwrap().into_inner()
}

#[test]
fn inspect_counts_footnotes_once_per_note_and_ignores_separators() {
    // A two-paragraph footnote next to the blank's two separator notes.
    let base = rewritten(|name, text| {
        if name != "word/footnotes.xml" {
            return text;
        }
        text.replace(
            "</w:footnotes>",
            "<w:footnote w:id=\"7\"><w:p><w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>two</w:t></w:r></w:p></w:footnote></w:footnotes>",
        )
    });
    let info = serde_json::to_value(inspect(&base).unwrap()).unwrap();
    assert_eq!(info["footnoteCount"], 1, "{info}");
}

#[test]
fn section_settings_without_a_trailing_body_section_are_refused_without_change() {
    // The body-level w:sectPr replaced by a paragraph-level one: section_count()
    // is still 1, yet no trailing body section exists to apply settings to.
    let base = rewritten(|name, text| {
        if name != "word/document.xml" {
            return text;
        }
        let start = text.find("<w:sectPr>").unwrap();
        let end = text.find("</w:sectPr>").unwrap() + "</w:sectPr>".len();
        let mut now = text.clone();
        now.replace_range(start..end, "<w:p><w:pPr><w:sectPr/></w:pPr></w:p>");
        now
    });
    let sha = inspect(&base).unwrap().sha256;
    let before = base.clone();
    let mut plan = json!({"version":1,"base":{"sha256":sha},"created":CREATED,"sections":[{"titlePage":true,"blocks":[]}]});
    let e = build(Some(&base), &plan.to_string()).unwrap_err();
    assert_eq!((e.code, e.path.as_str()), ("UnsupportedInUnit", "/sections/0"));
    assert_eq!(base, before, "the base is untouched");
    plan["sections"][0] = json!({"blocks":[]});
    assert!(build(Some(&base), &plan.to_string()).is_ok());
}

#[test]
fn a_plan_without_section_settings_needs_no_section_properties() {
    // m1 (PR #846): a base whose body has no w:sectPr at all still takes content.
    let base = rewritten(|name, text| {
        if name != "word/document.xml" {
            return text;
        }
        let start = text.find("<w:sectPr>").unwrap();
        let end = text.find("</w:sectPr>").unwrap() + "</w:sectPr>".len();
        let mut now = text.clone();
        now.replace_range(start..end, "");
        now
    });
    let sha = inspect(&base).unwrap().sha256;
    let plan = json!({"version":1,"base":{"sha256":sha},"created":CREATED,
        "sections":[{"blocks":[para(json!({}), json!([run("x", json!({}))]))]}]});
    assert!(build(Some(&base), &plan.to_string()).is_ok());
}

#[test]
fn version_is_checked_before_unknown_fields() {
    // m2 (PR #846): a later version's fields must not hide the version refusal.
    let mut plan = empty();
    plan["version"] = json!(2);
    plan["styles"] = json!({});
    refused(&plan, "UnsupportedVersion", "/version");
}

// ---------------------------------------------------------------- images (du8)

const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01,
    0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41,
    0x54, 0x78, 0x9c, 0x63, 0x60, 0x60, 0x60, 0x00, 0x00, 0x00, 0x04, 0x00, 0x01, 0xf6, 0x17, 0x38, 0x55, 0x00, 0x00, 0x00,
    0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn image(extra: Value) -> Value {
    let mut i = json!({"kind":"image","media":0,"type":"png","cx":1905000,"cy":952500});
    for (k, v) in extra.as_object().unwrap() {
        i[k] = v.clone();
    }
    i
}

fn with_media(inlines: Value, lens: &[usize]) -> Value {
    let mut p = with_blocks(json!([para(json!({}), inlines)]));
    p["media"] = lens.iter().map(|n| json!({"len": n})).collect();
    p
}

fn make_media(plan: &Value, media: &[u8]) -> Vec<u8> {
    ooxml_docx_wasm::build_media(None, &plan.to_string(), media).unwrap_or_else(|e| panic!("{e:?}"))
}

#[track_caller]
fn refused_media(plan: &Value, media: &[u8], code: &str, path: &str) {
    let e = ooxml_docx_wasm::build_media(None, &plan.to_string(), media).expect_err("expected a refusal");
    assert_eq!((e.code, e.path.as_str()), (code, path));
}

#[test]
fn image_is_written_in_order_with_size_rotation_flip_and_alt() {
    let plan = with_media(
        json!([run("a", json!({})), image(json!({"rotation":2700000,"flipH":true,"alt":{"description":"d"}})), run("b", json!({}))]),
        &[PNG.len()],
    );
    let out = make_media(&plan, PNG);
    let xml = body(&out);
    let (a, img, b) = (xml.find("<w:t>a</w:t>").unwrap(), xml.find("<w:drawing>").unwrap(), xml.find("<w:t>b</w:t>").unwrap());
    assert!(a < img && img < b, "{xml}");
    assert!(xml.contains(r#"<wp:extent cx="1905000" cy="952500"/>"#), "{xml}");
    assert!(xml.contains(r#"rot="2700000""#) && xml.contains(r#"flipH="1""#) && !xml.contains("flipV"), "{xml}");
    assert!(xml.contains(r#"descr="d""#), "{xml}");
    assert!(names(&out).contains("word/media/image1.png"));
    assert_eq!(out, make_media(&plan, PNG), "byte-identical twice");
}

#[test]
fn the_same_bytes_are_one_part() {
    let plan = with_media(json!([image(json!({})), image(json!({"media":1}))]), &[PNG.len(), PNG.len()]);
    let out = make_media(&plan, &[PNG, PNG].concat());
    assert_eq!(names(&out).iter().filter(|n| n.starts_with("word/media/")).count(), 1);
    assert_eq!(body(&out).matches("<w:drawing>").count(), 2);
}

#[test]
fn image_refusals() {
    let ok = with_media(json!([image(json!({}))]), &[PNG.len()]);
    let at = "/sections/0/blocks/0/inlines/0";
    refused_media(&with_media(json!([image(json!({"type":"jpg"}))]), &[PNG.len()]), PNG, "MediaKindMismatch", &format!("{at}/type"));
    refused_media(&with_media(json!([image(json!({"media":1}))]), &[PNG.len()]), PNG, "DanglingReference", &format!("{at}/media"));
    refused_media(&ok, &PNG[1..], "InvalidPlan", "/media");
    refused_media(&with_media(json!([image(json!({}))]), &[64 * 1024 * 1024 + 1]), PNG, "ValueOutOfRange", "/media/0/len");
    refused_media(&with_media(json!([image(json!({}))]), &[40 << 20, 40 << 20]), PNG, "PlanTooLarge", "/media");
    refused_media(&with_media(json!([image(json!({"cx":0}))]), &[PNG.len()]), PNG, "ValueOutOfRange", &format!("{at}/cx"));
    refused_media(&with_media(json!([image(json!({"floating":{}}))]), &[PNG.len()]), PNG, "UnsupportedInUnit", &format!("{at}/floating"));
    refused_media(&with_media(json!([image(json!({"alt":{"name":"n"}}))]), &[PNG.len()]), PNG, "UnsupportedInUnit", &format!("{at}/alt/name"));
    refused_media(&with_media(json!([image(json!({"alt":{"id":"7"}}))]), &[PNG.len()]), PNG, "UnsupportedInUnit", &format!("{at}/alt/id"));
    refused_media(&with_media(json!([image(json!({"type":"svg"}))]), &[PNG.len()]), PNG, "InvalidPlan", &format!("{at}/type"));
    // a header-looking but unreadable image reaches ooxml-docx's own refusal, at the inline
    let bad = [&PNG[..8], &[0u8; 8]].concat();
    refused_media(&with_media(json!([image(json!({}))]), &[bad.len()]), &bad, "UnsupportedImage", at);
}
