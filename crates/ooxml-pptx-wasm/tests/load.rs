// ADR-0037 §4 and §4b on loaded decks (M1 unit 13), acceptance criterion 7
// (a)-(d) on repository fixtures. The two-master PowerPoint deck with
// sections is owner-inbox 4; until it lands `powerpoint_two_masters` is
// ignored and `libreoffice/slide-sections.pptx` (3 masters, sections) stands in.
use std::{collections::BTreeMap, io::Read, path::PathBuf};
use ooxml_pptx_wasm::{DeckInfo, build, inspect};
use serde_json::{Value, json};

const CREATED: &str = "2024-02-29T23:59:59Z";
const PLAIN: [&str; 3] = [
    "poi/sample.pptx", "project/powerpoint-mixed-deck-resaved.pptx", "open-xml-sdk/animation.pptx",
];

fn read(name: &str) -> Vec<u8> {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "../../reference/fixtures/pptx", name].iter().collect();
    std::fs::read(path).unwrap()
}

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len()).map(|i| {
        let mut file = zip.by_index(i).unwrap();
        let mut data = vec![];
        file.read_to_end(&mut data).unwrap();
        (file.name().unwrap().into_owned(), data)
    }).collect()
}

fn plan_for(base: &[u8]) -> (DeckInfo, Value) {
    let info = inspect(base).unwrap();
    let p = json!({"version":1,"base":{"sha256":info.sha256},"created":CREATED,"presentation":{},"slides":[]});
    (info, p)
}

fn slide_on(info: &DeckInfo, master: usize, layout: usize, objects: Value) -> Value {
    let l = &info.masters[master].layouts[layout];
    json!({"layout":{"existing":{"master":master,"layout":layout,"name":l.name,"part":l.part}},
        "objects":objects,"hidden":false})
}

fn blank_slide(info: &DeckInfo, objects: Value) -> Value {
    let layout = info.masters[0].layouts.iter().position(|l| l.r#type.as_deref() == Some("blank")).unwrap();
    slide_on(info, 0, layout, objects)
}

fn text(name: &str) -> Value {
    json!({"kind":"shape","name":name,"textBox":true,"rect":{"x":0,"y":0,"cx":1000000,"cy":500000},
        "geometry":{"preset":"rect"},"fill":{"none":true},"body":{},
        "paragraphs":[{"runs":[{"text":"New"}]}]})
}

// (c) a plan that adds nothing returns the base bytes.
#[test]
fn empty_plan_is_the_base() {
    for name in PLAIN.into_iter().chain(["libreoffice/slide-sections.pptx", "poi/bug65551.pptx"]) {
        let base = read(name);
        let (_, p) = plan_for(&base);
        assert_eq!(build(Some(&base), &p.to_string(), None).unwrap(), base, "{name}");
    }
}

// (a) and (c): only the parts ADR-0037 §4 lists change; docProps/core.xml
// (no assigned property) and every theme and existing slide stay identical.
#[test]
fn added_slides_touch_only_listed_parts() {
    for name in PLAIN {
        let base = read(name);
        let (info, mut p) = plan_for(&base);
        p["slides"] = json!([blank_slide(&info, json!([text("A")])), blank_slide(&info, json!([]))]);
        p["slides"][1]["notes"] = json!("Notes");
        let out = build(Some(&base), &p.to_string(), None).unwrap();
        let (before, after) = (parts(&base), parts(&out));
        let listed = ["[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels", "docProps/app.xml"];
        for (part, data) in &before {
            if !listed.contains(&part.as_str()) {
                assert_eq!(after.get(part), Some(data), "{name}: {part} changed");
            }
        }
        let added = after.keys().filter(|k| !before.contains_key(*k)).count();
        assert!(added >= 3, "{name}: {added} new parts");
        assert_eq!(inspect(&out).unwrap().slide_count, info.slide_count + 2);
    }
}

// (d) a build refused in Rust returns no bytes; the loaded base is unchanged.
#[test]
fn refusal_keeps_the_base() {
    for name in PLAIN {
        let base = read(name);
        let copy = base.clone();
        let (info, mut p) = plan_for(&base);
        p["slides"] = json!([blank_slide(&info, json!([text("A")]))]);
        p["slides"][0]["objects"][0]["paragraphs"][0]["runs"][0]["text"] = json!("a\u{1}");
        let err = build(Some(&base), &p.to_string(), None).expect_err("refused");
        assert_eq!((err.code, err.path.as_str()), ("InvalidXmlChar", "/slides/0/objects/0/paragraphs/0/runs/0/text"));
        assert_eq!(base, copy);
        // A late application error (a missing placeholder) too.
        p["slides"][0]["objects"] = json!([{"kind":"shape","placeholder":{"type":"title"},"paragraphs":[]}]);
        let err = build(Some(&base), &p.to_string(), None).expect_err("refused");
        assert_eq!(err.code, "PlaceholderNotFound");
        assert_eq!(base, copy);
    }
}

#[test]
fn inspect_reports_layout_type() {
    let info = inspect(&read("poi/sample.pptx")).unwrap();
    let json = json!(info);
    let layouts = json["masters"][0]["layouts"].as_array().unwrap();
    assert!(layouts.iter().any(|l| l["type"] == "blank"));
    assert!(layouts.iter().any(|l| l["type"] == "title"));
}

fn sections(bytes: &[u8]) -> Vec<(String, usize)> {
    inspect(bytes).unwrap().sections.into_iter().map(|s| (s.name, s.slide_count)).collect()
}

fn on_sectioned(name: &str) -> (Vec<u8>, DeckInfo, Value, Value) {
    let base = read(name);
    let (info, p) = plan_for(&base);
    // The first master of these decks has no blank layout: use layout 0.
    let slide = slide_on(&info, 0, 0, json!([text("S")]));
    (base, info, p, slide)
}

// §4b: slides join the last existing section, new sections follow it.
#[test]
fn join_last_existing_section_and_add_new_ones() {
    let (base, info, mut p, slide) = on_sectioned("libreoffice/slide-sections.pptx");
    let last = info.sections.len() - 1;
    let mut joining = slide.clone();
    joining["section"] = json!({"existing":last,"name":info.sections[last].name});
    let mut fresh = slide.clone();
    fresh["section"] = json!({"new":0});
    let mut again = slide.clone();
    again["section"] = json!({"new":1});
    p["sections"] = json!([{"title":"Fresh"},{"title":"Tail"}]);
    p["slides"] = json!([joining, fresh, again]);
    let out = build(Some(&base), &p.to_string(), None).unwrap();
    let was: Vec<_> = info.sections.iter().map(|s| (s.name.clone(), s.slide_count)).collect();
    let mut want = was.clone();
    want[last].1 += 1;
    want.extend([("Fresh".to_owned(), 1), ("Tail".to_owned(), 1)]);
    assert_eq!(sections(&out), want);
    // Only new sections: an empty trailing one.
    p["slides"] = json!([]);
    p["sections"] = json!([{"title":"Empty"}]);
    let out = build(Some(&base), &p.to_string(), None).unwrap();
    let mut want = was;
    want.push(("Empty".to_owned(), 0));
    assert_eq!(sections(&out), want);
}

// A trailing existing section with no slides can still take new slides.
#[test]
fn join_an_empty_last_section() {
    let (base, info, mut p, slide) = on_sectioned("poi/bug65551.pptx");
    let last = info.sections.len() - 1;
    let mut joining = slide;
    joining["section"] = json!({"existing":last,"name":"Appendix"});
    p["slides"] = json!([joining]);
    let out = build(Some(&base), &p.to_string(), None).unwrap();
    let got = sections(&out);
    assert_eq!(got[last], ("Appendix".to_owned(), 1));
    assert_eq!(got.iter().map(|s| s.1).sum::<usize>(), info.slide_count + 1);
}

// M1 (§4b): new sections go after every existing one, even when the last
// existing section is empty.
#[test]
fn new_sections_follow_an_empty_last_section() {
    let (base, info, mut p, slide) = on_sectioned("poi/bug65551.pptx");
    let last = info.sections.len() - 1;
    let was: Vec<_> = info.sections.iter().map(|s| (s.name.clone(), s.slide_count)).collect();
    let mut fresh = slide.clone();
    fresh["section"] = json!({"new":0});
    p["sections"] = json!([{"title":"Fresh"}]);
    p["slides"] = json!([fresh.clone()]);
    let mut want = was.clone();
    want.push(("Fresh".to_owned(), 1));
    let out = build(Some(&base), &p.to_string(), None).unwrap();
    assert_eq!(sections(&out), want);
    let listed = ["[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels", "docProps/app.xml"];
    let after = parts(&out);
    for (part, data) in &parts(&base) {
        if !listed.contains(&part.as_str()) {
            assert_eq!(after.get(part), Some(data), "{part} changed");
        }
    }
    // join + new
    let mut joining = slide;
    joining["section"] = json!({"existing":last,"name":info.sections[last].name});
    p["slides"] = json!([joining, fresh]);
    let mut want = was;
    want[last].1 += 1;
    want.push(("Fresh".to_owned(), 1));
    assert_eq!(sections(&build(Some(&base), &p.to_string(), None).unwrap()), want);
}

fn refuse(base: &[u8], p: &Value, code: &str, path: &str) {
    let copy = base.to_vec();
    let err = build(Some(base), &p.to_string(), None).expect_err("refused");
    assert_eq!((err.code, err.path.as_str()), (code, path), "{err:?}");
    assert_eq!(base, copy);
}

#[test]
fn existing_section_refusals() {
    let (base, info, p, slide) = on_sectioned("libreoffice/slide-sections.pptx");
    let last = info.sections.len() - 1;
    let with = |sel: Value| {
        let mut p = p.clone();
        let mut s = slide.clone();
        s["section"] = sel;
        p["slides"] = json!([s]);
        p
    };
    // Not the last section, wrong name, no name.
    refuse(&base, &with(json!({"existing":0,"name":"Default Section"})), "SectionMismatch", "/slides/0/section/existing");
    refuse(&base, &with(json!({"existing":last+1,"name":"x"})), "SectionMismatch", "/slides/0/section/existing");
    refuse(&base, &with(json!({"existing":last,"name":"Other"})), "SectionMismatch", "/slides/0/section/name");
    refuse(&base, &with(json!({"existing":last})), "InvalidPlan", "/slides/0/section");
    // A slide outside sections would silently join the last one.
    refuse(&base, &with(Value::Null), "InvalidPlan", "/slides/0/section");
    // Existing after a new section would reorder slides.
    let mut p2 = with(json!({"new":0}));
    p2["sections"] = json!([{"title":"Fresh"}]);
    let mut joining = slide.clone();
    joining["section"] = json!({"existing":last,"name":info.sections[last].name});
    p2["slides"].as_array_mut().unwrap().push(joining);
    refuse(&base, &p2, "InvalidPlan", "/slides/1/section/existing");
    // A new section may not reuse an existing name; duplicates among new ones stay legal.
    let mut p3 = p.clone();
    p3["sections"] = json!([{"title":info.sections[0].name}]);
    refuse(&base, &p3, "InvalidPlan", "/sections/0/title");
    p3["sections"] = json!([{"title":"Same"},{"title":"Same"}]);
    build(Some(&base), &p3.to_string(), None).unwrap();
}

// §4b "Slides before the first section": a loaded deck without sections
// puts its slides (and leading new ones) into `Default Section`.
#[test]
fn first_section_on_a_deck_without_sections() {
    let base = read("poi/sample.pptx");
    let (info, mut p) = plan_for(&base);
    p["sections"] = json!([{"title":"A"}]);
    let out = build(Some(&base), &p.to_string(), None).unwrap();
    assert_eq!(sections(&out), [("Default Section".to_owned(), info.slide_count), ("A".to_owned(), 0)]);
    let mut leading = blank_slide(&info, json!([]));
    let mut inside = blank_slide(&info, json!([]));
    inside["section"] = json!({"new":0});
    leading["section"] = Value::Null;
    p["slides"] = json!([leading, inside]);
    let out = build(Some(&base), &p.to_string(), None).unwrap();
    assert_eq!(sections(&out), [("Default Section".to_owned(), info.slide_count + 1), ("A".to_owned(), 1)]);
    // `existing` has nothing to join on such a deck.
    let mut joining = blank_slide(&info, json!([]));
    joining["section"] = json!({"existing":0,"name":"Default Section"});
    p["sections"] = json!([]);
    p["slides"] = json!([joining]);
    refuse(&base, &p, "SectionMismatch", "/slides/0/section/existing");
}

// Owner-inbox 4: a deck made in PowerPoint with two masters and sections.
#[test]
#[ignore = "fixture reference/fixtures/pptx/project/powerpoint-two-masters-sections.pptx comes with owner-inbox 4"]
fn powerpoint_two_masters() {
    let base = read("project/powerpoint-two-masters-sections.pptx");
    let (info, mut p) = plan_for(&base);
    assert!(info.masters.len() >= 2 && !info.sections.is_empty());
    p["slides"] = json!([slide_on(&info, 1, 0, json!([text("S")]))]);
    p["slides"][0]["section"] = json!({"existing":info.sections.len()-1,"name":info.sections.last().unwrap().name});
    build(Some(&base), &p.to_string(), None).unwrap();
}
