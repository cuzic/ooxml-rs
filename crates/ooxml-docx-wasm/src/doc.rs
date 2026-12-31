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
struct Prepared<'a> {
    format: docx::SectionFormat,
    paragraphs: Vec<(String, Option<String>, docx::NewParagraph)>,
    /// Paragraphs (by position in `paragraphs`) that hold an image, with their inlines in order.
    images: Vec<(usize, Vec<Step<'a>>)>,
}

enum Step<'a> {
    Runs(Vec<docx::NewRun>),
    Image { path: String, bytes: &'a [u8], image: &'a plan::Image },
}

/// The plan's media, cut out of the buffer that follows the plan.
fn split_media<'a>(plan: &Plan, media: &'a [u8]) -> Result<Vec<&'a [u8]>> {
    let total: i64 = plan.media.iter().map(|m| m.len.0).sum();
    if total > plan::MAX_MEDIA_BYTES || plan.media.iter().any(|m| m.len.0 > plan::MAX_MEDIA_BYTES) {
        return Err(error("PlanTooLarge", "/media", "media exceed 64 MiB"));
    }
    if usize::try_from(total).ok() != Some(media.len()) {
        return Err(error("InvalidPlan", "/media", "the lengths do not add up to the media buffer"));
    }
    let mut rest = media;
    Ok(plan.media.iter().map(|m| { let (head, tail) = rest.split_at(m.len.0 as usize); rest = tail; head }).collect())
}

fn prepare<'a>(plan: &'a Plan, media: &'a [u8]) -> Result<Prepared<'a>> {
    let media = split_media(plan, media)?;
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
    let mut images = Vec::new();
    for (i, block) in section.blocks.iter().enumerate() {
        let plan::Block::Paragraph(p) = block;
        let path = format!("/sections/0/blocks/{i}");
        let (mut new, segs) = p.new_paragraph(&path)?;
        if let Some(segs) = segs {
            let mut steps = Vec::with_capacity(segs.len());
            for seg in segs {
                steps.push(match seg {
                    plan::Seg::Runs(runs) => Step::Runs(runs),
                    plan::Seg::Image(image, at) => {
                        let Some(&bytes) = media.get(image.media.0 as usize) else {
                            return Err(error("DanglingReference", &format!("{at}/media"), "no such media"));
                        };
                        if !image.r#type.matches(bytes) {
                            return Err(error("MediaKindMismatch", &format!("{at}/type"), "the media bytes are not of the given type"));
                        }
                        Step::Image { path: at, bytes, image }
                    }
                });
            }
            images.push((paragraphs.len(), steps));
        }
        // The style goes through set_paragraph_style so a bad id names `/style`.
        let style = new.style.take();
        paragraphs.push((path, style, new));
    }
    Ok(Prepared { format, paragraphs, images })
}

/// Apply a version 1 plan to `base` (or the blank base) and return the package.
pub fn build(base: Option<&[u8]>, plan_text: &str) -> Result<Vec<u8>> {
    build_media(base, plan_text, &[])
}

/// [`build`] for a plan with `media`: their bytes, back to back in the order of the plan's list.
pub fn build_media(base: Option<&[u8]>, plan_text: &str, media: &[u8]) -> Result<Vec<u8>> {
    build_with(base, plan_text, media, true)
}

/// `batch: false` takes the one-by-one reference path (what the tests compare against).
fn build_with(base: Option<&[u8]>, plan_text: &str, media: &[u8], batch: bool) -> Result<Vec<u8>> {
    let plan = plan::parse(plan_text)?;
    match (base, &plan.base) {
        (None, None) => {}
        (Some(bytes), Some(b)) if digest(bytes) == b.sha256 => {}
        _ => return Err(error("BaseMismatch", "/base", "the plan was made for a different base")),
    }
    let prepared = prepare(&plan, media)?;
    let mut doc = at(Document::from_bytes(Arc::<[u8]>::from(base.unwrap_or(BLANK))), "/base")?;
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
    let indexes: Vec<usize> = if batch && doc.can_append_paragraphs() {
        let items: Vec<_> = prepared.paragraphs.iter().map(|(_, style, p)| docx::NewParagraph { style: style.clone(), ..p.clone() }).collect();
        let first = match doc.append_paragraphs_at(&items) {
            Ok(first) => first,
            Err(e) => {
            let path = &prepared.paragraphs[e.index].0;
            let path = match e.step {
                docx::BatchStep::Append => path.clone(),
                docx::BatchStep::Style => format!("{path}/style"),
                docx::BatchStep::Format => format!("{path}/pPr"),
                docx::BatchStep::Runs => format!("{path}/inlines"),
            };
            return at(Err(e.error), &path);
            }
        };
        (first..first + items.len()).collect()
    } else {
        append_one_by_one(&mut doc, &prepared.paragraphs)?
    };
    // Paragraphs with an image take their inlines in order, after every paragraph is in place
    // (the same on both paths, so they refuse in the same order).
    for (k, steps) in &prepared.images {
        let path = &prepared.paragraphs[*k].0;
        for step in steps {
            let p = doc.paragraph(indexes[*k]).expect("just appended").para_ref();
            match step {
                Step::Runs(runs) => { at(doc.insert_runs(RunPosition::EndOf(p), runs), &format!("{path}/inlines"))?; }
                Step::Image { path, bytes, image } => {
                    let alt = image.alt.as_ref();
                    // shortcut: ImageOptions has no name/title until dg14 (#918) is in this tree; refuse, never drop.
                    if let Some(key) = alt.and_then(|a| a.name.as_ref().map(|_| "name").or(a.title.as_ref().map(|_| "title"))) {
                        return Err(error("UnsupportedInUnit", &format!("{path}/alt/{key}"), "needs dg14 (ImageOptions name/title)"));
                    }
                    let options = docx::ImageOptions {
                        size: docx::ImageSize::Emu { cx: image.cx.0 as u64, cy: image.cy.0 as u64 },
                        alt: alt.and_then(|a| a.description.as_deref()).unwrap_or(""),
                        rotation: image.rotation.map_or(0, |n| n.0 as i32),
                        flip_horizontal: image.flip_h.unwrap_or(false),
                        flip_vertical: image.flip_v.unwrap_or(false),
                    };
                    at(doc.insert_image_with(RunPosition::EndOf(p), bytes, &options), path)?;
                }
            }
        }
    }
    at(doc.to_bytes(), "")
}

/// The reference path of [`build`]: one paragraph at a time, each error at its own path.
fn append_one_by_one(doc: &mut Document, paragraphs: &[(String, Option<String>, docx::NewParagraph)]) -> Result<Vec<usize>> {
    let mut indexes = Vec::with_capacity(paragraphs.len());
    for (path, style, paragraph) in paragraphs {
        let index = at(doc.append_paragraph(""), path)?;
        indexes.push(index);
        let p: ParaRef = doc.paragraph(index).expect("just appended").para_ref();
        if style.is_some() {
            at(doc.set_paragraph_style(p, style.as_deref()), &format!("{path}/style"))?;
        }
        at(doc.format_paragraph(p, &paragraph.format), &format!("{path}/pPr"))?;
        if !paragraph.runs.is_empty() {
            at(doc.insert_runs(RunPosition::EndOf(p), &paragraph.runs), &format!("{path}/inlines"))?;
        }
    }
    Ok(indexes)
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

    /// The blank base with `edit` applied to `word/document.xml`.
    fn base_with(edit: impl Fn(String) -> String) -> Vec<u8> {
        use std::io::{Read, Write};
        let mut zin = zip::ZipArchive::new(std::io::Cursor::new(BLANK)).unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..zin.len() {
            let mut f = zin.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            if name == "word/document.xml" {
                data = edit(String::from_utf8(data).unwrap()).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(&data).unwrap();
        }
        out.finish().unwrap().into_inner()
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
            let (a, b) = (build_with(*base, text, &[], true), build_with(*base, text, &[], false));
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
