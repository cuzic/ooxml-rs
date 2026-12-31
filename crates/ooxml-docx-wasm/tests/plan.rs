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
    refused(&with_blocks(json!([para(json!(null), json!([{"kind":"image"}]))])), "UnsupportedInUnit", "/sections/0/blocks/0/inlines/0/kind");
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
    for (styles, code, path) in [
        (json!({"remove":["Normal"]}), "InvalidPlan", "/styles/remove/0"),
        (json!({"remove":["TOC1"]}), "InvalidPlan", "/styles/remove/0"),
        (json!({"remove":["TOC1","TOC1"],"add":[{"id":"E","name":"toc 1","type":"paragraph"}]}), "InvalidPlan", "/styles/remove/1"),
        (json!({"add":[{"id":"A","name":"normal","type":"paragraph"}]}), "DUPLICATE_STYLE_NAME", "/styles/add/0/name"),
        (json!({"add":[{"id":"A","name":"A","type":"paragraph","basedOn":"Missing"}]}), "UnknownStyle", "/styles/add/0"),
        (json!({"docDefaults":{"rPr":{"color":"xxx"}}}), "InvalidPlan", "/styles/docDefaults/rPr/color"),
        (json!({"add":[{"id":"A","name":"A","type":"paragraph"},{"id":"A","name":"B","type":"paragraph"}]}), "InvalidPlan", "/styles/add/1/id"),
    ] {
        let mut p = empty();
        p["styles"] = styles;
        let e = build(None, &p.to_string()).expect_err("blank refusal");
        assert_eq!((e.code, e.path.as_str()), (code, path));
        p["base"] = json!({"sha256": inspect(&base).unwrap().sha256});
        let e = build(Some(&base), &p.to_string()).expect_err("loaded refusal");
        assert_eq!((e.code, e.path.as_str()), ("UnsupportedInUnit", "/styles"));
        assert_eq!(before, base);
    }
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
