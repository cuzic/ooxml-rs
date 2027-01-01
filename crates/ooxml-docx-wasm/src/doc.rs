//! `inspect` and `build` (ADR-0038 §1): a private `Document`, the plan applied through
//! ooxml-docx's public API, the package out. Nothing outlives the call.
use std::{collections::BTreeSet, sync::Arc};

use crate::plan::{self, Item, Plan, Result, error};
use ooxml_docx::{self as docx, Container, Document, HeaderFooterType, ParaRef, RunPosition, StoryKind, StyleKind};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// ADR-0038 §3: upstream's output for an empty document, normalized.
static BLANK: &[u8] = include_bytes!("../blank/blank.docx");

fn at<T>(result: docx::Result<T>, path: &str) -> Result<T> {
    result.map_err(|e| {
        // ADR-0038 §4: a bookmark name the document already has.
        let kind = if e.kind() == "DuplicateBookmarkName" { "BookmarkExists" } else { e.kind() };
        error(kind, path, e.to_string())
    })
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
struct Prepared<'p> {
    /// Set for a body with a table: every block of every section, as a tree.
    nodes: Option<Vec<Node<'p>>>,
    tocs: Vec<(usize, String, docx::TocSpec)>,
    sections: Vec<SectionPrep<'p>>,
    paragraphs: Vec<Prepare<'p>>,
    /// Offsets in `paragraphs` of the last paragraph of each section but the last (a body without a table).
    ends: Vec<usize>,
    notes: Notes<'p>,
}

impl Prepared<'_> {
    /// One empty paragraph in front of the appended content, to carry the base's last section (§4 rule 1).
    fn add_carrier(&mut self) {
        let path = String::from("/sections/0");
        if let Some(nodes) = &mut self.nodes {
            nodes.insert(0, Node::Para { path, style: None, new: docx::NewParagraph::default(), items: None, src: None, ends: false });
        } else {
            self.paragraphs.insert(0, (path, None, docx::NewParagraph::default(), None, None));
            self.ends.iter_mut().for_each(|o| *o += 1);
            self.tocs.iter_mut().for_each(|t| t.0 += 1);
        }
    }
}

/// Where a loaded base's last section ends (ADR-0038 §4 rules 1-2).
struct Tail {
    /// The base's section count: the index of the first appended section once the break is in.
    sections: usize,
    /// No base paragraph can carry the break (the base ends in something other than a paragraph, or in a
    /// paragraph that ends a section, holds a complex field or carries a tracked change), so an empty one is written in front of the appended content.
    carrier: bool,
    /// The main story's paragraph count before anything is written.
    start: usize,
}

/// Checks the base can take a section break and where it goes. Nothing is changed in `doc`.
fn section_tail(doc: &mut Document, bytes: &[u8], update_fields: bool) -> Result<Tail> {
    let sections = doc.section_count();
    // An empty format never mutates: it stops at the path lookup, failing with `NoSectionProperties` exactly
    // when no body-level w:sectPr ends the body (the gates come first, so they surface here as well).
    match doc.format_section(sections, &docx::SectionFormat::default()) {
        Err(e) if e.kind() == "NoSectionProperties" => {
            return Err(error("NO_SECTION_PROPERTIES", "/base", "the body has no w:sectPr of its own, so its last section cannot be kept"));
        }
        Err(docx::Error::NoSuchSection(_)) => {}
        other => at(other, "/base")?,
    }
    let start = doc.paragraph_count();
    // The break goes after the base's last paragraph when that is a body paragraph that ends no section.
    // A scratch copy asks ooxml-docx itself, so the answer is the one the real edit will get.
    let carrier = if start == 0 || !doc.body_ends_in_paragraph() {
        // Nothing after the last paragraph may move into the appended section: altChunk, mc:AlternateContent, ...
        true
    } else {
        let mut scratch = at(Document::from_bytes(Arc::<[u8]>::from(bytes)), "/base")?;
        if update_fields {
            at(scratch.enable_update_fields_on_open(), "/settings/updateFields")?;
        }
        at(scratch.append_paragraph(""), "/base")?;
        match scratch.insert_section_break(ParaRef::new(docx::StoryIndex::MAIN, start - 1), docx::SectionBreak::NextPage) {
            Ok(()) => false,
            Err(e) if matches!(e.kind(), "UnsupportedContext" | "AlreadySectionEnd" | "InsideField" | "InsideRevision" | "TrackedPropertyChange") => true,
            Err(e) => return at(Err(e), "/base"),
        }
    };
    Ok(Tail { sections, carrier, start })
}

/// A note's paragraphs (all `Node::Para`), written where the note is referenced.
struct NoteDef<'p> {
    key: &'p str,
    nodes: Vec<Node<'p>>,
}

#[derive(Default)]
struct Notes<'p> {
    foot: Vec<NoteDef<'p>>,
    end: Vec<NoteDef<'p>>,
}

impl<'p> Notes<'p> {
    fn of(&self, endnote: bool) -> &[NoteDef<'p>] {
        if endnote { &self.end } else { &self.foot }
    }

    fn find(&self, endnote: bool, key: &str) -> Option<(usize, &NoteDef<'p>)> {
        self.of(endnote).iter().enumerate().find(|(_, n)| n.key == key)
    }
}

/// The notes of one kind. A note is written where it is referenced (ooxml-docx has no way to write a
/// note without its reference), so each must be referenced exactly once. A note holds paragraphs; a
/// reference in a note, a page field, a table and a TOC are refused (known differences, ADR-0038).
fn prepare_notes<'p>(kind: &str, notes: &'p [plan::Note], base: bool, names: &mut std::collections::HashSet<String>) -> Result<Vec<NoteDef<'p>>> {
    let mut seen = BTreeSet::new();
    let mut defs = Vec::with_capacity(notes.len());
    for (i, note) in notes.iter().enumerate() {
        let path = format!("/{kind}/{i}");
        if !seen.insert(note.key.as_str()) {
            return Err(error("InvalidPlan", &format!("{path}/key"), "duplicate note key"));
        }
        if note.blocks.is_empty() {
            return Err(error("UnsupportedInUnit", &format!("{path}/blocks"), "a note needs at least one paragraph"));
        }
        for (j, block) in note.blocks.iter().enumerate() {
            if !matches!(block, plan::Block::Paragraph(_)) {
                return Err(error("UnsupportedInUnit", &format!("{path}/blocks/{j}"), "a note holds paragraphs only in this unit"));
            }
        }
        let nodes = nodes(&note.blocks, &format!("{path}/blocks"), base, names, false)?;
        for node in &nodes {
            let Node::Para { items, .. } = node else { unreachable!("paragraphs only") };
            for item in items.iter().flatten() {
                match item {
                    Item::NoteRef { path, .. } => return Err(error("UnsupportedInUnit", path, "a note cannot contain a note reference")),
                    Item::Page { path, .. } => return Err(error("UnsupportedInUnit", path, "a page field in a note is not supported in this unit")),
                    _ => {}
                }
            }
        }
        defs.push(NoteDef { key: note.key.as_str(), nodes });
    }
    Ok(defs)
}

/// Every note is referenced by exactly one reference of its kind in the body; a reference names a note of its kind.
fn check_refs(items: &[&Item], notes: &Notes) -> Result<()> {
    let mut referenced = [vec![false; notes.foot.len()], vec![false; notes.end.len()]];
    for item in items {
        let Item::NoteRef { path, endnote, key } = item else { continue };
        let Some((index, _)) = notes.find(*endnote, key) else {
            let name = if *endnote { "UnknownEndnote" } else { "UnknownFootnote" };
            return Err(error(name, path, format!("no note with key {key:?}")));
        };
        if std::mem::replace(&mut referenced[usize::from(*endnote)][index], true) {
            return Err(error("UnsupportedInUnit", path, "a note can be referenced once"));
        }
    }
    for (kind, flags) in ["footnotes", "endnotes"].into_iter().zip(&referenced) {
        if let Some(i) = flags.iter().position(|f| !f) {
            return Err(error("UnsupportedInUnit", &format!("/{kind}/{i}"), "a note nobody references cannot be written"));
        }
    }
    Ok(())
}

/// A plan that restyles `FootnoteReference` under another name would get a second style (`FootnoteReference1`)
/// from ooxml-docx, which finds the reference style by name; upstream uses the id. Refused (known difference).
fn check_note_styles(plan: &Plan) -> Result<()> {
    let Some(styles) = &plan.styles else { return Ok(()) };
    for (notes, id, name) in [(&plan.footnotes, "FootnoteReference", "footnote reference"), (&plan.endnotes, "EndnoteReference", "endnote reference")] {
        if notes.is_empty() {
            continue;
        }
        for (i, style) in styles.replace.iter().enumerate() {
            if style.id == id && !(style.name.eq_ignore_ascii_case(name) && matches!(style.kind, plan::StyleType::Character)) {
                return Err(error("UnsupportedInUnit", &format!("/styles/replace/{i}/name"), format!("{id} is the style of note references; it keeps the name {name:?}")));
            }
        }
    }
    Ok(())
}

struct SectionPrep<'p> {
    format: docx::SectionFormat,
    stories: Vec<StoryPrep<'p>>,
}

struct StoryPrep<'p> {
    header: bool,
    kind: HeaderFooterType,
    path: String,
    nodes: Vec<Node<'p>>,
}

/// A page field's anchor run (by run index in its paragraph), its field and its path.
type PageRun = (ParaRef, usize, docx::FieldSpec, String);

/// A paragraph: its path, its style (set separately so a bad id names `/style`), the paragraph, its
/// items when it has a hyperlink, field or bookmark, and its plan paragraph (`None` for the empty
/// paragraph that ends a section).
type Prepare<'p> = (String, Option<String>, docx::NewParagraph, Option<Vec<Item>>, Option<&'p plan::Paragraph>);

/// A story's blocks hold no list, TOC (refused by `nodes`), hyperlink, bookmark, pageRef or seq (known differences).
fn check_story(nodes: &[Node]) -> Result<()> {
    for node in nodes {
        match node {
            Node::Para { path, items, src, .. } => {
                if src.is_some_and(|p| p.p_pr.as_ref().is_some_and(|p| p.numbering.is_some())) {
                    return Err(error("UnsupportedInUnit", &format!("{path}/pPr/numbering"), "a list in a header or footer"));
                }
                for item in items.iter().flatten() {
                    if let Item::NoteRef { path, .. } = item {
                        return Err(error("UnsupportedInUnit", path, "a note reference in a header or footer (upstream does not support it either)"));
                    }
                    if let Item::Hyperlink { path, .. } | Item::Field { path, .. } | Item::Open { path, .. } = item {
                        return Err(error("UnsupportedInUnit", path, "not supported in a header or footer in this unit"));
                    }
                }
            }
            Node::Table { cells, .. } => cells.iter().try_for_each(|(_, _, c)| check_story(c))?,
            Node::Toc(path, _) => return Err(error("UnsupportedInUnit", path, "a table of contents in a header or footer")),
        }
    }
    Ok(())
}

/// The headers and footers of a section: paragraphs and tables, with images and page fields.
fn stories<'p>(section: &'p plan::Section, path: &str, base: bool) -> Result<Vec<StoryPrep<'p>>> {
    let mut out = Vec::new();
    for (name, header, stories) in [("headers", true, &section.headers), ("footers", false, &section.footers)] {
        let Some(stories) = stories else { continue };
        for (key, kind, story) in [
            ("default", HeaderFooterType::Default, &stories.default),
            ("first", HeaderFooterType::First, &stories.first),
            ("even", HeaderFooterType::Even, &stories.even),
        ] {
            let Some(story) = story else { continue };
            let root = format!("{path}/{name}/{key}");
            let nodes = nodes(&story.blocks, &format!("{root}/blocks"), base, &mut std::collections::HashSet::new(), false)?;
            check_story(&nodes)?;
            out.push(StoryPrep { header, kind, path: root, nodes });
        }
    }
    Ok(out)
}

fn prepare(plan: &Plan) -> Result<Prepared<'_>> {
    check_note_styles(plan)?;
    let mut names = std::collections::HashSet::new();
    let base = plan.base.is_some();
    // Body first, so a name used in the body and in a note is refused at the note copy (#959 n1).
    let mut prepared = prepare_body(plan, &mut names)?;
    let notes = Notes { foot: prepare_notes("footnotes", &plan.footnotes, base, &mut names)?, end: prepare_notes("endnotes", &plan.endnotes, base, &mut names)? };
    let mut items: Vec<&Item> = prepared.paragraphs.iter().filter_map(|p| p.3.as_ref()).flatten().collect();
    if let Some(nodes) = &prepared.nodes {
        tree_items(nodes, &mut items);
    }
    check_refs(&items, &notes)?;
    prepared.notes = notes;
    Ok(prepared)
}

fn prepare_body<'p>(plan: &'p Plan, names: &mut std::collections::HashSet<String>) -> Result<Prepared<'p>> {
    if !plan::valid_timestamp(&plan.created) {
        return Err(error("InvalidPlan", "/created", "expected YYYY-MM-DDTHH:MM:SSZ"));
    }
    if plan.sections.is_empty() {
        return Err(error("InvalidPlan", "/sections", "expected at least one section"));
    }
    let mut sections = Vec::with_capacity(plan.sections.len());
    for (i, section) in plan.sections.iter().enumerate() {
        let path = format!("/sections/{i}");
        sections.push(SectionPrep { format: section.format(&path)?, stories: stories(section, &path, plan.base.is_some())? });
    }
    let last = plan.sections.len() - 1;
    let mut tocs = Vec::new();
    let mut paragraphs = Vec::new();
    let mut ends = Vec::new();
    let table = plan.sections.iter().flat_map(|s| &s.blocks).any(|b| matches!(b, plan::Block::Table(_)));
    if table {
        let mut all = Vec::new();
        for (i, section) in plan.sections.iter().enumerate() {
            let mut body = nodes(&section.blocks, &format!("/sections/{i}/blocks"), plan.base.is_some(), names, true)?;
            // A section break needs a paragraph to hold it; a section that ends in a table or TOC, or is empty, gets one
            // (upstream adds one the same way).
            let ends_in_paragraph = matches!(body.last(), Some(Node::Para { .. }));
            if i < last && !ends_in_paragraph {
                body.push(Node::Para { path: format!("/sections/{i}"), style: None, new: docx::NewParagraph::default(), items: None, src: None, ends: false });
            }
            if i == last && (last > 0 || plan.base.is_some()) && !section.blocks.iter().any(|b| matches!(b, plan::Block::Paragraph(_) | plan::Block::Table(_))) {
                body.push(Node::Para { path: format!("/sections/{i}"), style: None, new: docx::NewParagraph::default(), items: None, src: None, ends: false });
            }
            if i < last && let Some(Node::Para { ends, .. }) = body.last_mut() {
                *ends = true;
            }
            all.extend(body);
        }
        return Ok(Prepared { sections, paragraphs, tocs, ends, nodes: Some(all), notes: Notes::default() });
    }
    for (si, section) in plan.sections.iter().enumerate() {
        for (i, block) in section.blocks.iter().enumerate() {
            let path = format!("/sections/{si}/blocks/{i}");
            let p = match block {
                plan::Block::Paragraph(p) => p,
                plan::Block::Table(_) => unreachable!("handled above"),
                plan::Block::Toc(t) => {
                    tocs.push((paragraphs.len(), path.clone(), t.spec(plan.base.is_some(), &path)?));
                    continue;
                }
            };
            let (mut new, items) = p.new_paragraph(&path, names)?;
            // The style goes through set_paragraph_style so a bad id names `/style`.
            let style = new.style.take();
            paragraphs.push((path, style, new, items, Some(&**p)));
        }
        let ends_in_paragraph = matches!(section.blocks.last(), Some(plan::Block::Paragraph(_)));
        let lacks_paragraph = !section.blocks.iter().any(|b| matches!(b, plan::Block::Paragraph(_)));
        if (si < last && !ends_in_paragraph) || (si == last && (last > 0 || plan.base.is_some()) && lacks_paragraph) {
            paragraphs.push((format!("/sections/{si}"), None, docx::NewParagraph::default(), None, None));
        }
        if si < last {
            ends.push(paragraphs.len() - 1);
        }
    }
    Ok(Prepared { sections, paragraphs, tocs, ends, nodes: None, notes: Notes::default() })
}

/// Apply a version 1 plan to `base` (or the blank base) and return the package.
pub fn build(base: Option<&[u8]>, plan_text: &str) -> Result<Vec<u8>> {
    build_media(base, plan_text, &[])
}

/// [`build`] for a plan with `media`: their bytes, back to back in the order of the plan's list.
pub fn build_media(base: Option<&[u8]>, plan_text: &str, media: &[u8]) -> Result<Vec<u8>> {
    build_with(base, plan_text, media, true)
}

/// The plan's media, cut out of the buffer that follows the plan.
fn split_media<'a>(plan: &Plan, media: &'a [u8]) -> Result<Vec<&'a [u8]>> {
    let total: i64 = plan.media.iter().map(|m| m.len.0).sum();
    if total > plan::MAX_MEDIA_BYTES {
        return Err(error("PlanTooLarge", "/media", "media exceed 64 MiB"));
    }
    if usize::try_from(total).ok() != Some(media.len()) {
        return Err(error("InvalidPlan", "/media", "the lengths do not add up to the media buffer"));
    }
    let mut rest = media;
    Ok(plan.media.iter().map(|m| { let (head, tail) = rest.split_at(m.len.0 as usize); rest = tail; head }).collect())
}

/// Every image refers to media that is there and is of the type it names.
fn check_images(prepared: &Prepared, media: &[&[u8]]) -> Result<()> {
    let mut items: Vec<&Item> = prepared.paragraphs.iter().filter_map(|p| p.3.as_ref()).flatten().collect();
    if let Some(nodes) = &prepared.nodes {
        tree_items(nodes, &mut items);
    }
    for story in prepared.sections.iter().flat_map(|s| &s.stories) {
        tree_items(&story.nodes, &mut items);
    }
    for note in prepared.notes.foot.iter().chain(&prepared.notes.end) {
        tree_items(&note.nodes, &mut items);
    }
    for item in items {
        let Item::Image { path, image } = item else { continue };
        let Some(bytes) = media.get(image.media.0 as usize) else {
            return Err(error("DanglingReference", &format!("{path}/media"), "no such media"));
        };
        if !image.r#type.matches(bytes) {
            return Err(error("MediaKindMismatch", &format!("{path}/type"), "the media bytes are not of the given type"));
        }
    }
    Ok(())
}

/// A loaded base's styles are never replaced or removed (§4): only additions, each a caller style or a missing built-in.
fn check_styles(styles: &plan::Styles, loaded: bool) -> Result<()> {
    let plain = |path: &str, what: &str| error("UnsupportedInUnit", path, format!("{what} needs a blank document"));
    if loaded {
        if styles.doc_defaults.is_some() {
            return Err(plain("/styles/docDefaults", "docDefaults"));
        }
        if !styles.replace.is_empty() {
            return Err(plain("/styles/replace", "replacing a style"));
        }
        if !styles.remove.is_empty() {
            return Err(plain("/styles/remove", "removing a style"));
        }
    } else if let Some(i) = styles.add.iter().position(|s| s.builtin.is_some()) {
        return Err(error("InvalidPlan", &format!("/styles/add/{i}/builtin"), "builtin is for a loaded base"));
    } else if let Some(i) = styles.replace.iter().position(|s| s.builtin.is_some()) {
        return Err(error("InvalidPlan", &format!("/styles/replace/{i}/builtin"), "builtin is for a loaded base"));
    }
    Ok(())
}

fn apply_styles(doc: &mut Document, styles: &plan::Styles, loaded: bool) -> Result<()> {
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
            // §4: a style of a loaded base is never replaced, so an id or a name it has is refused.
            if loaded && let Some(have) = doc.styles().find(|s| s.id.to_lowercase() == style.id.to_lowercase()
                || s.name.is_some_and(|n| n.to_lowercase() == style.name.to_lowercase())) {
                return Err(error("STYLE_EXISTS", &path, format!("the base already has the style {:?}", have.name.unwrap_or(have.id))));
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
            } else if style.builtin == Some(true) || spec.name.to_ascii_lowercase().strip_prefix("toc ")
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
            if loaded && e.kind() == "UnknownStyle" {
                return Err(error("UNKNOWN_STYLE", &path, e.to_string()));
            }
            return Err(error(e.kind(), &path, e.to_string()));
        }
    }
    Ok(())
}

/// `batch: false` takes the one-by-one reference path (what the tests compare against).
fn build_with(base: Option<&[u8]>, plan_text: &str, media: &[u8], batch: bool) -> Result<Vec<u8>> {
    let plan = plan::parse(plan_text)?;
    match (base, &plan.base) {
        (None, None) => {}
        (Some(bytes), Some(b)) if digest(bytes) == b.sha256 => {}
        _ => return Err(error("BaseMismatch", "/base", "the plan was made for a different base")),
    }
    if let Some(styles) = &plan.styles {
        check_styles(styles, base.is_some())?;
    }
    // ADR-0038 §4: turning even headers on would change the base's even pages, and it is not a load option.
    if base.is_some() && plan.settings.as_ref().is_some_and(|s| s.even_and_odd_headers.is_some()) {
        return Err(error("UnsupportedInUnit", "/settings/evenAndOddHeaders", "not a Document.load option"));
    }
    let media = split_media(&plan, media)?;
    let mut prepared = prepare(&plan)?;
    check_images(&prepared, &media)?;
    let mut doc = at(Document::from_bytes(Arc::<[u8]>::from(base.unwrap_or(BLANK))), "/base")?;
    // ADR-0038 §4 rule 4: an `even` story is refused unless the base already shows even pages differently.
    if base.is_some() && doc.even_and_odd_headers() != Some(true) {
        for (i, section) in plan.sections.iter().enumerate() {
            for (name, stories) in [("headers", &section.headers), ("footers", &section.footers)] {
                if stories.as_ref().is_some_and(|s| s.even.is_some()) {
                    return Err(error("EVEN_HEADERS_OFF", &format!("/sections/{i}/{name}/even"), "the base does not have w:evenAndOddHeaders"));
                }
            }
        }
    }
    if let Some(styles) = &plan.styles {
        apply_styles(&mut doc, styles, base.is_some())?;
    }
    // shortcut: section settings reach only a one-section base (format_section(0) would rewrite
    // the first of several); a loaded base is handled by `section_tail`.
    let needs_section = base.is_some() || plan.sections.len() > 1 || plan.sections.iter().any(|s| s.page.is_some() || s.kind.is_some()
        || s.title_page.is_some() || s.columns.is_some() || s.page_numbers.is_some() || s.headers.is_some() || s.footers.is_some());
    if needs_section && base.is_none() {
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
    set_lists(&mut prepared, &plan, &nums)?;
    // G11: the setting goes in before any edit, so a base with fields passes the stale-field gate.
    if plan.settings.as_ref().and_then(|s| s.update_fields) == Some(true) {
        at(doc.enable_update_fields_on_open(), "/settings/updateFields")?;
    }
    if let Some(on) = plan.settings.as_ref().and_then(|s| s.even_and_odd_headers) {
        at(doc.set_even_and_odd_headers(on), "/settings/evenAndOddHeaders")?;
    }
    // §4 rules 1-2: the base's last section moves into a break, so a loaded base always takes the section path.
    // After the updateFields opt-in, so a base with fields passes the same gate the edits see.
    let update_fields = plan.settings.as_ref().and_then(|s| s.update_fields) == Some(true);
    let tail = match base {
        Some(bytes) => Some(section_tail(&mut doc, bytes, update_fields)?),
        None => None,
    };
    if let Some(tail) = &tail && tail.carrier {
        prepared.add_carrier();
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
    // #859: one batch is linear; a loop of single appends re-walks the body each time. The batch
    // names the item and step that refuse, so no replay is needed to find the path. A base the
    // batch cannot place into (alternate content in the body, a section break at its end) takes
    // the one-by-one loop, which is quadratic but never writes twice.
    if base.is_some() && let Some(path) = prepared.notes.foot.iter().chain(&prepared.notes.end).find_map(|n| first_link(&n.nodes)) {
        ensure_hyperlink_style(&mut doc, path)?;
    }
    if let Some(nodes) = &prepared.nodes {
        // ADR-0038 du7: a body with a table is written block by block.
        write_tree(&mut doc, nodes, &prepared.notes, &media, base.is_none(), batch, &prepared.sections, needs_section.then_some(tail.as_ref()))?;
        return at(doc.to_bytes(), "");
    }
    // A paragraph with a hyperlink, field or bookmark is built item by item, so the whole plan then takes the loop.
    if base.is_some() && let Some(path) = prepared.paragraphs.iter().filter_map(|p| p.3.as_ref()).flatten().find_map(|i| match i {
        Item::Hyperlink { path, .. } => Some(path),
        _ => None,
    }) {
        ensure_hyperlink_style(&mut doc, path)?;
    }
    // #942: runs and note references only (a reference after a run, at most one after each) ride the batch too.
    let plain = prepared.paragraphs.iter().all(|p| p.3.as_deref().is_none_or(note_batchable));
    let start = doc.paragraph_count();
    let mut w = Written::new(&prepared.notes);
    if batch && plain && doc.can_append_paragraphs() {
        let items: Vec<_> = prepared.paragraphs.iter().map(|(_, style, p, items, _)| docx::NewParagraph {
            style: style.clone(),
            runs: items.as_deref().map_or_else(|| p.runs.clone(), |items| items.iter().filter_map(|i| if let Item::Run(r, _) = i { Some(r.clone()) } else { None }).collect()),
            ..p.clone()
        }).collect();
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
        write_batch_notes(&mut doc, &prepared, start, &mut w)?;
    } else {
        append_one_by_one(&mut doc, &prepared.paragraphs, &media, base.is_none(), &mut w)?;
    }
    // Section breaks and formats first: a structure edit refuses neighbours that hold fields.
    let ends: Vec<ParaRef> = prepared.ends.iter().map(|o| ParaRef::new(docx::StoryIndex::MAIN, start + o)).collect();
    finish_sections(&mut doc, &prepared.sections, &ends, needs_section.then_some(tail.as_ref()), &media, base.is_none())?;
    write_pages(&mut doc, &w.pages)?;
    let later = std::mem::take(&mut w.later);
    resolve_later(&mut doc, later, &prepared.notes, &w.noted, &media, base.is_none(), |doc| {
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
        Ok(())
    })?;
    at(doc.to_bytes(), "")
}

/// Runs and note references, each reference after a run and at most one after the same run (one after the
/// last run, or several at the end, are placed at the end): what `add_notes_at` places like the one-by-one loop.
fn note_batchable(items: &[Item]) -> bool {
    if !items.iter().all(|i| matches!(i, Item::Run(..) | Item::NoteRef { .. })) {
        return false;
    }
    let total = items.iter().filter(|i| matches!(i, Item::Run(..))).count();
    let (mut runs, mut last, mut prev) = (0, None, None::<&docx::NewRun>);
    for item in items {
        match item {
            Item::Run(r, _) => (runs, prev) = (runs + 1, Some(r)),
            _ if runs == 0 => return false,
            _ if runs < total && last == Some(runs) => return false,
            // `After` refuses a run that is not text only (page and column breaks, M1 of PR #993).
            _ if runs < total && !prev.is_some_and(|r| r.pieces.iter().all(|p| matches!(p, docx::RunPiece::Text(_) | docx::RunPiece::Tab | docx::RunPiece::Break(docx::BreakKind::Line)))) => return false,
            _ => last = Some(runs),
        }
    }
    true
}

/// The references of the batch-appended paragraphs, one `add_notes_at` for all (ids in plan order, as the loop).
fn write_batch_notes(doc: &mut Document, prepared: &Prepared, start: usize, w: &mut Written<'_>) -> Result<()> {
    let mut blocks: Vec<Vec<docx::NewParagraph>> = Vec::new();
    let mut at_ = Vec::new();
    for (k, (.., items, _)) in prepared.paragraphs.iter().enumerate() {
        let p = ParaRef::new(docx::StoryIndex::MAIN, start + k);
        let total = items.iter().flatten().filter(|i| matches!(i, Item::Run(..))).count();
        let mut runs = 0;
        for item in items.iter().flatten() {
            match item {
                Item::Run(..) => runs += 1,
                Item::NoteRef { path, endnote, key } => {
                    let (index, def) = prepared.notes.find(*endnote, key).expect("checked by check_refs");
                    blocks.push(note_blocks(def));
                    let pos = if runs == total { RunPosition::EndOf(p) } else { RunPosition::After(docx::RunRef::new(p, runs - 1)) };
                    at_.push((pos, *endnote, path, index));
                }
                _ => unreachable!("note_batchable"),
            }
        }
    }
    let batch: Vec<_> = at_.iter().zip(&blocks).map(|((at, endnote, ..), b)| docx::NoteItem { at: *at, endnote: *endnote, blocks: b }).collect();
    match doc.add_notes_at(&batch) {
        Ok(ids) => w.noted.extend(at_.iter().zip(ids).map(|((_, endnote, _, index), id)| (*endnote, *index, id))),
        Err(e) => return at(Err(e.error), at_[e.index].2),
    }
    Ok(())
}

/// The blocks a note is written with; the list and the items of a paragraph are written into the note afterwards (`write_notes`).
fn note_blocks(def: &NoteDef) -> Vec<docx::NewParagraph> {
    def.nodes.iter().map(|n| match n {
        Node::Para { style, new, .. } => docx::NewParagraph { style: style.clone(), list: None, ..new.clone() },
        _ => unreachable!("paragraphs only"),
    }).collect()
}

/// Checks each numbered paragraph against its list and stores `(numId, level)` in its
/// `NewParagraph`, so both append paths write it (M1 of PR #913: one re-index, not one per paragraph).
fn set_lists(prepared: &mut Prepared, plan: &Plan, nums: &[docx::NumId]) -> Result<()> {
    for note in prepared.notes.foot.iter_mut().chain(&mut prepared.notes.end) {
        set_node_lists(&mut note.nodes, plan, nums)?;
    }
    if let Some(nodes) = &mut prepared.nodes {
        return set_node_lists(nodes, plan, nums);
    }
    for (path, _, new, _, src) in prepared.paragraphs.iter_mut() {
        if let Some(p) = src {
            new.list = list_of(p, path, plan, nums)?;
        }
    }
    Ok(())
}

/// Section breaks, section formats and the headers and footers, once the body is in.
/// `needs_section`: `None` when no section work is due; `Some(tail)` for a loaded base (`tail`), `Some(None)` for a blank one.
fn finish_sections(doc: &mut Document, sections: &[SectionPrep], ends: &[ParaRef], needs_section: Option<Option<&Tail>>, media: &[&[u8]], blank: bool) -> Result<()> {
    let Some(tail) = needs_section else {
        return Ok(());
    };
    // A header or footer holds no note reference (`check_story`), so it needs no notes.
    let none = Notes::default();
    // §4 rule 1: the base's last section keeps its properties in a break at the end of the base; the appended
    // content then starts the section that keeps the body-level w:sectPr (restarts dropped by insert_section_break, rule 3).
    let offset = tail.map_or(0, |t| t.sections);
    if let Some(t) = tail {
        let end = ParaRef::new(docx::StoryIndex::MAIN, if t.carrier { t.start } else { t.start - 1 });
        at(doc.insert_section_break(end, docx::SectionBreak::NextPage), "/sections/0")?;
    }
    for (i, end) in ends.iter().enumerate() {
        at(doc.insert_section_break(*end, docx::SectionBreak::NextPage), &format!("/sections/{}", i + 1))?;
    }
    for (i, section) in sections.iter().enumerate() {
        // m1 (PR #846): a plan without section settings must not need a body-level w:sectPr.
        at(doc.format_section(offset + i, &section.format), &format!("/sections/{i}"))?;
        for story in &section.stories {
            let id = at(if story.header { doc.add_header(offset + i, story.kind) } else { doc.add_footer(offset + i, story.kind) }, &story.path)?;
            // Written as a body is, from the story's own first paragraph, with its own index tracker.
            let mut w = Written::new(&none);
            write_nodes(doc, &story.nodes, Some(ParaRef::new(id, 0)), false, media, blank, &mut w)?;
            write_pages(doc, &w.pages)?;
        }
    }
    Ok(())
}

/// A page field (no result run, as upstream writes it) replaces its anchor run. Right to left, so that the five runs of a
/// field do not move an anchor still to come; the anchors of one paragraph are in run order.
fn write_pages(doc: &mut Document, pages: &[PageRun]) -> Result<()> {
    for (p, index, spec, path) in pages.iter().rev() {
        let anchor = docx::RunRef::new(*p, *index);
        at(doc.replace_run_with_page_field(anchor, spec.clone()), path)?;
    }
    Ok(())
}

fn list_of(p: &plan::Paragraph, path: &str, plan: &Plan, nums: &[docx::NumId]) -> Result<Option<(docx::NumId, u8)>> {
    let Some(n) = p.p_pr.as_ref().and_then(|p| p.numbering.as_ref()) else { return Ok(None) };
    let path = format!("{path}/pPr/numbering");
    let id = nums.get(n.num).ok_or_else(|| error("InvalidPlan", &format!("{path}/num"), "unknown list"))?;
    if !plan.abstract_nums[plan.nums[n.num].definition].levels.iter().any(|l| l.ilvl.0 == n.ilvl.0) {
        return Err(error("InvalidPlan", &format!("{path}/ilvl"), "undefined level"));
    }
    Ok(Some((*id, n.ilvl.0 as u8)))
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

/// ADR-0038 §4: a loaded base resolves `Hyperlink` by its built-in name; a missing one is added with
/// upstream's definition, and an ambiguous or wrong-type match is refused.
fn ensure_hyperlink_style(doc: &mut Document, path: &str) -> Result<()> {
    let found: Vec<StyleKind> = doc.styles().filter(|s| s.name.is_some_and(|n| n.eq_ignore_ascii_case("hyperlink"))).map(|s| s.kind).collect();
    match found.as_slice() {
        [StyleKind::Character] => Ok(()),
        [] => {
            // §4: based on Default Paragraph Font, resolved by name, when the base has it.
            // Like Hyperlink above: several matches, or one of the wrong type, are refused.
            let dpfs: Vec<(StyleKind, String)> = doc.styles()
                .filter(|s| s.name.is_some_and(|n| n.eq_ignore_ascii_case("default paragraph font")))
                .map(|s| (s.kind, s.id.to_owned())).collect();
            let dpf = match dpfs.as_slice() {
                [] => None,
                [(StyleKind::Character, id)] => Some(id.clone()),
                _ => return Err(error("AmbiguousStyle", path, "the base's Default Paragraph Font style is ambiguous or not a character style")),
            };
            let spec = docx::StyleSpec {
                kind: StyleKind::Character, name: "Hyperlink", id: None, based_on: dpf.as_deref(), next: None, link: None,
                ui_priority: Some(99), semi_hidden: None, unhide_when_used: Some(true), quick_format: None,
                run: docx::RunFormat {
                    color: docx::Prop::Set(docx::Color::Rgb(0x05, 0x63, 0xC1)),
                    underline: docx::Prop::Set(docx::Underline::Single),
                    ..Default::default()
                },
                paragraph: Default::default(),
            };
            at(doc.add_builtin_style(&spec), path).map(drop)
        }
        _ => Err(error("AmbiguousStyle", path, "the base's Hyperlink style is ambiguous or not a character style")),
    }
}

/// The reference path of [`build`]: one paragraph at a time, each error at its own path. Hyperlinks to
/// a bookmark not yet written and every field wait until the whole plan is in, so they resolve
/// against the complete plan and base.
fn append_one_by_one<'a>(doc: &mut Document, paragraphs: &'a [Prepare], media: &[&[u8]], base_is_blank: bool, w: &mut Written<'a>) -> Result<()> {
    for (path, style, paragraph, items, _) in paragraphs {
        let index = at(doc.append_paragraph(""), path)?;
        let p: ParaRef = doc.paragraph(index).expect("just appended").para_ref();
        fill(doc, p, path, style.as_deref(), paragraph)?;
        if let Some(items) = items {
            apply_items(doc, p, items, media, base_is_blank, w)?;
        }
    }
    Ok(())
}

/// Style, format, runs and list of one new paragraph, each error at its own path.
fn fill(doc: &mut Document, p: ParaRef, path: &str, style: Option<&str>, paragraph: &docx::NewParagraph) -> Result<()> {
    if style.is_some() {
        at(doc.set_paragraph_style(p, style), &format!("{path}/style"))?;
    }
    at(doc.format_paragraph(p, &paragraph.format), &format!("{path}/pPr"))?;
    if !paragraph.runs.is_empty() {
        at(doc.insert_runs(RunPosition::EndOf(p), &paragraph.runs), &format!("{path}/inlines"))?;
    }
    if let Some((num, level)) = paragraph.list {
        at(doc.apply_list(p, num, level), &format!("{path}/pPr/numbering"))?;
    }
    Ok(())
}

/// A block of a body that has a table, resolved before the document is opened.
enum Node<'p> {
    /// `ends`: the last paragraph of a section that is not the last. `src` is `None` for the paragraph added to hold a break.
    Para { path: String, style: Option<String>, new: docx::NewParagraph, items: Option<Vec<Item>>, src: Option<&'p plan::Paragraph>, ends: bool },
    Toc(String, docx::TocSpec),
    Table { path: String, spec: docx::TableSpec, cells: Vec<(usize, usize, Vec<Node<'p>>)> },
}

fn nodes<'p>(blocks: &'p [plan::Block], root: &str, base: bool, names: &mut std::collections::HashSet<String>, top: bool) -> Result<Vec<Node<'p>>> {
    let mut out = Vec::with_capacity(blocks.len());
    for (i, block) in blocks.iter().enumerate() {
        let path = format!("{root}/{i}");
        out.push(match block {
            plan::Block::Paragraph(p) => {
                let (mut new, items) = p.new_paragraph(&path, names)?;
                let style = new.style.take();
                Node::Para { path, style, new, items, src: Some(p), ends: false }
            }
            // A TOC is placed by a paragraph at its own level; a cell has no such place.
            plan::Block::Toc(_) if !top => return Err(error("UnsupportedInUnit", &path, "a table of contents inside a table cell")),
            plan::Block::Toc(t) => Node::Toc(path.clone(), t.spec(base, &path)?),
            plan::Block::Table(t) => {
                let spec = t.spec(&path)?;
                let mut cells = Vec::new();
                for (r, c, children) in t.cells() {
                    cells.push((r, c, nodes(children, &format!("{path}/rows/{r}/cells/{c}/blocks"), base, names, false)?));
                }
                Node::Table { path, spec, cells }
            }
        });
    }
    Ok(out)
}

/// The items of every paragraph in the tree, cells included.
fn tree_items<'a>(nodes: &'a [Node], out: &mut Vec<&'a Item>) {
    for node in nodes {
        match node {
            Node::Para { items: Some(items), .. } => out.extend(items),
            Node::Table { cells, .. } => cells.iter().for_each(|(_, _, c)| tree_items(c, out)),
            _ => {}
        }
    }
}

fn set_node_lists(nodes: &mut [Node], plan: &Plan, nums: &[docx::NumId]) -> Result<()> {
    for node in nodes {
        match node {
            Node::Para { path, new, src: Some(src), .. } => new.list = list_of(src, path, plan, nums)?,
            Node::Table { cells, .. } => cells.iter_mut().try_for_each(|(_, _, c)| set_node_lists(c, plan, nums))?,
            Node::Toc(..) | Node::Para { .. } => {}
        }
    }
    Ok(())
}

fn first_link<'a>(nodes: &'a [Node]) -> Option<&'a str> {
    nodes.iter().find_map(|n| match n {
        Node::Para { items: Some(items), .. } => items.iter().find_map(|i| match i { Item::Hyperlink { path, .. } => Some(path.as_str()), _ => None }),
        Node::Table { cells, .. } => cells.iter().find_map(|(_, _, c)| first_link(c)),
        _ => None,
    })
}

/// A table of contents waiting for the whole body: `at` is a paragraph index and whether it goes after it.
struct TocAt<'a> {
    path: &'a str,
    spec: &'a docx::TocSpec,
    at: Option<(usize, bool)>,
}

/// Later items and TOCs hold paragraph indices, so an insertion shifts those at or after it.
struct Written<'a> {
    later: Vec<Later<'a>>,
    tocs: Vec<TocAt<'a>>,
    pages: Vec<PageRun>,
    /// The last paragraph of each section but the last (top level, so no later insertion moves it).
    ends: Vec<ParaRef>,
    notes: &'a Notes<'a>,
    /// Notes written so far: kind, index in the plan, id.
    noted: Vec<(bool, usize, docx::NoteId)>,
}

impl<'a> Written<'a> {
    fn new(notes: &'a Notes<'a>) -> Self {
        Written { later: Vec::new(), tocs: Vec::new(), pages: Vec::new(), ends: Vec::new(), notes, noted: Vec::new() }
    }
}

impl Written<'_> {
    fn shift(&mut self, from: usize, delta: usize) {
        for l in &mut self.later {
            if l.p.index() >= from {
                l.p = ParaRef::new(l.p.story(), l.p.index() + delta);
            }
        }
        for t in &mut self.tocs {
            if let Some((i, _)) = &mut t.at && *i >= from {
                *i += delta;
            }
        }
        for p in self.pages.iter_mut().map(|p| &mut p.0) {
            if p.index() >= from {
                *p = ParaRef::new(p.story(), p.index() + delta);
            }
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "the build's context, passed through")]
fn write_tree<'a>(doc: &mut Document, nodes: &'a [Node], notes: &'a Notes<'a>, media: &[&[u8]], blank: bool, batch: bool, sections: &[SectionPrep], needs_section: Option<Option<&Tail>>) -> Result<()> {
    if !blank && let Some(path) = first_link(nodes) {
        ensure_hyperlink_style(doc, path)?;
    }
    let mut w = Written::new(notes);
    // #945: a tree of runs and tables is one batch (one re-index); a plan the batch does not place like
    // `write_nodes` (or a document it refuses, which decides before writing anything) takes the loop.
    let batched = batch && doc.can_append_paragraphs() && blocks(nodes).is_some_and(|b| doc.append_blocks(&b).is_ok());
    if !batched {
        write_nodes(doc, nodes, None, true, media, blank, &mut w)?;
    }
    // Section breaks and formats first: a structure edit refuses neighbours that hold fields.
    finish_sections(doc, sections, &w.ends, needs_section, media, blank)?;
    write_pages(doc, &w.pages)?;
    let later = std::mem::take(&mut w.later);
    let noted = std::mem::take(&mut w.noted);
    resolve_later(doc, later, notes, &noted, media, blank, |doc| {
        // G10 scans the finished body. Several TOCs after the same paragraph go in last first.
        let mut i = 0;
        while i < w.tocs.len() {
            let mut j = i + 1;
            while j < w.tocs.len() && w.tocs[j].at == w.tocs[i].at && w.tocs[i].at.is_some_and(|(_, after)| after) {
                j += 1;
            }
            for k in (i..j).rev() {
                let (index, after) = w.tocs[k].at.expect("placed");
                let anchor = doc.paragraph(index).expect("placement paragraph").para_ref();
                let before = doc.paragraph_count();
                let place = if after { docx::Place::After(anchor) } else { docx::Place::Before(anchor) };
                at(doc.insert_table_of_contents(place, w.tocs[k].spec), w.tocs[k].path)?;
                w.shift(index + usize::from(after), doc.paragraph_count() - before);
            }
            i = j;
        }
        Ok(())
    })
}

/// The tree as blocks for `append_blocks`, when every paragraph is runs only and none ends a section or
/// is a table of contents (their anchors are paragraph indices `write_nodes` tracks).
fn blocks(nodes: &[Node]) -> Option<Vec<docx::NewBlock>> {
    nodes.iter().map(|n| match n {
        Node::Para { style, new, items, ends: false, .. } => {
            let runs = match items {
                None => new.runs.clone(),
                Some(items) => items.iter().map(|i| if let Item::Run(r, _) = i { Some(r.clone()) } else { None }).collect::<Option<_>>()?,
            };
            Some(docx::NewBlock::Paragraph(docx::NewParagraph { style: style.clone(), runs, ..new.clone() }))
        }
        Node::Table { spec, cells, .. } => {
            let cells = cells.iter().map(|(r, c, children)| Some((*r, *c, blocks(children)?))).collect::<Option<_>>()?;
            Some(docx::NewBlock::Table { spec: spec.clone(), cells })
        }
        _ => None,
    }).collect()
}

/// Resolve the deferred items of the body and the notes, with `toc` (G10) run on the finished body.
/// Main's order: body items, TOCs, then the notes' paragraphs and items (so bookmark ids are as before). Only when a body
/// link or PAGEREF names a bookmark that is not in the body (#959: one in a note) do the notes go in first.
fn resolve_later<'a>(doc: &mut Document, later: Vec<Later<'a>>, notes: &'a Notes<'a>, noted: &[(bool, usize, docx::NoteId)], media: &[&[u8]], blank: bool, toc: impl FnOnce(&mut Document) -> Result<()>) -> Result<()> {
    let names: Vec<String> = doc.bookmark_names().iter().map(|n| n.to_lowercase()).collect();
    let cross = later.iter().any(|l| match &l.what {
        What::Link { target: docx::HyperlinkTarget::Bookmark(n), .. } | What::Field(docx::FieldSpec::PageRef { bookmark: n, .. }) => !names.contains(&n.to_lowercase()),
        _ => false,
    });
    if cross {
        let mut all = later;
        all.extend(write_notes(doc, notes, noted, media, blank)?);
        apply_later(doc, &all, blank)?;
        toc(doc)
    } else {
        apply_later(doc, &later, blank)?;
        toc(doc)?;
        let in_notes = write_notes(doc, notes, noted, media, blank)?;
        apply_later(doc, &in_notes, blank)
    }
}

/// What a note's paragraphs need once the note exists (`add_*_blocks` takes runs only): their items and lists.
/// Runs before the caller's `apply_later` and the TOCs, neither of which adds a story, so no story is added after a note story's index is looked up.
/// Returns the notes' deferred items, for the caller's `apply_later`.
fn write_notes<'a>(doc: &mut Document, notes: &'a Notes<'a>, noted: &[(bool, usize, docx::NoteId)], media: &[&[u8]], blank: bool) -> Result<Vec<Later<'a>>> {
    if noted.iter().all(|(e, i, _)| notes.of(*e)[*i].nodes.iter().all(|n| matches!(n, Node::Para { items: None, new, .. } if new.list.is_none()))) {
        return Ok(Vec::new());
    }
    let mut paragraphs: std::collections::HashMap<(bool, String), Vec<ParaRef>> = std::collections::HashMap::new();
    for story in doc.stories().filter(|s| matches!(s.id().kind(), StoryKind::Footnotes | StoryKind::Endnotes)) {
        for para in story.paragraphs() {
            if let Container::Note { kind, id: Some(id), .. } = para.container() {
                paragraphs.entry((kind == StoryKind::Endnotes, id)).or_default().push(para.para_ref());
            }
        }
    }
    let mut w = Written::new(notes);
    for &(endnote, index, id) in noted {
        let def = &notes.of(endnote)[index];
        let refs = &paragraphs[&(endnote, id.0.to_string())];
        debug_assert_eq!(refs.len(), def.nodes.len());
        for (&p, node) in refs.iter().zip(&def.nodes) {
            let Node::Para { path, new, items, .. } = node else { unreachable!("paragraphs only") };
            if let Some(items) = items {
                apply_items(doc, p, items, media, blank, &mut w)?;
            }
            if let Some((num, level)) = new.list {
                at(doc.apply_list(p, num, level), &format!("{path}/pPr/numbering"))?;
            }
        }
    }
    Ok(w.later)
}

/// Keep one empty paragraph as the next insertion point (`anchor`). A paragraph consumes it, while a
/// table goes before it and shifts it right by the paragraphs the table added. Cells are written last
/// to first, so an earlier cell's paragraph index is not shifted by a later cell.
fn write_nodes<'a>(doc: &mut Document, nodes: &'a [Node], mut anchor: Option<ParaRef>, top: bool, media: &[&[u8]], blank: bool, w: &mut Written<'a>) -> Result<()> {
    let mut previous: Option<ParaRef> = None;
    let mut waiting: Vec<usize> = Vec::new();
    for node in nodes {
        let path = match node {
            Node::Toc(path, spec) => {
                w.tocs.push(TocAt { path, spec, at: None });
                waiting.push(w.tocs.len() - 1);
                continue;
            }
            Node::Para { path, .. } | Node::Table { path, .. } => path,
        };
        let p = if let Some(p) = anchor.take() {
            p
        } else if let Some(prev) = previous {
            let p = at(doc.insert_paragraph_with(docx::Place::After(prev), &docx::NewParagraph::default()), path)?;
            w.shift(prev.index() + 1, 1);
            p
        } else {
            ParaRef::new(docx::StoryIndex::MAIN, at(doc.append_paragraph(""), path)?)
        };
        match node {
            Node::Para { path, style, new, items, ends, .. } => {
                fill(doc, p, path, style.as_deref(), new)?;
                if let Some(items) = items {
                    apply_items(doc, p, items, media, blank, w)?;
                }
                if *ends {
                    w.ends.push(p);
                }
                for t in waiting.drain(..) {
                    w.tocs[t].at = Some((p.index(), false));
                }
                previous = Some(p);
            }
            Node::Table { path, spec, cells } => {
                for t in waiting.drain(..) {
                    let Some(prev) = previous else {
                        return Err(error("UnsupportedInUnit", w.tocs[t].path, "a table of contents directly before a table needs a paragraph before it"));
                    };
                    w.tocs[t].at = Some((prev.index(), true));
                }
                let before = story_count(doc, p);
                let inserted = at(doc.insert_table(docx::Place::Before(p), spec), path)?;
                let added = story_count(doc, p) - before;
                w.shift(p.index(), added);
                for (r, c, children) in cells.iter().rev() {
                    write_nodes(doc, children, Some(inserted.cells[*r][*c]), false, media, blank, w)?;
                }
                anchor = Some(ParaRef::new(p.story(), p.index() + (story_count(doc, p) - before)));
                previous = None;
            }
            Node::Toc(..) => unreachable!("continued above"),
        }
    }
    // TOCs at the end of the body: before the empty paragraph a table left, else after the last one,
    // where a second needs a paragraph of its own to keep plan order.
    if !waiting.is_empty() {
        let (index, after) = match (anchor, previous) {
            (Some(p), _) => (p.index(), false),
            (None, Some(prev)) if waiting.len() == 1 => (prev.index(), true),
            (None, Some(prev)) => {
                let p = at(doc.insert_paragraph_with(docx::Place::After(prev), &docx::NewParagraph::default()), w.tocs[waiting[0]].path)?;
                w.shift(prev.index() + 1, 1);
                (p.index(), false)
            }
            (None, None) => unreachable!("a body with a table has a paragraph"),
        };
        debug_assert!(top);
        for t in waiting {
            w.tocs[t].at = Some((index, after));
        }
    }
    Ok(())
}

fn story_count(doc: &Document, p: ParaRef) -> usize {
    doc.story_at(p.story()).expect("the story exists").paragraph_count()
}

/// Bytes of the paragraph's text so far (what a `Match` range counts).
fn text_len(doc: &Document, p: ParaRef) -> usize {
    doc.paragraph_at(p).expect("appended").text().len()
}

enum What<'a> {
    Link { text: &'a str, target: &'a docx::HyperlinkTarget, format: &'a Option<docx::RunFormat> },
    Field(&'a docx::FieldSpec),
}

/// A link or field waiting for the end of the build, at a text offset of its paragraph.
struct Later<'a> {
    p: ParaRef,
    path: &'a str,
    offset: usize,
    /// The paragraph's text length once its other items were in.
    len: usize,
    /// A bookmark marker sits at `offset` before this item in the plan.
    after_marker: bool,
    /// Images at `offset` that come before this item in the plan (they have no text, so they sit right after the run ending at `offset`).
    imgs_before: usize,
    what: What<'a>,
    /// For a link: how much its insertion grew the paragraph text (the stored text, so a `\r\n` counts as it is stored).
    grew: std::cell::Cell<usize>,
}

fn place_link(doc: &mut Document, pos: RunPosition, path: &str, what: &What, blank: bool) -> Result<()> {
    let What::Link { text, target, format } = what else { unreachable!("links only") };
    let run = at(doc.insert_hyperlink(pos, text, target), path)?;
    // ADR-0038 §4: only a blank base keeps upstream's unstyled link; ooxml-docx styles it otherwise.
    if blank {
        at(doc.set_run_style(run, None), path)?;
    }
    if let Some(format) = format {
        at(doc.format_run(run, format), &format!("{path}/inlines/0/rPr"))?;
    }
    Ok(())
}

/// A deferred item is written after the bookmark's end, so one inside a bookmark cannot keep its boundary.
fn unsupported_in_bookmark(path: &str) -> plan::BuildError {
    error("UnsupportedInUnit", path, "a field or a link to a later bookmark inside a bookmark is not supported in this unit")
}

/// A closed bookmark waiting to be added; `seq` is its place in plan order.
struct Pending<'a> {
    seq: usize,
    path: &'a str,
    name: &'a str,
    range: std::ops::Range<usize>,
}

fn flush_bookmarks(doc: &mut Document, p: ParaRef, pending: &mut Vec<Pending>) -> Result<()> {
    pending.sort_by_key(|b| b.seq);
    for b in pending.drain(..) {
        let text = doc.paragraph_at(p).expect("appended").text()[b.range.clone()].to_owned();
        let m = docx::Match { para: p, range: b.range, text, doc: doc.id(), generation: doc.generation(p), status: Ok(()) };
        at(doc.add_bookmark(b.name, docx::BookmarkRange::Match(&m)), &format!("{}/name", b.path))?;
    }
    Ok(())
}

/// One item at a time at the end of the paragraph. A bookmark is added when its content is complete.
/// A link to a bookmark that is not there yet, and every field, go to `later`.
fn apply_items<'a>(doc: &mut Document, p: ParaRef, items: &'a [Item], media: &[&[u8]], blank: bool, w: &mut Written<'a>) -> Result<()> {
    let Written { later, pages, notes, noted, .. } = w;
    // A paragraph with a page field holds no link, pageRef or seq (plan.rs), so each item is one run (a bookmark marker none).
    let mut runs = 0;
    let mut open: Vec<(&str, &str, usize, usize, usize)> = Vec::new();
    // Text offsets of the images so far: an image has no text, so it is placed by its offset and plan order.
    let mut imgs: Vec<usize> = Vec::new();
    // Closed bookmarks inside an open one wait, so ids follow plan order (outer first), as upstream's counter does.
    let mut pending: Vec<Pending> = Vec::new();
    let mut opened = 0;
    let mut markers: Vec<usize> = Vec::new();
    let first = later.len();
    for item in items {
        match item {
            Item::Run(run, path) => {
                at(doc.insert_runs(RunPosition::EndOf(p), std::slice::from_ref(run)), path)?;
                runs += 1;
            }
            Item::Page { path, spec, format } => {
                if !open.is_empty() {
                    return Err(unsupported_in_bookmark(path));
                }
                // An anchor run that takes the field's format; `write_pages` empties it and puts the field after it.
                let anchor = docx::NewRun { pieces: vec![docx::RunPiece::Text(" ".into())], format: format.clone(), ..Default::default() };
                at(doc.insert_runs(RunPosition::EndOf(p), &[anchor]), path)?;
                pages.push((p, runs, spec.clone(), path.clone()));
                runs += 1;
            }
            Item::Image { path, image } => {
                // A deferred item at this same offset would land after this image, against plan order.
                let at_offset = text_len(doc, p);
                if later[first..].iter().any(|l| l.offset == at_offset) {
                    return Err(error("UnsupportedInUnit", path, "an image right after a field or a link to a later bookmark, with no text between, is not supported in this unit"));
                }
                imgs.push(at_offset);
                let alt = image.alt.as_ref();
                let options = docx::ImageOptions {
                    size: docx::ImageSize::Emu { cx: image.cx.0 as u64, cy: image.cy.0 as u64 },
                    alt: alt.and_then(|a| a.description.as_deref()).unwrap_or(""),
                    name: Some(alt.and_then(|a| a.name.as_deref()).unwrap_or("")),
                    title: alt.and_then(|a| a.title.as_deref()),
                    rotation: image.rotation.map_or(0, |n| n.0 as i32),
                    flip_horizontal: image.flip_h.unwrap_or(false),
                    flip_vertical: image.flip_v.unwrap_or(false),
                };
                at(doc.insert_image_with(RunPosition::EndOf(p), media[image.media.0 as usize], &options), path)?;
                // An image is one run, so a page field after it keeps its run index.
                runs += 1;
            }
            Item::NoteRef { path, endnote, key } => {
                // A reference has no text, like an image: it is placed by offset and plan order, and a bookmark cannot end on it.
                let at_offset = text_len(doc, p);
                if later[first..].iter().any(|l| l.offset == at_offset) {
                    return Err(error("UnsupportedInUnit", path, "a note reference right after a field or a link to a later bookmark, with no text between, is not supported in this unit"));
                }
                imgs.push(at_offset);
                let (index, def) = notes.find(*endnote, key).expect("checked by check_refs");
                let blocks = note_blocks(def);
                let id = at(if *endnote { doc.add_endnote_blocks(RunPosition::EndOf(p), &blocks) } else { doc.add_footnote_blocks(RunPosition::EndOf(p), &blocks) }, path)?;
                noted.push((*endnote, index, id));
                runs += 1;
            }
            Item::Hyperlink { path, text, target, format } => {
                let known = match target {
                    docx::HyperlinkTarget::Bookmark(name) => doc.bookmark_names().iter().any(|n| n.to_lowercase() == name.to_lowercase()),
                    _ => true,
                };
                let what = What::Link { text, target, format };
                if !known && !open.is_empty() {
                    return Err(unsupported_in_bookmark(path));
                }
                if known {
                    place_link(doc, RunPosition::EndOf(p), path, &what, blank)?;
                } else {
                    let offset = text_len(doc, p);
                    later.push(Later { p, path, offset, len: 0, after_marker: markers.contains(&offset), imgs_before: imgs.iter().filter(|o| **o == offset).count(), what, grew: Default::default() });
                }
            }
            Item::Field { path, spec } => {
                if !open.is_empty() {
                    return Err(unsupported_in_bookmark(path));
                }
                let offset = text_len(doc, p);
                later.push(Later { p, path, offset, len: 0, after_marker: markers.contains(&offset), imgs_before: imgs.iter().filter(|o| **o == offset).count(), what: What::Field(spec), grew: Default::default() });
            }
            Item::Open { path, name } => {
                let offset = text_len(doc, p);
                markers.push(offset);
                open.push((path, name, offset, opened, imgs.len()));
                opened += 1;
            }
            Item::Close => {
                let (path, name, start, seq, img_from) = open.pop().expect("Open comes before Close");
                let end = text_len(doc, p);
                markers.push(end);
                // A bookmark is a text range; an image on its edge (or alone in it) would fall outside it.
                if imgs[img_from..].iter().any(|o| *o == start || *o == end) {
                    return Err(error("UnsupportedInUnit", &format!("{path}/inlines"), "an image or note reference at the start or end of a bookmark is not supported in this unit"));
                }
                if start == end {
                    return Err(error("InvalidPlan", &format!("{path}/inlines"), "a bookmark must cover text"));
                }
                pending.push(Pending { seq, path, name, range: start..end });
                if open.is_empty() {
                    flush_bookmarks(doc, p, &mut pending)?;
                }
            }
        }
    }
    let len = text_len(doc, p);
    for l in &mut later[first..] {
        l.len = len;
    }
    Ok(())
}

/// ooxml-docx refuses to add a run or hyperlink to a paragraph that already holds a field, so per
/// paragraph the links go in first, then the fields; each goes after the run that ends at its text
/// offset, right to left so the offsets still to come hold. An item at the end of the text goes at
/// the end of the paragraph, in plan order, so it lands after any bookmark end there. Elsewhere a
/// marker at the offset would end up on the wrong side of the item, so that is refused.
fn apply_later(doc: &mut Document, later: &[Later], blank: bool) -> Result<()> {
    // An unknown target is reported before any positional refusal.
    let names: Vec<String> = doc.bookmark_names().iter().map(|n| n.to_lowercase()).collect();
    for l in later {
        if let What::Link { target: docx::HyperlinkTarget::Bookmark(name), .. } = &l.what && !names.contains(&name.to_lowercase()) {
            return Err(error("UnknownBookmark", l.path, format!("no bookmark named {name}")));
        }
    }
    for group in later.chunk_by(|a, b| a.p == b.p) {
        let is_link = |l: &Later| matches!(l.what, What::Link { .. });
        for l in group {
            if l.offset < l.len && l.after_marker {
                return Err(error("UnsupportedInUnit", l.path, "a link or field right after a bookmark marker and before more text is not supported in this unit"));
            }
        }
        let tail_field = group.iter().position(|l| !is_link(l) && l.offset == l.len);
        if let Some(f) = tail_field && let Some(l) = group[f..].iter().find(|l| is_link(l) && l.offset == l.len) {
            return Err(error("UnsupportedInUnit", l.path, "a hyperlink cannot follow a field in this unit"));
        }
        for fields in [false, true] {
            let mut done = 0;
            let mine: Vec<(usize, &Later)> = group.iter().enumerate().filter(|(_, l)| is_link(l) != fields).collect();
            // tail items first, in plan order; the rest right to left
            for &(_, l) in mine.iter().filter(|(_, l)| l.offset == l.len) {
                place(doc, l, RunPosition::EndOf(l.p), blank)?;
                done += 1;
            }
            for &(i, l) in mine.iter().rev().filter(|(_, l)| l.offset != l.len) {
                let shift: usize = if fields {
                    group[..i].iter().map(|k| k.grew.get()).sum()
                } else {
                    0
                };
                let offset = l.offset + shift;
                let mut end = 0;
                let mut anchor = None;
                // Images at this offset have no text: skip the ones before this item, after the run that ends here
                // (at offset 0 they are the first runs).
                let mut skip = l.imgs_before;
                let mut past = offset == 0;
                for run in doc.paragraph_at(l.p).expect("appended").runs() {
                    let len = run.text().len();
                    end += len;
                    if len > 0 && end == offset {
                        anchor = Some(run.run_ref());
                        skip = l.imgs_before;
                        past = true;
                    } else if past && len == 0 && skip > 0 && end <= offset {
                        anchor = Some(run.run_ref());
                        skip -= 1;
                    }
                }
                let Some(anchor) = anchor else {
                    return Err(error("UnsupportedInUnit", l.path, "a link or field cannot come before the first text of its paragraph in this unit"));
                };
                place(doc, l, RunPosition::After(anchor), blank)?;
                done += 1;
            }
            debug_assert_eq!(done, mine.len());
        }
    }
    Ok(())
}

fn place(doc: &mut Document, l: &Later, pos: RunPosition, blank: bool) -> Result<()> {
    match &l.what {
        What::Field(spec) => at(doc.insert_dirty_field(pos, (*spec).clone()), l.path),
        link => {
            let before = text_len(doc, l.p);
            place_link(doc, pos, l.path, link, blank)?;
            l.grew.set(text_len(doc, l.p) - before);
            Ok(())
        }
    }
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
    fn base_with_part(part: &str, edit: impl Fn(String) -> String) -> Vec<u8> {
        base_parts(|name, xml| if name == part { edit(xml) } else { xml })
    }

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
        let (a, b) = (build_with(Some(&base), &text, &[], true).unwrap(), build_with(Some(&base), &text, &[], false).unwrap());
        assert_eq!(a, b, "batch and one-by-one write the same bytes");
        let xml = part(&a, "word/document.xml");
        let body = &xml[xml.find("<w:body>").unwrap()..];
        assert_eq!(body.matches("<w:numPr>").count(), 1, "{body}");
        // only the <w:p> holding the numPr is cut out: it is the appended one, not a base paragraph
        let at = body.find("<w:numPr>").unwrap();
        let start = [body[..at].rfind("<w:p>"), body[..at].rfind("<w:p ")].into_iter().flatten().max().unwrap();
        let p = &body[start..at + body[at..].find("</w:p>").unwrap()];
        assert!(p.contains("n0") && !p.contains("b0") && !p.contains("b1"), "{p}");
        assert!(!body.contains(r#"<w:numId w:val="1"/>"#), "the new paragraph must not point at the base's list 1: {body}");
        let numbering = part(&a, "word/numbering.xml");
        assert_eq!(numbering.matches("<w:abstractNum ").count(), 2, "{numbering}");
        assert!(numbering.contains(r#"w:abstractNumId="1""#) && numbering.contains(r#"<w:numFmt w:val="decimal"/>"#));
    }

    /// A numbered paragraph keeps its numPr when it also holds a hyperlink (the one-by-one path), on both bases.
    #[test]
    fn numbered_paragraph_with_a_hyperlink_keeps_its_numbering() {
        let paragraph = json!({"kind":"paragraph","pPr":{"numbering":{"num":0,"ilvl":0}},"inlines":[text_run("n0"), {"kind":"hyperlink","url":"https://a.b","inlines":[text_run("l")]}]});
        let blank = build(None, &bullet_plan("default-bullet-numbering", json!([[0, 1]]), json!([paragraph.clone()]), None)).unwrap();
        let xml = part(&blank, "word/document.xml");
        assert_eq!(xml.matches("<w:numPr>").count(), 1, "{xml}");
        assert!(xml.contains("<w:hyperlink "), "{xml}");
        let base = base_with(|x| x.replacen("<w:body>", "<w:body><w:p><w:r><w:t>b0</w:t></w:r></w:p>", 1));
        let loaded = build(Some(&base), &bullet_plan("default-bullet-numbering", json!([[0, 1]]), json!([paragraph]), Some(&base))).unwrap();
        let xml = part(&loaded, "word/document.xml");
        assert_eq!(xml.matches("<w:numPr>").count(), 1, "{xml}");
        let at = xml.find("<w:numPr>").unwrap();
        let end = at + xml[at..].find("</w:p>").unwrap();
        assert!(xml[at..end].contains("n0") && xml[at..end].contains("<w:hyperlink "), "{xml}");
    }

    /// m3 of PR #913: only the blank's own list is reused, and only for its reference name and the
    /// single level-0 override. A different name, or other overrides, get fresh ids.
    #[test]
    fn blank_bullet_is_reused_only_for_its_name_and_overrides() {
        let list_id = |name: &str, overrides: Value| {
            let text = bullet_plan(name, overrides, json!([numbered("x")]), None);
            let (a, b) = (build_with(None, &text, &[], true).unwrap(), build_with(None, &text, &[], false).unwrap());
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

    /// M1 of PR #937: several sections, a page field, a list and a TOC take the batch and the one-by-one path
    /// to the same bytes, and a section may end in a page field's paragraph.
    #[test]
    fn sections_match_single_append() {
        let mut input: Value = serde_json::from_str(&plan(json!([
            {"kind":"paragraph","inlines":[{"kind":"field","field":"page"}, run(1)]},
            {"kind":"toc","alias":"","switches":{},"fill":"cached","cachedEntries":[]},
        ]))).unwrap();
        input["sections"].as_array_mut().unwrap().push(json!({"blocks":[]}));
        input["sections"].as_array_mut().unwrap().push(json!({"blocks":[{"kind":"paragraph","inlines":[run(2)]}]}));
        let text = input.to_string();
        assert_eq!(build(None, &text).unwrap(), build_with(None, &text, &[], false).unwrap());
        let mut plain = input.clone();
        plain["sections"][0]["blocks"] = json!([{"kind":"paragraph","inlines":[run(0)]}]);
        let text = plain.to_string();
        assert_eq!(build(None, &text).unwrap(), build_with(None, &text, &[], false).unwrap());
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
        // notes: a paragraph with a reference takes the one-by-one loop in both modes, so both must agree on bytes and refusals
        let with_notes = |refs: Value, note: Value| {
            let mut p: Value = serde_json::from_str(&plan(json!([
                {"kind":"paragraph","inlines":[run(0), {"kind":"footnoteRef","key":"a"}, run(1), {"kind":"endnoteRef","key":"b"}, run(2)]},
                {"kind":"paragraph","inlines":refs},
            ]))).unwrap();
            p["footnotes"] = json!([{"key":"a","blocks":[{"kind":"paragraph","inlines":note}]}]);
            p["endnotes"] = json!([{"key":"b","blocks":[{"kind":"paragraph","inlines":[run(4)]}]}]);
            p.to_string()
        };
        let link = json!({"kind":"hyperlink","url":"https://example.com/","inlines":[run(6)]});
        plans.push((None, with_notes(json!([run(5)]), json!([run(3)]))));
        plans.push((None, with_notes(json!([{"kind":"footnoteRef","key":"a"}]), json!([run(3)]))));
        plans.push((None, with_notes(json!([{"kind":"footnoteRef","key":"zz"}]), json!([run(3)]))));
        plans.push((None, with_notes(json!([run(5)]), json!([run(3), link.clone()]))));
        for base in [&with_ac, &section_end] {
            plans.push((Some(base), with_notes(json!([run(5)]), json!([run(3)]))));
            plans.push((Some(base), with_notes(json!([run(5)]), json!([run(3), link.clone()]))));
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

    /// `n` paragraphs with one note each; `shape` is the inlines around the reference (`#` is the reference).
    fn noted_plan(n: usize, shape: &[&str], note: Value) -> String {
        let mut footnotes = Vec::new();
        let mut endnotes = Vec::new();
        let paragraphs: Vec<Value> = (0..n).map(|i| {
            let endnote = i % 3 == 2;
            let key = i.to_string();
            let refs = json!([{"kind": if endnote { "endnoteRef" } else { "footnoteRef" }, "key": key}]);
            (if endnote { &mut endnotes } else { &mut footnotes }).push(json!({"key":key,"blocks":[{"kind":"paragraph","inlines":[run(i)]}, {"kind":"paragraph","style":"Heading1","inlines":[run(i + 1)]}]}));
            let inlines: Vec<Value> = shape.iter().enumerate().flat_map(|(j, s)| match *s {
                "#" => refs.as_array().unwrap().clone(),
                "pb" => vec![json!({"kind":"break","type":"page"})],
                "cb" => vec![json!({"kind":"break","type":"column"})],
                "tab" => vec![json!({"kind":"tab"})],
                "lb" => vec![json!({"kind":"break","type":"line"})],
                _ => vec![run(j)],
            }).collect();
            json!({"kind":"paragraph","inlines":inlines})
        }).collect();
        let mut p: Value = serde_json::from_str(&plan(Value::Array(paragraphs))).unwrap();
        p["footnotes"] = Value::Array(footnotes);
        p["endnotes"] = Value::Array(endnotes);
        if !note.is_null() {
            p["footnotes"][0]["blocks"][0]["style"] = note;
        }
        p.to_string()
    }

    /// #942: references ride `add_notes_at` (after a run, at the end, several at the end) and the loop takes the
    /// rest (first in the paragraph, two after one run); both write the same bytes and refuse at the same path.
    #[test]
    fn notes_batch_matches_one_by_one() {
        for shape in [&["r", "#"][..], &["r", "#", "r"], &["r", "r", "#", "r", "#", "r"], &["r", "#", "#"], &["#", "r"], &["r", "#", "#", "r"], &["r", "#", "r", "#"], &["r", "pb", "#", "r"], &["r", "cb", "#", "r"], &["r", "tab", "#", "r"], &["r", "lb", "#", "r"], &["pb", "#", "r"], &["r", "pb", "#"], &["r", "pb", "r", "#", "r"]] {
            for bad in [Value::Null, json!("NoSuchStyle")] {
                let text = noted_plan(7, shape, bad);
                match (build_with(None, &text, &[], true), build_with(None, &text, &[], false)) {
                    (Ok(a), Ok(b)) => assert_eq!(a, b, "{shape:?}"),
                    (Err(a), Err(b)) => assert_eq!((a.code, a.path), (b.code, b.path), "{shape:?}"),
                    (a, b) => panic!("{shape:?}: {a:?} vs {b:?}"),
                }
            }
        }
    }

    /// #942: the body and the notes of a build with notes walk the story a constant number of times.
    #[test]
    fn noted_build_walks_the_story_a_constant_number_of_times() {
        let walks = |n: usize, batch: bool| {
            let text = noted_plan(n, &["r", "#", "r"], Value::Null);
            let before = docx::reindex_count();
            build_with(None, &text, &[], batch).unwrap();
            docx::reindex_count() - before
        };
        assert_eq!(walks(300, true), walks(10, true));
        assert!(walks(300, false) >= 300);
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
            build_with(None, &text, &[], batch).unwrap();
            docx::reindex_count() - before
        };
        assert_eq!(walks(1000, true), walks(10, true));
        let slow = walks(1000, false);
        assert!(slow >= 1000, "the reference path re-indexes per paragraph, got {slow}");
    }


    /// Text of a paragraph's XML in order: `<w:t>` texts, `<w:br/>` as `/`, fields as `[SEQ ..]`/`[PAGEREF ..]`.
    fn outline(xml: &str) -> String {
        let body = &xml[xml.find("<w:body>").unwrap()..];
        let mut out = String::new();
        let mut rest = body;
        while let Some(i) = rest.find('<') {
            let tag = &rest[i..];
            if let Some(t) = tag.strip_prefix("<w:t>").or_else(|| tag.strip_prefix("<w:t xml:space=\"preserve\">")) {
                out += &t[..t.find('<').unwrap()];
            } else if tag.starts_with("<w:br/>") {
                out += "/";
            } else if let Some(t) = tag.strip_prefix("<w:instrText xml:space=\"preserve\">") {
                out += &format!("[{}]", t[..t.find('<').unwrap()].trim());
            }
            rest = &tag[1..];
        }
        out
    }

    fn links_plan(inlines: Value) -> String {
        plan(json!([{"kind":"paragraph","inlines":inlines}]))
    }

    fn text_run(t: &str) -> Value {
        json!({"kind":"run","text":t})
    }

    /// du10: hyperlinks, bookmarks and dirty fields reach the package as upstream writes them.
    #[test]
    fn links_bookmarks_and_fields() {
        let text = plan(json!([
            {"kind":"paragraph","inlines":[
                {"kind":"bookmark","name":"outer","inlines":[text_run("Intro "),{"kind":"bookmark","name":"inner","inlines":[text_run("deep")]}]},
                {"kind":"hyperlink","url":"https://example.com/a?b=1&c=2","inlines":[{"kind":"run","text":"site","rPr":{"b":true}}]},
                {"kind":"hyperlink","anchor":"inner","inlines":[text_run("jump")]},
                text_run(" p."),
                {"kind":"field","field":"pageRef","bookmark":"outer","hyperlink":true},
                text_run(" fig "),
                {"kind":"field","field":"seq","identifier":"Figure"},
                {"kind":"field","field":"seq","identifier":"Table"},
                text_run("."),
            ]}
        ]));
        let out = build(None, &text).unwrap();
        assert_eq!(out, build(None, &text).unwrap());
        let xml = part(&out, "word/document.xml");
        assert!(xml.contains(r#"w:name="inner""#), "{xml}");
        assert!(xml.contains(r#"w:name="outer""#), "{xml}");
        assert!(xml.contains(r#"w:anchor="inner""#), "{xml}");
        assert!(xml.contains(r#"PAGEREF "outer" \h"#), "{xml}");
        assert!(xml.contains(r#"SEQ "Figure""#), "{xml}");
        assert_eq!(xml.matches(r#"w:dirty="true""#).count(), 3, "{xml}");
        // fields keep their place among the runs, though they are added last
        let at = |needle: &str| xml.find(needle).unwrap_or_else(|| panic!("{needle} in {xml}"));
        assert!(at(" p.") < at("PAGEREF") && at("PAGEREF") < at(" fig ") && at(" fig ") < at("SEQ \"Figure") && at("SEQ \"Figure") < at("SEQ \"Table") && at("SEQ \"Table") < at("<w:t>.</w:t>"), "{xml}");
        // a blank base keeps upstream's unstyled link
        assert!(!xml.contains("w:rStyle"), "{xml}");
        let rels = part(&out, "word/_rels/document.xml.rels");
        assert!(rels.contains("https://example.com/a?b=1&amp;c=2") && rels.contains("External"), "{rels}");
        // settings change only when asked
        assert!(!part(&out, "word/settings.xml").contains("updateFields"));
        let asked = text.replacen("\"sections\"", "\"settings\":{\"updateFields\":true},\"sections\"", 1);
        let out = build(None, &asked).unwrap();
        assert!(part(&out, "word/settings.xml").contains(r#"<w:updateFields w:val="true"/>"#));
        let off = text.replacen("\"sections\"", "\"settings\":{\"updateFields\":false},\"sections\"", 1);
        assert!(!part(&build(None, &off).unwrap(), "word/settings.xml").contains("updateFields"));
    }

    /// #931 M1/R1: a field after a link added later lands where the plan puts it, however the link text is stored.
    #[test]
    fn field_after_deferred_link_keeps_its_place() {
        for (text, shown) in [("B", "AB"), ("B\r\n", "AB/"), ("B\u{e9}", "AB\u{e9}")] {
            let plan = plan(json!([
                {"kind":"paragraph","inlines":[text_run("A"), {"kind":"hyperlink","anchor":"later","inlines":[text_run(text)]}, text_run("C"),
                    {"kind":"field","field":"seq","identifier":"F"}, text_run("D")]},
                {"kind":"paragraph","inlines":[{"kind":"bookmark","name":"later","inlines":[text_run("x")]}]},
            ]));
            let xml = part(&build(None, &plan).unwrap(), "word/document.xml");
            assert!(outline(&xml).starts_with(&format!("{shown}C[SEQ \"F\"]D")), "{text:?}: {xml}");
        }
    }

    /// #931 M2 (R3, R4) and m1: a loaded base without a Hyperlink style gets one, based on its Default
    /// Paragraph Font; an ambiguous Hyperlink or Default Paragraph Font is refused.
    #[test]
    fn hyperlink_style_in_a_loaded_base() {
        let without = |what: &str| {
            let what = what.to_owned();
            move |x: String| {
                let at = x.find(&format!("<w:style w:type=\"character\" w:styleId=\"{what}\"")).unwrap();
                let end = at + x[at..].find("</w:style>").unwrap() + "</w:style>".len();
                format!("{}{}", &x[..at], &x[end..])
            }
        };
        let run_with = |base: &[u8]| {
            links_plan(json!([text_run("x"), {"kind":"hyperlink","url":"https://a.b","inlines":[text_run("l")]}]))
                .replacen("\"base\":null", &format!("\"base\":{{\"sha256\":\"{}\"}}", digest(base)), 1)
        };
        let style = |out: &[u8]| {
            let s = part(out, "word/styles.xml");
            let at = s.find("w:styleId=\"Hyperlink\"").unwrap_or_else(|| panic!("no Hyperlink style: {s}"));
            s[at..at + s[at..].find("</w:style>").unwrap()].to_owned()
        };
        // Default Paragraph Font under another id: the new style is based on it
        let renamed = base_with_part("word/styles.xml", |x| without("Hyperlink")(x).replace("w:styleId=\"DefaultParagraphFont\"", "w:styleId=\"DPF1\""));
        let out = build(Some(&renamed), &run_with(&renamed)).unwrap();
        assert!(style(&out).contains("<w:basedOn w:val=\"DPF1\"/>"), "{}", style(&out));
        assert!(part(&out, "word/document.xml").contains("w:rStyle w:val=\"Hyperlink\""));
        // neither style: added without basedOn
        let neither = base_with_part("word/styles.xml", |x| without("DefaultParagraphFont")(without("Hyperlink")(x)));
        let out = build(Some(&neither), &run_with(&neither)).unwrap();
        assert!(!style(&out).contains("basedOn"), "{}", style(&out));
        // two Hyperlink styles, or two Default Paragraph Fonts when Hyperlink is missing: refused
        let twice = |x: String, id: &str| {
            let at = x.find(&format!("<w:style w:type=\"character\" w:styleId=\"{id}\"")).unwrap();
            let end = at + x[at..].find("</w:style>").unwrap() + "</w:style>".len();
            let copy = x[at..end].replacen(&format!("w:styleId=\"{id}\""), "w:styleId=\"Copy\"", 1).replace(" w:default=\"1\"", "");
            format!("{}{}", &x[..end], x[end..].replacen("</w:styles>", &format!("{copy}</w:styles>"), 1))
        };
        let two_links = base_with_part("word/styles.xml", |x| twice(x, "Hyperlink"));
        let two_dpf = base_with_part("word/styles.xml", |x| twice(without("Hyperlink")(x), "DefaultParagraphFont"));
        for base in [&two_links, &two_dpf] {
            let e = build(Some(base), &run_with(base)).unwrap_err();
            assert_eq!((e.code, e.path), ("AmbiguousStyle", "/sections/0/blocks/0/inlines/1".into()));
        }
    }

    /// du11: a link in a note is held to the same Hyperlink-style rule as one in the body (an ambiguous base is refused, at the link).
    #[test]
    fn a_link_in_a_note_follows_the_hyperlink_style_rule() {
        let two = base_with_part("word/styles.xml", |x| {
            let at = x.find("<w:style w:type=\"character\" w:styleId=\"Hyperlink\"").unwrap();
            let end = at + x[at..].find("</w:style>").unwrap() + "</w:style>".len();
            let copy = x[at..end].replacen("w:styleId=\"Hyperlink\"", "w:styleId=\"Copy\"", 1);
            format!("{}{}", &x[..end], x[end..].replacen("</w:styles>", &format!("{copy}</w:styles>"), 1))
        });
        let mut p: Value = serde_json::from_str(&plan(json!([{"kind":"paragraph","inlines":[run(0), {"kind":"footnoteRef","key":"a"}]}]))).unwrap();
        p["footnotes"] = json!([{"key":"a","blocks":[{"kind":"paragraph","inlines":[{"kind":"hyperlink","url":"https://example.com/","inlines":[run(1)]}]}]}]);
        p["base"] = json!({"sha256": digest(&two)});
        let e = build(Some(&two), &p.to_string()).unwrap_err();
        assert_eq!((e.code, e.path), ("AmbiguousStyle", "/footnotes/0/blocks/0/inlines/0".into()));
    }

    /// #931 M2 (R2): a link's run keeps its formatting, whether added in order or later.
    #[test]
    fn link_run_keeps_its_format() {
        let bold = |anchor: &str| json!({"kind":"hyperlink","anchor":anchor,"inlines":[{"kind":"run","text":"l","rPr":{"b":true}}]});
        let plan = plan(json!([
            {"kind":"paragraph","inlines":[{"kind":"bookmark","name":"known","inlines":[text_run("k")]}, bold("known")]},
            {"kind":"paragraph","inlines":[text_run("x"), bold("later"), text_run("y"), bold("here")]},
            {"kind":"paragraph","inlines":[{"kind":"bookmark","name":"later","inlines":[text_run("z")]}]},
            {"kind":"paragraph","inlines":[{"kind":"bookmark","name":"here","inlines":[text_run("w")]}]},
        ]));
        let xml = part(&build(None, &plan).unwrap(), "word/document.xml");
        let links: Vec<&str> = xml.split("<w:hyperlink ").skip(1).map(|h| &h[..h.find("</w:hyperlink>").unwrap()]).collect();
        assert_eq!(links.len(), 3, "{xml}");
        assert!(links.iter().all(|l| l.contains("<w:b/>")), "{xml}");
    }

    /// #931 m3: bookmark ids follow plan order, nested ones included (du-common).
    #[test]
    fn bookmark_ids_follow_plan_order() {
        let bm = |name: &str, inner: Vec<Value>| json!({"kind":"bookmark","name":name,"inlines":inner});
        let ids = |inlines: Value| {
            let xml = part(&build(None, &links_plan(inlines)).unwrap(), "word/document.xml");
            xml.split("<w:bookmarkStart ").skip(1).map(|s| {
                let attr = |k: &str| { let at = s.find(k).unwrap() + k.len(); s[at..at + s[at..].find('"').unwrap()].to_owned() };
                (attr("w:name=\""), attr("w:id=\""))
            }).collect::<Vec<_>>()
        };
        let want = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(ids(json!([bm("o", vec![text_run("A"), bm("i", vec![text_run("B")]), text_run("C")])])), want(&[("o", "1"), ("i", "2")]));
        assert_eq!(ids(json!([bm("o", vec![bm("i", vec![text_run("B")])])])), want(&[("o", "1"), ("i", "2")]));
        assert_eq!(ids(json!([bm("a", vec![bm("b", vec![text_run("B")]), bm("c", vec![text_run("C")])]), bm("d", vec![text_run("D")])])),
            want(&[("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")]));
    }

    /// du10: every refusal names its code and path, and returns no bytes.
    #[test]
    fn link_refusals() {
        let bm = |name: &str, t: &str| json!({"kind":"bookmark","name":name,"inlines":[text_run(t)]});
        let code = |inlines: Value| {
            let e = build(None, &links_plan(inlines)).unwrap_err();
            (e.code, e.path)
        };
        assert_eq!(code(json!([bm("a", "x"), bm("A", "y")])), ("BookmarkExists", "/sections/0/blocks/0/inlines/1/name".into()));
        assert_eq!(code(json!([{"kind":"hyperlink","anchor":"nope","inlines":[text_run("x")]}])), ("UnknownBookmark", "/sections/0/blocks/0/inlines/0".into()));
        // an unknown target wins over a positional refusal
        assert_eq!(code(json!([{"kind":"hyperlink","anchor":"missing","inlines":[text_run("x")]}, text_run(" suffix")])), ("UnknownBookmark", "/sections/0/blocks/0/inlines/0".into()));
        // references resolve against the whole plan: a link or PAGEREF may come before its bookmark
        let forward = plan(json!([
            {"kind":"paragraph","inlines":[text_run("t"), {"kind":"hyperlink","anchor":"later","inlines":[text_run("x")]}, text_run("u"), {"kind":"field","field":"pageRef","bookmark":"later"}]},
            {"kind":"paragraph","inlines":[bm("later", "x")]},
        ]));
        let xml = part(&build(None, &forward).unwrap(), "word/document.xml");
        assert!(xml.contains(r#"w:anchor="later""#) && xml.contains(r#"PAGEREF "later""#), "{xml}");
        build(None, &links_plan(json!([text_run("t"), {"kind":"field","field":"pageRef","bookmark":"later"}, bm("later", "x")]))).unwrap();
        build(None, &links_plan(json!([text_run("t"), {"kind":"hyperlink","anchor":"later","inlines":[text_run("l")]}, text_run("m"), bm("later", "x")]))).unwrap();
        // marker order is kept: a field after a bookmark follows its end; one that cannot is refused
        let xml = part(&build(None, &links_plan(json!([bm("a", "X"), {"kind":"field","field":"seq","identifier":"Figure"}]))).unwrap(), "word/document.xml");
        let at = |needle: &str| xml.find(needle).unwrap_or_else(|| panic!("{needle} in {xml}"));
        assert!(at("<w:bookmarkEnd") < at("SEQ \"Figure"), "{xml}");
        assert_eq!(code(json!([bm("a", "X"), {"kind":"field","field":"seq","identifier":"Figure"}, text_run("after")])), ("UnsupportedInUnit", "/sections/0/blocks/0/inlines/1".into()));
        // a deferred item inside a bookmark would land after its end
        assert_eq!(code(json!([json!({"kind":"bookmark","name":"a","inlines":[text_run("X"), {"kind":"field","field":"seq","identifier":"Figure"}]})])).0, "UnsupportedInUnit");
        assert_eq!(code(json!([{"kind":"hyperlink","url":"x","anchor":"y","inlines":[text_run("x")]}])).0, "InvalidPlan");
        assert_eq!(code(json!([{"kind":"hyperlink","url":"https://a.b","inlines":[text_run("x"), text_run("y")]}])).0, "UnsupportedInUnit");
        assert_eq!(code(json!([{"kind":"hyperlink","url":"no scheme","inlines":[text_run("x")]}])).0, "InvalidValue");
        assert_eq!(code(json!([{"kind":"field","field":"page"}, {"kind":"hyperlink","url":"https://a.b","inlines":[text_run("x")]}])), ("UnsupportedInUnit", "/sections/0/blocks/0/inlines/0".into()));
        // ooxml-docx cannot add runs after a field, nor a field right after a hyperlink or before the first text
        assert_eq!(code(json!([{"kind":"field","field":"seq","identifier":"F"}, text_run("x")])), ("UnsupportedInUnit", "/sections/0/blocks/0/inlines/0".into()));
        assert_eq!(code(json!([bm("h", "x"), {"kind":"hyperlink","url":"https://a.b","inlines":[text_run("y")]}, {"kind":"field","field":"pageRef","bookmark":"h"}, text_run("z")])).0, "UnsupportedContext");
        assert_eq!(code(json!([{"kind":"field","field":"toc"}])).0, "InvalidPlan");
        assert_eq!(code(json!([{"kind":"field","field":"seq"}])).0, "InvalidPlan");
        assert_eq!(code(json!([{"kind":"field","field":"seq","identifier":"1bad"}])).0, "InvalidValue");
        assert_eq!(code(json!([{"kind":"bookmark","name":"e","inlines":[]}])).0, "InvalidPlan");
        assert_eq!(code(json!([bm("bad name", "x")])).0, "InvalidValue");
        // a name the base already has
        let base = build(None, &links_plan(json!([bm("have", "x")]))).unwrap();
        let again = links_plan(json!([bm("Have", "y")])).replacen("\"base\":null", &format!("\"base\":{{\"sha256\":\"{}\"}}", digest(&base)), 1);
        assert_eq!(build(Some(&base), &again).unwrap_err().code, "BookmarkExists");
    }

    /// #959: names resolve across the body and the notes, both ways; duplicates and unknown names are refused.
    #[test]
    fn links_cross_body_and_notes() {
        let bm = |name: &str, t: &str| json!({"kind":"bookmark","name":name,"inlines":[text_run(t)]});
        let link = |a: &str| json!({"kind":"hyperlink","anchor":a,"inlines":[text_run("go")]});
        let pageref = |a: &str| json!({"kind":"field","field":"pageRef","bookmark":a});
        let with = |body: Value, foot: Value, end: Value| {
            let mut p: Value = serde_json::from_str(&plan(json!([
                {"kind":"paragraph","inlines":[text_run("a"), {"kind":"footnoteRef","key":"f"}, text_run("b"), {"kind":"endnoteRef","key":"e"}, text_run("c")]},
                {"kind":"paragraph","inlines":body},
            ]))).unwrap();
            p["footnotes"] = json!([{"key":"f","blocks":[{"kind":"paragraph","inlines":foot}]}]);
            p["endnotes"] = json!([{"key":"e","blocks":[{"kind":"paragraph","inlines":end}]}]);
            p.to_string()
        };
        let parts = |text: &str| {
            let b = build(None, text).unwrap();
            assert_eq!(b, build_with(None, text, &[], false).unwrap(), "batch and loop agree");
            (part(&b, "word/document.xml"), part(&b, "word/footnotes.xml"), part(&b, "word/endnotes.xml"))
        };
        // body -> note bookmark (link and PAGEREF), in both kinds of note
        let (doc, foot, end) = parts(&with(json!([link("nf"), pageref("ne")]), json!([bm("nf", "x")]), json!([bm("ne", "y")])));
        assert!(doc.contains(r#"w:anchor="nf""#) && doc.contains(r#"PAGEREF "ne""#), "{doc}");
        assert!(foot.contains(r#"w:name="nf""#) && end.contains(r#"w:name="ne""#), "{foot}{end}");
        // note -> body bookmark, and note -> other note
        let (_, foot, end) = parts(&with(json!([bm("b", "z")]), json!([link("b"), pageref("b")]), json!([link("b")])));
        assert!(foot.contains(r#"w:anchor="b""#) && foot.contains(r#"PAGEREF "b""#) && end.contains(r#"w:anchor="b""#), "{foot}{end}");
        let (_, foot, end) = parts(&with(json!([text_run("t")]), json!([link("ne")]), json!([bm("ne", "y")])));
        assert!(foot.contains(r#"w:anchor="ne""#) && end.contains(r#"w:name="ne""#), "{foot}{end}");
        // refusals: no bytes, at the later copy (body first, then footnotes, then endnotes)
        let code = |text: String| { let e = build(None, &text).unwrap_err(); (e.code, e.path) };
        assert_eq!(code(with(json!([bm("d", "x")]), json!([bm("D", "y")]), json!([text_run("e")]))), ("BookmarkExists", "/footnotes/0/blocks/0/inlines/0/name".into()));
        assert_eq!(code(with(json!([text_run("t")]), json!([bm("d", "y")]), json!([bm("d", "z")]))), ("BookmarkExists", "/endnotes/0/blocks/0/inlines/0/name".into()));
        assert_eq!(code(with(json!([link("nope")]), json!([bm("a", "y")]), json!([text_run("e")]))), ("UnknownBookmark", "/sections/0/blocks/1/inlines/0".into()));
        assert_eq!(code(with(json!([text_run("t")]), json!([pageref("nope")]), json!([text_run("e")]))).0, "UnknownBookmark");
    }

    /// #1011 M2: the same, with a table in the body (the table path of `write_tree`, or the loop if a batch does not place it).
    #[test]
    fn links_cross_body_and_notes_with_a_table() {
        let bm = |name: &str, t: &str| json!({"kind":"bookmark","name":name,"inlines":[text_run(t)]});
        let link = |a: &str| json!({"kind":"hyperlink","anchor":a,"inlines":[text_run("go")]});
        let pageref = |a: &str| json!({"kind":"field","field":"pageRef","bookmark":a});
        let para = |inlines: Value| json!({"kind":"paragraph","inlines":inlines});
        let mut p: Value = serde_json::from_str(&plan(json!([
            para(json!([text_run("a"), {"kind":"footnoteRef","key":"f"}, text_run("b"), {"kind":"endnoteRef","key":"e"}, text_run("c")])),
            grid(vec![vec![para(json!([text_run("p"), link("nf"), pageref("ne")])), para(json!([bm("tb", "cell")]))]]),
            para(json!([text_run("after")])),
        ]))).unwrap();
        p["footnotes"] = json!([{"key":"f","blocks":[para(json!([bm("nf", "x"), text_run("m"), link("tb")]))]}]);
        p["endnotes"] = json!([{"key":"e","blocks":[para(json!([bm("ne", "y"), text_run("m"), pageref("tb"), link("nf")]))]}]);
        let text = p.to_string();
        let b = build(None, &text).unwrap();
        assert_eq!(b, build_with(None, &text, &[], false).unwrap(), "batch and loop agree");
        let (doc, foot, end) = (part(&b, "word/document.xml"), part(&b, "word/footnotes.xml"), part(&b, "word/endnotes.xml"));
        assert!(doc.contains(r#"w:anchor="nf""#) && doc.contains(r#"PAGEREF "ne""#), "{doc}");
        assert!(foot.contains(r#"w:anchor="tb""#) && end.contains(r#"PAGEREF "tb""#) && end.contains(r#"w:anchor="nf""#), "{foot}{end}");
    }

    /// #1011 round 2 M1: a body PAGEREF alone (no body link) to a note's bookmark, flat and in a table cell.
    #[test]
    fn pageref_alone_reaches_a_note_bookmark() {
        let pageref = |a: &str| json!({"kind":"field","field":"pageRef","bookmark":a});
        let para = |inlines: Value| json!({"kind":"paragraph","inlines":inlines});
        let fnref = para(json!([text_run("a"), {"kind":"footnoteRef","key":"f"}]));
        let note = json!([{"key":"f","blocks":[para(json!([{"kind":"bookmark","name":"nf","inlines":[text_run("x")]}]))]}]);
        for blocks in [
            json!([fnref.clone(), para(json!([text_run("p"), pageref("nf")]))]),
            json!([fnref.clone(), grid(vec![vec![para(json!([text_run("p"), pageref("nf")]))]]), para(json!([text_run("z")]))]),
        ] {
            let mut p: Value = serde_json::from_str(&plan(blocks)).unwrap();
            p["footnotes"] = note.clone();
            let text = p.to_string();
            let b = build(None, &text).unwrap();
            assert_eq!(b, build_with(None, &text, &[], false).unwrap(), "batch and loop agree");
            assert!(part(&b, "word/document.xml").contains(r#"PAGEREF "nf""#));
            assert!(part(&b, "word/footnotes.xml").contains(r#"w:name="nf""#));
        }
    }

    /// #1011 M1: without a link that crosses stories, a TOC's `_Toc` bookmarks get their ids before a note's bookmark, as before #959.
    #[test]
    fn toc_ids_come_before_note_bookmark_ids() {
        let mut p: Value = serde_json::from_str(&plan(json!([
            {"kind":"paragraph","style":"Heading1","inlines":[text_run("H"), {"kind":"footnoteRef","key":"f"}]},
            {"kind":"toc","alias":"","switches":{},"fill":"fromHeadings"},
        ]))).unwrap();
        p["footnotes"] = json!([{"key":"f","blocks":[{"kind":"paragraph","inlines":[{"kind":"bookmark","name":"nb","inlines":[text_run("x")]}]}]}]);
        let b = build(None, &p.to_string()).unwrap();
        let id_of = |xml: &str, name: &str| {
            let at = xml.find(&format!("w:name=\"{name}\"")).unwrap_or_else(|| panic!("{name} in {xml}"));
            let tag = &xml[xml[..at].rfind("<w:bookmarkStart").unwrap()..at + 40];
            let v = &tag[tag.find("w:id=\"").unwrap() + 6..];
            v[..v.find('"').unwrap()].parse::<u32>().unwrap()
        };
        let (doc, foot) = (part(&b, "word/document.xml"), part(&b, "word/footnotes.xml"));
        let toc = id_of(&doc, "_Toc1");
        assert!(toc < id_of(&foot, "nb"), "{doc}{foot}");
    }

    /// #1017: a field in the paragraph right after a TOC (or in a table cell after one) must not refuse the TOC.
    #[test]
    fn field_right_after_a_toc_builds() {
        let toc = json!({"kind":"toc","alias":"","switches":{},"fill":"fromHeadings"});
        let head = json!({"kind":"paragraph","style":"Heading1","inlines":[text_run("H")]});
        let page = json!({"kind":"field","field":"page"});
        let pageref = json!({"kind":"field","field":"pageRef","bookmark":"bm"});
        let target = json!({"kind":"paragraph","inlines":[{"kind":"bookmark","name":"bm","inlines":[text_run("t")]}]});
        let after = |f: &Value| json!({"kind":"paragraph","inlines":[text_run("p "), f]});
        let table = |f: &Value| json!({"kind":"table","columnWidths":[1000],"rows":[{"header":false,"cantSplit":false,"cells":[{"span":1,"vMerge":null,"blocks":[after(f)]}]}]});
        let cases = [
            ("page", json!([head, toc, after(&page)])),
            ("pageref", json!([head, toc, after(&pageref), target])),
            ("page at start", json!([toc, after(&page)])),
            ("two tocs", json!([head, toc, toc, after(&page)])),
            ("field before and after", json!([after(&page), toc, after(&page)])),
            ("field before only", json!([after(&page), toc])),
            ("cell", json!([head, toc, table(&page)])),
        ];
        for (name, blocks) in cases {
            let text = plan(blocks);
            match (build_with(None, &text, &[], true), build_with(None, &text, &[], false)) {
                (Ok(a), Ok(b)) => assert_eq!(a, b, "{name}: batch and loop agree"),
                (a, b) => panic!("{name}: {:?} / {:?}", a.err(), b.err()),
            }
        }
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

    fn grid(cells: Vec<Vec<Value>>) -> Value {
        let row: Vec<Value> = cells.into_iter().map(|blocks| json!({"span":1,"blocks":blocks})).collect();
        json!({"kind":"table","columnWidths":vec![1000; row.len()],"rows":[{"header":false,"cantSplit":false,"cells":row}]})
    }

    /// M1 of PR #940: paragraphs in cells and after tables take main's list, link and bookmark paths,
    /// and a later paragraph's index is not shifted by the cells written before it.
    #[test]
    fn table_bodies_carry_lists_and_items() {
        let linked = |t: &str| json!({"kind":"paragraph","inlines":[text_run(t), {"kind":"hyperlink","anchor":"later","inlines":[text_run("there")]}]});
        let target = json!({"kind":"paragraph","inlines":[{"kind":"bookmark","name":"later","inlines":[text_run("x")]}]});
        let inner = grid(vec![vec![json!({"kind":"paragraph","inlines":[text_run("n")]})]]);
        let blocks = json!([numbered("a"), grid(vec![vec![numbered("c0"), inner, linked("l0")], vec![linked("l1")], vec![numbered("c2")]]), target, numbered("z")]);
        let text = bullet_plan("default-bullet-numbering", json!([[0, 1]]), blocks, None);
        let xml = part(&build(None, &text).unwrap(), "word/document.xml");
        assert_eq!(xml.matches("<w:numPr>").count(), 4, "{xml}");
        // Each link sits in the paragraph that asked for it, though a nested table was inserted before it.
        for t in ["l0", "l1"] {
            let at = xml.find(&format!("<w:t>{t}</w:t>")).unwrap();
            let end = at + xml[at..].find("</w:p>").unwrap();
            assert!(xml[at..end].contains("w:anchor=\"later\"") && xml[at..end].contains("there"), "{t}: {xml}");
        }
        assert_eq!(xml.matches("w:anchor=\"later\"").count(), 2, "{xml}");
        let after = &xml[xml.rfind("</w:tbl>").unwrap()..];
        assert!(after.contains("<w:bookmarkStart") && after.contains("<w:numPr>"), "{xml}");
    }

    /// M1 of PR #940: TOC positions are counted from the paragraphs after them, so a body with a table
    /// (and the cell paragraphs inside it) places them right.
    #[test]
    fn tocs_in_a_body_with_tables() {
        let toc = |alias: &str| json!({"kind":"toc","alias":alias,"switches":{},"fill":"fromHeadings"});
        let heading = json!({"kind":"paragraph","style":"Heading1","inlines":[text_run("H")]});
        let table = || grid(vec![vec![json!({"kind":"paragraph","inlines":[text_run("c")]})]]);
        let xml_of = |blocks: Value| part(&build(None, &plan(blocks)).unwrap(), "word/document.xml");
        let at = |xml: &str, needle: &str| xml.find(needle).unwrap_or_else(|| panic!("{needle} in {xml}"));
        // after a table, before the paragraph that follows it
        let xml = xml_of(json!([heading, table(), toc("A"), heading]));
        assert!(at(&xml, "</w:tbl>") < at(&xml, "<w:alias w:val=\"A\"/>") && at(&xml, "<w:alias w:val=\"A\"/>") < xml.rfind("Heading1").unwrap(), "{xml}");
        // trailing after a table
        let xml = xml_of(json!([heading, table(), toc("A")]));
        assert!(at(&xml, "</w:tbl>") < at(&xml, "<w:alias"), "{xml}");
        // right before a table, after a paragraph; two keep their order
        let xml = xml_of(json!([heading, toc("A"), toc("B"), table()]));
        assert!(at(&xml, "Heading1") < at(&xml, "<w:alias w:val=\"A\"/>") && at(&xml, "<w:alias w:val=\"A\"/>") < at(&xml, "<w:alias w:val=\"B\"/>")
            && at(&xml, "<w:alias w:val=\"B\"/>") < at(&xml, "<w:tbl>"), "{xml}");
        // several at the end after a paragraph keep their order as well
        let xml = xml_of(json!([table(), heading, toc("A"), toc("B")]));
        assert!(at(&xml, "<w:alias w:val=\"A\"/>") < at(&xml, "<w:alias w:val=\"B\"/>") && at(&xml, "</w:tbl>") < at(&xml, "<w:alias w:val=\"A\"/>"), "{xml}");
        // nothing to place a TOC against
        for (blocks, path) in [(json!([toc("A"), table()]), "/sections/0/blocks/0"), (json!([table(), toc("A"), table()]), "/sections/0/blocks/1"),
            (json!([grid(vec![vec![toc("A")]])]), "/sections/0/blocks/0/rows/0/cells/0/blocks/0")] {
            let e = build(None, &plan(blocks)).unwrap_err();
            assert_eq!((e.code, e.path.as_str()), ("UnsupportedInUnit", path));
        }
    }


    const PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01,
        0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41,
        0x54, 0x78, 0x9c, 0x63, 0x60, 0x60, 0x60, 0x00, 0x00, 0x00, 0x04, 0x00, 0x01, 0xf6, 0x17, 0x38, 0x55, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    fn para_of(t: &str) -> Value {
        json!({"kind":"paragraph","inlines":[text_run(t)]})
    }

    /// A table of `rows` rows whose cells hold `blocks(r, c)`, `widths` grid columns and `cells` cells per row.
    fn table_of(widths: usize, rows: &[Vec<Value>]) -> Value {
        let rows: Vec<Value> = rows.iter().map(|cells| json!({"header":false,"cantSplit":false,"cells":cells})).collect();
        json!({"kind":"table","columnWidths":vec![1000; widths],"rows":rows})
    }

    fn cell(blocks: Vec<Value>) -> Value {
        json!({"span":1,"blocks":blocks})
    }

    /// #945: the batch and the one-by-one path write the same bytes (and refuse at the same path with the
    /// same code) for tables among paragraphs: merges, ragged rows (#983), empty cells, cells with several
    /// blocks, nested tables, a table last in its cell and in the body, lists, styles and formats, notes
    /// and images (which take the loop), on a blank base and on bases with tables, with a section end, or
    /// with alternate content (which the batch refuses).
    #[test]
    fn table_batch_matches_one_by_one() {
        let nested = table_of(1, &[vec![cell(vec![para_of("in")])]]);
        let merged = json!({"kind":"table","columnWidths":[1000,1000],"rows":[
            {"header":true,"cantSplit":true,"cells":[{"span":1,"vMerge":"restart","blocks":[para_of("m")]},{"span":1,"blocks":[para_of("r")]}]},
            {"header":false,"cantSplit":false,"cells":[{"span":1,"vMerge":"continue","blocks":[]},{"span":1,"blocks":[]}]},
            {"header":false,"cantSplit":false,"cells":[{"span":2,"blocks":[para_of("wide")]}]}]});
        let ragged = table_of(3, &[vec![cell(vec![para_of("a")]), cell(vec![para_of("b")])], vec![cell(vec![para_of("c")])]]);
        let styled = json!({"kind":"paragraph","style":"Heading1","pPr":{"jc":"left","spacing":{"before":120}},"inlines":[run(1), {"kind":"tab"}, run(2)]});
        let image = json!({"kind":"paragraph","inlines":[{"kind":"image","media":0,"type":"png","cx":1905000,"cy":952500}]});
        let noted = json!({"kind":"paragraph","inlines":[run(0), {"kind":"footnoteRef","key":"a"}, run(1)]});
        let linked = json!({"kind":"paragraph","inlines":[run(0), {"kind":"hyperlink","url":"https://example.com/","inlines":[run(1)]}]});
        let item = |name: &str| match name {
            "p" => para_of("p"), "s" => styled.clone(), "n" => nested.clone(), "m" => merged.clone(), "r" => ragged.clone(),
            "t" => table_of(2, &[vec![cell(vec![para_of("x")]), cell(vec![])], vec![cell(vec![styled.clone(), para_of("y")]), cell(vec![para_of("z"), nested.clone()])]]),
            "e" => table_of(1, &[vec![cell(vec![])]]),
            "l" => table_of(1, &[vec![cell(vec![numbered("in a cell")])]]),
            "i" => table_of(1, &[vec![cell(vec![image.clone()])]]),
            "f" => table_of(1, &[vec![cell(vec![noted.clone()])]]),
            "k" => table_of(1, &[vec![cell(vec![linked.clone()])]]),
            "bad" => table_of(1, &[vec![cell(vec![json!({"kind":"paragraph","style":"NoSuchStyle","inlines":[]})])]]),
            "pn" => numbered("top"), "pf" => noted.clone(), "pi" => image.clone(),
            "cn" => table_of(2, &[vec![cell(vec![nested.clone(), nested.clone()]), cell(vec![para_of("a"), nested.clone()])]]),
            _ => unreachable!(),
        };
        let ac = r#"<w:p/><mc:AlternateContent><mc:Choice Requires="w"><w:p/></mc:Choice><mc:Fallback><w:p/></mc:Fallback></mc:AlternateContent>"#;
        let table = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="1000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>old</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
        let with_ac = base_with(|x| x.replacen("<w:body>", &format!("<w:body>{ac}"), 1));
        let first = base_with(|x| x.replacen("<w:body>", &format!("<w:body>{table}"), 1));
        let last = base_with(|x| x.replacen("<w:body>", &format!("<w:body><w:p/>{table}"), 1));
        let section_end = base_with(|x| {
            let at = x.find("<w:body>").unwrap() + 8;
            format!("{}<w:p><w:pPr><w:sectPr/></w:pPr></w:p></w:body></w:document>", &x[..at])
        });
        let shapes: &[&[&str]] = &[
            &["t"], &["p", "t"], &["t", "p"], &["p", "t", "p"], &["t", "t"], &["p", "t", "t", "p"], &["n"], &["m"], &["r"], &["e"],
            &["m", "r", "t", "n", "e"], &["p", "m", "p", "r", "p", "t", "p"], &["cn"], &["cn", "p", "cn"], &["s", "t", "s"],
            &["pn", "t", "pn"], &["l"], &["p", "l"], &["i"], &["p", "i", "p"], &["pi", "t"], &["f"], &["t", "f", "p"], &["t", "pf", "t"],
            &["k"], &["p", "k", "t"], &["bad"], &["p", "t", "bad"], &["t", "p", "bad", "t"],
        ];
        // Shapes that must take the batch (one story walk fewer than the loop): nested, merged, ragged, styled.
        let must_batch = ["t", "n", "m", "r", "e", "cn", "s+t+s", "m+r+t+n+e"];
        let mut batched = 0;
        let mut shapes_batched = std::collections::BTreeSet::new();
        for base in [None, Some(&first), Some(&last), Some(&section_end), Some(&with_ac)] {
            for shape in shapes {
                let mut p: Value = serde_json::from_str(&plan(Value::Array(shape.iter().map(|n| item(n)).collect()))).unwrap();
                p["abstractNums"] = json!([{"ref":"a","levels":[{"ilvl":0,"fmt":"decimal","text":"%1.","start":1,"jc":"left"}]}]);
                p["nums"] = json!([{"abstract":0,"startOverrides":[[0,1]]}]);
                if shape.iter().any(|n| matches!(*n, "f" | "pf")) {
                    p["footnotes"] = json!([{"key":"a","blocks":[{"kind":"paragraph","inlines":[run(9)]}]}]);
                }
                if shape.iter().any(|n| matches!(*n, "i" | "pi")) {
                    p["media"] = json!([{"len": PNG.len()}]);
                }
                let mut text = p.to_string();
                if let Some(base) = base {
                    text = text.replacen("\"base\":null", &format!("\"base\":{{\"sha256\":\"{}\"}}", digest(base)), 1);
                }
                let walks = |batch: bool| {
                    let media = if shape.iter().any(|n| matches!(*n, "i" | "pi")) { PNG } else { &[] };
                    let before = docx::reindex_count();
                    let out = build_with(base.map(|b| &b[..]), &text, media, batch);
                    (out, docx::reindex_count() - before)
                };
                let ((a, walks_batch), (b, walks_loop)) = (walks(true), walks(false));
                match (a, b) {
                    (Ok(a), Ok(b)) => {
                        assert_eq!(a, b, "{shape:?}");
                        // the batch path walks the story fewer times than the loop; equal means it fell back
                        if walks_batch < walks_loop {
                            batched += 1;
                            shapes_batched.insert(shape.join("+"));
                        }
                    }
                    (Err(a), Err(b)) => assert_eq!((a.code, a.path), (b.code, b.path), "{shape:?}"),
                    (a, b) => panic!("{shape:?}: {a:?} vs {b:?}"),
                }
            }
        }
        assert!(batched >= 40, "{batched}");
        for name in must_batch {
            assert!(shapes_batched.contains(name), "{name} never took the batch path: {shapes_batched:?}");
        }
    }

    /// #945: a body of `n` tables (each with two cells of two paragraphs) and paragraphs between walks the
    /// story a constant number of times; the loop re-indexes for every block.
    #[test]
    fn table_build_walks_the_story_a_constant_number_of_times() {
        let body = |n: usize| {
            let blocks: Vec<Value> = (0..n).flat_map(|i| [para_of("p"), table_of(2, &[vec![cell(vec![para_of("a"), para_of("b")]), cell(vec![para_of(&i.to_string())])]])]).collect();
            plan(Value::Array(blocks))
        };
        let walks = |n: usize, batch: bool| {
            let text = body(n);
            let before = docx::reindex_count();
            build_with(None, &text, &[], batch).unwrap();
            docx::reindex_count() - before
        };
        assert_eq!(walks(300, true), walks(10, true));
        assert!(walks(300, false) >= 300);
    }
}
