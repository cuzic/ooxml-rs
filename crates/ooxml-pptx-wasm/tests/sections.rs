// ADR-0037 §4b section plans (M1 unit 5). Self-contained: the shared
// plan fixtures live in tests/plan.rs, which this unit must not touch.
use std::sync::LazyLock;
use ooxml_pptx::Presentation;
use ooxml_pptx_wasm::{build, inspect};
use serde_json::{Value, json};

const CREATED: &str = "2024-02-29T23:59:59Z";

fn empty() -> Value {
    json!({"version":1,"base":null,"created":CREATED,"presentation":{"props":{}},"slides":[]})
}

static BASE: LazyLock<Vec<u8>> = LazyLock::new(|| build(None, &empty().to_string(), None).unwrap());
static INFO: LazyLock<Value> = LazyLock::new(|| json!(inspect(&BASE).unwrap()));

fn slide(info: &Value, i: usize, objects: Value) -> Value {
    let l = &info["masters"][0]["layouts"][i];
    json!({"layout":{"existing":{"master":0,"layout":i,"name":l["name"],"part":l["part"]}},
        "objects":objects,"hidden":false})
}

fn shape() -> Value {
    json!({"kind":"shape","name":"Sample","textBox":true,"rect":{"x":0,"y":1,"cx":2000000,"cy":500000},
        "geometry":{"preset":"rect"},"fill":{"none":true},"line":{"w":12700,"solid":{"scheme":"accent2"}},
        "body":{"insets":[1,2,3,4],"anchor":"ctr","wrap":"square","autofit":"none"},
        "paragraphs":[{"align":"l","level":1,"runs":[{"text":"Hello","sz":2400,"b":true,
        "color":{"rgb":"0088CC","alpha":50000},"font":"Arial"},{"text":"!","i":true,"u":"sng"}]},
        {"runs":[{"text":"World","color":{"scheme":"accent1"}}]}]})
}

fn plan() -> Value {
    let mut p = empty();
    p["base"] = json!({"sha256":INFO["sha256"]});
    p["slides"] = json!([slide(&INFO, 6, json!([shape()]))]);
    p
}

fn refuse(text: &str, loaded: bool, code: &str, path: &str) {
    let bytes = BASE.clone();
    let err = build(loaded.then_some(bytes.as_slice()), text, None).expect_err("unexpected success");
    assert_eq!((err.code, err.path.as_str()), (code, path), "{err:?}");
    assert_eq!(bytes, *BASE);
}

fn reject(p: Value, code: &str, path: &str) {
    refuse(&p.to_string(), true, code, path);
}

fn sectioned_plan(sections: Value, assigns: &[Option<usize>]) -> Value {
    let mut p = empty();
    p["sections"] = sections;
    p["slides"] = assigns.iter().map(|a| {
        let mut s = slide(&INFO, 6, json!([]));
        if let Some(i) = a {
            s["section"] = json!({"new": i});
        }
        s
    }).collect();
    p
}

// ADR-0037 acceptance criterion 12: concatenating the output sections
// gives p:sldIdLst. Section.slides maps each entry to its sldIdLst
// index, so the concatenation matches exactly when it reads 0..n.
fn sectioned(bytes: &[u8]) -> Vec<(String, Vec<usize>)> {
    let mut pres = Presentation::from_bytes(bytes.to_vec()).unwrap();
    let count = pres.slide_count();
    let secs = pres.deck().unwrap().sections().unwrap();
    assert!(secs.unsectioned.is_empty() && secs.duplicated.is_empty() && secs.unknown.is_empty());
    let order: Vec<usize> = secs.sections.iter().flat_map(|s| s.slides.iter())
        .copied().collect::<Option<Vec<_>>>().unwrap();
    assert_eq!(order, (0..count).collect::<Vec<_>>());
    secs.sections.iter().map(|s| (s.name.to_string(), s.slides.iter().map(|i| i.unwrap()).collect())).collect()
}

#[test]
fn sections_concatenate_to_slide_list() {
    // No sections: no section list at all.
    let bytes = build(None, &sectioned_plan(json!([]), &[None, None]).to_string(), None).unwrap();
    assert!(Presentation::from_bytes(bytes).unwrap().deck().unwrap().sections().is_none());
    for (sections, assigns, names, members) in [
        // Slides before the first section land in Default Section.
        (json!([{"title":"A"}]), vec![None, Some(0)], vec!["Default Section", "A"], vec![vec![0],vec![1]]),
        // A Default-1 started by an untitled slide; A stays empty.
        (json!([{"title":"A"},{"title":"Default-1"}]), vec![Some(1), Some(1)], vec!["A", "Default-1"], vec![vec![],vec![0,1]]),
        // Two user sections with slides.
        (json!([{"title":"A"},{"title":"B"}]), vec![Some(0), Some(0), Some(1)], vec!["A", "B"], vec![vec![0,1],vec![2]]),
        // An empty middle section from a middle order.
        (json!([{"title":"A"},{"title":"C"},{"title":"B"}]), vec![Some(2)], vec!["A", "C", "B"], vec![vec![],vec![],vec![0]]),
        // A trailing empty section.
        (json!([{"title":"A"},{"title":"B"}]), vec![Some(0)], vec!["A", "B"], vec![vec![0],vec![]]),
        // A gapped index leaves the middle section empty.
        (json!([{"title":"A"},{"title":"B"},{"title":"C"}]), vec![Some(0), Some(2)], vec!["A", "B", "C"], vec![vec![0],vec![],vec![1]]),
        // Sections with no slides at all.
        (json!([{"title":"A"}]), vec![], vec!["A"], vec![vec![]]),
    ] {
        let bytes = build(None, &sectioned_plan(sections, &assigns).to_string(), None).unwrap();
        let want: Vec<(String, Vec<usize>)> = names.iter().zip(members).map(|(n, m)| (n.to_string(), m)).collect();
        assert_eq!(sectioned(&bytes), want);
        let info = json!(inspect(&bytes).unwrap());
        let reported: Vec<&str> = info["sections"].as_array().unwrap().iter()
            .map(|s| s["name"].as_str().unwrap()).collect();
        assert_eq!(reported, names);
    }
}

// Loaded decks have their own section rules; tests/load.rs covers them.
#[test]
fn sections_on_load_need_matching_existing_sections() {
    // A blank-deck base has no sections: `existing` has nothing to join,
    // and a null section stays a leading run as before.
    let mut p = plan();
    p["slides"][0]["section"] = json!({"existing":0,"name":"A"});
    reject(p, "SectionMismatch", "/slides/0/section/existing");
    let mut p = plan();
    p["sections"] = json!([{"title":"A"}]);
    p["slides"][0]["section"] = json!({"new":0});
    let bytes = build(Some(&BASE), &p.to_string(), None).unwrap();
    let names: Vec<String> = inspect(&bytes).unwrap().sections.iter().map(|s| s.name.clone()).collect();
    assert_eq!(names, ["A"]);
}

#[test]
fn section_assignment() {
    fn blank1() -> Value {
        let mut p = plan();
        p["base"] = Value::Null;
        p
    }
    fn refuse_blank(p: Value, code: &str, path: &str) {
        refuse(&p.to_string(), false, code, path);
    }
    for sections in [json!([{"title":"A"},{"title":"B"}]), Value::Null] {
        let mut p = blank1();
        if !sections.is_null() {
            p["sections"] = sections;
        }
        p["slides"][0]["section"] = json!({"new":2});
        refuse_blank(p, "InvalidPlan", "/slides/0/section/new");
    }
    for (sel, path) in [
        (json!({"new":0,"existing":1,"name":"A"}), "/slides/0/section"),
        (json!({}), "/slides/0/section"),
        (json!({"new":0,"name":"A"}), "/slides/0/section/name"),
        (json!({"existing":1}), "/slides/0/section"),
    ] {
        let mut p = blank1();
        p["sections"] = json!([{"title":"A"},{"title":"B"}]);
        p["slides"][0]["section"] = sel;
        refuse_blank(p, "InvalidPlan", path);
    }
    let mut p = blank1();
    p["slides"][0]["section"] = json!({"existing":0,"name":"A"});
    refuse_blank(p, "SectionMismatch", "/slides/0/section/existing");
    let mut p = blank1();
    p["sections"] = json!([{"title":"A"}]);
    p["slides"][0]["section"] = json!({"new":0});
    p["slides"].as_array_mut().unwrap().push(slide(&INFO, 6, json!([])));
    refuse_blank(p, "InvalidPlan", "/slides/1/section");
    let mut p = blank1();
    p["sections"] = json!([{"title":"A"},{"title":"B"}]);
    p["slides"][0]["section"] = json!({"new":1});
    p["slides"].as_array_mut().unwrap().push({
        let mut s = slide(&INFO, 6, json!([]));
        s["section"] = json!({"new":0});
        s
    });
    refuse_blank(p, "InvalidPlan", "/slides/1/section/new");
    let mut p = blank1();
    p["sections"] = json!([{"title":"b"}]);
    p["sections"][0]["title"] = json!("a\0");
    refuse_blank(p, "InvalidXmlChar", "/sections/0/title");
    let mut p = blank1();
    p["sections"] = json!([{"title":"A","type":"user"}]);
    refuse_blank(p, "InvalidPlan", "/sections/0/type");
    let mut p = blank1();
    p["sections"] = json![["A"]];
    refuse_blank(p, "InvalidPlan", "/sections/0");
}
