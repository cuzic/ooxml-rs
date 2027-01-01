//! Block table of contents (ADR-0038 G10).
use std::collections::{BTreeMap, BTreeSet};
use ooxml_core::{RawNode, XmlDocument};
use crate::names::descendants;
use std::fmt::{NumBuffer, Write};

use ooxml_core::{ChildOf, Content, ElementSpec, QName, Slot, LensMut, NsDecl, RegistryPlan, name::XML_SPACE};
use ooxml_schema::wml::{self, *};

use crate::insert_field::{marker, quote};
use crate::names::w;
use crate::structure::next_slot_sibling;
use crate::text::map_text;
use crate::{Document, Error, ParaRef, Place, Result, StoryIndex, StyleKind, TabLeader};

/// Field instruction switches in docx 9.21.0 serialization order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TocSwitches {
    pub caption_label: Option<String>,                 // \a
    pub entries_from_bookmark: Option<String>,         // \b
    pub caption_label_including_numbers: Option<String>, // \c
    pub sequence_and_page_numbers_separator: Option<String>, // \d
    pub tc_field_identifier: Option<String>,           // \f
    pub hyperlink: bool,                                // \h
    pub tc_field_level_range: Option<(u8, u8)>,        // \l
    pub page_numbers_entry_levels_range: Option<(u8, u8)>, // \n
    pub heading_style_range: Option<(u8, u8)>,         // \o
    pub entry_and_page_number_separator: Option<String>, // \p
    pub seq_field_identifier_for_prefix: Option<String>, // \s
    pub styles_with_levels: Vec<(String, u8)>,          // \t
    pub use_applied_paragraph_outline_level: bool,      // \u
    pub preserve_tab_in_entries: bool,                  // \w
    pub preserve_new_line_in_entries: bool,             // \x
    pub hide_tab_and_page_numbers_in_web_view: bool,    // \z
}

/// A supplied result. An absent page produces an empty text element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TocEntry {
    pub title: String,
    pub level: u8,
    pub page: Option<u32>,
    pub href: Option<String>,
}

/// Empty results and empty caches have the same two-paragraph representation.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TocContent {
    Empty,
    /// Populate from main-story headings at insertion time.
    FromHeadings,
    Cached(Vec<TocEntry>),
}

/// An empty alias suppresses w:alias. The field defaults to dirty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TocSpec {
    pub alias: String,
    pub switches: TocSwitches,
    pub begin_dirty: Option<bool>,
    pub tab_leader: TabLeader,
    pub content: TocContent,
}

fn invalid(what: &'static str, value: impl ToString) -> Error {
    Error::InvalidValue { what, value: value.to_string() }
}

fn check_level(level: u8) -> Result<()> {
    if !(1..=9).contains(&level) {
        return Err(invalid("TOC level", level));
    }
    Ok(())
}

impl TocSwitches {
    // field-instruction.ts:52-104
    fn instruction(&self) -> Result<String> {
        let mut code = String::from("TOC");
        for (key, arg) in [
            ('a', &self.caption_label),
            ('b', &self.entries_from_bookmark),
            ('c', &self.caption_label_including_numbers),
            ('d', &self.sequence_and_page_numbers_separator),
            ('f', &self.tc_field_identifier),
        ] {
            if let Some(value) = arg {
                write!(code, " \\{key} {}", quote(value)?).unwrap();
            }
        }
        if self.hyperlink {
            code.push_str(" \\h");
        }
        for (key, range) in [
            ('l', self.tc_field_level_range),
            ('n', self.page_numbers_entry_levels_range),
            ('o', self.heading_style_range),
        ] {
            if let Some((first, last)) = range {
                check_level(first)?;
                check_level(last)?;
                if first > last {
                    return Err(invalid("TOC range", format!("{first}-{last}")));
                }
                write!(code, r#" \{key} "{first}-{last}""#).unwrap();
            }
        }
        for (key, arg) in [('p', &self.entry_and_page_number_separator), ('s', &self.seq_field_identifier_for_prefix)] {
            if let Some(value) = arg {
                write!(code, " \\{key} {}", quote(value)?).unwrap();
            }
        }
        if !self.styles_with_levels.is_empty() {
            let mut styles = String::new();
            for (name, level) in &self.styles_with_levels {
                check_level(*level)?;
                if name.contains(',') || name.trim().is_empty() {
                    return Err(invalid("TOC style", name));
                }
                if !styles.is_empty() {
                    styles.push(',');
                }
                write!(styles, "{name},{level}").unwrap();
            }
            write!(code, " \\t {}", quote(&styles)?).unwrap();
        }
        for (enabled, switch) in [
            (self.use_applied_paragraph_outline_level, " \\u"),
            (self.preserve_tab_in_entries, " \\w"),
            (self.preserve_new_line_in_entries, " \\x"),
            (self.hide_tab_and_page_numbers_in_web_view, " \\z"),
        ] {
            if enabled {
                code.push_str(switch);
            }
        }
        map_text(&code)?;
        Ok(code)
    }
}

// Like controls/wrap.rs, project only the sequence we create. The full
// CT_SdtPr content model cannot be represented by generated slots.
enum TocProperties {}

impl ElementSpec for TocProperties {
    const QNAME: QName = SdtProperties::QNAME;
    const SDK_NAME: &'static str = SdtProperties::SDK_NAME;
    const ATTRS: &'static [ooxml_core::AttrSpec] = &[];
    const CONTENT: Content = Content::Slots(&[
        Slot { names: &[SdtAlias::QNAME], wildcard: None, max_each: Some(1), max_total: Some(1) },
        Slot { names: &[SdtContentDocPartObject::QNAME], wildcard: None, max_each: Some(1), max_total: Some(1) },
    ]);
}

impl ChildOf<SdtBlock> for TocProperties {}
impl ChildOf<TocProperties> for SdtAlias {}
impl ChildOf<TocProperties> for SdtContentDocPartObject {}

impl Document {
    /// The entry style of a level: the override, a style named `toc N`, else the id `TOC{N}` (docx `entryStyleOf`).
    fn toc_style(&self, overrides: &[(String, u8)], level: u8) -> Result<String> {
        let id = if let Some((name, _)) = overrides.iter().find(|(_, n)| *n == level) {
            name.clone()
        } else {
            let name = format!("toc {level}");
            match self.style_ids_by_name(&name).as_slice() {
                [] => format!("TOC{level}"),
                [id] => (*id).to_owned(),
                _ => return Err(Error::AmbiguousStyle { id: name }),
            }
        };
        if id.is_empty() {
            return Err(Error::InvalidValue { what: "style id", value: String::new() });
        }
        self.resolve_style(&id, StyleKind::Paragraph)?;
        Ok(id)
    }

    /// Inserts a table of contents as docx 9.21.0 writes it, before or after a body paragraph.
    ///
    /// For a blank document, append all other blocks before using [`TocContent::FromHeadings`].
    /// Appending preserves the placement paragraph's index. This also inserts bookmark pairs
    /// outside the insertion point in selected headings. Use [`TocContent::Empty`] on load
    /// to leave the base document's headings untouched.
    pub fn insert_table_of_contents(&mut self, place: Place, spec: &TocSpec) -> Result<()> {
        self.write_gate_for(crate::Operation::Structure)?;
        let dirty = spec.begin_dirty.unwrap_or(true);
        if !(dirty || self.fields_opt_in && self.update_fields_on_open() == Some(true)) {
            return Err(Error::StaleFieldRisk { codes: vec!["TOC".into()] });
        }
        let (anchor, after) = match place {
            Place::Before(p) => (p, false),
            Place::After(p) => (p, true),
        };
        let (path, item) = self.para_location(anchor)?;
        if anchor.story != StoryIndex::MAIN || path.len() != 1 {
            return Err(Error::UnsupportedContext { ancestor: "outside the main body" });
        }
        self.check_boundary_neighbour(anchor, after)?;
        // M1 (PR #814): after a paragraph holding the final sectPr the TOC would fall outside every section.
        let data = &self.stories[0].index;
        if after && anchor.index + 1 == data.paragraphs.len()
            && crate::document::ends_with_section_break(self.story_root_node(StoryIndex::MAIN), data)
        {
            return Err(Error::SectionBreakAtEnd);
        }
        map_text(&spec.alias)?;
        let instruction = spec.switches.instruction()?;
        let mut xml = self.pkg.parsed_part(&self.stories[0].id.part).expect("parsed main").clone();
        let mut changed = Vec::new();
        let generated;
        let from_headings = spec.content == TocContent::FromHeadings;
        let entries = match &spec.content {
            TocContent::FromHeadings => {
                generated = self.heading_entries(&spec.switches, &mut xml, &mut changed)?;
                generated.as_slice()
            }
            TocContent::Empty => &[][..],
            TocContent::Cached(entries) => entries.as_slice(),
        };
        // For headings, the style switch selects inputs only (heading-entries.ts:427-431).
        let overrides = if from_headings { &[][..] } else { spec.switches.styles_with_levels.as_slice() };
        let mut styles: [Option<String>; 9] = Default::default();
        for entry in entries {
            check_level(entry.level)?;
            map_text(&entry.title)?;
            if !from_headings && let Some(name) = &entry.href {
                // ADR-0011 add_bookmark syntax plus a leading `_` (Word's `_Toc…`, ADR-0038), no existing target needed.
                let mut chars = name.chars();
                if !chars.next().is_some_and(|c| c == '_' || c.is_alphabetic())
                    || !chars.all(|c| c.is_alphanumeric() || c == '_')
                    || name.chars().count() > 40
                {
                    return Err(invalid("bookmark name", name));
                }
            }
            let style = &mut styles[usize::from(entry.level - 1)];
            if style.is_none() {
                *style = Some(self.toc_style(overrides, entry.level)?);
            }
        }
        let index_link = self.styles().any(|s| s.id == "IndexLink");
        let mut body = xml.lens_mut::<wml::Document>()?.into_child_at::<Body>(path[0])
            .ok_or(Error::NoSuchParagraph(anchor.index))?;
        let pos = if after { next_slot_sibling(body.node(), item) } else { item };
        let width = from_headings.then(|| section_width(body.node(), pos).unwrap_or(9026));
        let mut sdt = body.insert_at_with_ns::<SdtBlock>(pos, &[NsDecl { prefix: "w", uri: NS_W }])?;
        // sdt-properties.ts:52-59,85-89
        let mut pr = sdt.insert::<TocProperties>()?;
        if !spec.alias.is_empty() {
            pr.insert::<SdtAlias>()?.set_attr(w("val"), &spec.alias)?;
        }
        let mut obj = pr.insert::<SdtContentDocPartObject>()?;
        obj.insert::<DocPartGallery>()?.set_attr(w("val"), "Table of Contents")?;
        obj.insert::<DocPartUnique>()?;
        let mut content = sdt.insert::<SdtContentBlock>()?;
        // table-of-contents.ts:111-172. The first paragraph never carries the end.
        let count = (entries.len() + usize::from(from_headings)).max(2);
        for i in 0..count {
            let mut p = content.insert::<Paragraph>()?;
            let entry = entries.get(i);
            if let Some(e) = entry {
                let id = styles[usize::from(e.level - 1)].as_deref().expect("validated level");
                properties(&mut p, id, e.level, spec.tab_leader, width)?;
            }
            if i == 0 {
                let mut run = p.insert::<Run>()?;
                let mut begin = run.insert::<FieldChar>()?;
                begin.set_attr(w("fldCharType"), "begin")?;
                begin.set_attr(w("dirty"), if dirty { "true" } else { "false" })?;
                let mut code = run.insert::<FieldCode>()?;
                code.set_attr(XML_SPACE, "preserve")?;
                code.set_text(&instruction)?;
                marker(&mut run, "separate", false)?;
            }
            if let Some(e) = entry {
                if spec.switches.hyperlink && let Some(href) = &e.href {
                    let mut link = p.insert::<Hyperlink>()?;
                    link.set_attr(w("anchor"), href)?;
                    link.set_attr(w("history"), "1")?;
                    if from_headings {
                        heading_runs(&mut link, e, &spec.switches)?;
                    } else {
                        cached_run(link.insert::<Run>()?, e, index_link)?;
                    }
                } else if from_headings {
                    heading_runs(&mut p, e, &spec.switches)?;
                } else {
                    cached_run(p.insert::<Run>()?, e, false)?;
                }
            }
            if i + 1 == count {
                marker(&mut p.insert::<Run>()?, "end", false)?;
            }
        }
        let mut plan = RegistryPlan::new(&self.pkg);
        plan.stage_part(&self.pkg, &self.stories[0].id.part, xml)?;
        self.pkg.apply(plan)?;
        self.reindex_counted(StoryIndex::MAIN);
        let n = self.stories[0].index.paragraphs.len();
        self.generations[0].resize(n, 0);
        let first = anchor.index + usize::from(after);
        for i in changed.into_iter().filter(|i| *i < first).chain(first..n) {
            self.bump(ParaRef::new(StoryIndex::MAIN, i));
        }
        Ok(())
    }
}

// table-of-contents.ts:197-215
fn properties(p: &mut LensMut<'_, Paragraph>, id: &str, level: u8, leader: TabLeader, width: Option<i64>) -> Result<()> {
    let mut pr = p.insert::<ParagraphProperties>()?;
    pr.insert::<ParagraphStyleId>()?.set_attr(w("val"), id)?;
    let mut tabs = pr.insert::<Tabs>()?;
    if width.is_none() {
        let mut clear = tabs.insert::<TabStop>()?;
        clear.set_attr(w("val"), "clear")?;
        let pos = 9026 - (u16::from(level) - 1) * 240;
        clear.set_attr(w("pos"), pos.format_into(&mut NumBuffer::new()))?;
    }
    let mut right = tabs.insert::<TabStop>()?;
    right.set_attr(w("val"), "right")?;
    right.set_attr(w("pos"), width.unwrap_or(9025).format_into(&mut NumBuffer::new()))?;
    right.set_attr(w("leader"), leader.as_str())?;
    Ok(())
}

// table-of-contents.ts:217-242
fn cached_run(mut run: LensMut<'_, Run>, entry: &TocEntry, styled: bool) -> Result<()> {
    if styled {
        run.insert::<RunProperties>()?.insert::<RunStyle>()?.set_attr(w("val"), "IndexLink")?;
    }
    let mut title = run.insert::<Text>()?;
    title.set_attr(XML_SPACE, "default")?;
    title.set_text(&entry.title)?;
    run.insert::<TabChar>()?;
    let mut page = run.insert::<Text>()?;
    page.set_attr(XML_SPACE, "default")?;
    let mut buf = NumBuffer::new();
    page.set_text(entry.page.map_or("", |n| n.format_into(&mut buf)))?;
    Ok(())
}

fn child<'a>(node: &'a RawNode, local: &'static str) -> Option<&'a RawNode> {
    node.elements().find(|n| n.is(w(local)))
}

fn val<'a>(node: &'a RawNode, local: &'static str) -> Option<&'a str> {
    child(node, local)?.attr(w("val"))
}

// section-properties.ts:290-295,368-394. createPageSize already swaps w/h
// for landscape when writing XML (page-size.ts:122-129).
fn section_width(body: &RawNode, pos: usize) -> Option<i64> {
    let section = body.children()[pos..].iter().filter_map(|i| i.as_element()).find_map(|n| {
        if n.is(w("sectPr")) { Some(n) } else if n.is(w("p")) {
            child(child(n, "pPr")?, "sectPr")
        } else { None }
    })?;
    let number = |s: &str| s.parse::<i32>().ok().map(i64::from);
    let mar = child(section, "pgMar")?;
    let width = number(child(section, "pgSz")?.attr(w("w"))?)?
        - number(mar.attr(w("left"))?)? - number(mar.attr(w("right"))?)?
        - number(mar.attr(w("gutter")).unwrap_or("0"))?;
    let cols = child(section, "cols");
    let count = number(cols.and_then(|n| n.attr(w("num"))).unwrap_or("1"))?;
    if count <= 1 {
        return Some(width);
    }
    let space = number(cols.and_then(|n| n.attr(w("space"))).unwrap_or("720"))?;
    Some((width - space * (count - 1)) / count)
}

// heading-entries.ts:151-216. Nested results are visible only in the
// result of every enclosing field.
fn read_text(node: &RawNode, fields: &mut Vec<bool>, out: &mut String) {
    for n in node.elements().filter(|n| n.name().ns() == NS_W) {
        match n.name().local() {
            "r" | "hyperlink" | "ins" | "moveTo" | "smartTag" | "customXml" | "sdt"
            | "sdtContent" | "fldSimple" | "dir" | "bdo" => read_text(n, fields, out),
            "fldChar" => match n.attr(w("fldCharType")) {
                Some("begin") => fields.push(false),
                Some("separate") => {
                    if let Some(result) = fields.last_mut() {
                        *result = true;
                    }
                }
                _ => { fields.pop(); }
            },
            _ if fields.contains(&false) => {}
            "t" => out.push_str(&n.text().replace("\r\n", "\n").replace('\r', "\n")),
            "tab" => out.push('\t'),
            "br" if matches!(n.attr(w("type")), None | Some("textWrapping")) => out.push('\n'),
            "cr" => out.push('\n'),
            "noBreakHyphen" => out.push('-'),
            _ => {}
        }
    }
}

type Styles<'a> = BTreeMap<&'a str, &'a RawNode>;

fn outline(n: &RawNode) -> Option<u8> {
    val(child(n, "pPr")?, "outlineLvl")?.trim().parse().ok()
}

// heading-entries.ts:298-318,345-389
fn heading(id: &str, styles: &Styles<'_>) -> Option<u8> {
    let name = styles.get(id).and_then(|s| val(s, "name")).unwrap_or(id);
    let (prefix, digit) = name.split_at_checked(7)?;
    if prefix.eq_ignore_ascii_case("heading") {
        let digit = digit.strip_prefix(' ').unwrap_or(digit);
        if let [d @ b'1'..=b'9'] = digit.as_bytes() {
            return Some(d - b'0');
        }
    }
    None
}

fn inherited_outline<'a>(mut id: &'a str, styles: &Styles<'a>) -> Option<u8> {
    for _ in 0..=styles.len() {
        let style = styles.get(id);
        if let Some(n) = style.and_then(|s| outline(s)) {
            return Some(n);
        }
        if let Some(n) = heading(id, styles) {
            return Some(n - 1);
        }
        id = val(style?, "basedOn")?;
    }
    None
}

fn level_in(p: &RawNode, styles: &Styles<'_>, s: &TocSwitches) -> Option<u8> {
    let id = child(p, "pPr").and_then(|pr| val(pr, "pStyle"));
    let name = id.and_then(|id| styles.get(id)).and_then(|style| val(style, "name"));
    for (key, level) in &s.styles_with_levels {
        if [id, name].into_iter().flatten().any(|n| n.to_lowercase() == key.to_lowercase()) {
            return Some(*level);
        }
    }
    let default_range = s.styles_with_levels.is_empty() && !s.use_applied_paragraph_outline_level
        && s.tc_field_identifier.is_none() && s.tc_field_level_range.is_none()
        && s.caption_label.is_none() && s.caption_label_including_numbers.is_none();
    let (first, last) = s.heading_style_range.unwrap_or((1, 9));
    if (default_range || s.heading_style_range.is_some())
        && let Some(n) = id.and_then(|id| heading(id, styles))
        && (first..=last).contains(&n)
    {
        return Some(n);
    }
    if s.use_applied_paragraph_outline_level {
        let n = outline(p).or_else(|| inherited_outline(id?, styles))?.checked_add(1)?;
        return (first..=last).contains(&n).then_some(n);
    }
    None
}

// heading-entries.ts:220-252. Track only the requested name. descendants
// visits siblings in reverse order, so replay the marks in document order.
fn in_bookmark(p: &RawNode, name: &str, open: &mut BTreeSet<String>) -> bool {
    let mut included = !open.is_empty();
    let marks = descendants(p).filter(|n| n.is(w("bookmarkStart")) || n.is(w("bookmarkEnd")));
    for mark in marks.collect::<Vec<_>>().into_iter().rev() {
        let id = mark.attr(w("id")).unwrap_or("");
        if mark.is(w("bookmarkStart")) && mark.attr(w("name")) == Some(name) {
            open.insert(id.into());
            included = true;
        } else {
            open.remove(id);
        }
    }
    included
}

fn covering_name(p: &RawNode) -> Option<&str> {
    let mut elements = p.elements().filter(|n| !n.is(w("pPr")));
    let first = elements.next()?;
    let last = elements.last()?;
    if first.is(w("bookmarkStart")) && last.is(w("bookmarkEnd"))
        && first.attr(w("id"))? == last.attr(w("id"))?
    {
        let name = first.attr(w("name"))?;
        let suffix = name.strip_prefix("_Toc")?;
        if !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) {
            return Some(name);
        }
    }
    None
}

// heading-entries.ts:487-498
fn bookmark(xml: &mut XmlDocument, path: &[usize], name: &str, id: u32) -> Result<()> {
    let mut p = xml.lens_mut_at::<Paragraph>(path)?;
    let start = p.node().indexed_elements().find(|(_, n)| n.is(w("pPr"))).map_or(0, |(i, _)| i + 1);
    let ns = &[NsDecl { prefix: "w", uri: NS_W }];
    let mut buf = NumBuffer::new();
    let id = id.format_into(&mut buf);
    let mut mark = p.insert_at_with_ns::<BookmarkStart>(start, ns)?;
    mark.set_attr(w("id"), id)?;
    mark.set_attr(w("name"), name)?;
    let end = p.node().children().len();
    p.insert_at_with_ns::<BookmarkEnd>(end, ns)?.set_attr(w("id"), id)?;
    Ok(())
}

impl Document {
    // heading-entries.ts:135-149,269-288,505-554. BodyIndex already
    // traverses block containers and excludes text boxes.
    fn heading_entries(&mut self, s: &TocSwitches, xml: &mut XmlDocument, changed: &mut Vec<usize>) -> Result<Vec<TocEntry>> {
        let mut max = self.annotation_high_water;
        let mut taken = BTreeSet::new();
        let stories = self.annotation_story_parts()?;
        for part in self.registry_parts(&[])? {
            let root = self.pkg.xml_part(&part)?.root();
            if stories.binary_search(&part).is_ok() {
                crate::fields::bookmark_names(root, &mut taken);
            }
            max = descendants(root).filter_map(crate::bookmarks::annotation_id).fold(max, u32::max);
        }
        let styles: Styles<'_> = self.styles_root().into_iter().flat_map(RawNode::elements)
            .filter(|n| n.is(w("style")) && StyleKind::of(n.attr(w("type"))) == StyleKind::Paragraph)
            .filter_map(|n| Some((n.attr(w("styleId"))?, n))).collect();
        let root = self.story_root_node(StoryIndex::MAIN);
        let data = &self.stories[0].index;
        let mut entries = Vec::new();
        let mut open = BTreeSet::new();
        let mut place = 0usize;
        for (i, info) in data.paragraphs.iter().enumerate() {
            let path = data.path(info.frame);
            let mut p = root;
            let mut toc = false;
            for &index in &path {
                p = p.children()[index].as_element().expect("indexed element");
                if p.is(w("sdt")) && child(p, "sdtPr").and_then(|pr| child(pr, "docPartObj"))
                    .and_then(|obj| val(obj, "docPartGallery")) == Some("Table of Contents")
                {
                    toc = true;
                    break;
                }
            }
            if toc || s.entries_from_bookmark.as_ref().is_some_and(|name| !in_bookmark(p, name, &mut open)) {
                continue;
            }
            let Some(level) = level_in(p, &styles, s) else { continue };
            let mut title = String::new();
            let mut fields = Vec::new();
            read_text(p, &mut fields, &mut title);
            if title.trim().is_empty() {
                continue;
            }
            if info.starts_in_field || !fields.is_empty() {
                return Err(Error::InsideField);
            }
            if info.in_revision_range {
                return Err(Error::InsideRevision { context: crate::RunContext::Direct });
            }
            crate::revisions::check_path(root, &path)?;
            let name = if let Some(existing) = covering_name(p) {
                existing.to_owned()
            } else {
                let name = loop {
                    place += 1;
                    let candidate = format!("_Toc{place}");
                    if taken.insert(crate::fields::normalize_name(&candidate)) {
                        break candidate;
                    }
                };
                max = max.checked_add(1).filter(|id| *id <= i32::MAX as u32).ok_or(Error::AnnotationIdsExhausted)?;
                bookmark(xml, &path, &name, max)?;
                changed.push(i);
                name
            };
            entries.push(TocEntry { title, level, page: None, href: Some(name) });
        }
        Ok(entries)
    }
}

// heading-entries.ts:391-406,427-484
fn heading_runs<E: ElementSpec>(parent: &mut LensMut<'_, E>, e: &TocEntry, s: &TocSwitches) -> Result<()>
where Run: ChildOf<E> {
    let mut title = e.title.clone();
    if !s.preserve_tab_in_entries {
        title = title.replace('\t', " ");
    }
    if !s.preserve_new_line_in_entries {
        title = title.replace('\n', " ");
    }
    for (i, line) in title.split('\n').enumerate() {
        let mut run = parent.insert::<Run>()?;
        if i > 0 {
            run.insert::<Break>()?;
        }
        for (j, part) in line.split('\t').enumerate() {
            if j > 0 {
                run.insert::<TabChar>()?;
            }
            if !part.is_empty() {
                let mut text = run.insert::<Text>()?;
                text.set_attr(XML_SPACE, "preserve")?;
                text.set_text(part)?;
            }
        }
    }
    if s.page_numbers_entry_levels_range.is_some_and(|(a, b)| (a..=b).contains(&e.level)) {
        return Ok(());
    }
    let mut sep = parent.insert::<Run>()?;
    if let Some(value) = &s.entry_and_page_number_separator {
        let mut text = sep.insert::<Text>()?;
        text.set_attr(XML_SPACE, "preserve")?;
        text.set_text(value)?;
    } else {
        sep.insert::<TabChar>()?;
    }
    let name = e.href.as_deref().expect("heading bookmark");
    let code = format!("PAGEREF {name}{}", if s.hyperlink { " \\h" } else { "" });
    crate::insert_field::insert_field_runs(parent, parent.node().children().len(), None, &code, true, None)
}
