//! `inspect` and `build` (ADR-0038 §1): a private `Document`, the plan applied through
//! ooxml-docx's public API, the package out. Nothing outlives the call.
use std::sync::Arc;

use crate::plan::{self, Plan, Result, error};
use ooxml_core::{QName, RawNode};
use ooxml_docx::{self as docx, Document, HeaderFooterType, ParaRef, RunPosition, StoryKind, StyleKind};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// ADR-0038 §3: upstream's output for an empty document, normalized.
static BLANK: &[u8] = include_bytes!("../blank/blank.docx");

const NUMBERING_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering";
const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const fn w(local: &'static str) -> QName {
    QName::new(NS_W, local)
}

fn at<T>(result: docx::Result<T>, path: &str) -> Result<T> {
    result.map_err(|e| error(e.kind(), path, e.to_string()))
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocInfo {
    pub sha256: String,
    pub styles: Vec<StyleEntry>,
    pub num_ids: Vec<i64>,
    /// The last section; `None` when the body's sections cannot be addressed.
    pub section: Option<SectionInfo>,
    pub bookmarks: Vec<String>,
    pub footnote_count: usize,
    pub write_gate: WriteGate,
}

#[derive(Debug, Serialize)]
pub struct StyleEntry {
    pub id: String,
    pub r#type: &'static str,
    pub name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SectionInfo {
    pub page: Option<PageInfo>,
    pub headers: Vec<&'static str>,
    pub footers: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct PageInfo {
    pub w: Option<i64>,
    pub h: Option<i64>,
    pub orient: Option<String>,
    pub margin: Vec<(String, i64)>,
}

#[derive(Debug, Serialize)]
pub struct WriteGate {
    pub ok: bool,
    /// `Error::kind()` of every document-level gate that refuses writes.
    pub errors: Vec<GateError>,
}

#[derive(Debug, Serialize)]
pub struct GateError {
    pub code: &'static str,
    pub message: String,
}

fn walk<'a>(node: &'a RawNode, f: &mut impl FnMut(&'a RawNode)) {
    f(node);
    for child in node.elements() {
        walk(child, f);
    }
}

fn number(node: &RawNode, name: &'static str) -> Option<i64> {
    node.attr(w(name))?.parse().ok()
}

fn page(section: &RawNode) -> Option<PageInfo> {
    let size = section.elements().find(|e| e.is(w("pgSz")));
    let margin = section.elements().find(|e| e.is(w("pgMar")));
    if size.is_none() && margin.is_none() {
        return None;
    }
    Some(PageInfo {
        w: size.and_then(|s| number(s, "w")),
        h: size.and_then(|s| number(s, "h")),
        orient: size.and_then(|s| s.attr(w("orient"))).map(str::to_owned),
        margin: ["top", "right", "bottom", "left", "header", "footer", "gutter"]
            .into_iter()
            .filter_map(|k| Some((k.to_owned(), number(margin?, k)?)))
            .collect(),
    })
}

fn kinds(doc: &Document, story: StoryKind, last: usize) -> Vec<&'static str> {
    let mut found = [false; 3];
    for s in doc.stories().filter(|s| s.id().kind() == story) {
        for u in s.sections().iter().filter(|u| u.section == last) {
            found[match u.kind {
                HeaderFooterType::Default => 0,
                HeaderFooterType::First => 1,
                _ => 2,
            }] = true;
        }
    }
    ["default", "first", "even"].into_iter().zip(found).filter_map(|(k, f)| f.then_some(k)).collect()
}

fn facts(doc: &Document, sha256: String) -> DocInfo {
    let styles = doc
        .styles()
        .map(|s| StyleEntry {
            id: s.id.into(),
            r#type: match s.kind {
                StyleKind::Paragraph => "paragraph",
                StyleKind::Character => "character",
                StyleKind::Table => "table",
                StyleKind::Numbering => "numbering",
                _ => "other",
            },
            name: s.name.map(str::to_owned),
        })
        .collect();
    let mut num_ids = vec![];
    // The part the main document's numbering relationship names, as ooxml-docx resolves it.
    let pkg = doc.package();
    let numbering = pkg.relationships(doc.main_part_name()).ok().and_then(|rels| {
        let rel = rels.by_type(NUMBERING_REL).next()?;
        pkg.part_name(&rels.resolve(rel)?).map(str::to_owned)
    });
    if let Some(name) = numbering
        && let Ok(xml) = pkg.parse_part(&name)
    {
        walk(xml.root(), &mut |n| {
            if n.is(w("num")) && let Some(id) = number(n, "numId") {
                num_ids.push(id);
            }
        });
    }
    let (mut bookmarks, mut footnote_count) = (vec![], 0);
    for story in doc.stories() {
        let notes = story.id().kind() == StoryKind::Footnotes;
        walk(story.raw(), &mut |n| {
            footnote_count += usize::from(notes && n.is(w("footnote")) && n.attr(w("type")).is_none_or(|t| t == "normal"));
            if n.is(w("bookmarkStart")) && let Some(name) = n.attr(w("name")) {
                bookmarks.push(name.to_owned());
            }
        });
    }
    let section = doc.section_count().checked_sub(1).and_then(|last| {
        Some(SectionInfo {
            page: page(doc.section(last)?.raw()),
            headers: kinds(doc, StoryKind::Header, last),
            footers: kinds(doc, StoryKind::Footer, last),
        })
    });
    let errors: Vec<_> = doc.write_gates().iter().map(|e| GateError { code: e.kind(), message: e.to_string() }).collect();
    DocInfo {
        sha256, styles, num_ids, section, bookmarks, footnote_count,
        write_gate: WriteGate { ok: errors.is_empty(), errors },
    }
}

/// Read the facts against which a version 1 plan is resolved.
pub fn inspect(bytes: &[u8]) -> Result<DocInfo> {
    let doc = at(Document::from_bytes(Arc::<[u8]>::from(bytes)), "/base")?;
    Ok(facts(&doc, digest(bytes)))
}

/// Everything that can be refused without opening the document.
struct Prepared {
    format: docx::SectionFormat,
    paragraphs: Vec<(String, Option<String>, docx::NewParagraph)>,
}

fn prepare(plan: &Plan) -> Result<Prepared> {
    if !plan::valid_timestamp(&plan.created) {
        return Err(error("InvalidPlan", "/created", "expected YYYY-MM-DDTHH:MM:SSZ"));
    }
    let section = match plan.sections.as_slice() {
        [one] => one,
        [] => return Err(error("InvalidPlan", "/sections", "expected one section")),
        _ => return Err(error("UnsupportedInUnit", "/sections/1", "one section only in this unit")),
    };
    let format = section.format("/sections/0")?;
    let mut paragraphs = Vec::with_capacity(section.blocks.len());
    for (i, block) in section.blocks.iter().enumerate() {
        let plan::Block::Paragraph(p) = block;
        let path = format!("/sections/0/blocks/{i}");
        let mut new = p.new_paragraph(&path)?;
        // The style goes through set_paragraph_style so a bad id names `/style`.
        let style = new.style.take();
        paragraphs.push((path, style, new));
    }
    Ok(Prepared { format, paragraphs })
}

/// Apply a version 1 plan to `base` (or the blank base) and return the package.
pub fn build(base: Option<&[u8]>, plan_text: &str) -> Result<Vec<u8>> {
    let plan = plan::parse(plan_text)?;
    match (base, &plan.base) {
        (None, None) => {}
        (Some(bytes), Some(b)) if digest(bytes) == b.sha256 => {}
        _ => return Err(error("BaseMismatch", "/base", "the plan was made for a different base")),
    }
    let prepared = prepare(&plan)?;
    let mut doc = at(Document::from_bytes(Arc::<[u8]>::from(base.unwrap_or(BLANK))), "/base")?;
    // shortcut: section settings reach only a one-section base (format_section(0) would rewrite
    // the first of several); lift when the unit that adds sections lands.
    let section = &plan.sections[0];
    if doc.section_count() > 1 && (section.page.is_some() || section.kind.is_some() || section.title_page.is_some()) {
        return Err(error("UnsupportedInUnit", "/sections/0", "section settings on a base with several sections"));
    }

    let assigned = plan.props.assigned();
    for (key, value) in &assigned {
        at(doc.set_core_text_property(key, value), &format!("/props/{}", key))?;
    }
    // ADR-0038 §4 and criterion 11: a blank document gets `created` for both dates,
    // a loaded one only `modified`, and only when a property was assigned.
    if base.is_none() {
        at(doc.set_core_text_property("created", &plan.created), "/created")?;
    }
    if base.is_none() || !assigned.is_empty() {
        at(doc.set_core_text_property("modified", &plan.created), "/created")?;
    }
    at(doc.format_section(0, &prepared.format), "/sections/0")?;
    for (path, style, paragraph) in &prepared.paragraphs {
        let index = at(doc.append_paragraph(""), path)?;
        let p: ParaRef = doc.paragraph(index).expect("just appended").para_ref();
        if style.is_some() {
            at(doc.set_paragraph_style(p, style.as_deref()), &format!("{path}/style"))?;
        }
        at(doc.format_paragraph(p, &paragraph.format), &format!("{path}/pPr"))?;
        if !paragraph.runs.is_empty() {
            at(doc.insert_runs(RunPosition::EndOf(p), &paragraph.runs), &format!("{path}/inlines"))?;
        }
    }
    at(doc.to_bytes(), "")
}

