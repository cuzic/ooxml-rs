use std::{fs, path::Path, sync::LazyLock};
use ooxml_pptx::{NewOptions, Presentation};
use ooxml_pptx_wasm::{build, inspect};
use serde_json::{Value, json};

const CREATED: &str = "2024-02-29T23:59:59Z";

fn created_time() -> std::time::SystemTime {
    let y = CREATED[0..4].parse::<i64>().unwrap();
    let m = CREATED[5..7].parse::<i64>().unwrap();
    let d = CREATED[8..10].parse::<i64>().unwrap();
    let hh = CREATED[11..13].parse::<u64>().unwrap();
    let mm = CREATED[14..16].parse::<u64>().unwrap();
    let ss = CREATED[17..19].parse::<u64>().unwrap();
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(days as u64 * 86400 + hh * 3600 + mm * 60 + ss)
}
const OBJ: &str = "/slides/0/objects/0";
const RUN: &str = "/slides/0/objects/0/paragraphs/0/runs/0";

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

fn shadow_body() -> Value {
    json!({"blur":101600,"distance":50800,"direction":16200000,
        "color":{"rgb":"000000"},"alpha":75000})
}

fn with_shadow(shadow: Value) -> Value {
    let mut p = plan();
    p.pointer_mut(OBJ).unwrap()["shadow"] = shadow;
    p
}

#[test]
fn blank() {
    let mut p = empty();
    p["presentation"]["slideSize"] = json!({"cx":9144000,"cy":5143500});
    p["presentation"]["props"] = json!({"author":"Writer","title":"Title","company":"Co","revision":"3","subject":"Notes"});
    let bytes = build(None, &p.to_string(), None).unwrap();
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
    let bytes = build(None, &p.to_string(), None).unwrap();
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
    assert_eq!(build(Some(base), &p.to_string(), None).unwrap(), base.as_slice());
    p["presentation"]["slideSize"] = info["slideSize"].clone();
    assert_eq!(build(Some(base), &p.to_string(), None).unwrap(), base.as_slice());
    let title = ph(1, json!({"type":"title"})).pointer(OBJ).unwrap().clone();
    p["slides"] = json!([slide(&info, 1, json!([title, shape()]))]);
    p["slides"][0]["notes"] = json!("Loaded deck notes");
    let old = Presentation::from_bytes(base.to_vec()).unwrap();
    let mut new = Presentation::from_bytes(build(Some(base), &p.to_string(), None).unwrap()).unwrap();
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
    let changed = Presentation::from_bytes(build(Some(base), &p.to_string(), None).unwrap()).unwrap();
    check_locality(&changed, true);
    assert_eq!(changed.core_text_property("modified").unwrap().as_deref(), Some(CREATED));
    assert_eq!(changed.core_text_property("creator").unwrap(), old.core_text_property("creator").unwrap());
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

#[test]
fn invalid_plan() {
    refuse("{", true, "InvalidPlan", "");
    refuse(&format!("{} true", plan()), true, "InvalidPlan", "");
    for (path, value) in [
        ("/presentation/rtl", json!("true")), ("/presentation/props", json!(["t","s","a","c","1"])),
        ("/slides/0/hidden", json!("false")), ("/base/sha256", json!("A".repeat(64))),
        ("/base/sha256", json!("a")), ("/slides/0/objects/0/kind", json!("chart")),
        ("/presentation/themeFonts", json!("Arial")),
    ] { change(path, value, "InvalidPlan"); }
    {
        let mut p = plan();
        p["presentation"]["themeFonts"] = json!({"major":"Arial","minor":"Calibri"});
        p["presentation"]["themeFonts"]["major"] = json!(42);
        reject(p, "InvalidPlan", "/presentation/themeFonts/major");
    }
    for key in ["major", "minor"] {
        let mut p = empty();
        p["presentation"]["themeFonts"] = json!({"major":"Arial","minor":"Calibri"});
        p["presentation"]["themeFonts"][key] = json!("");
        refuse(&p.to_string(), false, "InvalidPlan", &format!("/presentation/themeFonts/{key}"));
    }
    for (field, value) in [
        ("geometry/adj", json!(1)), ("geometry/preset", json!("unknown")),
        ("body/anchor", json!("left")), ("body/autofit", json!("bad")), ("body/wrap", json!("bad")),
        ("body/wrap", json!({"square":null})), ("body/autofit", json!({"normal":null})),
        ("fill/none", json!(false)), ("line/solid/scheme", json!("bad")),
        ("line/dash", json!("dotted")), ("line/head", json!("square")), ("line/tail", json!("round")),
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
    let mut p = empty();
    p["presentation"]["themeFonts"] = json!({"major":"a\0"});
    refuse(&p.to_string(), false, "InvalidXmlChar", "/presentation/themeFonts/major");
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
    let mut p = ph(1, json!({"type":"title"}));
    p.pointer_mut(OBJ).unwrap()["textBox"] = json!(true);
    reject(p, "UnsupportedInUnit", &format!("{OBJ}/textBox"));
    let mut p = ph(1, json!({"type":"title"}));
    p.pointer_mut(OBJ).unwrap()["geometry"] = json!({"preset":"roundRect","adj":[["adj",1]]});
    reject(p, "UnsupportedInUnit", &format!("{OBJ}/geometry/adj"));
    for (key, value) in [("rot", json!(1)), ("flipH", json!(true)), ("flipV", json!(false)),
        ("shadow", json!({"outer":shadow_body()}))] {
        let mut p = ph(1, json!({"type":"title"}));
        p.pointer_mut(OBJ).unwrap()[key] = value;
        reject(p, "UnsupportedInUnit", &format!("{OBJ}/{key}"));
    }
    reject(ph(1, json!({"type":"dt"})), "UnsupportedInUnit", &format!("{OBJ}/placeholder"));
}

// PptxGenJS writes text in a defineSlideMaster placeholder as an ordinary shape with
// its own xfrm, prstGeom, fill and line (src/gen-objects.ts:1021-1026): the plan may restate them.
#[test]
fn placeholder_restated_as_shape() {
    let mut p = ph(3, json!({"idx":2}));
    let obj = p.pointer_mut(OBJ).unwrap();
    for key in ["rect","fill","line","geometry"] {
        obj[key] = shape()[key].take();
    }
    obj["rect"] = json!({"x":12345,"y":23456,"cx":345678,"cy":456789});
    let xml = slide_xml(&build(Some(&BASE), &p.to_string(), None).unwrap(), "ppt/slides/slide1.xml");
    let at = xml.find("A title").unwrap();
    let sp = &xml[xml[..at].rfind("<p:sp>").unwrap()..at];
    for token in ["idx=\"2\"", "<a:off x=\"12345\" y=\"23456\"/>", "<a:ext cx=\"345678\" cy=\"456789\"/>",
        "prst=\"rect\"", "<a:noFill/>", "<a:ln w=\"12700\">"] {
        assert!(sp.contains(token), "{token}: {sp}");
    }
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
    build(Some(&BASE), &p.to_string(), None).unwrap();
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
fn shape_formatting() {
    let mut p = plan();
    p["base"] = Value::Null;
    let obj = p.pointer_mut(OBJ).unwrap();
    obj["rot"] = json!(2700000);
    obj["flipH"] = json!(true);
    obj["flipV"] = json!(false);
    obj["geometry"] = json!({"preset":"roundRect","adj":[["adj",16667]]});
    obj["line"] = json!({"w":12700,"solid":{"rgb":"112233"},"dash":"dash",
        "head":"triangle","tail":"oval"});
    obj["shadow"] = json!({"outer":shadow_body()});
    let mut inner = obj.clone();
    inner["rot"] = json!(-5400000);
    inner["shadow"] = json!({"inner":{"blur":0,"distance":0,"direction":0,
        "color":{"rgb":"FF0000"},"alpha":100000}});
    p["slides"][0]["objects"].as_array_mut().unwrap().push(inner);
    let bytes = build(None, &p.to_string(), None).unwrap();
    let pres = Presentation::from_bytes(bytes).unwrap();
    let xml = String::from_utf8(pres.package().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    for token in ["rot=\"2700000\"", "flipH=\"1\"", "name=\"adj\" fmla=\"val 16667\"",
        "prstDash val=\"dash\"", "headEnd type=\"triangle\"", "tailEnd type=\"oval\"",
        "outerShdw", "algn=\"bl\" rotWithShape=\"0\"", "blurRad=\"101600\"", "dist=\"50800\"",
        "dir=\"16200000\"", "srgbClr val=\"000000\"", "alpha val=\"75000\"",
        "innerShdw", "rot=\"-5400000\""] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    assert!(!xml.contains("flipV="), "{xml}");
}

#[test]
fn shadow_refusals() {
    reject(with_shadow(json!({"none":true})), "InvalidPlan", &format!("{OBJ}/shadow"));
    let mut scheme = shadow_body();
    scheme["color"] = json!({"scheme":"accent1"});
    reject(with_shadow(json!({"outer":scheme})), "InvalidPlan", &format!("{OBJ}/shadow/outer/color/scheme"));
    let mut hex = shadow_body();
    hex["color"] = json!({"rgb":"xyz"});
    reject(with_shadow(json!({"inner":hex})), "InvalidPlan", &format!("{OBJ}/shadow/inner/color/rgb"));
    for (field, min, max) in [("blur", 0i64, 27_273_042_316_900i64),
        ("distance", 0, 27_273_042_316_900), ("direction", 0, 21_599_999), ("alpha", 0, 100_000)] {
        for n in [min - 1, max + 1] {
            let mut body = shadow_body();
            body[field] = json!(n);
            reject(with_shadow(json!({"outer":body})), "ValueOutOfRange",
                &format!("{OBJ}/shadow/outer/{field}"));
        }
    }
    for n in [-2_147_483_649i64, 2_147_483_648] {
        change(&format!("{OBJ}/rot"), json!(n), "ValueOutOfRange");
    }
    let mut p = plan();
    p.pointer_mut(OBJ).unwrap()["geometry"]["adj"] = json!([["nope", 1]]);
    reject(p, "UnknownAdjustment", &format!("{OBJ}/geometry/adj/0"));
    let mut p = plan();
    p.pointer_mut(OBJ).unwrap()["geometry"]["adj"] = json!([["adj", 1], ["adj", 2]]);
    reject(p, "InvalidPlan", &format!("{OBJ}/geometry/adj/1"));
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
    let pres = Presentation::from_bytes(build(Some(&BASE), &p.to_string(), None).unwrap()).unwrap();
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
    let xml = slide_xml(&build(Some(&BASE), &table_plan().to_string(), None).unwrap(), "ppt/slides/slide1.xml");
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
    let xml = slide_xml(&build(Some(&BASE), &p.to_string(), None).unwrap(), "ppt/slides/slide1.xml");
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
    let xml = slide_xml(&build(Some(&BASE), &p.to_string(), None).unwrap(), "ppt/slides/slide1.xml");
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
    let xml = slide_xml(&build(Some(&BASE), &p.to_string(), None).unwrap(), "ppt/slides/slide1.xml");
    assert!(xml.contains("cx=\"16459200\""), "{xml}");
    assert_eq!(xml.matches("w=\"8229600\"").count(), 2);
}

// PptxGenJS v4.0.1 on a named layout: a 0 EMU frame over a grid of 914,400 EMU columns (#990).
#[test]
fn table_zero_frame_keeps_grid() {
    let mut t = table();
    t["rect"]["cx"] = json!(0);
    t["grid"] = json!([914400, 914400]);
    let mut p = table_plan();
    p["slides"][0]["objects"] = json!([t]);
    let xml = slide_xml(&build(Some(&BASE), &p.to_string(), None).unwrap(), "ppt/slides/slide1.xml");
    let frame = &xml[xml.find("<p:graphicFrame").unwrap()..];
    assert!(frame.contains("<a:ext cx=\"0\""), "{frame}");
    assert_eq!(frame.matches("w=\"914400\"").count(), 2);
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
    reject(two, "InvalidPlan", &format!("{TABLE}/rowHeights"));
    let mut linked = table_plan();
    linked.pointer_mut(&format!("{TABLE}/rows/0/cells/1/paragraphs/0/runs/0")).unwrap()["link"] =
        json!({"slide":9999});
    reject(linked, "LinkSlideNotFound", &format!("{TABLE}/rows/0/cells/1/paragraphs/0/runs/0/link/slide"));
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
    table_change(&format!("{cell}/borders/bottom/dash"), json!("dot"), "InvalidPlan");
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

const LINK: &str = "/slides/0/objects/0/link";
const RUN_LINK: &str = "/slides/0/objects/0/paragraphs/0/runs/0/link";

#[test]
fn links() {
    let mut first = slide(&INFO, 6, json!([]));
    let mut url_shape = shape();
    url_shape["paragraphs"] = json!([]);
    url_shape["link"] = json!({"url": "https://example.com/docs", "tooltip": "Read the docs"});
    let mut jump_shape = shape();
    jump_shape["paragraphs"] = json!([]);
    jump_shape["link"] = json!({"slide": 2});
    let mut runs = shape();
    runs["paragraphs"] = json!([{"runs": [{"text": "Docs", "link": {"url": "https://example.com/run"}},
        {"text": "Next", "link": {"slide": 2, "tooltip": "Go"}}]}]);
    first["objects"] = json!([url_shape, jump_shape, runs]);
    let mut p = empty();
    p["slides"] = json!([first, slide(&INFO, 6, json!([shape()]))]);
    let pres = Presentation::from_bytes(build(None, &p.to_string(), None).unwrap()).unwrap();
    let xml = String::from_utf8(pres.package().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert_eq!(xml.matches("<a:hlinkClick").count(), 4, "{xml}");
    assert!(xml.contains("tooltip=\"Read the docs\""), "{xml}");
    assert!(xml.contains("tooltip=\"Go\""), "{xml}");
    assert_eq!(xml.matches("ppaction://hlinksldjump").count(), 2, "{xml}");
    // Only run links keep the run color (ahyp:hlinkClr val="tx").
    assert_eq!(xml.matches("hlinkClr").count(), 2, "{xml}");
    let rels = String::from_utf8(pres.package().read_part("ppt/slides/_rels/slide1.xml.rels").unwrap()).unwrap();
    assert!(rels.contains("relationships/hyperlink\" Target=\"https://example.com/docs\" TargetMode=\"External\""), "{rels}");
    assert!(rels.contains("relationships/hyperlink\" Target=\"https://example.com/run\" TargetMode=\"External\""), "{rels}");
    assert!(rels.contains("relationships/slide\" Target=\"slide2.xml\""), "{rels}");
    let xml2 = String::from_utf8(pres.package().read_part("ppt/slides/slide2.xml").unwrap()).unwrap();
    assert!(!xml2.contains("hlinkClick"), "{xml2}");
}

#[test]
fn link_slide_out_of_range() {
    for n in [0, -1, 2, 99] {
        let mut p = plan();
        p.pointer_mut(OBJ).unwrap()["link"] = json!({"slide": n});
        reject(p, "LinkSlideNotFound", &format!("{LINK}/slide"));
        let mut p = plan();
        p.pointer_mut(RUN).unwrap()["link"] = json!({"slide": n});
        reject(p, "LinkSlideNotFound", &format!("{RUN_LINK}/slide"));
    }
}

#[test]
fn link_empty_run_out_of_range() {
    // JS keeps linked empty runs (text "" or numeric 0) in the plan so that
    // the slide target is validated here instead of being dropped silently.
    let mut p = plan();
    p.pointer_mut(RUN).unwrap()["text"] = json!("");
    p.pointer_mut(RUN).unwrap()["link"] = json!({"slide": 99});
    reject(p, "LinkSlideNotFound", &format!("{RUN_LINK}/slide"));
}

#[test]
fn link_shape() {
    for link in [json!({}), json!({"tooltip": "x"}), json!({"url": "https://example.com", "slide": 1})] {
        let mut p = plan();
        p.pointer_mut(OBJ).unwrap()["link"] = link.clone();
        reject(p, "InvalidPlan", LINK);
        let mut p = plan();
        p.pointer_mut(RUN).unwrap()["link"] = link;
        reject(p, "InvalidPlan", RUN_LINK);
    }
    for slide in [json!(1.5), json!("2")] {
        let mut p = plan();
        p.pointer_mut(OBJ).unwrap()["link"] = json!({"slide": slide});
        reject(p, "InvalidPlan", &format!("{LINK}/slide"));
    }
    let mut p = plan();
    p.pointer_mut(OBJ).unwrap()["link"] = json!({"url": "https://example.com", "target": "_blank"});
    reject(p, "InvalidPlan", &format!("{LINK}/target"));
}

#[test]
fn link_url_rejected() {
    for (url, code) in [("javascript:alert(1)", "UnsafeLinkScheme"), ("javaScript:alert(1)", "UnsafeLinkScheme"),
        ("https://exa mple.com", "InvalidLinkUrl"), ("", "InvalidLinkUrl")] {
        let mut p = plan();
        p.pointer_mut(OBJ).unwrap()["link"] = json!({"url": url});
        reject(p, code, LINK);
        let mut p = plan();
        p.pointer_mut(RUN).unwrap()["link"] = json!({"url": url});
        reject(p, code, RUN_LINK);
    }
}

#[test]
fn link_slide_on_loaded_deck() {
    let mut b = empty();
    b["slides"] = json!([slide(&INFO, 6, json!([]))]);
    let base = build(None, &b.to_string(), None).unwrap();
    let info = json!(inspect(&base).unwrap());
    let mut obj = shape();
    obj["link"] = json!({"slide": 1});
    obj["paragraphs"] = json!([{"runs": [{"text": "Self", "link": {"slide": 2}}]}]);
    let mut p = empty();
    p["base"] = json!({"sha256": info["sha256"]});
    p["slides"] = json!([slide(&info, 6, json!([obj]))]);
    let pres = Presentation::from_bytes(build(Some(&base), &p.to_string(), None).unwrap()).unwrap();
    let xml = String::from_utf8(pres.package().read_part("ppt/slides/slide2.xml").unwrap()).unwrap();
    assert_eq!(xml.matches("<a:hlinkClick").count(), 2, "{xml}");
    let rels = String::from_utf8(pres.package().read_part("ppt/slides/_rels/slide2.xml.rels").unwrap()).unwrap();
    assert!(rels.contains("Target=\"slide1.xml\""), "{rels}");
    assert!(rels.contains("Target=\"slide2.xml\""), "{rels}");
    let mut bad = p.clone();
    *bad.pointer_mut("/slides/0/objects/0/paragraphs/0/runs/0/link/slide").unwrap() = json!(3);
    let before = base.clone();
    let err = build(Some(&base), &bad.to_string(), None).expect_err("unexpected success");
    assert_eq!((err.code, err.path.as_str()),
        ("LinkSlideNotFound", "/slides/0/objects/0/paragraphs/0/runs/0/link/slide"));
    assert_eq!(base, before);
}

#[test]
fn link_on_placeholder() {
    let mut p = ph(1, json!({"type": "title"}));
    let obj = p.pointer_mut(OBJ).unwrap();
    obj["link"] = json!({"url": "https://example.com/ph"});
    obj["paragraphs"] = json!([{"runs": [{"text": "A title", "link": {"slide": 1}}]}]);
    let pres = Presentation::from_bytes(build(Some(&BASE), &p.to_string(), None).unwrap()).unwrap();
    let xml = String::from_utf8(pres.package().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert_eq!(xml.matches("<a:hlinkClick").count(), 2, "{xml}");
}

#[test]
fn placeholder_validation_precedes_application() {
    let mut p = application_failure();
    let later = ph(1, json!({"idx":999}))["slides"][0].take();
    p["slides"].as_array_mut().unwrap().push(later);
    reject(p, "PlaceholderNotFound", "/slides/1/objects/0/placeholder");
}

#[test]
fn rtl_blank() {
    let unset = build(None, &empty().to_string(), None).unwrap();
    let pres = Presentation::from_bytes(unset.clone()).unwrap();
    assert!(!pres.rtl());
    let xml = String::from_utf8(pres.package().read_part("ppt/presentation.xml").unwrap()).unwrap();
    assert!(!xml.contains("rtl=\"1\""), "{xml}");

    let mut p = empty();
    p["presentation"]["rtl"] = json!(false);
    let explicit = build(None, &p.to_string(), None).unwrap();
    assert!(!Presentation::from_bytes(explicit.clone()).unwrap().rtl());
    let xml_unset = String::from_utf8(Presentation::from_bytes(unset).unwrap()
        .package().read_part("ppt/presentation.xml").unwrap()).unwrap();
    let xml_false = String::from_utf8(Presentation::from_bytes(explicit).unwrap()
        .package().read_part("ppt/presentation.xml").unwrap()).unwrap();
    assert_eq!(xml_unset, xml_false);

    let mut p = empty();
    p["presentation"]["rtl"] = json!(true);
    let bytes = build(None, &p.to_string(), None).unwrap();
    assert!(Presentation::from_bytes(bytes.clone()).unwrap().rtl());
    let xml = String::from_utf8(Presentation::from_bytes(bytes).unwrap()
        .package().read_part("ppt/presentation.xml").unwrap()).unwrap();
    assert!(xml.contains("rtl=\"1\""), "{xml}");
}

#[test]
fn rtl_loaded() {
    let mut p = empty();
    p["base"] = json!({"sha256": INFO["sha256"]});
    p["presentation"]["rtl"] = json!(true);
    let out = build(Some(&BASE), &p.to_string(), None).unwrap();
    assert!(Presentation::from_bytes(out.clone()).unwrap().rtl());
    let old = Presentation::from_bytes(BASE.clone()).unwrap();
    let new = Presentation::from_bytes(out.clone()).unwrap();
    for name in old.package().part_names() {
        if name == "ppt/presentation.xml" {
            continue;
        }
        assert_eq!(old.package().read_part(name).unwrap(), new.package().read_part(name).unwrap(), "{name}");
    }
    assert_eq!(new.core_text_property("modified").unwrap(), old.core_text_property("modified").unwrap());

    let info = json!(inspect(&out).unwrap());
    let mut p2 = empty();
    p2["base"] = json!({"sha256": info["sha256"]});
    p2["presentation"]["rtl"] = json!(false);
    let out2 = build(Some(&out), &p2.to_string(), None).unwrap();
    assert!(!Presentation::from_bytes(out2).unwrap().rtl());

    let mut p3 = empty();
    p3["base"] = json!({"sha256": info["sha256"]});
    assert_eq!(build(Some(&out), &p3.to_string(), None).unwrap(), out);
}

fn theme_xml(bytes: &[u8]) -> String {
    let pres = Presentation::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pres.package().read_part("ppt/theme/theme1.xml").unwrap()).unwrap()
}

#[test]
fn theme_fonts_blank() {
    let base = theme_xml(&build(None, &empty().to_string(), None).unwrap());
    assert!(base.contains("<a:latin typeface=\"Calibri Light\""), "{base}");
    assert!(base.contains("<a:latin typeface=\"Calibri\""), "{base}");

    let mut p = empty();
    p["presentation"]["themeFonts"] = json!({"major":"Arial"});
    let major = theme_xml(&build(None, &p.to_string(), None).unwrap());
    assert!(major.contains("typeface=\"Arial\""), "{major}");
    assert!(!major.contains("Calibri Light"), "{major}");
    assert!(major.contains("<a:latin typeface=\"Calibri\""), "{major}");

    let mut p = empty();
    p["presentation"]["themeFonts"] = json!({"minor":"Verdana"});
    let minor = theme_xml(&build(None, &p.to_string(), None).unwrap());
    assert!(minor.contains("typeface=\"Verdana\""), "{minor}");
    assert!(minor.contains("Calibri Light"), "{minor}");
    assert!(!minor.contains("typeface=\"Calibri\""), "{minor}");

    let mut p = empty();
    p["presentation"]["themeFonts"] = json!({"major":"Arial","minor":"Verdana"});
    let both = theme_xml(&build(None, &p.to_string(), None).unwrap());
    assert!(both.contains("typeface=\"Arial\""), "{both}");
    assert!(both.contains("typeface=\"Verdana\""), "{both}");
    assert!(!both.contains("Calibri Light"), "{both}");
    assert!(!both.contains("typeface=\"Calibri\""), "{both}");

    let mut p = empty();
    p["presentation"]["themeFonts"] = json!({});
    let unchanged = theme_xml(&build(None, &p.to_string(), None).unwrap());
    assert_eq!(unchanged, base);
}

#[test]
fn theme_on_load() {
    for fonts in [json!({"major":"Arial"}), json!({"minor":"Verdana"}),
                  json!({"major":"A","minor":"B"}), json!({})] {
        let mut p = plan();
        p["presentation"]["themeFonts"] = fonts;
        reject(p, "ThemeOnLoad", "/presentation/themeFonts");
    }
}

#[test]
fn theme_typeface_prefix_refused() {
    for prefix in ["+mj-lt", "+MN-EA", "  +mj-cs"] {
        let mut p = empty();
        p["presentation"]["themeFonts"] = json!({"major": prefix});
        refuse(&p.to_string(), false, "ValueOutOfRange", "/presentation/themeFonts/major");
    }
}

fn master_xml(bytes: &[u8]) -> String {
    let pres = Presentation::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pres.package().read_part("ppt/slideMasters/slideMaster1.xml").unwrap()).unwrap()
}

#[test]
fn blank_matches_pptxgenjs_theme_and_body_sizes() {
    let bytes = build(None, &empty().to_string(), None).unwrap();
    let theme = theme_xml(&bytes);
    for slot in [
        "<a:dk1><a:sysClr val=\"windowText\" lastClr=\"000000\"/></a:dk1>",
        "<a:lt1><a:sysClr val=\"window\" lastClr=\"FFFFFF\"/></a:lt1>",
        "<a:dk2><a:srgbClr val=\"44546A\"/></a:dk2>",
        "<a:lt2><a:srgbClr val=\"E7E6E6\"/></a:lt2>",
        "<a:accent1><a:srgbClr val=\"4472C4\"/></a:accent1>",
        "<a:accent2><a:srgbClr val=\"ED7D31\"/></a:accent2>",
        "<a:accent3><a:srgbClr val=\"A5A5A5\"/></a:accent3>",
        "<a:accent4><a:srgbClr val=\"FFC000\"/></a:accent4>",
        "<a:accent5><a:srgbClr val=\"5B9BD5\"/></a:accent5>",
        "<a:accent6><a:srgbClr val=\"70AD47\"/></a:accent6>",
        "<a:hlink><a:srgbClr val=\"0563C1\"/></a:hlink>",
        "<a:folHlink><a:srgbClr val=\"954F72\"/></a:folHlink>",
    ] {
        assert!(theme.contains(slot), "{slot}: {theme}");
    }
    let master = master_xml(&bytes);
    let body = &master[master.find("<p:bodyStyle>").unwrap()..master.find("</p:bodyStyle>").unwrap()];
    let mut last = 0;
    for (level, size) in [
        (1, 3200),
        (2, 2800),
        (3, 2400),
        (4, 2000),
        (5, 2000),
        (6, 2000),
        (7, 2000),
        (8, 2000),
        (9, 2000),
    ] {
        let tag = format!("<a:lvl{level}pPr");
        assert_eq!(body.matches(&tag).count(), 1, "{tag}: {body}");
        let start = body.find(&tag).unwrap();
        assert!(last < start, "lvl{level} out of order: {body}");
        last = start;
        let next = body[start + tag.len()..].find("<a:lvl")
            .map(|i| start + tag.len() + i).unwrap_or(body.len());
        let element = &body[start..next];
        assert!(element.contains(&format!("sz=\"{size}\"")), "lvl{level}: {element}");
    }
    let title = &master[master.find("<p:titleStyle>").unwrap()..master.find("</p:titleStyle>").unwrap()];
    assert!(title.contains("sz=\"4400\""), "{title}");
    assert!(!title.contains("<a:lvl2pPr"), "{title}");
    let other = &master[master.find("<p:otherStyle>").unwrap()..master.find("</p:otherStyle>").unwrap()];
    assert!(other.contains("sz=\"1800\""), "{other}");
    assert!(!other.contains("<a:lvl2pPr"), "{other}");
}

#[test]
fn loaded_theme_and_master_are_byte_identical() {
    let base = BASE.clone();
    let before = Presentation::from_bytes(base.clone()).unwrap();
    let theme = before.package().read_part("ppt/theme/theme1.xml").unwrap();
    let master = before.package().read_part("ppt/slideMasters/slideMaster1.xml").unwrap();
    let after = Presentation::from_bytes(build(Some(base.as_slice()), &plan().to_string(), None).unwrap()).unwrap();
    assert_eq!(after.package().read_part("ppt/theme/theme1.xml").unwrap(), theme);
    assert_eq!(after.package().read_part("ppt/slideMasters/slideMaster1.xml").unwrap(), master);
    let mut p = empty();
    p["base"] = json!({"sha256": INFO["sha256"]});
    assert_eq!(build(Some(base.as_slice()), &p.to_string(), None).unwrap(), base.as_slice());

    // An unadjusted deck keeps the template values, which differ from the
    // blank-deck defaults: applying blank_defaults on load would rewrite
    // these parts, so a no-op setter cannot hide the mutation.
    let raw = Presentation::new_with(NewOptions { created: created_time(), slide_size: None })
        .unwrap()
        .to_bytes()
        .unwrap();
    let raw_theme = theme_xml(&raw);
    for (template, pptxgenjs) in [
        ("<a:dk2><a:srgbClr val=\"1F2A44\"/></a:dk2>", "44546A"),
        ("<a:lt2><a:srgbClr val=\"EDEFF2\"/></a:lt2>", "E7E6E6"),
        ("<a:accent1><a:srgbClr val=\"2F6DB5\"/></a:accent1>", "4472C4"),
        ("<a:accent2><a:srgbClr val=\"E07B39\"/></a:accent2>", "ED7D31"),
        ("<a:accent3><a:srgbClr val=\"8C8C8C\"/></a:accent3>", "A5A5A5"),
        ("<a:accent4><a:srgbClr val=\"E8B931\"/></a:accent4>", "FFC000"),
        ("<a:accent5><a:srgbClr val=\"4A90C9\"/></a:accent5>", "5B9BD5"),
        ("<a:accent6><a:srgbClr val=\"5BA35B\"/></a:accent6>", "70AD47"),
        ("<a:hlink><a:srgbClr val=\"1F5FBF\"/></a:hlink>", "0563C1"),
        ("<a:folHlink><a:srgbClr val=\"7A4FA0\"/></a:folHlink>", "954F72"),
    ] {
        assert!(raw_theme.contains(template), "{template}: {raw_theme}");
        assert!(!raw_theme.contains(pptxgenjs), "{pptxgenjs}: {raw_theme}");
    }
    let raw_master = master_xml(&raw);
    let raw_body = &raw_master[raw_master.find("<p:bodyStyle>").unwrap()..raw_master.find("</p:bodyStyle>").unwrap()];
    assert!(raw_body.contains("sz=\"2800\""), "{raw_body}");
    assert!(!raw_body.contains("sz=\"3200\""), "{raw_body}");
    assert!(!raw_body.contains("<a:lvl2pPr"), "{raw_body}");
    let raw_info = json!(inspect(&raw).unwrap());
    assert_eq!(raw_info["masters"][0]["layouts"][6]["name"], "Blank");
    let mut p = empty();
    p["base"] = json!({"sha256": raw_info["sha256"]});
    p["slides"] = json!([slide(&raw_info, 6, json!([shape()]))]);
    let before = Presentation::from_bytes(raw.clone()).unwrap();
    let theme = before.package().read_part("ppt/theme/theme1.xml").unwrap();
    let master = before.package().read_part("ppt/slideMasters/slideMaster1.xml").unwrap();
    let out = build(Some(raw.as_slice()), &p.to_string(), None).unwrap();
    let after = Presentation::from_bytes(out).unwrap();
    assert_eq!(after.slide_count(), 1);
    assert_eq!(after.package().read_part("ppt/theme/theme1.xml").unwrap(), theme);
    assert_eq!(after.package().read_part("ppt/slideMasters/slideMaster1.xml").unwrap(), master);
    let mut q = empty();
    q["base"] = json!({"sha256": raw_info["sha256"]});
    assert_eq!(build(Some(raw.as_slice()), &q.to_string(), None).unwrap(), raw.as_slice());
}

fn zip_methods(bytes: &[u8]) -> Vec<(String, zip::CompressionMethod)> {
    let mut ar = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..ar.len()).map(|i| {
        let f = ar.by_index_raw(i).unwrap();
        (f.name().unwrap().into_owned(), f.compression())
    }).collect()
}

#[test]
fn compression_blank() {
    let mut p = plan();
    p["base"] = Value::Null;
    for (compressed, want) in [(Some(true), zip::CompressionMethod::Deflated),
                               (Some(false), zip::CompressionMethod::Stored)] {
        let out = build(None, &p.to_string(), compressed).unwrap();
        let methods = zip_methods(&out);
        assert!(!methods.is_empty());
        for (name, method) in &methods {
            if name.ends_with('/') {
                continue;
            }
            assert_eq!(*method, want, "{name} (compressed={compressed:?})");
        }
        assert_eq!(Presentation::from_bytes(out).unwrap().slide_count(), 1);
    }
    let out = build(None, &p.to_string(), None).unwrap();
    for (name, method) in zip_methods(&out) {
        if name.ends_with('/') {
            continue;
        }
        assert_eq!(method, zip::CompressionMethod::Deflated, "{name} (compressed=None)");
    }
}

#[test]
fn compression_loaded() {
    for compressed in [true, false] {
        let out = build(Some(&BASE), &plan().to_string(), Some(compressed)).unwrap();
        let want = if compressed { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
        let before = zip_methods(&BASE);
        let after = zip_methods(&out);
        let rewritten = ["ppt/presentation.xml", "ppt/_rels/presentation.xml.rels",
                         "[Content_Types].xml", "docProps/app.xml", "ppt/slides/slide1.xml"];
        for (name, method) in &after {
            if name.ends_with('/') {
                continue;
            }
            match before.iter().find(|(n, _)| n == name) {
                None => assert_eq!(*method, want, "{name} new (compressed={compressed})"),
                Some(_) if rewritten.contains(&name.as_str()) =>
                    assert_eq!(*method, want, "{name} rewritten (compressed={compressed})"),
                Some((_, orig)) => assert_eq!(*method, *orig, "{name} untouched (compressed={compressed})"),
            }
        }
        let theme = after.iter().find(|(n, _)| n == "ppt/theme/theme1.xml").unwrap();
        assert_eq!(theme.1, zip::CompressionMethod::Deflated);
    }
    let out = build(Some(&BASE), &plan().to_string(), None).unwrap();
    let after = zip_methods(&out);
    let slide = after.iter().find(|(n, _)| n == "ppt/slides/slide1.xml").unwrap();
    assert_eq!(slide.1, zip::CompressionMethod::Deflated);
}

#[test]
fn defined_layout_and_refusals() {
    let mut p = ph(6, json!({"name":"topic"}));
    p["layouts"] = json!([{"name":"Custom","objects":[shape()],"placeholders":[{
        "name":"topic","kind":"body","rect":{"x":0,"y":0,"cx":100,"cy":200},"prompt":"Prompt"
    }]}]);
    p["slides"][0]["layout"] = json!({"defined":0});
    let bytes = build(Some(&BASE), &p.to_string(), None).unwrap();
    let info = json!(inspect(&bytes).unwrap());
    assert_eq!(info["masters"][0]["layouts"][11]["placeholders"][0]["name"], "topic");
    for (path, v) in [
        ("/layouts/0/name", json!("Blank")),
        ("/layouts/0/name", json!("")),
        ("/layouts/0/placeholders/0/kind", json!("unknown")),
        ("/layouts/0/placeholders/0/name", json!("")),
        ("/slides/0/layout/defined", json!(1)),
    ] {
        let mut bad = p.clone();
        *bad.pointer_mut(path).unwrap() = v;
        reject(bad, "InvalidPlan", path);
    }
    let mut bad = p.clone();
    bad["slides"][0]["objects"][0]["placeholder"]["type"] = json!("body");
    reject(bad, "InvalidPlan", "/slides/0/objects/0/placeholder/name");
    let mut bad = p.clone();
    bad["slides"][0]["objects"][0]["placeholder"]["name"] = json!("missing");
    reject(bad, "PlaceholderNotFound", "/slides/0/objects/0/placeholder/name");
    let mut bad = p.clone();
    bad["layouts"].as_array_mut().unwrap().push(p["layouts"][0].clone());
    reject(bad, "InvalidPlan", "/layouts/1/name");
    let mut bad = p.clone();
    bad["layouts"][0]["background"] = json!({"image":{"media":0}});
    reject(bad, "InvalidPlan", "/layouts/0/background/image/media");
    let mut bad = p.clone();
    bad["layouts"][0]["objects"] = p["slides"][0]["objects"].clone();
    bad["layouts"][0]["objects"][0]["placeholder"] = json!({"type":"body"});
    reject(bad, "InvalidPlan", "/layouts/0/objects/0/placeholder");
    let mut bad = p.clone();
    bad["layouts"][0]["placeholders"].as_array_mut().unwrap().push(p["layouts"][0]["placeholders"][0].clone());
    reject(bad, "InvalidPlan", "/layouts/0/placeholders/1/name");
    p["slides"] = json!([]);
    let bytes = build(Some(&BASE), &p.to_string(), None).unwrap();
    assert_eq!(inspect(&bytes).unwrap().masters[0].layouts.len(), 12);
}

// PptxGenJS writes a defineSlideMaster slide's objects in call order (src/gen-xml.ts:106); add_slide
// clones the layout's placeholders first, so a filled one moves to the front when applied. A loaded
// layout's placeholders keep the clone order.
#[test]
fn defined_layout_placeholders_in_call_order() {
    let mut p = ph(6, json!({"name":"foot"}));
    p["layouts"] = json!([{"name":"Custom","objects":[],"placeholders":[
        {"name":"topic","kind":"title","rect":{"x":0,"y":0,"cx":100,"cy":200}},
        {"name":"foot","kind":"body","rect":{"x":0,"y":300,"cx":100,"cy":200}}]}]);
    p["slides"][0]["layout"] = json!({"defined":0});
    let filled = p["slides"][0]["objects"][0].take();
    p["slides"][0]["objects"] = json!([shape(), filled]);
    let xml = slide_xml(&build(Some(&BASE), &p.to_string(), None).unwrap(), "ppt/slides/slide1.xml");
    let at = |token: &str| xml.find(token).unwrap_or_else(|| panic!("{token}: {xml}"));
    assert!(at("type=\"title\"") < at(">Hello<") && at(">Hello<") < at(">A title<"), "{xml}");

    let mut p = ph(1, json!({"type":"title"}));
    let filled = p["slides"][0]["objects"][0].take();
    p["slides"][0]["objects"] = json!([shape(), filled]);
    let xml = slide_xml(&build(Some(&BASE), &p.to_string(), None).unwrap(), "ppt/slides/slide1.xml");
    assert!(xml.find(">A title<").unwrap() < xml.find(">Hello<").unwrap(), "{xml}");
}

// PptxGenJS placeholder style options: the prompt is written with the given
// paragraph and run format (src/gen-xml.ts:1174 also puts it in lstStyle; ours does not).
#[test]
fn defined_layout_formatted_prompt() {
    let mut p = ph(6, json!({"name":"topic"}));
    p["layouts"] = json!([{"name":"Custom","objects":[],"placeholders":[{
        "name":"topic","kind":"body","rect":{"x":0,"y":0,"cx":100,"cy":200},"prompt":"Prompt",
        "paragraphs":[{"align":"ctr","runs":[{"text":"Prompt","sz":2800,"color":{"rgb":"404040"},"font":"Arial"}]}]
    }]}]);
    p["slides"][0]["layout"] = json!({"defined":0});
    let xml = slide_xml(&build(Some(&BASE), &p.to_string(), None).unwrap(), "ppt/slideLayouts/slideLayout12.xml");
    for token in ["hasCustomPrompt=\"1\"", "algn=\"ctr\"", "sz=\"2800\"", "404040", "typeface=\"Arial\"", ">Prompt<"] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    assert_eq!(xml.matches(">Prompt<").count(), 1, "{xml}");
    let mut bad = p.clone();
    bad["layouts"][0]["placeholders"][0]["paragraphs"][0]["runs"][0]["link"] = json!({"url":"https://example.com/"});
    reject(bad, "InvalidPlan", "/layouts/0/placeholders/0/paragraphs/0/runs/0/link");
    let mut bad = p.clone();
    bad["layouts"][0]["placeholders"][0]["paragraphs"][0]["runs"][0]["sz"] = json!(50);
    reject(bad, "ValueOutOfRange", "/layouts/0/placeholders/0/paragraphs/0/runs/0/sz");
    // Checked by validate_paragraphs only (PR #988 round 1 m2).
    let mut bad = p.clone();
    bad["layouts"][0]["placeholders"][0]["paragraphs"][0]["runs"][0]["text"] = json!("a\nb");
    reject(bad, "InvalidPlan", "/layouts/0/placeholders/0/paragraphs/0/runs/0/text");
}

#[test]
fn table_spans_and_styles() {
    let mut p = table_plan();
    let mut many = p.clone();
    let row = many.pointer(&format!("{TABLE}/rows/0")).unwrap().clone();
    many.pointer_mut(TABLE).unwrap()["rows"] = json!(vec![row; 1001]);
    reject(many, "InvalidPlan", &format!("{TABLE}/rows"));
    let t = p.pointer_mut(TABLE).unwrap();
    t["rowHeights"] = json!([0, 100]);
    t["rows"] = json!([t["rows"][0], t["rows"][0]]);
    t["rows"][0]["cells"][1]["rowspan"] = json!(2);
    let cell = &mut t["rows"][1]["cells"][0];
    cell["anchor"] = json!("ctr");
    cell["fill"] = json!({"rgb":"ABCDEF","alpha":75000});
    cell["paragraphs"][0]["runs"][0]["link"] = json!({"slide":1});
    let second = format!("{TABLE}/rows/1/cells");
    reject(p.clone(), "InvalidPlan", &format!("{second}/1/colspan"));
    p.pointer_mut(&second).unwrap().as_array_mut().unwrap().pop();
    let xml = slide_xml(&build(Some(&BASE), &p.to_string(), None).unwrap(), "ppt/slides/slide1.xml");
    for attr in [r#"rowSpan="2""#, r#"anchor="ctr""#, "ABCDEF", r#"alpha val="75000""#, "hlinkClick"] {
        assert!(xml.contains(attr), "{attr} in {xml}");
    }
    p.pointer_mut(&second).unwrap()[0]["colspan"] = json!(2);
    reject(p.clone(), "InvalidPlan", &format!("{second}/0/colspan"));
    *p.pointer_mut(&second).unwrap() = json!([]);
    reject(p, "InvalidPlan", &second);
    let cell = format!("{TABLE}/rows/0/cells/0");
    table_change(&format!("{cell}/colspan"), json!(0), "ValueOutOfRange");
    table_change(&format!("{cell}/rowspan"), json!(2), "InvalidPlan");
    let mut bad = table_plan();
    bad.pointer_mut(&cell).unwrap()["fill"] = json!({"rgb":"FFFFFF","alpha":100001});
    reject(bad, "ValueOutOfRange", &format!("{cell}/fill/alpha"));
    table_change(&format!("{cell}/anchor"), json!("middle"), "InvalidPlan");
}

#[test]
fn table_physical_cell_limit() {
    let mut p = table_plan();
    let t = p.pointer_mut(TABLE).unwrap();
    let mut cell = t["rows"][0]["cells"][0].clone();
    cell["colspan"] = json!(101);
    cell["rowspan"] = json!(100);
    t["grid"] = json!(vec![10000; 101]);
    t["rowHeights"] = json!(vec![0; 100]);
    t["rows"] = json!(vec![json!({"cells":[]}); 100]);
    t["rows"][0]["cells"] = json!([cell]);
    // The budget must fire before even checking row heights.
    let mut short = p.clone();
    short.pointer_mut(TABLE).unwrap()["rowHeights"] = json!([]);
    reject(short, "InvalidPlan", &format!("{TABLE}/rows"));
    reject(p, "InvalidPlan", &format!("{TABLE}/rows"));
}
