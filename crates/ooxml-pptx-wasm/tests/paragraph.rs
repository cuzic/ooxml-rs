// ADR-0037 M1 unit 7 paragraph plans (bullets, spacing, tab stops, indent level).
// Self-contained: the shared plan fixtures live in tests/plan.rs, which this unit must not touch.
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

fn change(path: &str, value: Value, code: &str) {
    let mut p = plan();
    let (parent, key) = path.rsplit_once('/').unwrap();
    let node = p.pointer_mut(parent).unwrap();
    if node.is_array() { node[key.parse::<usize>().unwrap()] = value; } else { node[key] = value; }
    reject(p, code, path);
}

fn application_failure() -> Value {
    ph(8, json!({"type":"pic"}))
}

fn para_with(patch: Value) -> Value {
    let mut para = json!({"runs":[{"text":"x"}]});
    for (key, value) in patch.as_object().unwrap() {
        para[key] = value.clone();
    }
    para
}

fn reject_paragraph(para: Value, code: &str, path: &str) {
    let mut p = plan();
    p["slides"][0]["objects"][0]["paragraphs"] = json!([para]);
    reject(p, code, path);
}

#[test]
fn paragraph_formatting() {
    let mut p = plan();
    p["base"] = Value::Null;
    p["slides"][0]["objects"][0]["paragraphs"] = json!([
        {"align":"l","level":2,
         "bullet":{"char":{"char":"•","sizePct":100000}},
         "marL":1028700,"indent":-342900,
         "spaceBefore":{"points":1200},"spaceAfter":{"points":600},
         "lineSpacing":{"points":2400},
         "tabStops":[{"pos":914400,"algn":"l"},{"pos":2743200,"algn":"dec"}],
         "runs":[{"text":"Bulleted"}]},
        {"bullet":{"autoNum":{"scheme":"romanUcPeriod","startAt":3,"sizePct":100000,"font":"+mj-lt"}},
         "marL":342900,"indent":-342900,
         "lineSpacing":{"percent":150000},
         "runs":[{"text":"Numbered"}]},
        {"bullet":{"none":true},"marL":0,"indent":0,"runs":[{"text":"Plain"}]},
        {"tabStops":[],"runs":[{"text":"Tabs"}]},
        {"bullet":{"char":{"char":"–"}},"runs":[{"text":"Unsized"}]}
    ]);
    let bytes = build(None, &p.to_string(), None).unwrap();
    let pres = Presentation::from_bytes(bytes).unwrap();
    let xml = String::from_utf8(pres.package().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    for token in [
        "lvl=\"2\"",
        "buChar char=\"•\"", "buChar char=\"–\"", "buSzPct val=\"100000\"",
        "buAutoNum", "type=\"romanUcPeriod\"", "startAt=\"3\"",
        "buNone",
        "marL=\"1028700\"", "indent=\"-342900\"", "marL=\"0\"", "indent=\"0\"",
        "spcBef", "spcPts val=\"1200\"", "spcAft", "spcPts val=\"600\"",
        "lnSpc", "spcPts val=\"2400\"", "spcPct val=\"150000\"",
        "tabLst", "pos=\"914400\"", "algn=\"dec\"",
    ] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    assert_eq!(xml.matches("buChar").count(), 2, "{xml}");
    // ADR-0037 M1 additional unit C: the numbered bullet's size and face (src/gen-xml.ts:894).
    assert!(xml.contains(r#"<a:buSzPct val="100000"/><a:buFont typeface="+mj-lt"/><a:buAutoNum type="romanUcPeriod" startAt="3"/>"#), "{xml}");
    assert_eq!(xml.matches("buSzPct").count(), 2, "{xml}");
    assert_eq!(xml.matches("buFont").count(), 1, "{xml}");
    assert_eq!(xml.matches("<a:tab ").count(), 2, "{xml}");
}

#[test]
fn paragraph_format_invalid() {
    const PARA: &str = "/slides/0/objects/0/paragraphs/0";
    for (patch, path) in [
        (json!({"bullet":{"none":false}}), format!("{PARA}/bullet/none")),
        (json!({"bullet":{"char":{"char":""}}}), format!("{PARA}/bullet/char/char")),
        (json!({"bullet":{"char":{"char":"ab"}}}), format!("{PARA}/bullet/char/char")),
        (json!({"bullet":{"char":{"char":"e\u{301}"}}}), format!("{PARA}/bullet/char/char")),
        (json!({"bullet":{"char":{}}}), format!("{PARA}/bullet/char")),
        (json!({"bullet":{"char":{"char":"•","bogus":1}}}), format!("{PARA}/bullet/char/bogus")),
        (json!({"bullet":{"autoNum":{"scheme":"bogus","startAt":1}}}), format!("{PARA}/bullet/autoNum/scheme")),
        (json!({"bullet":{"autoNum":{"scheme":"arabicPeriod"}}}), format!("{PARA}/bullet/autoNum")),
        (json!({"bullet":{"autoNum":{"scheme":"arabicPeriod","startAt":1,"font":""}}}), format!("{PARA}/bullet/autoNum/font")),
        (json!({"bullet":{"autoNum":{"scheme":"arabicPeriod","startAt":1,"font":1}}}), format!("{PARA}/bullet/autoNum/font")),
        (json!({"bullet":{"bogus":true}}), format!("{PARA}/bullet")),
        (json!({"bullet":{"none":true,"char":{"char":"•"}}}), format!("{PARA}/bullet")),
        (json!({"lineSpacing":{"points":100,"percent":100000}}), format!("{PARA}/lineSpacing")),
        (json!({"lineSpacing":{}}), format!("{PARA}/lineSpacing")),
        (json!({"spaceBefore":{"points":100,"percent":1}}), format!("{PARA}/spaceBefore")),
        (json!({"spaceAfter":{}}), format!("{PARA}/spaceAfter")),
        (json!({"tabStops":[{"pos":1}]}), format!("{PARA}/tabStops/0")),
        (json!({"tabStops":[{"pos":1,"algn":"left"}]}), format!("{PARA}/tabStops/0/algn")),
        (json!({"tabStops":"x"}), format!("{PARA}/tabStops")),
        (json!({"tabStops":{}}), format!("{PARA}/tabStops")),
    ] {
        reject_paragraph(para_with(patch), "InvalidPlan", &path);
    }
    reject_paragraph(
        para_with(json!({"bullet":{"char":{"char":"\0"}}})),
        "InvalidXmlChar", &format!("{PARA}/bullet/char/char"),
    );
}

#[test]
fn paragraph_format_ranges() {
    const PARA: &str = "/slides/0/objects/0/paragraphs/0";
    for (field, min, max) in [
        ("marL", 0i64, 51_206_400i64),
        ("indent", -51_206_400, 51_206_400),
    ] {
        for n in [min - 1, max + 1] {
            change(&format!("{PARA}/{field}"), json!(n), "ValueOutOfRange");
        }
    }
    for (patch, path) in [
        (json!({"lineSpacing":{"points":-1}}), format!("{PARA}/lineSpacing/points")),
        (json!({"lineSpacing":{"points":158401}}), format!("{PARA}/lineSpacing/points")),
        (json!({"lineSpacing":{"percent":-1}}), format!("{PARA}/lineSpacing/percent")),
        (json!({"lineSpacing":{"percent":13200001}}), format!("{PARA}/lineSpacing/percent")),
        (json!({"spaceBefore":{"points":158401}}), format!("{PARA}/spaceBefore/points")),
        (json!({"spaceAfter":{"percent":-1}}), format!("{PARA}/spaceAfter/percent")),
        (json!({"bullet":{"char":{"char":"•","sizePct":24999}}}), format!("{PARA}/bullet/char/sizePct")),
        (json!({"bullet":{"char":{"char":"•","sizePct":400001}}}), format!("{PARA}/bullet/char/sizePct")),
        (json!({"bullet":{"autoNum":{"scheme":"arabicPeriod","startAt":0}}}), format!("{PARA}/bullet/autoNum/startAt")),
        (json!({"bullet":{"autoNum":{"scheme":"arabicPeriod","startAt":32768}}}), format!("{PARA}/bullet/autoNum/startAt")),
        (json!({"bullet":{"autoNum":{"scheme":"arabicPeriod","startAt":1,"sizePct":24999}}}), format!("{PARA}/bullet/autoNum/sizePct")),
        (json!({"bullet":{"autoNum":{"scheme":"arabicPeriod","startAt":1,"sizePct":400001}}}), format!("{PARA}/bullet/autoNum/sizePct")),
        (json!({"tabStops":[{"pos":-2147483649i64,"algn":"l"}]}), format!("{PARA}/tabStops/0/pos")),
        (json!({"tabStops":[{"pos":2147483648i64,"algn":"l"}]}), format!("{PARA}/tabStops/0/pos")),
    ] {
        reject_paragraph(para_with(patch), "ValueOutOfRange", &path);
    }
    let stops: Vec<Value> = (0..33).map(|i| json!({"pos":i,"algn":"l"})).collect();
    reject_paragraph(
        para_with(json!({"tabStops":stops})),
        "ValueOutOfRange", &format!("{PARA}/tabStops"),
    );
}

#[test]
fn paragraph_format_bounds_accepted() {
    let stops: Vec<Value> = (0..32).map(|i| json!({"pos":i,"algn":"ctr"})).collect();
    let mut p = plan();
    p["base"] = Value::Null;
    p["slides"][0]["objects"][0]["paragraphs"] = json!([
        {"bullet":{"char":{"char":"•","sizePct":400000}},
         "spaceBefore":{"points":158400},"spaceAfter":{"percent":13200000},
         "lineSpacing":{"points":0},
         "tabStops":stops,"marL":51206400,"indent":-51206400,
         "runs":[{"text":"max"}]},
        {"bullet":{"autoNum":{"scheme":"arabicPeriod","startAt":32767}},
         "tabStops":[{"pos":2147483647,"algn":"l"},{"pos":-2147483648,"algn":"r"}],
         "runs":[{"text":"int"}]},
        {"bullet":{"char":{"char":"x","sizePct":25000}},
         "spaceBefore":{"percent":0},"indent":51206400,
         "runs":[{"text":"min"}]},
        {"bullet":{"autoNum":{"scheme":"arabicPeriod","startAt":1}},
         "runs":[{"text":"one"}]}
    ]);
    let bytes = build(None, &p.to_string(), None).unwrap();
    let pres = Presentation::from_bytes(bytes).unwrap();
    let xml = String::from_utf8(pres.package().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    for token in ["buSzPct val=\"400000\"", "buSzPct val=\"25000\"",
                  "spcPts val=\"158400\"", "spcPct val=\"13200000\"", "spcPct val=\"0\"",
                  "spcPts val=\"0\"", "startAt=\"32767\"", "startAt=\"1\"",
                  "pos=\"2147483647\"", "pos=\"-2147483648\"",
                  "marL=\"51206400\"", "indent=\"-51206400\"", "indent=\"51206400\""] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    assert_eq!(xml.matches("<a:tab ").count(), 34, "{xml}");
}

#[test]
fn paragraph_tab_limit_precedes_application() {
    let mut p = application_failure();
    let mut later = plan()["slides"][0].take();
    let stops: Vec<Value> = (0..33).map(|i| json!({"pos":i,"algn":"l"})).collect();
    later["objects"][0]["paragraphs"][0]["tabStops"] = json!(stops);
    p["slides"].as_array_mut().unwrap().push(later);
    reject(p, "ValueOutOfRange", "/slides/1/objects/0/paragraphs/0/tabStops");
}
#[test]
fn empty_tab_stops_write_an_empty_list() {
    let mut p = plan();
    p["base"] = Value::Null;
    p["slides"][0]["objects"][0]["paragraphs"] = json!([para_with(json!({"tabStops":[]}))]);
    let bytes = build(None, &p.to_string(), None).unwrap();
    let pres = Presentation::from_bytes(bytes).unwrap();
    let xml = String::from_utf8(pres.package().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert!(xml.contains("tabLst"), "{xml}");
    assert_eq!(xml.matches("<a:tab ").count(), 0, "{xml}");
}
