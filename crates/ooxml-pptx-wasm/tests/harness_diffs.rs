// Output fixes for the PptxGenJS harness differences (ADR-0037 note
// "Harness differences sorted"). Each test cites the PptxGenJS 4.0.1 source
// whose output it copies. Self-contained, like the other unit test files.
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

fn slide(objects: Value) -> Value {
    let l = &INFO["masters"][0]["layouts"][6];
    json!({"layout":{"existing":{"master":0,"layout":6,"name":l["name"],"part":l["part"]}},
        "objects":objects,"hidden":false})
}

fn text_box(line: Value) -> Value {
    json!({"kind":"shape","name":"Text 0","textBox":true,"rect":{"x":0,"y":1,"cx":2000000,"cy":500000},
        "geometry":{"preset":"rect"},"fill":{"none":true},"line":line,
        "paragraphs":[{"runs":[{"text":"Hello","font":"Segoe UI"}]}]})
}

fn plan(objects: Value) -> Value {
    let mut p = empty();
    p["slides"] = json!([slide(objects)]);
    p
}

fn slide_xml(p: &Value) -> String {
    let bytes = build(None, &p.to_string(), None).unwrap();
    let pres = Presentation::from_bytes(bytes).unwrap();
    String::from_utf8(pres.package().read_part("ppt/slides/slide1.xml").unwrap()).unwrap()
}

fn refuse(p: Value, code: &str, path: &str) {
    let mut p = p;
    p["base"] = json!({"sha256":INFO["sha256"]});
    let bytes = BASE.clone();
    let err = build(Some(&bytes), &p.to_string(), None).expect_err("unexpected success");
    assert_eq!((err.code, err.path.as_str()), (code, path), "{err:?}");
    assert_eq!(bytes, *BASE);
}

/// src/gen-xml.ts:996-999: a run's fontFace goes to latin, ea and cs.
#[test]
fn run_font_is_written_to_all_three_scripts() {
    let xml = slide_xml(&plan(json!([text_box(json!({}))])));
    for script in ["latin", "ea", "cs"] {
        assert!(xml.contains(&format!("<a:{script} typeface=\"Segoe UI\"/>")), "{script}: {xml}");
    }
}

/// src/gen-objects.ts:1062 and src/gen-xml.ts:507-515: an addText line with
/// no width or color is a bare `a:ln`.
#[test]
fn empty_line_is_a_bare_outline() {
    let xml = slide_xml(&plan(json!([text_box(json!({}))])));
    assert!(xml.contains("<a:ln/>"), "{xml}");
    let xml = slide_xml(&plan(json!([text_box(json!({"w":12700,"solid":{"rgb":"FF0000"}}))])));
    assert!(xml.contains("<a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:ln>"), "{xml}");
}

#[test]
fn partial_lines_are_refused() {
    const AT: &str = "/slides/0/objects/0/line";
    refuse(plan(json!([text_box(json!({"w":12700}))])), "InvalidPlan", AT);
    refuse(plan(json!([text_box(json!({"solid":{"rgb":"FF0000"}}))])), "InvalidPlan", AT);
    refuse(plan(json!([text_box(json!({"dash":"dash"}))])), "InvalidPlan", AT);
    refuse(plan(json!([text_box(json!({"head":"arrow"}))])), "InvalidPlan", AT);
    refuse(plan(json!([text_box(json!({"w":12700,"solid":{"rgb":"FF00"}}))])), "InvalidPlan", &format!("{AT}/solid/rgb"));
    refuse(plan(json!([text_box(json!({"w":20116801,"solid":{"rgb":"FF0000"}}))])), "ValueOutOfRange", &format!("{AT}/w"));
}

/// src/gen-xml.ts:713: every slide number (slide or layout) has `prstGeom rect`.
#[test]
fn slide_number_has_rect_geometry() {
    let sn = json!({"rect":{"x":0,"y":0,"cx":800000,"cy":300000},"align":"l"});
    let mut p = plan(json!([]));
    p["slides"][0]["slideNumber"] = sn.clone();
    let xml = slide_xml(&p);
    let at = xml.find("sldNum").unwrap();
    assert!(xml[at..].contains("<a:prstGeom prst=\"rect\""), "{xml}");

    let mut p = empty();
    p["layouts"] = json!([{"name":"Numbered","objects":[],"placeholders":[],"slideNumber":sn}]);
    p["slides"] = json!([{"layout":{"defined":0},"objects":[],"hidden":false}]);
    let bytes = build(None, &p.to_string(), None).unwrap();
    let part = json!(inspect(&bytes).unwrap())["masters"][0]["layouts"][11]["part"]
        .as_str().unwrap().to_owned();
    let pres = Presentation::from_bytes(bytes).unwrap();
    let xml = String::from_utf8(pres.package().read_part(part.trim_start_matches('/')).unwrap()).unwrap();
    let at = xml.find("sldNum").unwrap();
    assert!(xml[at..].contains("<a:prstGeom prst=\"rect\""), "{xml}");
}

/// src/gen-objects.ts:793 gives every addTable cell four borders and
/// src/gen-xml.ts:346-362 writes each in full.
#[test]
fn table_borders_are_written_in_full() {
    let cell = json!({"paragraphs":[{"runs":[{"text":"a"}]}],"margins":[0,0,0,0],
        "borders":{"left":null,"top":null,"right":null,"bottom":{"w":12700,"solid":{"rgb":"CFCFCF"}}}});
    let table = json!({"kind":"table","rect":{"x":0,"y":0,"cx":914400,"cy":914400},
        "grid":[914400],"rowHeights":[0],"rows":[{"cells":[cell]}]});
    let xml = slide_xml(&plan(json!([table])));
    for edge in ["lnL", "lnR", "lnT"] {
        assert!(xml.contains(&format!("<a:{edge} w=\"0\" cap=\"flat\" cmpd=\"sng\" algn=\"ctr\"><a:noFill/></a:{edge}>")), "{edge}: {xml}");
    }
    let bottom = "<a:lnB w=\"12700\" cap=\"flat\" cmpd=\"sng\" algn=\"ctr\"><a:solidFill><a:srgbClr val=\"CFCFCF\"/></a:solidFill>\
        <a:prstDash val=\"solid\"/><a:headEnd type=\"none\" w=\"med\" len=\"med\"/><a:tailEnd type=\"none\" w=\"med\" len=\"med\"/></a:lnB>";
    assert!(xml.contains(bottom), "{xml}");
}

/// src/gen-xml.ts:1308-1326 (review M1 of PR #962): the paragraph mark's size
/// sets the last line's height, so the plan's endPara is written.
#[test]
fn end_paragraph_properties_are_written() {
    let mut shape = text_box(json!({}));
    shape["paragraphs"][0]["endPara"] = json!({"lang":"en-US","sz":1200,"font":"Arial"});
    let xml = slide_xml(&plan(json!([shape.clone()])));
    assert!(xml.contains("<a:endParaRPr sz=\"1200\" lang=\"en-US\"><a:latin typeface=\"Arial\"/><a:ea typeface=\"Arial\"/><a:cs typeface=\"Arial\"/></a:endParaRPr>"), "{xml}");
    shape["paragraphs"][0]["endPara"] = json!({"lang":""});
    refuse(plan(json!([shape.clone()])), "InvalidPlan", "/slides/0/objects/0/paragraphs/0/endPara/lang");
    shape["paragraphs"][0]["endPara"] = json!({"lang":"en-US","sz":99});
    refuse(plan(json!([shape])), "ValueOutOfRange", "/slides/0/objects/0/paragraphs/0/endPara/sz");
    // src/gen-xml.ts:747: the slide number's paragraph ends with lang only.
    let mut p = plan(json!([]));
    p["slides"][0]["slideNumber"] = json!({"rect":{"x":0,"y":0,"cx":800000,"cy":300000},"align":"l"});
    let xml = slide_xml(&p);
    assert!(xml[xml.find("sldNum").unwrap()..].contains("</a:fld><a:endParaRPr lang=\"en-US\"/></a:p>"), "{xml}");
}
