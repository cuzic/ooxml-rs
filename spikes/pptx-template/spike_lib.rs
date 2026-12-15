//! Throwaway spike for ADR-0028: analyze + render on the existing public API.
use ooxml_pptx::{FindOptions, Presentation, ReplaceOptions, Scope};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct Marker { pub name: String, pub repeat: bool }

/// `{{name}}` / `{{#name}}` in one paragraph's text.
pub fn markers(text: &str) -> Vec<Marker> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(s) = rest.find("{{") {
        let after = &rest[s + 2..];
        let Some(e) = after.find("}}") else { break };
        let inner = &after[..e];
        let (repeat, name) = match inner.strip_prefix('#') { Some(n) => (true, n), None => (false, inner) };
        if !name.is_empty() && !name.contains(['{', '}', '#', ' ']) {
            out.push(Marker { name: name.to_owned(), repeat });
        }
        rest = &after[e + 2..];
    }
    out
}

fn directives(notes: &str) -> (Option<String>, Vec<(String, String)>) {
    let mut layout = None;
    let mut desc = Vec::new();
    for line in notes.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim(), v.trim());
            if k == "layout" { layout = Some(v.to_owned()) } else if !k.is_empty() && !k.contains(' ') { desc.push((k.to_owned(), v.to_owned())) }
        }
    }
    (layout, desc)
}

pub fn analyze(bytes: Vec<u8>) -> Result<Value, String> {
    let mut pres = Presentation::from_bytes(bytes).map_err(|e| e.to_string())?;
    let layouts = pres.layouts().map_err(|e| e.to_string())?;
    let n = pres.slide_count();
    let mut slides = Vec::new();
    for i in 0..n {
        let notes = pres.notes(i).map_err(|e| e.to_string())?.map(|nr| nr.text()).unwrap_or_default();
        let layout_part = { let d = pres.deck().map_err(|e| e.to_string())?; d.slide(i).map_err(|e| e.to_string())?.layout().map_err(|e| e.to_string())?.part_name().to_owned() };
        let layout_name = layouts.iter().find(|l| l.part == layout_part).and_then(|l| l.name.clone());
        let slide = pres.slide(i).map_err(|e| e.to_string())?;
        let mut fields = Vec::new();
        for sh in slide.shapes() {
            let ph = sh.placeholder().map(|p| json!({"type": format!("{:?}", p.kind()), "idx": p.idx().ok()}));
            if let Some(tb) = sh.text_body() {
                for (k, p) in tb.paragraphs().iter().enumerate() {
                    for m in markers(&p.text()) {
                        fields.push(json!({"name": m.name, "repeat": m.repeat, "shape": sh.name(), "paragraph": k, "placeholder": ph}));
                    }
                }
            }
        }
        let (layout, desc) = directives(&notes);
        slides.push(json!({"index": i, "layout": layout.unwrap_or(format!("slide{}", i + 1)), "slideLayout": layout_name, "fields": fields, "descriptions": desc}));
    }
    Ok(json!({ "slides": slides }))
}

pub fn render(bytes: Vec<u8>, data: &Value) -> Result<Vec<u8>, String> {
    let info = analyze(bytes.clone())?;
    let mut pres = Presentation::from_bytes(bytes).map_err(|e| e.to_string())?;
    let n = pres.slide_count();
    let tpls = info["slides"].as_array().unwrap();
    let out = data["slides"].as_array().ok_or("slides")?;
    for (k, s) in out.iter().enumerate() {
        let layout = s["layout"].as_str().ok_or("layout")?;
        let t = tpls.iter().find(|t| t["layout"] == layout).ok_or_else(|| format!("unknown layout {layout}"))?;
        let ti = t["index"].as_u64().unwrap() as usize;
        let at = n + k;
        pres.duplicate_slide(ti, Some(at)).map_err(|e| e.to_string())?;
        for f in t["fields"].as_array().unwrap() {
            let name = f["name"].as_str().unwrap();
            if f["repeat"].as_bool().unwrap() {
                let pat = format!("{{{{#{name}}}}}");
                let items: Vec<String> = s[name].as_array().map(|a| a.iter().map(|v| v.as_str().unwrap_or_default().to_owned()).collect()).unwrap_or_default();
                let hits = pres.find(&pat, &FindOptions::default().scope(Scope::Slide(at))).map_err(|e| e.to_string())?;
                let Some(h) = hits.first().cloned() else { continue };
                pres.replace_all(&pat, items.first().map_or("", String::as_str), &ReplaceOptions::default().find(FindOptions::default().scope(Scope::Slide(at)))).map_err(|e| e.to_string())?;
                // spike: the real design clones the paragraph (pPr + marker rPr); here append plain paragraphs
                let mut sm = pres.slide_mut(at).map_err(|e| e.to_string())?;
                let mut shp = sm.shape_mut(&h.location.shape).map_err(|e| e.to_string())?;
                let mut tb = shp.text_body_mut().map_err(|e| e.to_string())?;
                for it in items.iter().skip(1) { tb.add_paragraph(it).map_err(|e| e.to_string())?; }
            } else {
                let v = s[name].as_str().unwrap_or_default();
                pres.replace_all(&format!("{{{{{name}}}}}"), v, &ReplaceOptions::default().find(FindOptions::default().scope(Scope::Slide(at)))).map_err(|e| e.to_string())?;
            }
        }
        // drop directive lines from the copy's notes
        if pres.notes(at).map_err(|e| e.to_string())?.is_some() {
            let mut nm = pres.notes_mut(at).map_err(|e| e.to_string())?;
            let mut b = nm.body_mut().map_err(|e| e.to_string())?;
            b.set_text("").map_err(|e| e.to_string())?;
        }
    }
    for _ in 0..n { pres.delete_slide(0).map_err(|e| e.to_string())?; }
    pres.to_bytes().map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    pub fn analyze(bytes: Vec<u8>) -> Result<String, JsError> { super::analyze(bytes).map(|v| v.to_string()).map_err(|e| JsError::new(&e)) }
    #[wasm_bindgen]
    pub fn render(bytes: Vec<u8>, data: &str) -> Result<Vec<u8>, JsError> {
        let v: serde_json::Value = serde_json::from_str(data).map_err(|e| JsError::new(&e.to_string()))?;
        super::render(bytes, &v).map_err(|e| JsError::new(&e))
    }
}
