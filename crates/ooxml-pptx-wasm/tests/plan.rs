use std::{fs, path::Path, sync::LazyLock};
use ooxml_pptx::Presentation;
use ooxml_pptx_wasm::{build, inspect};
use serde_json::{Value, json};

const CREATED: &str = "2024-02-29T23:59:59Z";
const OBJ: &str = "/slides/0/objects/0";
const RUN: &str = "/slides/0/objects/0/paragraphs/0/runs/0";

fn empty() -> Value {
    json!({"version":1,"base":null,"created":CREATED,"presentation":{"props":{}},"slides":[]})
}

static BASE: LazyLock<Vec<u8>> = LazyLock::new(|| build(None, &empty().to_string()).unwrap());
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

#[test]
fn blank() {
    let mut p = empty();
    p["presentation"]["slideSize"] = json!({"cx":9144000,"cy":5143500});
    p["presentation"]["props"] = json!({"author":"Writer","title":"Title","company":"Co","revision":"3","subject":"Notes"});
    let bytes = build(None, &p.to_string()).unwrap();
    let info = json!(inspect(&bytes).unwrap());
    assert_eq!(info["slideCount"], 0);
    assert_eq!(info["slideSize"], p["presentation"]["slideSize"]);
    assert_eq!(info["masters"].as_array().unwrap().len(), 1);
    let layouts = &info["masters"][0]["layouts"];
    assert_eq!(layouts.as_array().unwrap().len(), 11);
    assert_eq!(layouts[6]["name"], "Blank");
    assert_eq!(layouts[6]["part"], "/ppt/slideLayouts/slideLayout7.xml");
    assert_eq!(layouts[1]["placeholders"][0]["idx"], Value::Null);
    assert_eq!(layouts[1]["placeholders"][1]["type"], "obj");
    assert_eq!(layouts[1]["placeholders"][1]["idx"], 1);
    let pres = Presentation::from_bytes(bytes).unwrap();
    for (key, value) in [("created", CREATED), ("modified", CREATED), ("creator", "Writer"),
                         ("title", "Title"), ("subject", "Notes"), ("revision", "3")] {
        assert_eq!(pres.core_text_property(key).unwrap().as_deref(), Some(value));
    }
    assert_eq!(pres.app_text_property("company").unwrap().as_deref(), Some("Co"));
}

#[test]
fn formatted_slides() {
    let mut p = plan();
    p["base"] = Value::Null;
    p["slides"][0]["hidden"] = json!(true);
    p["slides"][0]["notes"] = json!("Speaker");
    // Title Slide uses ctrTitle. Title and Content has a title.
    p["slides"].as_array_mut().unwrap().push(ph(1, json!({"type":"title"}))["slides"][0].take());
    let bytes = build(None, &p.to_string()).unwrap();
    let pres = Presentation::from_bytes(bytes).unwrap();
    let xml = |name| String::from_utf8(pres.package().read_part(name).unwrap()).unwrap();
    let first = xml("ppt/slides/slide1.xml");
    for token in ["Hello", "World", "sz=\"2400\"", "b=\"1\"", "0088CC", "50000", "accent1",
                  "Arial", "show=\"0\"", "Sample", "12700", "accent2", "sng", "noAutofit", "square"] {
        assert!(first.contains(token), "{token}: {first}");
    }
    assert_eq!(first.matches("<a:p>").count(), 2);
    assert!(xml("ppt/slides/slide2.xml").contains("A title"));
    assert!(xml("ppt/notesSlides/notesSlide1.xml").contains("Speaker"));
}

#[test]
fn loaded() {
    let base = include_bytes!("../../../reference/fixtures/pptx/poi/table_test2.pptx");
    let info = json!(inspect(base).unwrap());
    assert!(info["masters"][0]["layouts"].as_array().unwrap().len() > 1);
    let mut p = empty();
    p["base"] = json!({"sha256":info["sha256"]});
    assert_eq!(build(Some(base), &p.to_string()).unwrap(), base.as_slice());
    p["presentation"]["slideSize"] = info["slideSize"].clone();
    assert_eq!(build(Some(base), &p.to_string()).unwrap(), base.as_slice());
    let title = ph(1, json!({"type":"title"})).pointer(OBJ).unwrap().clone();
    p["slides"] = json!([slide(&info, 1, json!([title, shape()]))]);
    p["slides"][0]["notes"] = json!("Loaded deck notes");
    let old = Presentation::from_bytes(base.to_vec()).unwrap();
    let mut new = Presentation::from_bytes(build(Some(base), &p.to_string()).unwrap()).unwrap();
    assert_eq!(new.slide_count(), old.slide_count() + 1);
    let index = old.slide_count();
    let notes = new.notes(index).unwrap().unwrap();
    assert_eq!(notes.text(), "Loaded deck notes");
    assert!(!old.package().contains(notes.part_name()));
    assert!(new.slide(index).unwrap().placeholders().iter()
        .any(|s| s.text_body().is_some_and(|b| b.text() == "A title")));
    let check_locality = |output: &Presentation, props: bool| {
        for name in old.package().part_names() {
            if matches!(name, "ppt/presentation.xml" | "ppt/_rels/presentation.xml.rels" |
                "[Content_Types].xml" | "docProps/app.xml") || (props && name == "docProps/core.xml") {
                continue;
            }
            assert_eq!(old.package().read_part(name).unwrap(), output.package().read_part(name).unwrap(), "{name}");
        }
    };
    check_locality(&new, false);
    p["presentation"]["props"]["company"] = json!("Company");
    let changed = Presentation::from_bytes(build(Some(base), &p.to_string()).unwrap()).unwrap();
    check_locality(&changed, true);
    assert_eq!(changed.core_text_property("modified").unwrap().as_deref(), Some(CREATED));
    assert_eq!(changed.core_text_property("creator").unwrap(), old.core_text_property("creator").unwrap());
}

fn refuse(text: &str, loaded: bool, code: &str, path: &str) {
    let bytes = BASE.clone();
    let err = build(loaded.then_some(bytes.as_slice()), text).expect_err("unexpected success");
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

#[test]
fn invalid_plan() {
    refuse("{", true, "InvalidPlan", "");
    refuse(&format!("{} true", plan()), true, "InvalidPlan", "");
    for (path, value) in [
        ("/presentation/rtl", json!(false)), ("/presentation/props", json!(["t","s","a","c","1"])),
        ("/slides/0/hidden", json!("false")), ("/base/sha256", json!("A".repeat(64))),
        ("/base/sha256", json!("a")), ("/slides/0/objects/0/kind", json!("picture")),
    ] { change(path, value, "InvalidPlan"); }
    for (field, value) in [
        ("geometry/adj", json!(1)), ("geometry/preset", json!("unknown")),
        ("body/anchor", json!("left")), ("body/autofit", json!("bad")), ("body/wrap", json!("bad")),
        ("body/wrap", json!({"square":null})), ("body/autofit", json!({"normal":null})),
        ("fill/none", json!(false)), ("line/solid/scheme", json!("bad")),
        ("paragraphs/0/align", json!("bad")), ("paragraphs/0/runs/0/u", json!("bad")),
        ("paragraphs/0/runs/0/color/rgb", json!("12345G")),
        ("paragraphs/0/runs/0/color/rgb", json!("abc")),
    ] {
        change(&format!("{OBJ}/{field}"), value, "InvalidPlan");
    }
    {
        let mut p = plan();
        p.pointer_mut(RUN).unwrap()["color"]["a~b/c"] = json!(1);
        reject(p, "InvalidPlan", &format!("{RUN}/color/a~0b~1c"));
    }
    for field in ["rect", "geometry", "textBox"] {
        change(&format!("{OBJ}/{field}"), Value::Null, "InvalidPlan");
    }
    for color in [json!({}), json!({"rgb":"FFFFFF","scheme":"accent1"})] {
        change(&format!("{RUN}/color"), color, "InvalidPlan");
    }
    let mut bad = plan();
    bad.pointer_mut(OBJ).unwrap()["fill"] = json!({"solid":{"rgb":"xxxxxx"}});
    reject(bad, "InvalidPlan", &format!("{OBJ}/fill/solid/rgb"));
    change(&format!("{OBJ}/line/solid"), json!({}), "InvalidPlan");
    change(&format!("{OBJ}/fill"), json!({"none":true,"solid":{"rgb":"000000"}}), "InvalidPlan");
    reject(ph(1, json!({})), "InvalidPlan", &format!("{OBJ}/placeholder"));
    let mut p = plan();
    p.as_object_mut().unwrap().remove("base");
    reject(p, "InvalidPlan", "/base");
}

#[test]
fn impossible_date() {
    for date in ["2023-02-29", "2100-02-29", "2024-04-31", "2024-00-01", "2024-13-01", "2024-01-00", "1969-12-31"] {
        change("/created", json!(format!("{date}T00:00:00Z")), "InvalidPlan");
    }
    for time in ["24:00:00Z","00:60:00Z","00:00:60Z","00:00:00","00:00:00x"] {
        change("/created", json!(format!("2024-01-01T{time}")), "InvalidPlan");
    }
}

#[test]
fn unsupported_version() {
    change("/version", json!(2), "UnsupportedVersion");
}

#[test]
fn xml_character() {
    change(&format!("{OBJ}/geometry/preset"), json!("a\0"), "InvalidXmlChar");
    change("/slides/0/layout/existing/name", json!("a\0"), "InvalidXmlChar");
    change(&format!("{RUN}/text"), json!("a\0"), "InvalidXmlChar");
    change("/presentation/props/title", json!("\u{ffff}"), "InvalidXmlChar");
}

#[test]
fn too_large() {
    refuse(&" ".repeat(16 * 1024 * 1024 + 1), true, "PlanTooLarge", "");
}

#[test]
fn base_mismatch() {
    change("/base/sha256", json!("0".repeat(64)), "BaseMismatch");
    reject(empty(), "BaseMismatch", "/base");
    refuse(&plan().to_string(), false, "BaseMismatch", "/base/sha256");
}

#[test]
fn layout_mismatch() {
    for (field, value) in [("master", json!(3)), ("layout", json!(77)), ("part", json!("wrong")), ("name", json!("wrong"))] {
        change(&format!("/slides/0/layout/existing/{field}"), value, "LayoutMismatch");
    }
}

#[test]
fn placeholder_missing() {
    for selector in [json!({"type":"body"}),json!({"idx":999}),json!({"type":"title","idx":1})] {
        reject(ph(1, selector), "PlaceholderNotFound", &format!("{OBJ}/placeholder"));
    }
}

#[test]
fn placeholder_ambiguous() {
    reject(ph(3, json!({"type":"obj"})), "PlaceholderAmbiguous", &format!("{OBJ}/placeholder"));
}

#[test]
fn unsupported_in_unit() {
    for key in ["rect","fill","line","geometry","textBox"] {
        let mut p = ph(1, json!({"type":"title"}));
        p.pointer_mut(OBJ).unwrap()[key] = shape()[key].take();
        reject(p, "UnsupportedInUnit", &format!("{OBJ}/{key}"));
    }
    reject(ph(1, json!({"type":"dt"})), "UnsupportedInUnit", &format!("{OBJ}/placeholder"));
}

#[test]
fn size_on_load() {
    change("/presentation/slideSize", json!({"cx":9144000,"cy":5143500}), "PresentationSizeOnLoad");
}

#[test]
fn ranges() {
    let mut late = plan();
    late.pointer_mut(RUN).unwrap()["text"] = json!("a\nb");
    late.pointer_mut(OBJ).unwrap()["paragraphs"][1]["level"] = json!(9);
    reject(late, "ValueOutOfRange", &format!("{OBJ}/paragraphs/1/level"));
    for (field, min, max) in [
        ("rect/x", -27_273_042_329_600i64, 27_273_042_316_900i64),
        ("rect/y", -27_273_042_329_600, 27_273_042_316_900),
        ("rect/cx", 0, 27_273_042_316_900), ("rect/cy", 0, 27_273_042_316_900),
        ("body/insets/0", 0, 2_147_483_647), ("line/w", 0, 20_116_800),
        ("paragraphs/0/level", 0, 8), ("paragraphs/0/runs/0/sz", 100, 400000),
        ("paragraphs/0/runs/0/color/alpha", 0, 100000),
    ] {
        for n in [min - 1, max + 1] {
            change(&format!("{OBJ}/{field}"), json!(n), "ValueOutOfRange");
        }
    }
    for key in ["cx","cy"] {
        for n in [914399, 51206401] {
            let mut p = plan();
            p["presentation"]["slideSize"] = INFO["slideSize"].clone();
            p["presentation"]["slideSize"][key] = json!(n);
            reject(p, "ValueOutOfRange", &format!("/presentation/slideSize/{key}"));
        }
    }
}

#[test]
fn application_error() {
    reject(application_failure(), "NoTextBody", OBJ);
}

// A cloned picture placeholder has no text body. An earlier application
// failure must never mask a validation failure in a later object.
fn application_failure() -> Value {
    ph(8, json!({"type":"pic"}))
}

#[test]
fn run_breaks() {
    for text in ["a\nb", "a\rb", "a\r\nb"] {
        change(&format!("{RUN}/text"), json!(text), "InvalidPlan");
    }
    let mut p = application_failure();
    p["slides"].as_array_mut().unwrap().push(plan()["slides"][0].take());
    *p.pointer_mut("/slides/1/objects/0/paragraphs/0/runs/1/text").unwrap() = json!("a\nb");
    reject(p, "InvalidPlan", "/slides/1/objects/0/paragraphs/0/runs/1/text");
}

#[test]
fn placeholder_reused() {
    let mut p = ph(1, json!({"type":"title"}));
    let first = p.pointer(OBJ).unwrap().clone();
    p["slides"][0]["objects"].as_array_mut().unwrap().push(first);
    reject(p, "PlaceholderReused", "/slides/0/objects/1/placeholder");

    let mut p = application_failure();
    let mut later = ph(1, json!({"type":"obj"}))["slides"][0].take();
    let alias = ph(1, json!({"idx":1})).pointer(OBJ).unwrap().clone();
    later["objects"].as_array_mut().unwrap().push(alias);
    p["slides"].as_array_mut().unwrap().push(later);
    reject(p, "PlaceholderReused", "/slides/1/objects/1/placeholder");

    let mut p = ph(1, json!({"type":"title"}));
    let another = p["slides"][0].clone();
    p["slides"].as_array_mut().unwrap().push(another);
    build(Some(&BASE), &p.to_string()).unwrap();
}

#[test]
fn no_clock() {
    fn scan(dir: &Path) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                scan(&path);
            } else if path.extension().is_some_and(|s| s == "rs") {
                let code = fs::read_to_string(&path).unwrap();
                for line in code.lines() {
                    let src = line.split("//").next().unwrap();
                    for call in ["SystemTime::now", "NewOptions::default"] {
                        assert!(!src.contains(call), "{path:?}: {line}");
                    }
                }
            }
        }
    }
    scan(Path::new("src"));
}

#[test]
fn ordinary_shape_and_index_selection() {
    let mut p = ph(3, json!({"idx":2}));
    let mut obj = shape();
    obj["textBox"] = json!(false);
    obj["geometry"]["preset"] = json!("ellipse");
    obj["fill"] = json!({"solid":{"rgb":"ABCDEF","alpha":100000}});
    obj["body"]["autofit"] = json!("normal");
    p["slides"][0]["objects"].as_array_mut().unwrap().push(obj);
    let pres = Presentation::from_bytes(build(Some(&BASE), &p.to_string()).unwrap()).unwrap();
    let xml = String::from_utf8(pres.package().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    for token in ["ellipse", "ABCDEF", "normAutofit", "A title"] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
}

#[test]
fn validation_precedes_application() {
    let mut p = application_failure();
    let mut later = slide(&INFO, 6, json!([]));
    later["layout"]["existing"]["layout"] = json!(11);
    p["slides"].as_array_mut().unwrap().push(later);
    reject(p, "LayoutMismatch", "/slides/1/layout/existing/layout");
}

const TABLE: &str = "/slides/0/objects/0";

fn table_cell(text: &str, align: Value, bottom: Value) -> Value {
    json!({"paragraphs":[{"align":align,"runs":[{"text":text,"sz":1200,"color":{"rgb":"9F9F9F"}}]}],
        "margins":[38100,38100,38100,38100],
        "borders":{"left":null,"top":null,"right":null,"bottom":bottom}})
}

fn table() -> Value {
    let bottom = json!({"w":12700,"solid":{"rgb":"CFCFCF"}});
    json!({"kind":"table","rect":{"x":457200,"y":118872,"cx":9144000,"cy":914400},
        "grid":[8229600,3044952],"rowHeights":[0],
        "rows":[{"cells":[table_cell("Demo text", Value::Null, bottom.clone()),
            table_cell("PptxGenJS", json!("r"), bottom)]}]})
}

fn table_plan() -> Value {
    let mut p = plan();
    p["slides"][0] = slide(&INFO, 6, json!([table()]));
    p
}

fn slide_xml(bytes: &[u8], name: &str) -> String {
    let pres = Presentation::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pres.package().read_part(name).unwrap()).unwrap()
}

fn near(xml: &str, at: usize, len: usize) -> String {
    xml[at..].chars().take(len).collect()
}

#[test]
fn heading_table() {
    let xml = slide_xml(&build(Some(&BASE), &table_plan().to_string()).unwrap(), "ppt/slides/slide1.xml");
    // The frame differs from the grid total, as upstream writes it.
    for token in ["x=\"457200\"", "y=\"118872\"", "cx=\"9144000\"", "cy=\"914400\"",
        "w=\"8229600\"", "w=\"3044952\"", "h=\"0\"", "Demo text", "PptxGenJS",
        "sz=\"1200\"", "9F9F9F", "algn=\"r\"", "marL=\"38100\"", "marR=\"38100\"",
        "marT=\"38100\"", "marB=\"38100\"", "CFCFCF", "noFill"] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    assert_eq!(xml.matches("<a:gridCol").count(), 2);
    assert!(!xml.contains("cx=\"11274552\""), "frame must not follow the grid: {xml}");
    let lnb = xml.find("lnB").unwrap();
    assert!(near(&xml, lnb, 120).contains("w=\"12700\""), "{}", near(&xml, lnb, 120));
    // A null border writes an explicit noFill line, as upstream does.
    let lnl = xml.find("lnL").unwrap();
    assert!(near(&xml, lnl, 120).contains("noFill"), "{}", near(&xml, lnl, 120));
}

#[test]
fn table_sides_map_to_edges() {
    let mut t = table();
    t["rows"][0]["cells"][0]["margins"] = json!([1, 2, 3, 4]);
    for (side, w) in [("left", 111111), ("top", 222222), ("right", 777777), ("bottom", 333333)] {
        t["rows"][0]["cells"][0]["borders"][side] = json!({"w":w,"solid":{"scheme":"accent1"}});
    }
    for (side, w) in [("left", 777777), ("top", 555555), ("right", 444444), ("bottom", 666666)] {
        t["rows"][0]["cells"][1]["borders"][side] = json!({"w":w,"solid":{"scheme":"accent1"}});
    }
    let mut p = table_plan();
    p["slides"][0]["objects"] = json!([t]);
    let xml = slide_xml(&build(Some(&BASE), &p.to_string()).unwrap(), "ppt/slides/slide1.xml");
    for token in ["marL=\"1\"", "marT=\"2\"", "marR=\"3\"", "marB=\"4\"", "accent1"] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    for (edge, w) in [("lnL", 111111), ("lnT", 222222), ("lnB", 333333), ("lnR", 777777)] {
        let at = xml.find(edge).unwrap();
        assert!(near(&xml, at, 80).contains(&format!("w=\"{w}\"")), "{edge}: {}", near(&xml, at, 80));
    }
    let last = xml.rfind("lnR w=").unwrap();
    assert!(near(&xml, last, 80).contains("w=\"444444\""), "{}", near(&xml, last, 80));
}

#[test]
fn table_shared_edge_equal_written_to_both() {
    let mut t = table();
    let line = json!({"w":12700,"solid":{"rgb":"FF0000"}});
    t["rows"][0]["cells"][0]["borders"]["right"] = line.clone();
    t["rows"][0]["cells"][1]["borders"]["left"] = line;
    let mut p = table_plan();
    p["slides"][0]["objects"] = json!([t]);
    let xml = slide_xml(&build(Some(&BASE), &p.to_string()).unwrap(), "ppt/slides/slide1.xml");
    // Both sides hold the same line, so one coupled write covers the edge.
    assert_eq!(xml.matches("FF0000").count(), 2);
}

#[test]
fn table_shared_edge_explicit_over_none_refused() {
    let mut t = table();
    t["rows"][0]["cells"][0]["borders"]["right"] = json!({"w":12700,"solid":{"rgb":"FF0000"}});
    let mut p = table_plan();
    p["slides"][0]["objects"] = json!([t]);
    // Upstream keeps each cell's edges independent; TableMut couples a shared
    // edge with no independent-edge API, so a differing edge is refused
    // rather than resolved by dropping a value (fail closed, ADR-0037 §5).
    reject(p, "InvalidPlan", &format!("{TABLE}/rows/0/cells/1/borders/left"));
}

#[test]
fn table_shared_edge_conflict_refused() {
    let mut t = table();
    t["rows"][0]["cells"][0]["borders"]["right"] = json!({"w":12700,"solid":{"rgb":"FF0000"}});
    t["rows"][0]["cells"][1]["borders"]["left"] = json!({"w":25400,"solid":{"rgb":"00FF00"}});
    let mut p = table_plan();
    p["slides"][0]["objects"] = json!([t]);
    reject(p, "InvalidPlan", &format!("{TABLE}/rows/0/cells/1/borders/left"));
}

#[test]
fn table_even_split() {
    let mut t = table();
    t["rect"]["cx"] = json!(16459200);
    t["grid"] = json!([8229600, 8229600]);
    let mut p = table_plan();
    p["slides"][0]["objects"] = json!([t]);
    let xml = slide_xml(&build(Some(&BASE), &p.to_string()).unwrap(), "ppt/slides/slide1.xml");
    assert!(xml.contains("cx=\"16459200\""), "{xml}");
    assert_eq!(xml.matches("w=\"8229600\"").count(), 2);
}

fn table_change(path: &str, value: Value, code: &str) {
    let mut p = table_plan();
    let (parent, key) = path.rsplit_once('/').unwrap();
    let node = p.pointer_mut(parent).unwrap();
    if node.is_array() { node[key.parse::<usize>().unwrap()] = value; } else { node[key] = value; }
    reject(p, code, path);
}

#[test]
fn table_refusals() {
    table_change(&format!("{TABLE}/rows"), json!([]), "InvalidPlan");
    let mut two = table_plan();
    let row = two.pointer(&format!("{TABLE}/rows/0")).unwrap().clone();
    two.pointer_mut(&format!("{TABLE}/rows")).unwrap().as_array_mut().unwrap().push(row);
    reject(two, "UnsupportedInUnit", &format!("{TABLE}/rows"));
    table_change(&format!("{TABLE}/rows/0/cells"), json!([]), "InvalidPlan");
    table_change(&format!("{TABLE}/grid"), json!([1]), "InvalidPlan");
    table_change(&format!("{TABLE}/rowHeights"), json!([]), "InvalidPlan");
    let cell = format!("{TABLE}/rows/0/cells/1");
    table_change(&format!("{cell}/borders/bottom/solid"), json!({"rgb":"FFFFFF","alpha":1}), "InvalidPlan");
    table_change(&format!("{cell}/borders/bottom/solid/rgb"), json!("xyz"), "InvalidPlan");
    table_change(&format!("{cell}/borders/bottom/solid"), json!({}), "InvalidPlan");
    table_change(&format!("{cell}/paragraphs/0/runs/0/text"), json!("a\nb"), "InvalidPlan");
    table_change(&format!("{TABLE}/grid/0"), json!(-1), "ValueOutOfRange");
    table_change(&format!("{TABLE}/grid/0"), json!(2147483648i64), "ValueOutOfRange");
    table_change(&format!("{TABLE}/rowHeights/0"), json!(-1), "ValueOutOfRange");
    table_change(&format!("{TABLE}/margins"), json!(0), "InvalidPlan");
    table_change(&format!("{cell}/margins/0"), json!(2147483648i64), "ValueOutOfRange");
    table_change(&format!("{cell}/borders/bottom/w"), json!(20116801), "ValueOutOfRange");
    table_change(&format!("{cell}/borders/bottom/w"), json!(-1), "ValueOutOfRange");
    table_change(&format!("{TABLE}/rect"), json!([0, 0, 1, 1]), "InvalidPlan");
    // Duplicate keys are refused while buffering the object.
    let dup = table_plan().to_string().replacen("\"kind\":\"table\"", "\"kind\":\"table\",\"kind\":\"table\"", 1);
    refuse(&dup, true, "InvalidPlan", TABLE);
    let mut scalar = table_plan();
    scalar["slides"][0]["objects"] = json!([42]);
    reject(scalar, "InvalidPlan", TABLE);
}

#[test]
fn nested_duplicate_keys() {
    // A top-level duplicate in a shape is refused while buffering the object.
    let dup = plan().to_string().replacen("\"kind\":\"shape\"", "\"kind\":\"shape\",\"kind\":\"shape\"", 1);
    refuse(&dup, true, "InvalidPlan", OBJ);
    // Nested duplicates are refused from the buffered raw JSON instead
    // of collapsing last-wins in a Value. Derived decoding raises the
    // duplicate after the key, so the path is the enclosing object while
    // the message names the key ("duplicate field `x`").
    let dup = plan().to_string().replacen("\"x\":0", "\"x\":1,\"x\":0", 1);
    refuse(&dup, true, "InvalidPlan", &format!("{OBJ}/rect"));
    let dup = table_plan().to_string().replacen("\"x\":457200", "\"x\":1,\"x\":457200", 1);
    refuse(&dup, true, "InvalidPlan", &format!("{TABLE}/rect"));
    let dup = table_plan().to_string().replacen("\"w\":12700", "\"w\":1,\"w\":12700", 1);
    refuse(&dup, true, "InvalidPlan", &format!("{TABLE}/rows/0/cells/0/borders/bottom"));
}

#[test]
fn placeholder_validation_precedes_application() {
    let mut p = application_failure();
    let later = ph(1, json!({"idx":999}))["slides"][0].take();
    p["slides"].as_array_mut().unwrap().push(later);
    reject(p, "PlaceholderNotFound", "/slides/1/objects/0/placeholder");
}
