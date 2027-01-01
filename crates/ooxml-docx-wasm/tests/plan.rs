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
                run("Mixed", json!({"color":"aB12cD"})),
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
        "<w:b/>", "<w:i/>", r#"<w:u w:val="double"/>"#, "<w:strike/>", r#"<w:color w:val="ff0000"/>"#,
        r#"<w:sz w:val="24"/>"#, r#"w:ascii="Arial""#, r#"w:eastAsia="MS Gothic""#, r#"<w:highlight w:val="yellow"/>"#,
        r#"<w:br w:type="page"/>"#, "<w:tab/>", "<w:br/>", "<w:t>Hello</w:t>", "<w:t>plain</w:t>",
        r#"<w:pStyle w:val="Heading1"/>"#, r#"<w:color w:val="auto"/>"#, r#"<w:color w:val="aB12cD"/>"#,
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
    let two = json!({"version":1,"base":null,"created":CREATED,"sections":[{"blocks":[]},{"blocks":[]}]});
    assert_eq!(body(&make(&two)).matches("<w:sectPr").count(), 2);
    refused(&with_blocks(json!([{"kind":"image"}])), "UnsupportedInUnit", "/sections/0/blocks/0/kind");
    refused(&with_blocks(json!([{"kind":"nope","inlines":[]}])), "UnsupportedInUnit", "/sections/0/blocks/0/kind");
    refused(&with_blocks(json!([para(json!({"numbering":{"num":0,"ilvl":0}}), json!([]))])), "InvalidPlan", "/sections/0/blocks/0/pPr/numbering/num");
    refused(&with_blocks(json!([para(json!({"jc":"middle"}), json!([]))])), "InvalidPlan", "/sections/0/blocks/0/pPr/jc");
    refused(&with_blocks(json!([para(json!({"jc":{"left":null}}), json!([]))])), "InvalidPlan", "/sections/0/blocks/0/pPr/jc");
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
    p["nums"] = json!([{"abstract":0,"startOverrides":[]}]);
    refused(&p, "InvalidPlan", "/nums/0/abstract");
    let mut p = empty();
    p["border"] = json!([]);
    refused(&p, "UnsupportedInUnit", "/border");
    refused(
        &with_blocks(json!([{"kind":"image","rows":[{"cells":[]}]}])),
        "UnsupportedInUnit",
        "/sections/0/blocks/0/kind",
    );
}

#[test]
fn section_settings_on_a_multi_section_base_reach_only_the_appended_section() {
    // du13 (ADR-0038 §4): the base's last section is kept in a break and the settings apply to the appended one.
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
    let out = build(Some(&base), &plan.to_string()).unwrap();
    let body = body(&out);
    assert_eq!(body.matches("<w:titlePg/>").count(), 1, "{body}");
    assert!(body.rfind("<w:titlePg/>").unwrap() > body.find("<w:sectPr>").map_or(0, |i| body[i..].find("</w:sectPr>").unwrap() + i), "{body}");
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
fn a_base_without_a_trailing_body_section_is_refused_without_change() {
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
    assert_eq!((e.code, e.path.as_str()), ("NO_SECTION_PROPERTIES", "/base"));
    assert_eq!(base, before, "the base is untouched");
    // du13 (ADR-0038 §4): the section is kept whatever the plan sets, so a plan without settings is refused too
    plan["sections"][0] = json!({"blocks":[]});
    let e = build(Some(&base), &plan.to_string()).unwrap_err();
    assert_eq!((e.code, e.path.as_str()), ("NO_SECTION_PROPERTIES", "/base"));
}

#[test]
fn a_base_without_section_properties_is_refused_even_without_section_settings() {
    // ADR-0038 §4 (du13) replaces m1 of PR #846: without a body-level w:sectPr the last section cannot be kept.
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
    let e = build(Some(&base), &plan.to_string()).unwrap_err();
    assert_eq!((e.code, e.path.as_str()), ("NO_SECTION_PROPERTIES", "/base"));
}

#[test]
fn version_is_checked_before_unknown_fields() {
    // m2 (PR #846): a later version's fields must not hide the version refusal.
    let mut plan = empty();
    plan["version"] = json!(2);
    plan["styles"] = json!({});
    refused(&plan, "UnsupportedVersion", "/version");
}

#[test]
fn numbering_indices_formats_and_refusals() {
    let mut p = with_blocks(json!([para(json!({"numbering":{"num":0,"ilvl":2}}), json!([]))]));
    p["abstractNums"] = json!([{"ref":"a","levels":[
        {"ilvl":2,"fmt":"upperRoman","text":"%3","start":4,"jc":"right","rPr":{"b":true}}
    ]}]);
    p["nums"] = json!([{"abstract":0,"startOverrides":[[2,4]]}]);
    let bytes = make(&p);
    assert_eq!(bytes, make(&p));
    let xml = part(&bytes, "word/numbering.xml");
    assert!(xml.contains("upperRoman") && xml.contains("startOverride w:val=\"4\""));
    assert!(body(&bytes).contains("ilvl w:val=\"2\""));
    for (pointer, value, code) in [
        ("/abstractNums/0/ref", json!(""), "InvalidPlan"),
        ("/abstractNums/0/levels/0/fmt", json!("bad"), "InvalidPlan"),
        ("/abstractNums/0/levels/0/jc", json!("both"), "InvalidPlan"),
        ("/abstractNums/0/levels/0/jc", json!("distribute"), "InvalidPlan"),
        ("/abstractNums/0/levels/0/start", json!(-1), "ValueOutOfRange"),
        ("/abstractNums/0/levels/0/ilvl", json!(9), "ValueOutOfRange"),
        ("/nums/0/startOverrides/0/0", json!(1), "InvalidPlan"),
        ("/nums/0/startOverrides/0/1", json!(2147483648_i64), "ValueOutOfRange"),
        ("/sections/0/blocks/0/pPr/numbering/ilvl", json!(1), "InvalidPlan"),
    ] {
        let mut bad = p.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        refused(&bad, code, pointer);
    }
    let mut duplicate = p.clone();
    duplicate["abstractNums"].as_array_mut().unwrap().push(p["abstractNums"][0].clone());
    refused(&duplicate, "InvalidPlan", "/abstractNums/1/ref");
    let mut highlighted = p.clone();
    highlighted["abstractNums"][0]["levels"][0]["rPr"]["highlight"] = json!("yellow");
    refused(&highlighted, "UnsupportedInUnit", "/abstractNums/0/levels/0/rPr/highlight");
    p["abstractNums"][0]["levels"][0]["pPr"] = json!({"numbering":{"num":0,"ilvl":2}});
    refused(&p, "UnsupportedInUnit", "/abstractNums/0/levels/0/pPr/numbering");
}

#[test]
fn style_plan_resolves_forward_links_and_preserves_default_marks() {
    let mut p = empty();
    p["styles"] = json!({
        "docDefaults":{"rPr":{"sz":30},"pPr":{"keepNext":true}},
        "replace":[{"id":"Normal","type":"paragraph","name":"Body"},
                   {"id":"DefaultParagraphFont","type":"character","name":"Base font"}],
        "remove":["TOC1"],
        "add":[{"id":"Entry","type":"paragraph","name":"TOC 1","link":"Char","basedOn":"Normal"},
               {"id":"Char","type":"character","name":"Glyph","link":"Entry"}]
    });
    let bytes = make(&p);
    assert_eq!(bytes, make(&p));
    let xml = part(&bytes, "word/styles.xml");
    assert!(xml.contains("w:sz w:val=\"30\""));
    assert!(xml.contains("w:keepNext"));
    assert!(!xml.contains("w:styleId=\"TOC1\""));
    for id in ["Entry", "Char"] {
        assert!(xml.contains(&format!("w:link w:val=\"{id}\"")));
    }
    for id in ["Normal", "DefaultParagraphFont", "TableNormal"] {
        let tag = xml.split("<w:style ").find(|s| s.starts_with("w:type") && s.split('>').next().unwrap().contains(id)).unwrap();
        assert!(tag.split('>').next().unwrap().contains("w:default="));
    }
}

#[test]
fn invalid_style_operations_return_no_bytes_and_load_is_gated() {
    let base = make(&empty());
    let before = base.clone();
    // (styles, blank code and path, loaded code and path): du13 lets a loaded base take additions only
    for (styles, code, path, loaded) in [
        (json!({"remove":["Normal"]}), "InvalidPlan", "/styles/remove/0", ("UnsupportedInUnit", "/styles/remove")),
        (json!({"remove":["TOC1"]}), "InvalidPlan", "/styles/remove/0", ("UnsupportedInUnit", "/styles/remove")),
        (json!({"remove":["TOC1","TOC1"],"add":[{"id":"E","name":"toc 1","type":"paragraph"}]}), "InvalidPlan", "/styles/remove/1", ("UnsupportedInUnit", "/styles/remove")),
        (json!({"add":[{"id":"A","name":"normal","type":"paragraph"}]}), "DUPLICATE_STYLE_NAME", "/styles/add/0/name", ("STYLE_EXISTS", "/styles/add/0")),
        (json!({"add":[{"id":"A","name":"A","type":"paragraph","basedOn":"Missing"}]}), "UnknownStyle", "/styles/add/0", ("UNKNOWN_STYLE", "/styles/add/0")),
        (json!({"docDefaults":{"rPr":{"color":"xxx"}}}), "InvalidPlan", "/styles/docDefaults/rPr/color", ("UnsupportedInUnit", "/styles/docDefaults")),
        (json!({"add":[{"id":"A","name":"A","type":"paragraph"},{"id":"A","name":"B","type":"paragraph"}]}), "InvalidPlan", "/styles/add/1/id", ("InvalidPlan", "/styles/add/1/id")),
    ] {
        let mut p = empty();
        p["styles"] = styles;
        let e = build(None, &p.to_string()).expect_err("blank refusal");
        assert_eq!((e.code, e.path.as_str()), (code, path));
        p["base"] = json!({"sha256": inspect(&base).unwrap().sha256});
        let e = build(Some(&base), &p.to_string()).expect_err("loaded refusal");
        assert_eq!((e.code, e.path.as_str()), loaded);
        assert_eq!(before, base);
    }
}

#[test]
fn du4_run_and_paragraph_formats_reach_the_xml() {
    let r_pr = json!({
        "b":true,"bCs":true,"i":false,"iCs":false,"caps":true,"smallCaps":false,"dstrike":true,"spacing":-20,"kern":16,"szCs":28,"sz":24,"vertAlign":"superscript",
        "lang":{"val":"en-US","eastAsia":"ja-JP","bidi":"ar-SA"},
        "bdr":{"val":"single","sz":4,"space":1,"color":"00ff00"},
        "shd":{"val":"pct25","color":"auto","fill":"ffff00"},
        "font":{"ascii":"A","hAnsi":"B","eastAsia":"C","cs":"D"},
    });
    let p_pr = json!({
        "widowControl":false,"bidi":true,"outlineLvl":2,
        "pBdr":{"top":{"val":"double","sz":6,"space":2,"color":"ff0000"},"bottom":{"val":"single"},"between":{"val":"dotted","sz":2}},
        "shd":{"val":"solid","fill":"cccccc"},
        "tabs":[{"val":"right","pos":9026,"leader":"dot"},{"val":"clear","pos":-720},{"val":"decimal","pos":100,"leader":"none"}],
    });
    let xml = body(&make(&with_blocks(json!([para(p_pr, json!([run("x", r_pr)]))]))));
    for needle in [
        "<w:b/>", "<w:bCs/>", r#"<w:i w:val="0"/>"#, r#"<w:iCs w:val="0"/>"#,
        "<w:caps/>", r#"<w:smallCaps w:val="0"/>"#, "<w:dstrike/>", r#"<w:spacing w:val="-20"/>"#, r#"<w:kern w:val="16"/>"#,
        r#"<w:sz w:val="24"/>"#, r#"<w:szCs w:val="28"/>"#, r#"<w:vertAlign w:val="superscript"/>"#,
        r#"w:val="en-US""#, r#"w:eastAsia="ja-JP""#, r#"w:bidi="ar-SA""#,
        r#"<w:bdr w:val="single" w:sz="4" w:space="1" w:color="00ff00"/>"#,
        r#"w:val="pct25""#, r#"w:fill="ffff00""#, r#"w:hAnsi="B""#, r#"w:cs="D""#,
        r#"<w:widowControl w:val="0"/>"#, "<w:bidi/>", r#"<w:outlineLvl w:val="2"/>"#,
        r#"<w:top w:val="double" w:sz="6" w:space="2" w:color="ff0000"/>"#,
        r#"<w:bottom w:val="single" w:sz="0" w:space="0" w:color="auto"/>"#, r#"<w:between w:val="dotted" w:sz="2""#,
        r#"w:val="solid""#, r#"w:fill="cccccc""#,
        r#"<w:tab w:val="right" w:pos="9026" w:leader="dot"/>"#, r#"<w:tab w:val="clear" w:pos="-720"/>"#,
        r#"<w:tab w:val="decimal" w:pos="100" w:leader="none"/>"#,
    ] {
        assert!(xml.contains(needle), "missing {needle} in {xml}");
    }
    // schema order inside pPr and rPr is the library's, not the plan's
    assert!(xml.find("<w:pBdr>").unwrap() < xml.find("<w:tabs>").unwrap());
}

#[test]
fn du4_every_enum_value_is_accepted() {
    for v in ["single","dashDotStroked","dashed","dashSmallGap","dotDash","dotDotDash","dotted","double","doubleWave","inset","nil","none","outset",
        "thick","thickThinLargeGap","thickThinMediumGap","thickThinSmallGap","thinThickLargeGap","thinThickMediumGap","thinThickSmallGap",
        "thinThickThinLargeGap","thinThickThinMediumGap","thinThickThinSmallGap","threeDEmboss","threeDEngrave","triple","wave"] {
        make(&with_blocks(json!([para(json!(null), json!([run("x", json!({"bdr":{"val":v}}))]))])));
    }
    for v in ["clear","diagCross","diagStripe","horzCross","horzStripe","nil","pct5","pct10","pct12","pct15","pct20","pct25","pct30","pct35","pct37",
        "pct40","pct45","pct50","pct55","pct60","pct62","pct65","pct70","pct75","pct80","pct85","pct87","pct90","pct95","reverseDiagStripe",
        "solid","thinDiagCross","thinDiagStripe","thinHorzCross","thinReverseDiagStripe","thinVertStripe","vertStripe"] {
        make(&with_blocks(json!([para(json!({"shd":{"val":v}}), json!([]))])));
    }
    for v in ["left","right","center","bar","clear","decimal","end","num","start"] {
        make(&with_blocks(json!([para(json!({"tabs":[{"val":v,"pos":0}]}), json!([]))])));
    }
    for v in ["dot","hyphen","middleDot","none","underscore"] {
        make(&with_blocks(json!([para(json!({"tabs":[{"val":"left","pos":0,"leader":v}]}), json!([]))])));
    }
    make(&with_blocks(json!([para(json!(null), json!([run("x", json!({"vertAlign":"subscript"}))]))])));
}

#[test]
fn du4_refusals_and_both_sides_of_each_range() {
    const R: &str = "/sections/0/blocks/0/inlines/0/rPr";
    const P: &str = "/sections/0/blocks/0/pPr";
    let in_run = |r: Value| with_blocks(json!([para(json!(null), json!([run("x", r)]))]));
    let in_para = |p: Value| with_blocks(json!([para(p, json!([]))]));
    // (value that is accepted, value that is refused) per range field
    for (field, ok, bad) in [
        ("spacing", -31_680, -31_681), ("spacing", 31_680, 31_681), ("kern", 1, 0), ("kern", 3_276, 3_277),
        ("szCs", 1, 0), ("szCs", 3_276, 3_277),
    ] {
        make(&in_run(json!({field: ok})));
        refused(&in_run(json!({field: bad})), "ValueOutOfRange", &format!("{R}/{field}"));
    }
    for (key, ok, bad) in [("sz", 0, -1), ("sz", 96, 97), ("space", 0, -1), ("space", 31, 32)] {
        make(&in_run(json!({"bdr":{"val":"single", key: ok}})));
        refused(&in_run(json!({"bdr":{"val":"single", key: bad}})), "ValueOutOfRange", &format!("{R}/bdr/{key}"));
        make(&in_para(json!({"pBdr":{"left":{"val":"single", key: ok}}})));
        refused(&in_para(json!({"pBdr":{"left":{"val":"single", key: bad}}})), "ValueOutOfRange", &format!("{P}/pBdr/left/{key}"));
    }
    for (ok, bad) in [(0, -1), (9, 10)] {
        make(&in_para(json!({"outlineLvl": ok})));
        refused(&in_para(json!({"outlineLvl": bad})), "ValueOutOfRange", &format!("{P}/outlineLvl"));
    }
    for (ok, bad) in [(-31_680, -31_681), (31_680, 31_681)] {
        make(&in_para(json!({"tabs":[{"val":"left","pos":ok}]})));
        refused(&in_para(json!({"tabs":[{"val":"left","pos":bad}]})), "ValueOutOfRange", &format!("{P}/tabs/0/pos"));
    }
    // shape and value refusals
    refused(&in_para(json!({"tabs":[]})), "InvalidPlan", &format!("{P}/tabs"));
    refused(&in_para(json!({"tabs":{"val":"left","pos":0}})), "InvalidPlan", &format!("{P}/tabs"));
    refused(&in_para(json!({"tabs":[{"val":"left"}]})), "InvalidPlan", &format!("{P}/tabs/0"));
    refused(&in_para(json!({"tabs":[{"val":"middle","pos":0}]})), "InvalidPlan", &format!("{P}/tabs/0/val"));
    refused(&in_para(json!({"tabs":[{"val":"left","pos":0,"leader":"dash"}]})), "InvalidPlan", &format!("{P}/tabs/0/leader"));
    refused(&in_para(json!({"tabs":[{"val":{"a":1},"pos":0}]})), "InvalidPlan", &format!("{P}/tabs/0/val"));
    refused(&in_para(json!({"pBdr":{}})), "InvalidPlan", &format!("{P}/pBdr"));
    refused(&in_para(json!({"pBdr":{"bar":{"val":"single"}}})), "UnsupportedInUnit", &format!("{P}/pBdr/bar"));
    refused(&in_para(json!({"pBdr":{"top":{"sz":4}}})), "InvalidPlan", &format!("{P}/pBdr/top"));
    refused(&in_para(json!({"pBdr":{"top":{"val":"wavy"}}})), "InvalidPlan", &format!("{P}/pBdr/top/val"));
    refused(&in_para(json!({"pBdr":{"top":{"val":"single","color":"red"}}})), "InvalidPlan", &format!("{P}/pBdr/top/color"));
    refused(&in_para(json!({"shd":{"fill":"zzzzzz"}})), "InvalidPlan", &format!("{P}/shd/fill"));
    refused(&in_para(json!({"shd":{"color":"12"}})), "InvalidPlan", &format!("{P}/shd/color"));
    refused(&in_para(json!({"shd":{"val":"pct7"}})), "InvalidPlan", &format!("{P}/shd/val"));
    refused(&in_para(json!({"widowControl":1})), "InvalidPlan", &format!("{P}/widowControl"));
    refused(&in_para(json!({"bidi":"yes"})), "InvalidPlan", &format!("{P}/bidi"));
    refused(&in_para(json!({"outlineLvl":1.5})), "InvalidPlan", &format!("{P}/outlineLvl"));
    refused(&in_para(json!({"contextualSpacing":true})), "UnsupportedInUnit", &format!("{P}/contextualSpacing"));
    refused(&in_para(json!({"ind":{"start":1}})), "UnsupportedInUnit", &format!("{P}/ind/start"));
    refused(&in_run(json!({"lang":{}})), "InvalidPlan", &format!("{R}/lang"));
    refused(&in_run(json!({"lang":{"val":""}})), "InvalidPlan", &format!("{R}/lang/val"));
    refused(&in_run(json!({"lang":{"eastAsia":"ja JP"}})), "InvalidPlan", &format!("{R}/lang/eastAsia"));
    refused(&in_run(json!({"lang":{"bidi":"ar_SA"}})), "InvalidPlan", &format!("{R}/lang/bidi"));
    refused(&in_run(json!({"lang":{"x":"y"}})), "UnsupportedInUnit", &format!("{R}/lang/x"));
    refused(&in_run(json!({"vertAlign":"baseline"})), "InvalidPlan", &format!("{R}/vertAlign"));
    refused(&in_run(json!({"bdr":{"val":"single","color":"#ff0000"}})), "InvalidPlan", &format!("{R}/bdr/color"));
    refused(&in_run(json!({"shd":{"fill":1}})), "InvalidPlan", &format!("{R}/shd/fill"));
    refused(&in_run(json!({"caps":"yes"})), "InvalidPlan", &format!("{R}/caps"));
    refused(&in_run(json!({"emphasisMark":{"type":"dot"}})), "UnsupportedInUnit", &format!("{R}/emphasisMark"));
    refused(&in_run(json!({"kern":[1]})), "InvalidPlan", &format!("{R}/kern"));
    // `tabs` is no longer a later-unit field, but is still not accepted in a run
    refused(&in_run(json!({"tabs":[]})), "UnsupportedInUnit", &format!("{R}/tabs"));
}

#[test]
fn toc_fill_and_ranges() {
    let toc = json!({"kind":"toc","alias":"Contents","switches":{},"fill":"cached","cachedEntries":[]});
    let mut bad = toc.clone();
    bad["fill"] = json!("empty");
    refused(&with_blocks(json!([bad])), "InvalidPlan", "/sections/0/blocks/0/fill");
    for range in ["0-2","1-10","4-3","2"] {
        let mut bad = toc.clone();
        bad["switches"]["headingStyleRange"] = json!(range);
        refused(&with_blocks(json!([bad])), "InvalidPlan", "/sections/0/blocks/0/switches/headingStyleRange");
    }
    let mut bad = toc.clone();
    bad["cachedEntries"] = json!([{"title":"bad","level":10}]);
    refused(&with_blocks(json!([bad])), "InvalidValue", "/sections/0/blocks/0");
    let mut bad = toc.clone();
    bad["beginDirty"] = json!(false);
    refused(&with_blocks(json!([bad])), "StaleFieldRisk", "/sections/0/blocks/0");

    let heading = json!({"kind":"paragraph","style":"Heading1","inlines":[run("Chapter", json!({}))]});
    let blank = with_blocks(json!([toc, heading]));
    let base = make(&with_blocks(json!([heading])));
    assert!(!body(&make(&blank)).contains("_Toc"));
    let mut load = with_blocks(json!([{"kind":"toc","alias":"","switches":{},"fill":"empty"}]));
    load["base"] = json!({"sha256":inspect(&base).unwrap().sha256});
    let xml = body(&build(Some(&base), &load.to_string()).unwrap());
    assert!(xml.contains("<w:sdt>") && !xml.contains("_Toc"));
    let before = base.clone();
    load["sections"][0]["blocks"][0]["fill"] = json!("fromHeadings");
    let err = build(Some(&base), &load.to_string()).unwrap_err();
    assert_eq!((err.code, err.path.as_str()), ("InvalidPlan", "/sections/0/blocks/0/fill"));
    assert_eq!(base, before);
}

#[test]
fn adjacent_trailing_tocs_keep_plan_order() {
    let toc = |alias: &str| json!({"kind":"toc","alias":alias,"switches":{},"fill":"fromHeadings"});
    let heading = json!({"kind":"paragraph","style":"Heading1","inlines":[run("Chapter", json!({}))]});
    let plan = with_blocks(json!([heading, toc("Alpha"), toc("Beta")]));
    let bytes = make(&plan);
    assert_eq!(bytes, make(&plan));
    let xml = body(&bytes);
    assert!(xml.find("Alpha").unwrap() < xml.find("Beta").unwrap());
    assert_eq!(xml.matches("PAGEREF").count(), 2);
}

/// m4: entry style falls back to the id `TOC{level}` (docx `entryStyleOf`) when no style is named `toc N`.
#[test]
fn toc_entry_style_follows_replaced_toc_styles() {
    let heading = json!({"kind":"paragraph","style":"Heading2","inlines":[run("Sub", json!({}))]});
    let toc = json!({"kind":"toc","alias":"","switches":{},"fill":"fromHeadings"});
    let mut p = with_blocks(json!([heading, toc]));
    // TOC2 loses its `toc 2` name, so the id fallback applies.
    p["styles"] = json!({"replace":[{"id":"TOC2","type":"paragraph","name":"TOC2","rPr":{"b":true}}]});
    assert!(body(&make(&p)).contains("<w:pStyle w:val=\"TOC2\"/>"));
    // TOC2 replaced by another id named `TOC 2`: the name wins.
    p["styles"] = json!({"remove":["TOC2"],"add":[{"id":"Entry2","type":"paragraph","name":"TOC 2"}]});
    let xml = body(&make(&p));
    assert!(xml.contains("<w:pStyle w:val=\"Entry2\"/>") && !xml.contains("w:val=\"TOC2\""));
}

#[test]
fn table_plan_grid_and_nested_paths() {
    let mut table = json!({"kind":"table","columnWidths":[1200,800],"rows":[
        {"header":true,"cantSplit":true,"cells":[{"span":2,"vMerge":"restart","blocks":[
            para(json!({}), json!([run("hello", json!({"b":true}))]))
        ]}]},
        {"header":false,"cantSplit":false,"cells":[{"span":2,"vMerge":"continue","blocks":[]}]}
    ]});
    let plan = with_blocks(json!([table]));
    let bytes = make(&plan);
    assert_eq!(bytes, make(&plan));
    let xml = part(&bytes, "word/document.xml");
    for token in ["w:tblHeader", "w:cantSplit", "w:gridSpan", "w:vMerge", "hello", "<w:b"] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    let cell = &mut table["rows"][0]["cells"][0];
    cell["span"] = json!(0);
    refused(&with_blocks(json!([table])), "ValueOutOfRange", "/sections/0/blocks/0/rows/0/cells/0/span");
    table["rows"][0]["cells"][0]["span"] = json!(3);
    refused(&with_blocks(json!([table])), "InconsistentGrid", "/sections/0/blocks/0");
    table["rows"][0]["cells"][0]["span"] = json!(2);
    table["rows"][0]["cells"][0]["blocks"][0]["inlines"][0]["rPr"]["color"] = json!("xyz");
    refused(&with_blocks(json!([table])), "InvalidPlan", "/sections/0/blocks/0/rows/0/cells/0/blocks/0/inlines/0/rPr/color");
}

#[test]
fn restart_requires_matching_continuation() {
    let start = json!({"span":1,"vMerge":"restart","blocks":[]});
    let plain = json!({"span":1,"blocks":[]});
    let cont = json!({"span":1,"vMerge":"continue","blocks":[]});
    for below in [None, Some(json!([plain, plain])), Some(json!([plain, cont])),
                  Some(json!([{"span":2,"vMerge":"continue","blocks":[]}]))] {
        let mut rows = vec![json!({"header":false,"cantSplit":false,"cells":[start, plain]})];
        if let Some(cells) = below {
            rows.push(json!({"header":false,"cantSplit":false,"cells":cells}));
        }
        let plan = with_blocks(json!([{"kind":"table","columnWidths":[500,500],"rows":rows}]));
        refused(&plan, "InvalidPlan", "/sections/0/blocks/0/rows/0/cells/0/vMerge");
    }
}

/// M2 of PR #940: every table, row and cell format reaches `word/document.xml`, a continuation cell
/// included. Dropping any one mapping in `table.rs` fails one of these.
#[test]
fn table_formats_reach_the_xml() {
    let bd = |style: &str, color: &str| json!({"style":style,"size":12,"space":3,"color":color});
    let w = |n: u32| json!({"type":"dxa","size":n});
    let cell = |merge: Value| json!({"width":w(3000),"span":1,"vMerge":merge,"shading":{"type":"solid","color":"00ff00","fill":"00aaFF"},
        "vAlign":"bottom","margins":{"top":w(11),"left":w(22),"bottom":w(33),"right":w(44)},
        "borders":{"top":bd("dashed","1122aa"),"diagonalDown":bd("dotted","4455Bb")},"blocks":[]});
    let table = json!({"kind":"table","width":w(7000),"columnWidths":[3000,4000],"layout":"fixed","alignment":"center","indent":w(120),
        "margins":{"top":w(1),"left":w(2),"bottom":w(3),"right":w(4)},
        "borders":{"top":bd("double","ff0000"),"insideVertical":bd("single","00fF00")},
        "rows":[{"height":{"value":300,"rule":"exact"},"header":true,"cantSplit":true,"cells":[cell(json!("restart")),{"span":1,"blocks":[]}]},
                {"height":{"value":200,"rule":"atLeast"},"header":false,"cantSplit":false,"cells":[cell(json!("continue")),{"span":1,"blocks":[]}]}]});
    let xml = body(&make(&with_blocks(json!([table]))));
    for (token, count) in [
        (r#"<w:tblW w:type="dxa" w:w="7000"/>"#, 1),
        (r#"<w:jc w:val="center"/>"#, 1),
        (r#"<w:tblInd w:type="dxa" w:w="120"/>"#, 1),
        (r#"<w:tblLayout w:type="fixed"/>"#, 1),
        (r#"<w:tblBorders><w:top w:val="double" w:sz="12" w:space="3" w:color="ff0000"/><w:insideV w:val="single" w:sz="12" w:space="3" w:color="00fF00"/></w:tblBorders>"#, 1),
        (r#"<w:tblCellMar><w:top w:type="dxa" w:w="1"/><w:left w:type="dxa" w:w="2"/><w:bottom w:type="dxa" w:w="3"/><w:right w:type="dxa" w:w="4"/></w:tblCellMar>"#, 1),
        (r#"<w:trHeight w:val="300" w:hRule="exact"/>"#, 1),
        (r#"<w:trHeight w:val="200" w:hRule="atLeast"/>"#, 1),
        ("<w:cantSplit/>", 1),
        ("<w:tblHeader/>", 1),
        (r#"<w:tcW w:type="dxa" w:w="3000"/>"#, 2),
        (r#"<w:vAlign w:val="bottom"/>"#, 2),
        (r#"<w:shd w:val="solid" w:color="00ff00" w:fill="00aaFF"/>"#, 2),
        (r#"<w:tcMar><w:top w:type="dxa" w:w="11"/><w:left w:type="dxa" w:w="22"/><w:bottom w:type="dxa" w:w="33"/><w:right w:type="dxa" w:w="44"/></w:tcMar>"#, 2),
        (r#"<w:tcBorders><w:top w:val="dashed" w:sz="12" w:space="3" w:color="1122aa"/><w:tl2br w:val="dotted" w:sz="12" w:space="3" w:color="4455Bb"/></w:tcBorders>"#, 2),
        (r#"<w:vMerge w:val="restart"/>"#, 1),
        ("<w:vMerge/>", 1),
    ] {
        assert_eq!(xml.matches(token).count(), count, "{token}: {xml}");
    }
}

/// m3 of PR #940: a new body of tables alone starts with the table (upstream has no leading paragraph).
#[test]
fn a_table_only_body_has_no_leading_paragraph() {
    let table = json!({"kind":"table","columnWidths":[1000],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"blocks":[]}]}]});
    for blocks in [json!([table]), json!([table, table])] {
        let xml = body(&make(&with_blocks(blocks.clone())));
        assert!(xml.starts_with("<w:body><w:tbl>"), "{xml}");
        assert_eq!(xml.matches("<w:tbl>").count(), blocks.as_array().unwrap().len());
        assert!(xml.contains("</w:tbl><w:p/><w:sectPr>"), "{xml}");
    }
}

/// m4 of PR #940: cells are filled last to first, so an earlier cell's paragraph index is still right
/// after a later cell gained paragraphs and a nested table.
#[test]
fn cells_keep_their_own_content_in_order() {
    let p = |t: &str| para(json!({}), json!([run(t, json!({}))]));
    let inner = json!({"kind":"table","columnWidths":[500],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"blocks":[p("inner")]}]}]});
    let outer = json!({"kind":"table","columnWidths":[500,500,500],"rows":[{"header":false,"cantSplit":false,"cells":[
        {"span":1,"blocks":[p("a1"), p("a2"), inner]}, {"span":1,"blocks":[p("b1"), p("b2")]}, {"span":1,"blocks":[p("c")]}]}]});
    let xml = body(&make(&with_blocks(json!([p("before"), outer, p("after")]))));
    let text = |s: &str| s.split("<w:t>").skip(1).map(|t| &t[..t.find("</w:t>").unwrap()]).collect::<Vec<_>>().join(",");
    assert_eq!(text(&xml), "before,a1,a2,inner,b1,b2,c,after");
    // the nested table holds only its own paragraph
    let nested = &xml[xml.rfind("<w:tbl>").unwrap()..xml.find("</w:tbl>").unwrap()];
    assert_eq!(text(nested), "inner");
    assert_eq!(xml.matches("<w:tc>").count(), 4, "{xml}");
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

/// A refusal of a media plan: on the blank base and on a loaded one (whose bytes stay as they were).
#[track_caller]
fn refused_media(plan: &Value, media: &[u8], code: &str, path: &str) {
    let e = ooxml_docx_wasm::build_media(None, &plan.to_string(), media).expect_err("expected a refusal");
    assert_eq!((e.code, e.path.as_str()), (code, path), "blank base");
    let base = make(&with_blocks(json!([para(json!({}), json!([run("b0", json!({}))]))])));
    let before = base.clone();
    let mut plan = plan.clone();
    plan["base"] = json!({"sha256": inspect(&base).unwrap().sha256});
    let e = ooxml_docx_wasm::build_media(Some(&base), &plan.to_string(), media).expect_err("expected a refusal on a loaded base");
    assert_eq!((e.code, e.path.as_str()), (code, path), "loaded base");
    assert_eq!(base, before, "the base is untouched");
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

/// m1 of PR #941: a vertical flip alone.
#[test]
fn flip_v_alone_is_written() {
    let xml = body(&make_media(&with_media(json!([image(json!({"flipV":true}))]), &[PNG.len()]), PNG));
    assert!(xml.contains(r#"flipV="1""#) && !xml.contains("flipH"), "{xml}");
}

/// M1 of PR #941: name and title reach `wp:docPr`; with no altText the name is empty, as upstream's.
#[test]
fn doc_pr_name_and_title_are_read_back() {
    let alt = json!({"name":"my name","description":"d","title":"my title"});
    let xml = body(&make_media(&with_media(json!([image(json!({"alt":alt}))]), &[PNG.len()]), PNG));
    assert!(xml.contains(r#"name="my name""#) && xml.contains(r#"title="my title""#) && xml.contains(r#"descr="d""#), "{xml}");
    let xml = body(&make_media(&with_media(json!([image(json!({}))]), &[PNG.len()]), PNG));
    assert!(xml.contains(r#"<wp:docPr id="1" name=""/>"#), "{xml}");
}

/// M2 of PR #941: an image in a paragraph after a TOC lands in its own paragraph.
#[test]
fn image_after_a_toc_stays_in_its_paragraph() {
    let toc = json!({"kind":"toc","alias":"Contents","switches":{},"fill":"cached","cachedEntries":[]});
    let mut plan = with_blocks(json!([para(json!({}), json!([run("a", json!({}))]), ), toc, para(json!({}), json!([image(json!({}))])), para(json!({}), json!([run("z", json!({}))]))]));
    plan["media"] = json!([{"len": PNG.len()}]);
    let xml = body(&make_media(&plan, PNG));
    let (a, sdt_end, img, z) = (xml.find("<w:t>a</w:t>").unwrap(), xml.find("</w:sdt>").unwrap(), xml.find("<w:drawing>").unwrap(), xml.find("<w:t>z</w:t>").unwrap());
    assert!(a < sdt_end && sdt_end < img && img < z, "{xml}");
    assert!(!xml[sdt_end..img].contains("<w:t>"), "the image is alone in its paragraph: {xml}");
    assert_eq!(xml.matches("<w:drawing>").count(), 1);
}

#[test]
fn hyperlink_and_image_keep_their_order() {
    let link = json!({"kind":"hyperlink","url":"https://a.b","inlines":[run("l", json!({}))]});
    let plan = with_media(json!([run("a", json!({})), link, image(json!({})), run("b", json!({}))]), &[PNG.len()]);
    let xml = body(&make_media(&plan, PNG));
    let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s} in {xml}"));
    assert!(at("<w:t>a</w:t>") < at("<w:hyperlink ") && at("<w:hyperlink ") < at("<w:drawing>") && at("<w:drawing>") < at("<w:t>b</w:t>"), "{xml}");
}

/// M1/m1 of PR #941: an image has no text, so it is placed by plan order among items at its text offset.
#[test]
fn image_keeps_plan_order_around_fields_and_links_to_later_bookmarks() {
    let seq = json!({"kind":"field","field":"seq","identifier":"F"});
    let fwd = json!({"kind":"hyperlink","anchor":"later","inlines":[run("jump", json!({}))]});
    let later = para(json!({}), json!([{"kind":"bookmark","name":"later","inlines":[run("x", json!({}))]}]));
    let build = |inlines: Value| {
        let mut plan = with_media(inlines, &[PNG.len()]);
        plan["sections"][0]["blocks"].as_array_mut().unwrap().push(later.clone());
        body(&make_media(&plan, PNG))
    };
    let order = |xml: &str, marks: &[&str]| {
        let at: Vec<usize> = marks.iter().map(|m| xml.find(m).unwrap_or_else(|| panic!("{m} in {xml}"))).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{marks:?} out of order in {xml}");
    };
    let t = |s: &str| format!("<w:t>{s}</w:t>");
    let (a, b, img, f, h) = (t("a"), t("b"), "<w:drawing>".to_owned(), "SEQ".to_owned(), "<w:hyperlink ".to_owned());
    // image before the item, same offset
    order(&build(json!([run("a", json!({})), image(json!({})), seq.clone(), run("b", json!({}))])), &[&a, &img, &f, &b]);
    order(&build(json!([run("a", json!({})), image(json!({})), fwd.clone(), run("b", json!({}))])), &[&a, &img, &h, &b]);
    order(&build(json!([image(json!({})), seq.clone(), run("b", json!({}))])), &[&img, &f, &b]);
    order(&build(json!([run("a", json!({})), image(json!({})), image(json!({})), seq.clone(), run("b", json!({}))])), &[&a, &img, &f, &b]);
    // the caption pattern: text between the field and the image
    order(&build(json!([run("a", json!({})), seq.clone(), run("b", json!({})), image(json!({}))])), &[&a, &f, &b, &img]);
    // an image after the item at the same offset cannot be placed
    let at = "/sections/0/blocks/0/inlines/2";
    for item in [seq, fwd] {
        let mut plan = with_media(json!([run("a", json!({})), item, image(json!({})), run("b", json!({}))]), &[PNG.len()]);
        plan["sections"][0]["blocks"].as_array_mut().unwrap().push(later.clone());
        refused_media(&plan, PNG, "UnsupportedInUnit", at);
    }
}

/// M1 of PR #941 round 3: after a link to a later bookmark the field has no anchor, and later images must not become one.
#[test]
fn field_after_a_link_is_refused_even_with_images_around() {
    let seq = json!({"kind":"field","field":"seq","identifier":"F"});
    let fwd = json!({"kind":"hyperlink","anchor":"later","inlines":[run("jump", json!({}))]});
    let later = para(json!({}), json!([{"kind":"bookmark","name":"later","inlines":[run("x", json!({}))]}]));
    let (a, b) = (run("a", json!({})), run("b", json!({})));
    let check = |inlines: Value, numbered: bool, at: &str| {
        let mut plan = with_media(inlines, &[PNG.len()]);
        plan["sections"][0]["blocks"][0]["pPr"] = if numbered { json!({"numbering":{"num":0,"ilvl":0}}) } else { json!({}) };
        if numbered {
            plan["abstractNums"] = json!([{"ref":"a","levels":[{"ilvl":0,"fmt":"decimal","text":"%1","start":1,"jc":"left"}]}]);
            plan["nums"] = json!([{"abstract":0,"startOverrides":[]}]);
        }
        plan["sections"][0]["blocks"].as_array_mut().unwrap().push(later.clone());
        refused_media(&plan, PNG, "UnsupportedContext", at);
    };
    let at = "/sections/0/blocks/0/inlines/3";
    check(json!([a.clone(), image(json!({})), fwd.clone(), seq.clone(), b.clone(), image(json!({}))]), false, at);
    check(json!([a.clone(), image(json!({})), fwd.clone(), seq.clone(), b.clone(), image(json!({}))]), true, at);
    check(json!([image(json!({})), fwd.clone(), seq.clone(), b.clone(), image(json!({}))]), false, "/sections/0/blocks/0/inlines/2");
}

/// M1/m2 of PR #941: a bookmark is a text range, so an image on its edge or alone in it is refused.
#[test]
fn image_on_a_bookmark_edge_is_refused() {
    let bm = |inlines: Value| json!({"kind":"bookmark","name":"bm","inlines":inlines});
    let at = "/sections/0/blocks/0/inlines/1/inlines";
    let a = || run("a", json!({}));
    refused_media(&with_media(json!([run("z", json!({})), bm(json!([a(), image(json!({}))]))]), &[PNG.len()]), PNG, "UnsupportedInUnit", at);
    refused_media(&with_media(json!([run("z", json!({})), bm(json!([image(json!({})), a()]))]), &[PNG.len()]), PNG, "UnsupportedInUnit", at);
    refused_media(&with_media(json!([run("z", json!({})), bm(json!([image(json!({}))]))]), &[PNG.len()]), PNG, "UnsupportedInUnit", at);
    // inside the range, or outside it, is fine
    let xml = body(&make_media(&with_media(json!([a(), image(json!({})), bm(json!([a(), image(json!({})), run("c", json!({}))])), image(json!({}))]), &[PNG.len()]), PNG));
    assert_eq!(xml.matches("<w:drawing>").count(), 3, "{xml}");
}

#[test]
fn image_in_a_numbered_paragraph_keeps_its_numbering() {
    let mut p = with_blocks(json!([para(json!({"numbering":{"num":0,"ilvl":0}}), json!([image(json!({}))]))]));
    p["abstractNums"] = json!([{"ref":"a","levels":[{"ilvl":0,"fmt":"decimal","text":"%1","start":1,"jc":"left"}]}]);
    p["nums"] = json!([{"abstract":0,"startOverrides":[]}]);
    p["media"] = json!([{"len": PNG.len()}]);
    let xml = body(&make_media(&p, PNG));
    let (num, img) = (xml.find("<w:numPr>").unwrap(), xml.find("<w:drawing>").unwrap());
    assert!(num < img && xml.matches("<w:p>").count() + xml.matches("<w:p ").count() == 1, "{xml}");
}

#[test]
fn image_on_a_loaded_base_reuses_the_part() {
    let first = make_media(&with_media(json!([image(json!({}))]), &[PNG.len()]), PNG);
    let mut plan = with_media(json!([image(json!({}))]), &[PNG.len()]);
    plan["base"] = json!({"sha256": inspect(&first).unwrap().sha256});
    let out = ooxml_docx_wasm::build_media(Some(&first), &plan.to_string(), PNG).unwrap();
    assert_eq!(names(&out).iter().filter(|n| n.starts_with("word/media/")).count(), 1);
    assert_eq!(body(&out).matches("<w:drawing>").count(), 2);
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
    refused_media(&with_media(json!([image(json!({}))]), &[64 * 1024 * 1024 + 1]), PNG, "PlanTooLarge", "/media");
    refused_media(&with_media(json!([image(json!({}))]), &[40 << 20, 40 << 20]), PNG, "PlanTooLarge", "/media");
    refused_media(&with_media(json!([image(json!({"cx":0}))]), &[PNG.len()]), PNG, "ValueOutOfRange", &format!("{at}/cx"));
    refused_media(&with_media(json!([image(json!({"floating":{}}))]), &[PNG.len()]), PNG, "UnsupportedInUnit", &format!("{at}/floating"));
    refused_media(&with_media(json!([image(json!({"alt":{"id":"7"}}))]), &[PNG.len()]), PNG, "UnsupportedInUnit", &format!("{at}/alt/id"));
    refused_media(&with_media(json!([image(json!({"type":"svg"}))]), &[PNG.len()]), PNG, "InvalidPlan", &format!("{at}/type"));
    // a header-looking but unreadable image reaches ooxml-docx's own refusal, at the inline
    let bad = [&PNG[..8], &[0u8; 8]].concat();
    refused_media(&with_media(json!([image(json!({}))]), &[bad.len()]), &bad, "UnsupportedImage", at);
}

// ---------------------------------------------------------------- images in tables (du7 with du8)

fn table_with(inlines: Value) -> Value {
    json!({"kind":"table","columnWidths":[1200],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"blocks":[para(json!({}), inlines)]}]}]})
}

fn media_plan(blocks: Value, lens: &[usize]) -> Value {
    let mut p = with_blocks(blocks);
    p["media"] = lens.iter().map(|n| json!({"len": n})).collect();
    p
}

#[test]
fn image_in_a_table_cell_and_outside_the_table() {
    let plan = media_plan(
        json!([para(json!({}), json!([image(json!({}))])), table_with(json!([run("c", json!({})), image(json!({}))]))]),
        &[PNG.len()],
    );
    let bytes = make_media(&plan, PNG);
    let xml = part(&bytes, "word/document.xml");
    assert_eq!(xml.matches("<w:drawing>").count(), 2, "{xml}");
    let tbl = &xml[xml.find("<w:tbl>").unwrap()..xml.find("</w:tbl>").unwrap()];
    assert_eq!(tbl.matches("<w:drawing>").count(), 1, "the cell's image is inside the table: {xml}");
    assert!(xml[..xml.find("<w:tbl>").unwrap()].contains("<w:drawing>"), "the body's image is before the table");
    assert_eq!(bytes, make_media(&plan, PNG), "byte-identical twice");
}

#[test]
fn image_refusals_in_a_table_cell_leave_the_base_untouched() {
    let cell = "/sections/0/blocks/0/rows/0/cells/0/blocks/0/inlines/0";
    let plan = |extra: Value| media_plan(json!([table_with(json!([image(extra)]))]), &[PNG.len()]);
    refused_media(&plan(json!({"type":"jpg"})), PNG, "MediaKindMismatch", &format!("{cell}/type"));
    refused_media(&plan(json!({"media":3})), PNG, "DanglingReference", &format!("{cell}/media"));
    refused_media(&plan(json!({"cx":0})), PNG, "ValueOutOfRange", &format!("{cell}/cx"));
}

// ---------------------------------------------------------------- sections, headers, footers, page fields (du9)

fn field(name: &str) -> Value {
    json!({"kind":"field","field":name})
}

#[test]
fn section_stories_and_fields() {
    let mut p = empty();
    p["sections"][0]["columns"] = json!({"count":2,"equalWidth":false,"children":[{"width":2000,"space":720},{"width":4000}]});
    p["sections"][0]["pageNumbers"] = json!({"start":7,"fmt":"upperRoman"});
    p["sections"][0]["headers"] = json!({"first":{"blocks":[para(json!(null),json!([field("page"), field("numPages"), field("sectionPages")]))]}});
    p["sections"][0]["blocks"] = json!([para(json!(null),json!([
        {"kind":"field","field":"page","rPr":{"b":true}}, {"kind":"run","text":"after"}
    ]))]);
    let bytes = make(&p);
    assert_eq!(bytes, make(&p));
    let xml = body(&bytes);
    assert!(xml.find(" PAGE ").unwrap() < xml.find("after").unwrap());
    assert!(xml.matches("<w:b").count() >= 5, "{xml}");
    for attr in ["w:start=\"7\"", "w:fmt=\"upperRoman\"", "w:w=\"2000\"", "w:space=\"720\"", "w:w=\"4000\""] {
        assert!(xml.contains(attr), "{xml}");
    }
    let header = part(&bytes, &names(&bytes).into_iter().find(|n| n.starts_with("word/header")).unwrap());
    for f in [" PAGE ", " NUMPAGES ", " SECTIONPAGES "] {
        assert!(header.contains(f), "{header}");
    }
    let mut too_many = p.clone();
    too_many["sections"][0]["columns"] = json!({"count":46,"children":vec![json!({"width":100});46]});
    refused(&too_many, "InvalidPlan", "/sections/0/columns/children");
    p["sections"][0]["columns"]["count"] = json!(3);
    refused(&p, "InvalidPlan", "/sections/0/columns/children");
    p["sections"][0]["columns"]["count"] = json!(0);
    refused(&p, "ValueOutOfRange", "/sections/0/columns/count");
    p["sections"][0]["columns"]["count"] = json!(2);
    p["sections"][0]["pageNumbers"]["start"] = json!(-1);
    refused(&p, "ValueOutOfRange", "/sections/0/pageNumbers/start");
    p["sections"][0]["pageNumbers"]["start"] = json!(1);
    p["sections"][0]["headers"]["first"]["blocks"][0]["inlines"][0]["field"] = json!("bad");
    refused(&p, "InvalidPlan", "/sections/0/headers/first/blocks/0/inlines/0/field");
}

/// m3 of PR #937: the three page fields keep their own instructions, in plan order.
#[test]
fn page_fields_keep_their_instructions_in_order() {
    let xml = body(&make(&with_blocks(json!([para(json!(null), json!([field("page"), run("|", json!(null)), field("numPages"), field("sectionPages")]))]))));
    let at = |code: &str| xml.find(code).unwrap_or_else(|| panic!("{code}: {xml}"));
    assert!(at(" PAGE ") < at("|") && at("|") < at(" NUMPAGES ") && at(" NUMPAGES ") < at(" SECTIONPAGES "), "{xml}");
    // rPr on the field reaches all of its runs; without one the field is plain next to bold text
    let xml = body(&make(&with_blocks(json!([para(json!(null), json!([run("B", json!({"b":true})), field("page")]))]))));
    let field_xml = &xml[xml.find("w:fldChar").unwrap()..];
    assert!(!field_xml.contains("<w:b"), "{xml}");
}

fn two_sections(first: Value, second: Value) -> Value {
    let mut p = empty();
    p["sections"] = json!([{"blocks":first},{"blocks":second}]);
    p
}

fn list_plan(mut p: Value) -> Value {
    p["abstractNums"] = json!([{"ref":"a","levels":[{"ilvl":0,"fmt":"decimal","text":"%1.","start":1,"jc":"left"}]}]);
    p["nums"] = json!([{"abstract":0,"startOverrides":[[0,1]]}]);
    p
}

fn sectpr_count(xml: &str) -> usize {
    xml.matches("<w:sectPr").count()
}

/// M1 of PR #937: numbering, TOC, hyperlinks, bookmarks, tables, images and fields in the 2nd and
/// later sections, with the section break after a table, a TOC or nothing at all.
#[test]
fn every_block_works_in_a_later_section() {
    let toc = json!({"kind":"toc","alias":"Contents","switches":{},"fill":"cached","cachedEntries":[]});
    let table = json!({"kind":"table","columnWidths":[1200],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"blocks":[para(json!({}), json!([run("cell", json!({}))]))]}]}]});
    let numbered = para(json!({"numbering":{"num":0,"ilvl":0}}), json!([run("item", json!({}))]));
    let mut p = list_plan(json!({"version":1,"base":null,"created":CREATED,"media":[{"len":PNG.len()}],"sections":[
        {"blocks":[para(json!({}), json!([run("s0", json!({}))])), toc.clone()]},
        {"blocks":[
            para(json!({}), json!([{"kind":"bookmark","name":"bm","inlines":[run("marked", json!({}))]}, {"kind":"hyperlink","url":"https://example.com/","inlines":[run("web", json!({}))]}])),
            numbered.clone(),
            para(json!({}), json!([run("see ", json!({})), {"kind":"field","field":"pageRef","bookmark":"bm"}])),
            table.clone(),
        ]},
        {"blocks":[
            para(json!({}), json!([{"kind":"hyperlink","anchor":"bm","inlines":[run("back", json!({}))]}])),
            para(json!({}), json!([run("p", json!({})), field("page")])),
            numbered,
            para(json!({}), json!([image(json!({}))])),
            table,
        ]},
        {"blocks":[]},
    ]}));
    p["sections"][2]["headers"] = json!({"default":{"blocks":[para(json!({}), json!([run("H", json!({})), field("page")]))]}});
    let bytes = make_media(&p, PNG);
    assert_eq!(bytes, make_media(&p, PNG));
    let xml = body(&bytes);
    assert_eq!(sectpr_count(&xml), 4, "{xml}");
    for token in ["w:bookmarkStart", "PAGEREF", "w:hyperlink", "w:drawing", " PAGE ", "w:sdt", "<w:numPr>", "item", "cell", "back"] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    // numbering is written once per list paragraph, in the second and third sections alike
    assert_eq!(xml.matches("<w:numPr>").count(), 2, "{xml}");
    // a section that ends in a TOC or a table gets its own paragraph to hold the break: each break is in a paragraph
    let after_second_table = &xml[xml.find("</w:tbl>").unwrap()..];
    assert!(after_second_table.starts_with("</w:tbl><w:p>") && after_second_table[..after_second_table.find("</w:p>").unwrap()].contains("<w:sectPr"), "{after_second_table}");
    // the header: its own part, in the third section only
    let headers: Vec<_> = names(&bytes).into_iter().filter(|n| n.starts_with("word/header")).collect();
    assert_eq!(headers.len(), 1);
    assert!(part(&bytes, &headers[0]).contains(" PAGE "));
    assert!(xml.matches("<w:headerReference").count() >= 1);
}

/// A page field in a table cell keeps its paragraph when an earlier cell grows (the cells are written last to first).
#[test]
fn page_fields_in_table_cells_follow_their_paragraph() {
    let plain = |t: &str| para(json!({}), json!([run(t, json!({}))]));
    let table = json!({"kind":"table","columnWidths":[1200,1200],"rows":[{"header":false,"cantSplit":false,"cells":[
        {"span":1,"blocks":[plain("a"), plain("b"), plain("c")]},
        {"span":1,"blocks":[para(json!({}), json!([run("p", json!({})), field("page")])), para(json!({}), json!([field("numPages")]))]},
    ]}]});
    let xml = body(&make(&two_sections(json!([table]), json!([plain("z")]))));
    let at = |needle: &str| xml.find(needle).unwrap_or_else(|| panic!("{needle}: {xml}"));
    assert!(at(">c<") < at(">p<") && at(">p<") < at(" PAGE ") && at(" PAGE ") < at(" NUMPAGES ") && at(" NUMPAGES ") < at(">z<"), "{xml}");
    // the field sits in the second cell's paragraph, not in the first cell's
    let second = &xml[at(">c<")..];
    assert!(second[..second.find(" PAGE ").unwrap()].contains("</w:tc><w:tc>"), "{xml}");
}

/// What a header or footer cannot hold is refused at its own path, without output.
#[test]
fn a_header_refuses_what_it_cannot_hold() {
    let story = |blocks: Value, extra: Value| {
        let mut p = empty();
        p["sections"][0]["headers"] = json!({"default":{"blocks":blocks}});
        p["sections"][0]["footers"] = json!({"even":{"blocks":[]}});
        for (k, v) in extra.as_object().into_iter().flatten() { p[k] = v.clone(); }
        p
    };
    let at = |inline: Value| story(json!([para(json!({}), json!([inline]))]), json!({}));
    let root = "/sections/0/headers/default/blocks/0";
    refused(&at(json!({"kind":"hyperlink","url":"https://example.com/","inlines":[run("w", json!({}))]})), "UnsupportedInUnit", &format!("{root}/inlines/0"));
    refused(&at(json!({"kind":"bookmark","name":"b","inlines":[run("w", json!({}))]})), "UnsupportedInUnit", &format!("{root}/inlines/0"));
    refused(&at(json!({"kind":"field","field":"seq","identifier":"Figure"})), "UnsupportedInUnit", &format!("{root}/inlines/0"));
    refused(&story(json!([{"kind":"toc","alias":"","switches":{},"fill":"cached","cachedEntries":[]}]), json!({})), "UnsupportedInUnit", root);
    let mut listed = list_plan(story(json!([para(json!({"numbering":{"num":0,"ilvl":0}}), json!([]))]), json!({})));
    listed["nums"] = json!([{"abstract":0,"startOverrides":[[0,1]]}]);
    refused(&listed, "UnsupportedInUnit", &format!("{root}/pPr/numbering"));
    // a page field next to a link in a body paragraph
    refused(&with_blocks(json!([para(json!({}), json!([field("page"), {"kind":"hyperlink","url":"https://example.com/","inlines":[run("w", json!({}))]}]))])), "UnsupportedInUnit", "/sections/0/blocks/0/inlines/0");
}

/// A section that ends in a table or a TOC, or is empty, gets a paragraph for the break (like upstream).
#[test]
fn a_section_break_after_a_table_or_toc_gets_a_paragraph() {
    let table = json!({"kind":"table","columnWidths":[1200],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"blocks":[]}]}]});
    let xml = body(&make(&two_sections(json!([table]), json!([para(json!({}), json!([run("b", json!({}))]))]))));
    let end = xml.find("</w:tbl>").unwrap();
    let next = &xml[end + "</w:tbl>".len()..];
    assert!(next.starts_with("<w:p>") && next[..next.find("</w:p>").unwrap()].contains("<w:sectPr"), "{xml}");
    assert!(next.find("<w:sectPr").unwrap() < next.find(">b<").unwrap(), "{xml}");
    let toc = json!({"kind":"toc","alias":"","switches":{},"fill":"cached","cachedEntries":[]});
    let xml = body(&make(&two_sections(json!([toc]), json!([para(json!({}), json!([run("b", json!({}))]))]))));
    assert_eq!(sectpr_count(&xml), 2, "{xml}");
    assert!(xml.find("</w:sdt>").unwrap() < xml.find("<w:sectPr").unwrap(), "{xml}");
    // an empty last section: its own paragraph
    assert_eq!(sectpr_count(&body(&make(&two_sections(json!([]), json!([]))))), 2);
    let xml = body(&make(&two_sections(json!([para(json!({}), json!([]))]), json!([]))));
    assert_eq!(xml.matches("<w:p>").count() + xml.matches("<w:p/>").count(), 2, "{xml}");
}

#[test]
fn even_and_odd_headers_setting_and_sections_refuse_without_output() {
    let mut p = empty();
    p["settings"] = json!({"evenAndOddHeaders":true,"updateFields":true});
    let bytes = make(&p);
    let settings = part(&bytes, "word/settings.xml");
    // the blank writes it off; on means no `w:val="false"`
    assert!(settings.contains("<w:evenAndOddHeaders") && !settings.contains(r#"<w:evenAndOddHeaders w:val="false""#) && settings.contains("updateFields"), "{settings}");
    p["settings"] = json!({"evenAndOddHeaders":false});
    assert!(part(&make(&p), "word/settings.xml").contains(r#"<w:evenAndOddHeaders w:val="false""#));
    // a bad style in the third section names its own path
    let mut bad = empty();
    bad["sections"] = json!([{"blocks":[]},{"blocks":[]},{"blocks":[{"kind":"paragraph","style":"Nope","inlines":[]}]}]);
    refused(&bad, "UnknownStyle", "/sections/2/blocks/0/style");
}

// ---------------------------------------------------------------- tables and images in headers and footers (M1 of PR #937 round 2)

fn one_cell(blocks: Value) -> Value {
    json!({"kind":"table","columnWidths":[3000],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"blocks":blocks}]}]})
}

/// `rels`: (id, target) of a part's relationships file.
fn rels_of(bytes: &[u8], part_name: &str) -> Vec<(String, String)> {
    let (dir, file) = part_name.rsplit_once('/').unwrap();
    let xml = part(bytes, &format!("{dir}/_rels/{file}.rels"));
    attrs(&xml, "<Relationship ", "Id").into_iter().zip(attrs(&xml, "<Relationship ", "Target")).collect()
}

/// The value of `attr` in every `tag` of `xml` (an attribute is `attr="value"`).
fn attrs(xml: &str, tag: &str, attr: &str) -> Vec<String> {
    let key = format!("{attr}=\"");
    xml.match_indices(tag).map(|(i, _)| {
        let end = i + xml[i..].find('>').unwrap();
        let at = xml[i..end].find(&key).unwrap_or_else(|| panic!("{attr} in {}", &xml[i..end])) + i + key.len();
        xml[at..at + xml[at..].find('"').unwrap()].to_owned()
    }).collect()
}

/// Every embed resolves in its own part's rels, no id repeats, every target is in the package,
/// and docPr ids are unique across all parts.
#[track_caller]
fn assert_sound(bytes: &[u8]) {
    let all = names(bytes);
    let mut doc_pr = Vec::new();
    for name in all.iter().filter(|n| n.starts_with("word/") && n.ends_with(".xml") && n.matches('/').count() == 1) {
        let xml = part(bytes, name);
        doc_pr.extend(attrs(&xml, "<wp:docPr ", "id"));
        if !all.contains(&format!("word/_rels/{}.rels", &name[5..])) {
            assert!(!xml.contains("r:embed"), "{name} embeds without rels");
            continue;
        }
        let rels = rels_of(bytes, name);
        let ids: BTreeSet<_> = rels.iter().map(|r| &r.0).collect();
        assert_eq!(ids.len(), rels.len(), "duplicate rel ids in {name}: {rels:?}");
        for (_, target) in &rels {
            if !target.starts_with("http") {
                assert!(all.contains(&format!("word/{target}")), "{name}: dangling {target}");
            }
        }
        for embed in attrs(&xml, "<a:blip ", "r:embed") {
            assert!(ids.contains(&embed), "{name}: {embed} is not in its rels");
        }
    }
    let unique: BTreeSet<_> = doc_pr.iter().collect();
    assert_eq!(unique.len(), doc_pr.len(), "docPr ids {doc_pr:?}");
}

fn story_plan(stories: Value) -> Value {
    let mut p = with_blocks(json!([para(json!({}), json!([run("body ", json!({})), image(json!({}))]))]));
    p["media"] = json!([{"len": PNG.len()}]);
    p["sections"][0]["titlePage"] = json!(true);
    for (k, v) in stories.as_object().unwrap() {
        p["sections"][0][k] = v.clone();
    }
    p
}

fn header_part(bytes: &[u8], prefix: &str) -> Vec<String> {
    names(bytes).into_iter().filter(|n| n.starts_with(&format!("word/{prefix}")) && n.ends_with(".xml")).collect()
}

#[test]
fn headers_and_footers_hold_images_and_tables() {
    let logo = para(json!({}), json!([image(json!({})), {"kind":"tab"}, run("Page ", json!({})), field("page")]));
    let plan = story_plan(json!({
        "headers": {
            "default": {"blocks": [logo.clone()]},
            "first": {"blocks": [para(json!({}), json!([image(json!({})), run("first", json!({}))]))]},
            "even": {"blocks": [one_cell(json!([para(json!({}), json!([image(json!({"alt":{"description":"in a cell"}}))]))]))]},
        },
        "footers": {"default": {"blocks": [one_cell(json!([para(json!({}), json!([run("p", json!({})), field("page")]))]))]}},
    }));
    let bytes = make_media(&plan, PNG);
    assert_eq!(bytes, make_media(&plan, PNG));
    assert_sound(&bytes);
    let headers = header_part(&bytes, "header");
    let footers = header_part(&bytes, "footer");
    assert_eq!((headers.len(), footers.len()), (3, 1), "{:?}", names(&bytes));
    let xmls: Vec<_> = headers.iter().map(|h| part(&bytes, h)).collect();
    let find = |needle: &str| xmls.iter().find(|x| x.contains(needle)).unwrap_or_else(|| panic!("{needle}: {xmls:?}"));
    // the logo paragraph: image, tab, text, then the field, in order
    let logo_xml = find(">Page <");
    let at = |n: &str| logo_xml.find(n).unwrap_or_else(|| panic!("{n}: {logo_xml}"));
    assert!(at("<w:drawing>") < at("<w:tab/>") && at("<w:tab/>") < at(">Page <") && at(">Page <") < at(" PAGE "), "{logo_xml}");
    // an image in the first-page header, and one inside a table cell of the even header
    assert!(find(">first<").contains("<w:drawing>"));
    let cell = find("in a cell");
    assert!(cell.contains("<w:tbl>") && cell.contains("<w:tc>") && cell.contains("<w:drawing>"), "{cell}");
    // each header part has its own relationship to the image; the footer table holds its page field in the cell
    for h in &headers {
        assert_eq!(rels_of(&bytes, h).iter().filter(|r| r.1.starts_with("media/")).count(), 1, "{h}");
    }
    let footer = part(&bytes, &footers[0]);
    assert!(footer.contains("<w:tbl>") && footer[footer.find("<w:tc>").unwrap()..footer.find("</w:tc>").unwrap()].contains(" PAGE "), "{footer}");
    // the body's image is in document.xml.rels only
    assert_eq!(rels_of(&bytes, "word/document.xml").iter().filter(|r| r.1.starts_with("media/")).count(), 1);
    assert_eq!(names(&bytes).iter().filter(|n| n.starts_with("word/media/")).count(), 1);
}

/// A page field shares its paragraph with an image or a bookmark (m2), in a header and in the body.
#[test]
fn a_page_field_may_share_a_paragraph_with_an_image_or_bookmark() {
    let mut plan = with_blocks(json!([
        para(json!({}), json!([{"kind":"bookmark","name":"bm","inlines":[run("marked", json!({}))]}, image(json!({})), run("x", json!({})), field("page")])),
        para(json!({}), json!([field("page"), image(json!({})), {"kind":"tab"}, field("numPages")])),
    ]));
    plan["media"] = json!([{"len": PNG.len()}]);
    let xml = body(&make_media(&plan, PNG));
    let at = |n: &str| xml.find(n).unwrap_or_else(|| panic!("{n}: {xml}"));
    assert!(at("bookmarkStart") < at("<w:drawing>") && at("<w:drawing>") < at(">x<") && at(">x<") < at(" PAGE "), "{xml}");
    let second = &xml[xml.rfind(" PAGE ").unwrap()..];
    assert!(second.find("<w:drawing>").unwrap() < second.find("<w:tab/>").unwrap() && second.find("<w:tab/>").unwrap() < second.find(" NUMPAGES ").unwrap(), "{xml}");
    // a page field inside a bookmark, or next to a link, stays refused
    let mut inside = with_blocks(json!([para(json!({}), json!([{"kind":"bookmark","name":"bm","inlines":[run("m", json!({})), field("page")]}]))]));
    inside["media"] = json!([]);
    refused(&inside, "UnsupportedInUnit", "/sections/0/blocks/0/inlines/0/inlines/1");
}

#[test]
fn a_header_image_on_a_loaded_base() {
    let base = make(&with_blocks(json!([para(json!({}), json!([run("b0", json!({}))]))])));
    let mut plan = with_blocks(json!([para(json!({}), json!([run("b1", json!({}))]))]));
    plan["media"] = json!([{"len": PNG.len()}]);
    plan["base"] = json!({"sha256": inspect(&base).unwrap().sha256});
    plan["sections"][0]["headers"] = json!({"default":{"blocks":[para(json!({}), json!([image(json!({})), run("H", json!({}))]))]}});
    let before = base.clone();
    let out = ooxml_docx_wasm::build_media(Some(&base), &plan.to_string(), PNG).unwrap();
    assert_eq!(base, before);
    assert_sound(&out);
    let headers = header_part(&out, "header");
    assert_eq!(headers.len(), 1);
    assert!(part(&out, &headers[0]).contains("<w:drawing>"));
    assert_eq!(rels_of(&out, &headers[0]).iter().filter(|r| r.1.starts_with("media/")).count(), 1);
    assert!(!rels_of(&out, "word/document.xml").iter().any(|r| r.1.starts_with("media/")));
    // a refusal inside a header image leaves the base as it was and returns no bytes
    let at = "/sections/0/headers/default/blocks/0/inlines/0";
    plan["base"] = json!(null);
    plan["sections"][0]["headers"]["default"]["blocks"][0]["inlines"][0]["type"] = json!("jpg");
    refused_media(&plan, PNG, "MediaKindMismatch", &format!("{at}/type"));
    plan["sections"][0]["headers"]["default"]["blocks"][0]["inlines"][0] = image(json!({"media":3}));
    refused_media(&plan, PNG, "DanglingReference", &format!("{at}/media"));
}

/// m1 of PR #937, replaced by #1017: a page field or PAGEREF directly before or after a TOC is written, in
/// both orders, with the TOC and the field in their plan places.
#[test]
fn a_page_field_next_to_a_toc_is_written() {
    let toc = json!({"kind":"toc","alias":"","switches":{},"fill":"cached","cachedEntries":[]});
    let pageref = json!({"kind":"field","field":"pageRef","bookmark":"bm"});
    let target = para(json!({}), json!([{"kind":"bookmark","name":"bm","inlines":[run("t", json!({}))]}]));
    for f in [field("page"), pageref] {
        let page = para(json!({}), json!([run("a ", json!({})), f]));
        for toc_first in [true, false] {
            let blocks = if toc_first { json!([toc, page, target]) } else { json!([page, toc, target]) };
            let xml = body(&make(&with_blocks(blocks)));
            let (sdt, end, text) = (xml.find("<w:sdt>").unwrap(), xml.find("</w:sdt>").unwrap(), xml.find(">a </w:t>").unwrap());
            assert!(if toc_first { end < text } else { text < sdt }, "{xml}");
        }
    }
}

/// Blocks after a table in a header keep their place: the index tracker counts the story's own paragraphs.
#[test]
fn blocks_after_a_table_in_a_footer_keep_their_place() {
    let plain = |t: &str| para(json!({}), json!([run(t, json!({}))]));
    let plan = story_plan(json!({"footers": {"default": {"blocks": [
        plain("before"),
        one_cell(json!([plain("c1"), para(json!({}), json!([run("c2", json!({})), field("page")]))])),
        para(json!({}), json!([run("after", json!({})), field("numPages")])),
        plain("last"),
    ]}}}));
    let bytes = make_media(&plan, PNG);
    assert_sound(&bytes);
    let footer = part(&bytes, &header_part(&bytes, "footer")[0]);
    let at = |n: &str| footer.find(n).unwrap_or_else(|| panic!("{n}: {footer}"));
    assert!(at(">before<") < at(">c1<") && at(">c1<") < at(">c2<") && at(">c2<") < at(" PAGE ") && at(" PAGE ") < at("</w:tbl>")
        && at("</w:tbl>") < at(">after<") && at(">after<") < at(" NUMPAGES ") && at(" NUMPAGES ") < at(">last<"), "{footer}");
}

// ---------------------------------------------------------------- footnotes and endnotes (du11)

fn notes_plan(footnotes: Value, endnotes: Value, inlines: Value) -> Value {
    let mut p = with_blocks(json!([para(json!(null), inlines)]));
    p["footnotes"] = footnotes;
    p["endnotes"] = endnotes;
    p
}

fn note(key: &str, text: &str) -> Value {
    json!({"key":key,"blocks":[para(json!({"jc":"right"}), json!([run(text, json!({"b":true}))]))]})
}

fn note_of(key: &str, inlines: Value) -> Value {
    json!({"key":key,"blocks":[para(json!(null), inlines)]})
}

fn fref(key: &str) -> Value {
    json!({"kind":"footnoteRef","key":key})
}

#[test]
fn notes_are_written_where_they_are_referenced() {
    let plan = notes_plan(
        json!([note("7", "first"), note("2", "second")]),
        json!([note("1", "end")]),
        json!([run("a", json!(null)), fref("2"), run("b", json!(null)), {"kind":"endnoteRef","key":"1"},
               fref("7"), run("c", json!(null))]),
    );
    let out = make(&plan);
    assert_eq!(out, make(&plan), "deterministic");
    let b = body(&out);
    // runs and references keep the plan order; ids are Rust's, in reference order
    let at = |s: &str| b.find(s).unwrap_or_else(|| panic!("{s} in {b}"));
    assert!(at("<w:t>a</w:t>") < at("w:footnoteReference w:id=\"1\"") && at("w:footnoteReference w:id=\"1\"") < at("<w:t>b</w:t>"));
    assert!(at("<w:t>b</w:t>") < at("w:endnoteReference w:id=\"1\"") && at("w:endnoteReference w:id=\"1\"") < at("w:footnoteReference w:id=\"2\""));
    assert!(at("w:footnoteReference w:id=\"2\"") < at("<w:t>c</w:t>"));
    let foot = part(&out, "word/footnotes.xml");
    assert!(foot.contains("<w:footnoteRef/>") && foot.contains("<w:t>second</w:t>") && foot.contains("<w:t>first</w:t>"), "{foot}");
    assert!(foot.find("second").unwrap() < foot.find("first").unwrap(), "id 1 is the first reference: {foot}");
    assert!(foot.contains("<w:jc w:val=\"right\"/>"), "{foot}");
    assert!(part(&out, "word/endnotes.xml").contains("<w:t>end</w:t>"));
    assert_eq!(inspect(&out).unwrap().footnote_count, 2);
}

#[test]
fn note_refusals() {
    let r = fref;
    // a reference to a note nobody defined
    refused(&notes_plan(json!([]), json!([]), json!([r("9")])), "UnknownFootnote", "/sections/0/blocks/0/inlines/0");
    refused(&notes_plan(json!([]), json!([]), json!([{"kind":"endnoteRef","key":"9"}])), "UnknownEndnote", "/sections/0/blocks/0/inlines/0");
    // a footnote key does not name an endnote
    refused(&notes_plan(json!([note("1", "x")]), json!([]), json!([{"kind":"endnoteRef","key":"1"}])), "UnknownEndnote", "/sections/0/blocks/0/inlines/0");
    // ooxml-docx writes a note with its one reference
    refused(&notes_plan(json!([note("1", "x")]), json!([]), json!([r("1"), r("1")])), "UnsupportedInUnit", "/sections/0/blocks/0/inlines/1");
    refused(&notes_plan(json!([note("1", "x")]), json!([]), json!([])), "UnsupportedInUnit", "/footnotes/0");
    refused(&notes_plan(json!([note("1", "x"), note("1", "y")]), json!([]), json!([r("1")])), "InvalidPlan", "/footnotes/1/key");
    refused(&notes_plan(json!([{"key":"1","blocks":[]}]), json!([]), json!([r("1")])), "UnsupportedInUnit", "/footnotes/0/blocks");
    // no note inside a note
    refused(&notes_plan(json!([note_of("1", json!([r("1")]))]), json!([]), json!([r("1")])), "UnsupportedInUnit", "/footnotes/0/blocks/0/inlines/0");
    // content errors are at the reference that writes the note
    let bad = json!({"key":"1","blocks":[{"kind":"paragraph","style":"NoSuchStyle","inlines":[]}]});
    refused(&notes_plan(json!([bad]), json!([]), json!([r("1")])), "UnknownStyle", "/sections/0/blocks/0/inlines/0");
    refused(&notes_plan(json!([{"key":1,"blocks":[]}]), json!([]), json!([])), "InvalidPlan", "/footnotes/0/key");
    refused(&notes_plan(json!({}), json!([]), json!([])), "InvalidPlan", "/footnotes");
    refused(&notes_plan(json!([{"key":"1","blocks":[],"x":1}]), json!([]), json!([])), "UnsupportedInUnit", "/footnotes/0/x");
    // a TOC or a table in a note
    let toc = json!({"key":"1","blocks":[{"kind":"toc","alias":"Contents","switches":{},"fill":"cached","cachedEntries":[]}]});
    refused(&notes_plan(json!([toc]), json!([]), json!([r("1")])), "UnsupportedInUnit", "/footnotes/0/blocks/0");
    let table = json!({"key":"1","blocks":[{"kind":"table","columnWidths":[1000],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"blocks":[]}]}]}]});
    refused(&notes_plan(json!([table]), json!([]), json!([r("1")])), "UnsupportedInUnit", "/footnotes/0/blocks/0");
    // a page field in a note
    refused(&notes_plan(json!([note_of("1", json!([field("page")]))]), json!([]), json!([r("1")])), "UnsupportedInUnit", "/footnotes/0/blocks/0/inlines/0");
}

/// The note text, after the mark, of every note paragraph in a part.
fn note_xml(out: &[u8], name: &str) -> String {
    part(out, name)
}

#[test]
fn a_note_keeps_its_hyperlink_field_and_bookmark() {
    let link = json!({"kind":"hyperlink","url":"https://example.com/","inlines":[run("site", json!({}))]});
    let mark = json!({"kind":"bookmark","name":"inNote","inlines":[run("marked", json!({}))]});
    let seq = json!({"kind":"field","field":"seq","identifier":"F"});
    let inlines = json!([run("x", json!({})), link, run("y", json!({})), mark, run("z", json!({})), seq]);
    let plan = notes_plan(json!([note_of("1", inlines.clone())]), json!([note_of("1", inlines)]), json!([run("a", json!({})), fref("1")]));
    let mut plan = plan;
    plan["sections"][0]["blocks"][0]["inlines"].as_array_mut().unwrap().push(json!({"kind":"endnoteRef","key":"1"}));
    // one bookmark name per document: the endnote repeats it
    plan["endnotes"][0]["blocks"][0]["inlines"][3]["name"] = json!("inEnd");
    let out = make(&plan);
    for name in ["word/footnotes.xml", "word/endnotes.xml"] {
        let xml = note_xml(&out, name);
        assert!(xml.contains("<w:hyperlink") && xml.contains("<w:t>site</w:t>"), "{name}: {xml}");
        assert!(xml.contains("<w:bookmarkStart") && xml.contains("<w:t>marked</w:t>"), "{name}: {xml}");
        assert!(xml.contains("SEQ \"F\"") && xml.contains("w:dirty=\"true\""), "{name}: {xml}");
        let pos = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s} in {xml}"));
        assert!(pos("<w:t>x</w:t>") < pos("<w:hyperlink") && pos("<w:hyperlink") < pos("<w:t>y</w:t>") && pos("<w:t>y</w:t>") < pos("<w:bookmarkStart") && pos("<w:bookmarkStart") < pos("SEQ"), "{name}: {xml}");
    }
    assert!(part(&out, "word/_rels/footnotes.xml.rels").contains("https://example.com/"));
    // a link to a bookmark of the body, and a bookmark name the body already has
    let mut p = plan.clone();
    p["sections"][0]["blocks"].as_array_mut().unwrap().push(para(json!(null), json!([{"kind":"bookmark","name":"inNote","inlines":[run("b", json!({}))]}])));
    // refused at the later copy in document order: the note's (#959 n1)
    refused(&p, "BookmarkExists", "/footnotes/0/blocks/0/inlines/3/name");
}

#[test]
fn a_note_keeps_its_list_numbering() {
    let mut plan = notes_plan(
        json!([{"key":"1","blocks":[para(json!({"numbering":{"num":0,"ilvl":0}}), json!([run("item", json!({}))]))]}]),
        json!([]),
        json!([run("a", json!({})), fref("1")]),
    );
    plan["abstractNums"] = json!([{"ref":"a","levels":[{"ilvl":0,"fmt":"decimal","text":"%1.","start":1,"jc":"left"}]}]);
    plan["nums"] = json!([{"abstract":0,"startOverrides":[[0,1]]}]);
    let out = make(&plan);
    let xml = part(&out, "word/footnotes.xml");
    assert!(xml.contains("<w:numPr>") && xml.contains("<w:t>item</w:t>"), "{xml}");
    // and an undefined list is refused at the note's paragraph
    plan["footnotes"][0]["blocks"][0]["pPr"]["numbering"]["num"] = json!(3);
    refused(&plan, "InvalidPlan", "/footnotes/0/blocks/0/pPr/numbering/num");
}

#[test]
fn a_note_reference_in_a_table_cell_and_in_the_second_section() {
    let cell = json!({"kind":"table","columnWidths":[1000],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"blocks":[
        para(json!({}), json!([run("in cell", json!({})), fref("1")]))]}]}]});
    let mut plan = with_blocks(json!([cell]));
    plan["sections"] = json!([plan["sections"][0].clone(), {"blocks":[para(json!(null), json!([run("second", json!({})), {"kind":"endnoteRef","key":"1"}])) ]}]);
    plan["footnotes"] = json!([note("1", "cell note")]);
    plan["endnotes"] = json!([note("1", "section note")]);
    let out = make(&plan);
    let b = body(&out);
    let at = |s: &str| b.find(s).unwrap_or_else(|| panic!("{s} in {b}"));
    assert!(at("<w:tc>") < at("<w:footnoteReference") && at("<w:footnoteReference") < at("</w:tc>"), "{b}");
    assert!(at("<w:t>second</w:t>") < at("<w:endnoteReference"), "{b}");
    assert!(part(&out, "word/footnotes.xml").contains("cell note") && part(&out, "word/endnotes.xml").contains("section note"));
    assert_eq!(out, make(&plan));
}

#[test]
fn a_note_reference_in_a_header_is_refused() {
    let mut plan = notes_plan(json!([note("1", "x")]), json!([]), json!([fref("1")]));
    plan["sections"][0]["headers"] = json!({"default":{"blocks":[para(json!(null), json!([run("h", json!({})), fref("1")]))]}});
    refused(&plan, "UnsupportedInUnit", "/sections/0/headers/default/blocks/0/inlines/1");
    plan["sections"][0].as_object_mut().unwrap().remove("headers");
    plan["sections"][0]["footers"] = json!({"default":{"blocks":[para(json!(null), json!([{"kind":"endnoteRef","key":"1"}]))]}});
    refused(&plan, "UnsupportedInUnit", "/sections/0/footers/default/blocks/0/inlines/0");
}

#[test]
fn a_note_reference_keeps_its_place_next_to_an_image_and_a_page_field() {
    let mut plan = with_media(json!([run("a", json!({})), image(json!({})), fref("1"), field("page"), run("b", json!({}))]), &[PNG.len()]);
    plan["footnotes"] = json!([note("1", "n")]);
    let out = make_media(&plan, PNG);
    let xml = body(&out);
    let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s} in {xml}"));
    assert!(at("<w:t>a</w:t>") < at("<w:drawing>") && at("<w:drawing>") < at("<w:footnoteReference") && at("<w:footnoteReference") < at("PAGE") && at("PAGE") < at("<w:t>b</w:t>"), "{xml}");
    // the reference before the image, and after the page field
    let mut plan = with_media(json!([field("page"), fref("1"), image(json!({}))]), &[PNG.len()]);
    plan["footnotes"] = json!([note("1", "n")]);
    let xml = body(&make_media(&plan, PNG));
    let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s} in {xml}"));
    assert!(at("PAGE") < at("<w:footnoteReference") && at("<w:footnoteReference") < at("<w:drawing>"), "{xml}");
}

#[test]
fn a_note_reference_keeps_its_place_next_to_links_fields_and_bookmarks() {
    let seq = json!({"kind":"field","field":"seq","identifier":"F"});
    let link = json!({"kind":"hyperlink","url":"https://example.com/","inlines":[run("site", json!({}))]});
    let mark = json!({"kind":"bookmark","name":"m","inlines":[run("marked", json!({}))]});
    let mut plan = notes_plan(json!([note("1", "n")]), json!([]), json!([run("a", json!({})), link, fref("1"), run("b", json!({})), seq, mark]));
    let xml = body(&make(&plan));
    let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s} in {xml}"));
    assert!(at("<w:t>a</w:t>") < at("<w:hyperlink") && at("<w:hyperlink") < at("<w:footnoteReference") && at("<w:footnoteReference") < at("<w:t>b</w:t>") && at("<w:t>b</w:t>") < at("SEQ"), "{xml}");
    // a reference right after a field, with no text between, would land before it: refused
    let mut adjacent = plan.clone();
    adjacent["sections"][0]["blocks"][0]["inlines"] = json!([run("a", json!({})), json!({"kind":"field","field":"seq","identifier":"F"}), fref("1")]);
    refused(&adjacent, "UnsupportedInUnit", "/sections/0/blocks/0/inlines/2");
    // a reference on the edge of a bookmark cannot be kept inside it
    plan["sections"][0]["blocks"][0]["inlines"] = json!([{"kind":"bookmark","name":"m","inlines":[fref("1"), run("x", json!({}))]}]);
    refused(&plan, "UnsupportedInUnit", "/sections/0/blocks/0/inlines/0/inlines");
}

#[test]
fn replacing_the_note_reference_style_under_another_name_is_refused() {
    let style = |name: &str, kind: &str| json!({"id":"FootnoteReference","name":name,"type":kind});
    let mut plan = notes_plan(json!([note("1", "n")]), json!([]), json!([fref("1")]));
    plan["styles"] = json!({"replace":[style("my reference", "character")]});
    let e = build(None, &plan.to_string()).expect_err("renamed");
    assert_eq!((e.code, e.path.as_str()), ("UnsupportedInUnit", "/styles/replace/0/name"));
    // the same name (any case) and type is kept: the one style is used, no FootnoteReference1
    plan["styles"] = json!({"replace":[style("Footnote Reference", "character")]});
    let out = make(&plan);
    let styles = part(&out, "word/styles.xml");
    assert!(!styles.contains("FootnoteReference1"), "{styles}");
    assert!(body(&out).contains("w:val=\"FootnoteReference\""));
    // without a footnote in the plan the style is free to change
    let mut plan = empty();
    plan["styles"] = json!({"replace":[style("my reference", "character")]});
    make(&plan);
}

#[test]
fn an_image_in_a_note_is_written() {
    let mut plan = with_media(json!([run("a", json!({})), fref("1")]), &[PNG.len()]);
    plan["footnotes"] = json!([note_of("1", json!([image(json!({})), run("t", json!({}))]))]);
    let out = make_media(&plan, PNG);
    assert!(part(&out, "word/footnotes.xml").contains("<w:drawing>"));
}
