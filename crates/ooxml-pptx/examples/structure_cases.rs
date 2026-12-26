//! Writes the Phase 2 structure-oracle cases (ADR-0012 §10): every
//! operation on fixture decks, saved to `<dir>/NNN.pptx`, with
//! `<dir>/cases.json` describing input, operation and the parts the
//! operation may change. `tests/oracle/structure.py` checks them with
//! python-pptx and its own model. Refused operations are skipped (the
//! refusals are covered in `tests/structure.rs`).

use std::path::Path;

use ooxml_core::Package;
use ooxml_pptx::{Presentation, Rect};
use serde_json::{Value, json};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");

const CHANGED: &[&str] = &[
    "ppt/presentation.xml",
    "ppt/_rels/presentation.xml.rels",
    "[Content_Types].xml",
    "docProps/app.xml",
    "ppt/viewProps.xml",
    "ppt/_rels/viewProps.xml.rels",
];

fn write_hidden_slide_input(dir: &Path) {
    let mut package = Package::open(format!("{FIX}/poi/sample.pptx")).unwrap();
    let slide_name = "ppt/slides/slide1.xml";
    let slide = String::from_utf8(package.read_part(slide_name).unwrap()).unwrap();
    assert!(slide.contains("<p:sld "));
    let slide = slide.replacen("<p:sld ", "<p:sld show='&#x9;false ' ", 1);
    package.set_part(slide_name, slide.into_bytes()).unwrap();

    let app_name = "docProps/app.xml";
    let app = String::from_utf8(package.read_part(app_name).unwrap()).unwrap();
    assert!(app.contains("<HiddenSlides>0</HiddenSlides>"));
    let app = app.replacen("<HiddenSlides>0</HiddenSlides>", "<HiddenSlides>1</HiddenSlides>", 1);
    package.set_part(app_name, app.into_bytes()).unwrap();
    package.save(dir.join("hidden-whitespace.pptx")).unwrap();
}

fn main() {
    let dir = std::env::args().nth(1).expect("usage: structure_cases <out-dir>");
    std::fs::create_dir_all(&dir).unwrap();
    let mut files: Vec<String> = Vec::new();
    for d in ["libreoffice", "open-xml-sdk", "poi", "project", "python-pptx"] {
        for e in std::fs::read_dir(format!("{FIX}/{d}")).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "pptx") {
                files.push(format!("{d}/{}", p.file_name().unwrap().to_str().unwrap()));
            }
        }
    }
    files.sort();
    // the built-in template (ADR-0012 §8), as an input of its own
    let new_deck = Presentation::new_with(ooxml_pptx::NewOptions { created: std::time::UNIX_EPOCH, ..ooxml_pptx::NewOptions::default() }).unwrap().to_bytes().unwrap();
    std::fs::write(Path::new(&dir).join("new.pptx"), &new_deck).unwrap();
    files.insert(0, "@new.pptx".into());
    write_hidden_slide_input(Path::new(&dir));
    files.push("@hidden-whitespace.pptx".into());
    let mut cases: Vec<Value> = Vec::new();
    for f in &files {
        let src = match f.strip_prefix('@') {
            Some(n) => std::fs::read(Path::new(&dir).join(n)).unwrap(),
            None => std::fs::read(format!("{FIX}/{f}")).unwrap(),
        };
        let mut p0 = Presentation::from_bytes(src.clone()).unwrap();
        let n = p0.slide_count();
        let layouts = p0.layouts().unwrap();
        let mut ops: Vec<(&str, Value)> = Vec::new();
        let layout_count = match f.as_str() {
            "@new.pptx" => 11,
            "@hidden-whitespace.pptx" => 0,
            _ => 3,
        };
        for (k, l) in layouts.iter().enumerate().take(layout_count) {
            let at = if k == 0 { Value::Null } else { json!(k.min(n)) };
            ops.push(("add", json!({"layout_part": l.part, "layout": l.name, "at": at})));
        }
        let hidden_case = f == "@hidden-whitespace.pptx";
        for i in 0..if hidden_case { 1 } else { n } {
            ops.push(("delete", json!({"index": i})));
            ops.push(("duplicate", json!({"index": i, "at": null})));
        }
        if n > 1 && !hidden_case {
            ops.push(("move", json!({"from": 0, "to": n - 1})));
            ops.push(("move", json!({"from": n - 1, "to": 0})));
        }
        for (op, args) in ops {
            let mut p = Presentation::from_bytes(src.clone()).unwrap();
            let r = match op {
                "add" => {
                    let l = p.layouts().unwrap().into_iter().find(|l| l.part == args["layout_part"].as_str().unwrap()).unwrap();
                    p.add_slide(&l, args["at"].as_u64().map(|v| v as usize)).map(|_| ())
                }
                "delete" => p.delete_slide(args["index"].as_u64().unwrap() as usize),
                "duplicate" => p.duplicate_slide(args["index"].as_u64().unwrap() as usize, None).map(|_| ()),
                _ => p.move_slide(args["from"].as_u64().unwrap() as usize, args["to"].as_u64().unwrap() as usize),
            };
            if let Err(error) = r {
                assert!(!hidden_case, "{op} must succeed on the hidden-slide oracle input: {error}");
                continue;
            }
            let out = format!("{:03}.pptx", cases.len());
            p.save(Path::new(&dir).join(&out)).unwrap();
            cases.push(json!({
                "input": f, "output": out, "op": op, "args": args,
                "changed": CHANGED, "exact_app_counts": hidden_case,
            }));
        }
    }
    let input = "poi/sample.pptx";
    let mut deck = Presentation::open(format!("{FIX}/{input}")).unwrap();
    let output = format!("{:03}.pptx", cases.len());
    let mut slide = deck.slide_mut(0).unwrap();
    let part = slide.info().part_name.clone();
    let rect = Rect { x: 914_400, y: 457_200, cx: 2_743_200, cy: 914_400 };
    let text = "New box: <first> & second\nSecond paragraph";
    slide.add_text_box(rect, text).unwrap();
    deck.save(Path::new(&dir).join(&output)).unwrap();
    cases.push(json!({
        "input": input, "output": output, "op": "add_text_box",
        "args": {"index": 0, "rect": [rect.x, rect.y, rect.cx, rect.cy], "text": text},
        "changed": [part],
    }));
    std::fs::write(Path::new(&dir).join("cases.json"), serde_json::to_string_pretty(&cases).unwrap()).unwrap();
    println!("{} cases", cases.len());
}
