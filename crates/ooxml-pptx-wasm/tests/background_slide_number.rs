// Slide `background` (solid) and `slideNumber` plan coverage (ADR-0037 M1
// unit 6). Self-contained: the shared plan fixtures live in tests/plan.rs,
// which this unit must not modify, so the helpers it needs are repeated here.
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

fn ph(i: usize, selector: Value) -> Value {
    let mut p = plan();
    p["slides"][0] = slide(&INFO, i, json!([{"kind":"shape","placeholder":selector,
        "paragraphs":[{"runs":[{"text":"A title"}]}]}]));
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

// A cloned picture placeholder has no text body. An earlier application
// failure must never mask a validation failure in a later object.
fn application_failure() -> Value {
    ph(8, json!({"type":"pic"}))
}

const SN: &str = "/slides/0/slideNumber";

fn numbered() -> Value {
    let mut p = plan();
    p["base"] = Value::Null;
    p["slides"][0]["background"] = json!({"solid":{"rgb":"112233","alpha":25000}});
    p["slides"][0]["slideNumber"] = json!({
        "rect":{"x":914400,"y":1828800,"cx":800000,"cy":300000},"align":"ctr",
        "body":{"anchor":"b","insets":[12700,25400,38100,50800]},
        "run":{"sz":1400,"b":true,"color":{"scheme":"accent1"},"font":"Arial"}});
    let mut second = slide(&INFO, 6, json!([]));
    second["slideNumber"] = json!({"rect":{"x":0,"y":0,"cx":800000,"cy":300000},"align":"l"});
    p["slides"].as_array_mut().unwrap().push(second);
    // JS emits b:false for both omitted and explicit non-bold (gen-xml.ts:746).
    let mut third = slide(&INFO, 6, json!([]));
    third["slideNumber"] = json!({"rect":{"x":0,"y":0,"cx":800000,"cy":300000},"align":"l",
        "run":{"b":false}});
    p["slides"].as_array_mut().unwrap().push(third);
    p
}

#[test]
fn background_and_slide_number() {
    let bytes = build(None, &numbered().to_string(), None).unwrap();
    let pres = Presentation::from_bytes(bytes).unwrap();
    let xml = |name| String::from_utf8(pres.package().read_part(name).unwrap()).unwrap();
    let first = xml("ppt/slides/slide1.xml");
    for token in ["<p:bg>", "112233", "25000", "sldNum", "slidenum", ">1<",
                  "a:off x=\"914400\" y=\"1828800\"", "a:ext cx=\"800000\" cy=\"300000\"",
                  "algn=\"ctr\"", "anchor=\"b\"", "lIns=\"12700\"", "tIns=\"25400\"",
                  "rIns=\"38100\"", "bIns=\"50800\"", "sz=\"1400\"", "b=\"1\"",
                  "accent1", "<a:latin typeface=\"Arial\"", "<a:ea typeface=\"Arial\"", "<a:cs typeface=\"Arial\""] {
        // Search from the sldNum shape: the "Sample" shape also has b="1", Arial, accent1.
        let from = if matches!(token, "sz=\"1400\"" | "b=\"1\"" | "accent1") || token.starts_with("<a:") {
            first.find("sldNum").unwrap()
        } else {
            0
        };
        assert!(first[from..].contains(token), "{token}: {first}");
    }
    let second = xml("ppt/slides/slide2.xml");
    for token in ["sldNum", ">2<", "algn=\"l\""] {
        assert!(second.contains(token), "{token}: {second}");
    }
    assert!(!second.contains("<p:bg>"), "{second}");
    // Explicit non-bold writes b="0" on the field run, as upstream does.
    let third = xml("ppt/slides/slide3.xml");
    for token in ["sldNum", ">3<", "b=\"0\""] {
        assert!(third.contains(token), "{token}: {third}");
    }
    assert!(!third.contains("b=\"1\""), "{third}");
    // The slide number follows every object, as upstream writes it last.
    assert!(first.find("sldNum") > first.find("Sample"), "{first}");
}

#[test]
fn background_and_slide_number_refusals() {
    // Image backgrounds exist since m1u10; a dangling index is refused.
    let mut image = plan();
    image["slides"][0]["background"] = json!({"image":{"media":0}});
    reject(image, "InvalidPlan", "/slides/0/background/image/media");
    for (bg, path) in [
        (json!({"solid":{}}), "/slides/0/background/solid"),
        (json!({"solid":{"rgb":"FFFFFF","scheme":"accent1"}}), "/slides/0/background/solid"),
        (json!({"solid":{"rgb":"12345"}}), "/slides/0/background/solid/rgb"),
        (json!({"solid":{"rgb":"12345G"}}), "/slides/0/background/solid/rgb"),
        (json!({"solid":{"scheme":"bad"}}), "/slides/0/background/solid/scheme"),
        (json!({"solid":{"rgb":"FFFFFF","alpha":100001}}), "/slides/0/background/solid/alpha"),
        (json!("red"), "/slides/0/background"),
    ] {
        let mut p = plan();
        p["slides"][0]["background"] = bg;
        reject(p, if path.ends_with("alpha") { "ValueOutOfRange" } else { "InvalidPlan" }, path);
    }
    let mut sn = plan();
    sn["slides"][0]["slideNumber"] = numbered()["slides"][0]["slideNumber"].take();
    for (pointer, value, code) in [
        ("/rect/cx", json!(-1), "ValueOutOfRange"), ("/rect/x", json!(-27_273_042_329_601i64), "ValueOutOfRange"),
        ("/align", json!("bad"), "InvalidPlan"), ("/run/sz", json!(99), "ValueOutOfRange"),
        ("/run/sz", json!(400001), "ValueOutOfRange"), ("/run/color", json!({}), "InvalidPlan"),
        ("/run/color/scheme", json!("zzzzzz"), "InvalidPlan"),
        ("/body/anchor", json!("left"), "InvalidPlan"), ("/body/insets/0", json!(-1), "ValueOutOfRange"),
        ("/body/insets/3", json!(2_147_483_648i64), "ValueOutOfRange"),
        ("/run/font", json!("a\0"), "InvalidXmlChar"),
    ] {
        let mut p = sn.clone();
        *p.pointer_mut(&format!("{SN}{pointer}")).unwrap() = value;
        reject(p, code, &format!("{SN}{pointer}"));
    }
    let mut bad_rgb = sn.clone();
    *bad_rgb.pointer_mut(&format!("{SN}/run/color")).unwrap() = json!({"rgb":"zzzzzz"});
    reject(bad_rgb, "InvalidPlan", &format!("{SN}/run/color/rgb"));
    let mut missing = sn.clone();
    missing.pointer_mut(SN).unwrap().as_object_mut().unwrap().remove("align");
    reject(missing, "InvalidPlan", SN);
    let mut extra = sn.clone();
    extra.pointer_mut(SN).unwrap()["margin"] = json!(1);
    reject(extra, "InvalidPlan", &format!("{SN}/margin"));
    // Slide settings validate before any slide is applied.
    let mut p = application_failure();
    let mut later = plan()["slides"][0].take();
    later["background"] = json!({"solid":{"rgb":"xyz"}});
    p["slides"].as_array_mut().unwrap().push(later);
    reject(p, "InvalidPlan", "/slides/1/background/solid/rgb");
}

#[test]
fn defined_layout_slide_number_field_and_formatting() {
    // PR #877 M1: the layout's number placeholder carries the field and the
    // requested formatting, not just an empty sldNum shape.
    let mut p = plan();
    p["layouts"] = json!([{"name":"Numbered","objects":[],"placeholders":[],"slideNumber":{
        "rect":{"x":914400,"y":1828800,"cx":800000,"cy":300000},"align":"r",
        "run":{"sz":1400,"b":true,"color":{"rgb":"AA5500"},"font":"Arial"}}}]);
    p["slides"][0]["layout"] = json!({"defined":0});
    let bytes = build(Some(&BASE), &p.to_string(), None).unwrap();
    let part = json!(inspect(&bytes).unwrap())["masters"][0]["layouts"][11]["part"]
        .as_str().unwrap().to_owned();
    let pres = Presentation::from_bytes(bytes).unwrap();
    let xml = String::from_utf8(pres.package().read_part(part.trim_start_matches('/')).unwrap()).unwrap();
    let shape = &xml[xml.find("sldNum").expect("sldNum placeholder")..];
    for token in ["<a:fld ", "type=\"slidenum\"", "algn=\"r\"", "sz=\"1400\"", "b=\"1\"", "AA5500",
                  "<a:latin typeface=\"Arial\"", "<a:ea typeface=\"Arial\"", "<a:cs typeface=\"Arial\""] {
        assert!(shape.contains(token), "{token}: {xml}");
    }
}
