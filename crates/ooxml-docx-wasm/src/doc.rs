//! `inspect` and `build` (ADR-0038 §1): a private `Document`, the plan applied through
//! ooxml-docx's public API, the package out. Nothing outlives the call.
use std::{collections::BTreeSet, sync::Arc};

use crate::plan::{self, Plan, Result, error};
use ooxml_docx::{self as docx, Container, Document, HeaderFooterType, ParaRef, RunPosition, StoryKind, StyleKind};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// ADR-0038 §3: upstream's output for an empty document, normalized.
static BLANK: &[u8] = include_bytes!("../blank/blank.docx");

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
    pub orient: Option<&'static str>,
    /// The object shape of the plan's `margin`; `None` unless all seven are present.
    pub margin: Option<MarginInfo>,
}

#[derive(Debug, Serialize)]
pub struct MarginInfo {
    pub top: i64,
    pub right: i64,
    pub bottom: i64,
    pub left: i64,
    pub header: i64,
    pub footer: i64,
    pub gutter: i64,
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
    let num_ids = doc.numbering_ids().into_iter().map(i64::from).collect();
    // Distinct non-separator notes of the footnotes story, through public paragraph
    // containers only. A w:footnote without any paragraph has no public handle and
    // is not counted.
    let footnote_count = doc
        .stories()
        .filter(|s| s.id().kind() == StoryKind::Footnotes)
        .flat_map(|s| s.paragraphs())
        .filter_map(|p| match p.container() {
            Container::Note { id, separator: false, .. } => Some(id),
            _ => None,
        })
        .collect::<BTreeSet<_>>()
        .len();
    let bookmarks = doc.bookmark_names();
    let section = doc.section_count().checked_sub(1).map(|last| {
        let f = doc.section(last).map(|s| s.format()).unwrap_or_default();
        let size = if let docx::Prop::Set(z) = f.page_size { Some(z) } else { None };
        let margin = if let docx::Prop::Set(m) = f.margins {
            Some(MarginInfo {
                top: m.top.into(), right: m.right.into(), bottom: m.bottom.into(), left: m.left.into(),
                header: m.header.into(), footer: m.footer.into(), gutter: m.gutter.into(),
            })
        } else {
            None
        };
        let page = (size.is_some() || margin.is_some()).then(|| PageInfo {
            w: size.map(|z| z.width.into()),
            h: size.map(|z| z.height.into()),
            orient: size.and_then(|z| z.orientation).map(|o| match o {
                docx::Orientation::Portrait => "portrait",
                docx::Orientation::Landscape => "landscape",
            }),
            margin,
        });
        SectionInfo { page, headers: kinds(doc, StoryKind::Header, last), footers: kinds(doc, StoryKind::Footer, last) }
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
    tocs: Vec<(usize, String, docx::TocSpec)>,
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
    let mut tocs = Vec::new();
    let mut paragraphs = Vec::with_capacity(section.blocks.len());
    for (i, block) in section.blocks.iter().enumerate() {
        let path = format!("/sections/0/blocks/{i}");
        let p = match block {
            plan::Block::Paragraph(p) => p,
            plan::Block::Toc(t) => {
                tocs.push((paragraphs.len(), path.clone(), t.spec(plan.base.is_some(), &path)?));
                continue;
            }
        };
        let mut new = p.new_paragraph(&path)?;
        // The style goes through set_paragraph_style so a bad id names `/style`.
        let style = new.style.take();
        paragraphs.push((path, style, new));
    }
    Ok(Prepared { format, paragraphs, tocs })
}

/// Apply a version 1 plan to `base` (or the blank base) and return the package.
pub fn build(base: Option<&[u8]>, plan_text: &str) -> Result<Vec<u8>> {
    build_with(base, plan_text, true)
}

fn apply_styles(doc: &mut Document, styles: &plan::Styles) -> Result<()> {
    if let Some(d) = &styles.doc_defaults {
        let path = "/styles/docDefaults";
        let (run, para) = plan::formats(d.r_pr.as_ref(), d.p_pr.as_ref(), path)?;
        at(doc.replace_doc_defaults(&run, &para), path)?;
    }
    let mut ids = BTreeSet::new();
    for (i, id) in styles.remove.iter().enumerate() {
        let path = format!("/styles/remove/{i}");
        let Some(level) = id.strip_prefix("TOC").filter(|n| matches!(n.as_bytes(), [b'1'..=b'9'])) else {
            return Err(error("InvalidPlan", &path, "only blank TOC styles may be removed"));
        };
        let name = format!("toc {level}");
        if !styles.add.iter().chain(&styles.replace).any(|s| matches!(s.kind, plan::StyleType::Paragraph)
            && s.id != *id && s.name.eq_ignore_ascii_case(&name)) {
            return Err(error("InvalidPlan", &path, "missing replacement TOC paragraph style"));
        }
        if !ids.insert(id) {
            return Err(error("InvalidPlan", &path, "duplicate style operation"));
        }
        at(doc.remove_style(id), &path)?;
    }

    // Reserve all ids before resolving forward references and reciprocal links.
    // Clear replaced definitions first so even swaps of names or parents are safe.
    let mut names: BTreeSet<_> = doc.styles().filter_map(|s| s.name.map(str::to_lowercase)).collect();
    names.extend(styles.replace.iter().chain(&styles.add).map(|s| s.name.to_lowercase()));
    let mut serial = 0;
    let mut definitions = Vec::new();
    for (op, entries) in [("replace", &styles.replace), ("add", &styles.add)] {
        for (i, style) in entries.iter().enumerate() {
            let path = format!("/styles/{op}/{i}");
            if !ids.insert(&style.id) {
                return Err(error("InvalidPlan", &format!("{path}/id"), "duplicate style operation"));
            }
            let spec = style.spec(&path)?;
            let temporary = loop {
                serial += 1;
                let name = format!("reserved-{serial}");
                if !names.contains(&name) { break name; }
            };
            let shell = docx::StyleSpec {
                name: &temporary, based_on: None, next: None, link: None,
                run: Default::default(), paragraph: Default::default(), ..spec
            };
            if op == "replace" {
                at(doc.replace_style(&style.id, &shell), &path)?;
            } else if spec.name.to_ascii_lowercase().strip_prefix("toc ")
                .is_some_and(|n| styles.remove.contains(&format!("TOC{n}"))) {
                at(doc.add_builtin_style(&docx::StyleSpec { name: spec.name, ..shell }), &path)?;
            } else {
                at(doc.add_style(&shell), &path)?;
            }
            definitions.push((&style.id, spec, path));
        }
    }
    for (id, spec, path) in definitions {
        if let Err(e) = doc.replace_style(id, &spec) {
            if e.kind() == "DuplicateStyleName" {
                return Err(error("DUPLICATE_STYLE_NAME", &format!("{path}/name"), e.to_string()));
            }
            return Err(error(e.kind(), &path, e.to_string()));
        }
    }
    Ok(())
}

/// `batch: false` takes the one-by-one reference path (what the tests compare against).
fn build_with(base: Option<&[u8]>, plan_text: &str, batch: bool) -> Result<Vec<u8>> {
    let plan = plan::parse(plan_text)?;
    match (base, &plan.base) {
        (None, None) => {}
        (Some(bytes), Some(b)) if digest(bytes) == b.sha256 => {}
        _ => return Err(error("BaseMismatch", "/base", "the plan was made for a different base")),
    }
    if base.is_some() && plan.styles.is_some() {
        return Err(error("UnsupportedInUnit", "/styles", "styles require a blank document"));
    }
    let mut prepared = prepare(&plan)?;
    let mut doc = at(Document::from_bytes(Arc::<[u8]>::from(base.unwrap_or(BLANK))), "/base")?;
    if let Some(styles) = &plan.styles {
        apply_styles(&mut doc, styles)?;
    }
    // shortcut: section settings reach only a one-section base (format_section(0) would rewrite
    // the first of several); lift when the unit that adds sections lands.
    let section = &plan.sections[0];
    if section.page.is_some() || section.kind.is_some() || section.title_page.is_some() {
        if doc.section_count() > 1 {
            return Err(error("UnsupportedInUnit", "/sections/0", "section settings on a base with several sections"));
        }
        // A lone paragraph-level w:sectPr still makes section_count() 1, but formatting
        // section 0 would then rewrite that earlier section instead of the trailing one.
        // format_section(count) with an empty format never mutates: it stops at path
        // lookup, failing with NoSectionProperties exactly when no body-level w:sectPr
        // ends the body. Any other outcome resurfaces from the real call below.
        let end = doc.section_count();
        if matches!(doc.format_section(end, &docx::SectionFormat::default()), Err(docx::Error::NoSectionProperties)) {
            return Err(error("UnsupportedInUnit", "/sections/0", "section settings need a trailing body section"));
        }
    }

    let nums = write_numbering(&mut doc, &plan)?;
    // Resolved before any paragraph is written; the batch writes each `numPr` with its paragraph.
    set_lists(&mut prepared, section, &plan, &nums)?;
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
    // m1 (PR #846): a plan without section settings must not need a body-level w:sectPr.
    if section.page.is_some() || section.kind.is_some() || section.title_page.is_some() {
        at(doc.format_section(0, &prepared.format), "/sections/0")?;
    }
    // #859: one batch is linear; a loop of single appends re-walks the body each time. The batch
    // names the item and step that refuse, so no replay is needed to find the path. A base the
    // batch cannot place into (alternate content in the body, a section break at its end) takes
    // the one-by-one loop, which is quadratic but never writes twice.
    if batch && doc.can_append_paragraphs() {
        let items: Vec<_> = prepared.paragraphs.iter().map(|(_, style, p)| docx::NewParagraph { style: style.clone(), ..p.clone() }).collect();
        if let Err(e) = doc.append_paragraphs_at(&items) {
            let path = &prepared.paragraphs[e.index].0;
            let path = match e.step {
                docx::BatchStep::Append => path.clone(),
                docx::BatchStep::Style => format!("{path}/style"),
                docx::BatchStep::Format => format!("{path}/pPr"),
                docx::BatchStep::Runs => format!("{path}/inlines"),
                docx::BatchStep::List => format!("{path}/pPr/numbering"),
            };
            return at(Err(e.error), &path);
        }
    } else {
        append_one_by_one(&mut doc, &prepared.paragraphs)?;
    }
    // G10 scans the finished body. Keep the next paragraph as the anchor across
    // adjacent TOCs, accounting for any SDT paragraphs added to the index.
    let mut count = prepared.paragraphs.len();
    // An SDT cannot itself anchor the next insertion. A TOC-only body or
    // several trailing TOCs need one final body paragraph to retain plan order.
    let mut tail = prepared.tocs.iter().rev().take_while(|(offset, _, _)| *offset == count);
    if let Some((_, path, _)) = tail.next() && (count == 0 || tail.next().is_some()) {
        at(doc.append_paragraph(""), path)?;
        count += 1;
    }
    for (offset, path, spec) in prepared.tocs {
        let trailing = offset == count;
        let index = doc.paragraph_count() - (count - offset).max(1);
        let anchor = doc.paragraph(index).expect("placement paragraph").para_ref();
        let place = if trailing { docx::Place::After(anchor) } else { docx::Place::Before(anchor) };
        at(doc.insert_table_of_contents(place, &spec), &path)?;
    }
    at(doc.to_bytes(), "")
}

/// Checks each numbered paragraph against its list and stores `(numId, level)` in its
/// `NewParagraph`, so both append paths write it (M1 of PR #913: one re-index, not one per paragraph).
fn set_lists(prepared: &mut Prepared, section: &plan::Section, plan: &Plan, nums: &[docx::NumId]) -> Result<()> {
    let paragraphs = section.blocks.iter().filter_map(|b| match b { plan::Block::Paragraph(p) => Some(p), plan::Block::Toc(_) => None });
    for ((path, _, new), p) in prepared.paragraphs.iter_mut().zip(paragraphs) {
        let Some(n) = p.p_pr.as_ref().and_then(|p| p.numbering.as_ref()) else { continue };
        let path = format!("{path}/pPr/numbering");
        let id = nums.get(n.num).ok_or_else(|| error("InvalidPlan", &format!("{path}/num"), "unknown list"))?;
        if !plan.abstract_nums[plan.nums[n.num].definition].levels.iter().any(|l| l.ilvl.0 == n.ilvl.0) {
            return Err(error("InvalidPlan", &format!("{path}/ilvl"), "undefined level"));
        }
        new.list = Some((*id, n.ilvl.0 as u8));
    }
    Ok(())
}

// The normalized blank already contains this exact list (abstractNumId 1, numId 1).
// Only reuse it on the blank, never infer a loaded list's meaning from its id.
fn blank_bullets(levels: &[docx::LevelSpec]) -> bool {
    levels.len() == 9 && levels.iter().zip("●○■●○■●●●".chars()).enumerate().all(|(i, (l, marker))| {
        l.level as usize == i && l.format == docx::NumberFormat::Bullet && l.text == marker.to_string()
            && l.start == Some(1) && l.alignment == Some(docx::Alignment::Left)
            && l.run == docx::RunFormat::default()
            && l.paragraph == docx::ParagraphFormat {
                indent_left: docx::Prop::Set(720 * (i as i32 + 1)),
                first_line: docx::Prop::Set(docx::FirstLine::Hanging(360)),
                ..Default::default()
            }
    })
}

fn write_numbering(doc: &mut Document, plan: &Plan) -> Result<Vec<docx::NumId>> {
    let mut refs = std::collections::BTreeSet::new();
    let mut definitions = Vec::new();
    let mut builtin = None;
    for (i, def) in plan.abstract_nums.iter().enumerate() {
        let path = format!("/abstractNums/{i}");
        if def.reference.is_empty() || !refs.insert(&def.reference) {
            return Err(error("InvalidPlan", &format!("{path}/ref"), "empty or duplicate reference"));
        }
        let levels = def.levels.iter().enumerate().map(|(j, l)| {
            l.spec(&format!("{path}/levels/{j}"))
        }).collect::<Result<Vec<_>>>()?;
        if plan.base.is_none() && def.reference == "default-bullet-numbering" && blank_bullets(&levels) {
            builtin = Some(i);
            definitions.push(1);
        } else {
            definitions.push(at(doc.add_abstract_numbering(&levels), &format!("{path}/levels"))?);
        }
    }
    let mut nums = Vec::new();
    for (i, num) in plan.nums.iter().enumerate() {
        let path = format!("/nums/{i}");
        let id = definitions.get(num.definition)
            .ok_or_else(|| error("InvalidPlan", &format!("{path}/abstract"), "unknown definition"))?;
        let mut overrides = Vec::new();
        for (j, (level, start)) in num.start_overrides.iter().enumerate() {
            if !plan.abstract_nums[num.definition].levels.iter().any(|l| l.ilvl.0 == level.0) {
                return Err(error("InvalidPlan", &format!("{path}/startOverrides/{j}/0"), "undefined level"));
            }
            overrides.push((level.0 as u8, start.0 as u32));
        }
        if builtin == Some(num.definition) && overrides == [(0, 1)] {
            builtin = None;
            nums.push(1);
        } else {
            nums.push(at(doc.add_numbering_instance(*id, &overrides), &format!("{path}/startOverrides"))?);
        }
    }
    Ok(nums)
}

/// The reference path of [`build`]: one paragraph at a time, each error at its own path.
fn append_one_by_one(doc: &mut Document, paragraphs: &[(String, Option<String>, docx::NewParagraph)]) -> Result<()> {
    for (path, style, paragraph) in paragraphs {
        let index = at(doc.append_paragraph(""), path)?;
        let p: ParaRef = doc.paragraph(index).expect("just appended").para_ref();
        if style.is_some() {
            at(doc.set_paragraph_style(p, style.as_deref()), &format!("{path}/style"))?;
        }
        at(doc.format_paragraph(p, &paragraph.format), &format!("{path}/pPr"))?;
        if !paragraph.runs.is_empty() {
            at(doc.insert_runs(RunPosition::EndOf(p), &paragraph.runs), &format!("{path}/inlines"))?;
        }
        if let Some((num, level)) = paragraph.list {
            at(doc.apply_list(p, num, level), &format!("{path}/pPr/numbering"))?;
        }
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};

    fn plan(blocks: Value) -> String {
        json!({"version":1,"base":null,"created":"2024-02-29T23:59:59Z","sections":[{"blocks":blocks}]}).to_string()
    }

    fn run(i: usize) -> Value {
        json!({"kind":"run","text":format!("t{i}"),"rPr":{"color":"auto"}})
    }

    /// The blank base with `edit(part name, text)` applied to every XML part.
    fn base_parts(edit: impl Fn(&str, String) -> String) -> Vec<u8> {
        use std::io::{Read, Write};
        let mut zin = zip::ZipArchive::new(std::io::Cursor::new(BLANK)).unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..zin.len() {
            let mut f = zin.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            if name.ends_with(".xml") {
                data = edit(&name, String::from_utf8(data).unwrap()).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(&data).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    /// The blank base with `edit` applied to `word/document.xml`.
    fn base_with(edit: impl Fn(String) -> String) -> Vec<u8> {
        base_parts(|name, xml| if name == "word/document.xml" { edit(xml) } else { xml })
    }

    fn part(bytes: &[u8], name: &str) -> String {
        use std::io::Read;
        let mut s = String::new();
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    /// The default bullet list as the JS side requests it, under reference `name`.
    fn bullet_plan(name: &str, overrides: Value, blocks: Value, base: Option<&[u8]>) -> String {
        let levels: Vec<Value> = "●○■●○■●●●".chars().enumerate().map(|(i, c)| json!({
            "ilvl": i, "fmt": "bullet", "text": c.to_string(), "start": 1, "jc": "left",
            "pPr": {"ind": {"left": 720 * (i + 1), "hanging": 360}},
        })).collect();
        let mut p: Value = serde_json::from_str(&plan(blocks)).unwrap();
        p["abstractNums"] = json!([{"ref": name, "levels": levels}]);
        p["nums"] = json!([{"abstract": 0, "startOverrides": overrides}]);
        if let Some(base) = base {
            p["base"] = json!({"sha256": digest(base)});
        }
        p.to_string()
    }

    fn numbered(text: &str) -> Value {
        json!({"kind":"paragraph","pPr":{"numbering":{"num":0,"ilvl":0}},"inlines":[{"kind":"run","text":text}]})
    }

    /// M2 of PR #913: on a loaded base, whose abstractNum 1 and num 1 are not the bullet, the list gets
    /// fresh ids, only the appended paragraph is numbered, and the base's paragraphs and lists stay.
    #[test]
    fn numbering_on_a_loaded_base_uses_fresh_ids_and_touches_only_new_paragraphs() {
        let base = base_parts(|name, xml| match name {
            "word/document.xml" => xml.replacen("<w:body>", "<w:body><w:p><w:r><w:t>b0</w:t></w:r></w:p><w:p><w:r><w:t>b1</w:t></w:r></w:p>", 1),
            "word/numbering.xml" => xml.replace(r#"<w:numFmt w:val="bullet"/>"#, r#"<w:numFmt w:val="decimal"/>"#),
            _ => xml,
        });
        assert!(part(&base, "word/numbering.xml").contains(r#"<w:numFmt w:val="decimal"/>"#));
        let text = bullet_plan("default-bullet-numbering", json!([[0, 1]]), json!([numbered("n0")]), Some(&base));
        let (a, b) = (build_with(Some(&base), &text, true).unwrap(), build_with(Some(&base), &text, false).unwrap());
        assert_eq!(a, b, "batch and one-by-one write the same bytes");
        let xml = part(&a, "word/document.xml");
        let body = &xml[xml.find("<w:body>").unwrap()..];
        assert_eq!(body.matches("<w:numPr>").count(), 1, "{body}");
        // the paragraph that carries the numPr is the appended one: numPr is inside the p that holds `n0`
        let p_start = body[..body.find("<w:numPr>").unwrap()].rfind("<w:p>").or_else(|| body[..body.find("<w:numPr>").unwrap()].rfind("<w:p ")).unwrap();
        assert!(body[p_start..].contains("n0"), "{body}");
        assert!(!body.contains(r#"<w:numId w:val="1"/>"#), "the new paragraph must not point at the base's list 1: {body}");
        let numbering = part(&a, "word/numbering.xml");
        assert_eq!(numbering.matches("<w:abstractNum ").count(), 2, "{numbering}");
        assert!(numbering.contains(r#"w:abstractNumId="1""#) && numbering.contains(r#"<w:numFmt w:val="decimal"/>"#));
    }

    /// m3 of PR #913: only the blank's own list is reused, and only for its reference name and the
    /// single level-0 override. A different name, or other overrides, get fresh ids.
    #[test]
    fn blank_bullet_is_reused_only_for_its_name_and_overrides() {
        let list_id = |name: &str, overrides: Value| {
            let text = bullet_plan(name, overrides, json!([numbered("x")]), None);
            let (a, b) = (build_with(None, &text, true).unwrap(), build_with(None, &text, false).unwrap());
            assert_eq!(a, b);
            let xml = part(&a, "word/document.xml");
            let after = &xml[xml.find("<w:numId w:val=\"").unwrap() + 16..];
            let id = after[..after.find('"').unwrap()].to_owned();
            (id, part(&a, "word/numbering.xml").matches("<w:abstractNum ").count())
        };
        assert_eq!(list_id("default-bullet-numbering", json!([[0, 1]])), ("1".into(), 1));
        assert_ne!(list_id("other-name", json!([[0, 1]])).0, "1");
        assert_eq!(list_id("other-name", json!([[0, 1]])).1, 2);
        assert_ne!(list_id("default-bullet-numbering", json!([[0, 2]])).0, "1");
        assert_ne!(list_id("default-bullet-numbering", json!([])).0, "1");
    }

    /// B1 and M1 (PR #863): the batch and the one-by-one path write the same bytes and refuse at
    /// the same path with the same code, for a blank base and for bases the batch cannot place into.
    #[test]
    fn batch_matches_one_by_one() {
        let ac = r#"<w:p/><mc:AlternateContent><mc:Choice Requires="w"><w:p/></mc:Choice><mc:Fallback><w:p/></mc:Fallback></mc:AlternateContent>"#;
        let with_ac = base_with(|x| x.replacen("<w:body>", &format!("<w:body>{ac}"), 1));
        let section_end = base_with(|x| {
            let at = x.find("<w:body>").unwrap() + 8;
            format!("{}<w:p><w:pPr><w:sectPr/></w:pPr></w:p></w:body></w:document>", &x[..at])
        });
        let styled = |style: &str, later: Value| plan(json!([{"kind":"paragraph","inlines":[run(0)]}, {"kind":"paragraph","style":style,"inlines":[]}, later]));
        let mut plans: Vec<(Option<&[u8]>, String)> = vec![
            (None, plan(json!([]))),
            (None, plan(json!([
                {"kind":"paragraph","inlines":[]},
                {"kind":"paragraph","style":"Heading1","pPr":{"jc":"left","spacing":{"before":120}},"inlines":[run(1), {"kind":"tab"}, {"kind":"break","type":"page"}, run(2)]},
                {"kind":"paragraph","pPr":{"ind":{"left":240}},"inlines":[{"kind":"break","type":"line"}]},
            ]))),
            (None, plan(json!([{"kind":"paragraph","style":"NoSuchStyle","inlines":[]}]))),
            (None, plan(json!([{"kind":"paragraph","inlines":[]}, {"kind":"paragraph","pPr":{"spacing":{"before":-1}},"inlines":[]}]))),
            (None, plan(json!([{"kind":"paragraph","inlines":[]}, {"kind":"paragraph","inlines":[{"kind":"run","text":"","rPr":{}}]}]))),
            // a late failure in each step, and the same plan when it succeeds
            (None, styled("NoSuchStyle", json!({"kind":"paragraph","inlines":[]}))),
            (None, styled("Heading1", json!({"kind":"paragraph","inlines":[]}))),
            (None, styled("Heading1", json!({"kind":"paragraph","pPr":{"spacing":{"before":-1}},"inlines":[]}))),
            (None, styled("Heading1", json!({"kind":"paragraph","inlines":[{"kind":"run","text":"","rPr":{}}]}))),
        ];
        for base in [&with_ac, &section_end] {
            plans.push((Some(base), plan(json!([{"kind":"paragraph","inlines":[run(0)]}, {"kind":"paragraph","inlines":[run(1)]}]))));
            plans.push((Some(base), plan(json!([{"kind":"paragraph","inlines":[]}, {"kind":"paragraph","style":"NoSuchStyle","inlines":[]}]))));
        }
        for (base, text) in &mut plans {
            if let Some(base) = base {
                *text = text.replacen("\"base\":null", &format!("\"base\":{{\"sha256\":\"{}\"}}", digest(base)), 1);
            }
            let (a, b) = (build_with(*base, text, true), build_with(*base, text, false));
            match (a, b) {
                (Ok(a), Ok(b)) => assert_eq!(a, b, "{text}"),
                (Err(a), Err(b)) => assert_eq!((a.code, a.path), (b.code, b.path), "{text}"),
                (a, b) => panic!("{text}: {a:?} vs {b:?}"),
            }
        }
        // the AC base: t0 appears once (the old retry wrote it twice)
        let text = plans.iter().find(|(b, _)| *b == Some(&with_ac)).unwrap().1.clone();
        let out = build(Some(&with_ac), &text).unwrap();
        let xml = {
            use std::io::Read;
            let mut s = String::new();
            zip::ZipArchive::new(std::io::Cursor::new(out)).unwrap().by_name("word/document.xml").unwrap().read_to_string(&mut s).unwrap();
            s
        };
        assert_eq!(xml.matches("<w:t>t0</w:t>").count(), 1, "{xml}");
    }

    /// M1 of PR #913: numbered paragraphs ride the one-re-index batch (dg15). The work is counted,
    /// not timed: 10 and 1000 numbered paragraphs walk the story the same number of times, and the
    /// one-by-one reference path (a re-index per `apply_list`) does not.
    #[test]
    fn numbered_build_walks_the_story_a_constant_number_of_times() {
        let numbered = |n: usize| {
            let mut p: Value = serde_json::from_str(&plan(Value::Array((0..n).map(|_| json!({"kind":"paragraph","pPr":{"numbering":{"num":0,"ilvl":0}},"inlines":[]})).collect()))).unwrap();
            p["abstractNums"] = json!([{"ref":"a","levels":[{"ilvl":0,"fmt":"decimal","text":"%1.","start":1,"jc":"left"}]}]);
            p["nums"] = json!([{"abstract":0,"startOverrides":[[0,1]]}]);
            p.to_string()
        };
        let walks = |n: usize, batch: bool| {
            let text = numbered(n);
            let before = docx::reindex_count();
            build_with(None, &text, batch).unwrap();
            docx::reindex_count() - before
        };
        assert_eq!(walks(1000, true), walks(10, true));
        let slow = walks(1000, false);
        assert!(slow >= 1000, "the reference path re-indexes per paragraph, got {slow}");
    }

    /// #859: 4 times the plan must not take 16 times as long. The best of three runs per size, and a
    /// loose bound (a linear build gives about 4, a quadratic one about 16).
    #[test]
    #[ignore = "wall-clock ratio flakes on a loaded CI; the work is counted in ooxml-docx (structure.rs)"]
    fn build_time_is_not_quadratic() {
        let best = |blocks: &dyn Fn(usize) -> Value, n: usize| {
            let text = plan(blocks(n));
            (0..3).map(|_| { let t = Instant::now(); build(None, &text).unwrap(); t.elapsed() }).min().unwrap()
        };
        let paragraphs = |n| Value::Array((0..n).map(|i| json!({"kind":"paragraph","inlines":[run(i)]})).collect());
        let runs = |n| json!([{"kind":"paragraph","inlines":(0..n).map(run).collect::<Vec<_>>()}]);
        for (name, blocks) in [("paragraphs", &paragraphs as &dyn Fn(usize) -> Value), ("runs", &runs)] {
            let (small, large) = (best(blocks, 1000), best(blocks, 4000));
            let ratio = large.as_secs_f64() / small.as_secs_f64().max(Duration::from_millis(1).as_secs_f64());
            assert!(ratio < 8.0, "{name}: 1000 took {small:?}, 4000 took {large:?} (ratio {ratio:.1})");
        }
    }
}
