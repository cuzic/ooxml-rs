// ADR-0037 M1 additional unit A: run options (strike, baseline, spc/kern, highlight,
// underline fill) and soft breaks before runs.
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

fn plan(paragraphs: Value) -> Value {
    let l = &INFO["masters"][0]["layouts"][6];
    let mut p = empty();
    p["base"] = json!({"sha256":INFO["sha256"]});
    p["slides"] = json!([{"layout":{"existing":{"master":0,"layout":6,"name":l["name"],"part":l["part"]}},
        "objects":[{"kind":"shape","textBox":true,"rect":{"x":0,"y":0,"cx":2000000,"cy":500000},
        "geometry":{"preset":"rect"},"paragraphs":paragraphs}],"hidden":false}]);
    p
}

fn slide_xml(paragraphs: Value) -> String {
    let bytes = build(Some(&BASE), &plan(paragraphs).to_string(), None).unwrap();
    let pres = Presentation::from_bytes(bytes).unwrap();
    String::from_utf8(pres.package().read_part("ppt/slides/slide1.xml").unwrap()).unwrap()
}

fn reject(paragraphs: Value, code: &str, path: &str) {
    let bytes = BASE.clone();
    let err = build(Some(&bytes), &plan(paragraphs).to_string(), None).expect_err("unexpected success");
    assert_eq!((err.code, err.path.as_str()), (code, path), "{err:?}");
    assert_eq!(bytes, *BASE);
}

#[test]
fn run_options_are_written() {
    let xml = slide_xml(json!([{"runs":[
        {"text":"S","strike":"sngStrike","baseline":-40000,"spc":1600,"kern":0,
         "color":{"rgb":"112233"},"highlight":{"rgb":"FFFF00"},"u":"wavy","uFill":{"scheme":"accent4"}},
        {"text":"D","strike":"dblStrike","baseline":30000}
    ]}]));
    for token in [
        "strike=\"sngStrike\"", "baseline=\"-40000\"", "spc=\"1600\"", "kern=\"0\"", "u=\"wavy\"",
        "<a:highlight><a:srgbClr val=\"FFFF00\"/></a:highlight>",
        "<a:uFill><a:solidFill><a:schemeClr val=\"accent4\"/></a:solidFill></a:uFill>",
        "strike=\"dblStrike\"", "baseline=\"30000\"",
    ] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
}

#[test]
fn break_before_a_run() {
    let xml = slide_xml(json!([{"runs":[
        {"text":"one"}, {"text":"two","breakBefore":true}, {"text":"","breakBefore":true}, {"text":"three","b":true}
    ]}]));
    let p = &xml[xml.find("<a:p>").unwrap()..];
    let order: Vec<_> = p.match_indices("<a:br/>").map(|m| m.0).collect();
    assert_eq!(order.len(), 2, "{xml}");
    assert!(p.find(">one<").unwrap() < order[0] && order[0] < p.find(">two<").unwrap(), "{xml}");
    assert!(order[1] < p.find(">three<").unwrap(), "{xml}");
    // The skipped empty run does not shift later run formatting onto another run.
    assert!(p.contains("b=\"1\""), "{xml}");
    assert_eq!(p.matches("<a:r>").count(), 3, "{xml}");
}

#[test]
fn run_option_refusals() {
    let r = |run: Value| json!([{"runs":[run]}]);
    let at = "/slides/0/objects/0/paragraphs/0/runs/0";
    reject(r(json!({"text":"x","strike":"bogus"})), "InvalidPlan", &format!("{at}/strike"));
    reject(r(json!({"text":"x","baseline":400001})), "ValueOutOfRange", &format!("{at}/baseline"));
    reject(r(json!({"text":"x","spc":-400001})), "ValueOutOfRange", &format!("{at}/spc"));
    reject(r(json!({"text":"x","kern":-1})), "ValueOutOfRange", &format!("{at}/kern"));
    reject(r(json!({"text":"x","highlight":{"rgb":"XYZ"}})), "InvalidPlan", &format!("{at}/highlight/rgb"));
    reject(r(json!({"text":"x","uFill":{}})), "InvalidPlan", &format!("{at}/uFill"));
    reject(r(json!({"text":"x","breakBefore":false})), "InvalidPlan", &format!("{at}/breakBefore"));
    reject(r(json!({"text":"x","breakBefore":1})), "InvalidPlan", &format!("{at}/breakBefore"));
}
