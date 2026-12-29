//! Block table of contents (ADR-0038 G10).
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
    fn toc_style<'a>(&'a self, switches: &'a TocSwitches, level: u8) -> Result<&'a str> {
        let id = if let Some((name, _)) = switches.styles_with_levels.iter().find(|(_, n)| *n == level) {
            name.as_str()
        } else {
            let name = format!("toc {level}");
            match self.style_ids_by_name(&name).as_slice() {
                [] => return Err(Error::UnknownStyle { id: name, latent_only: false }),
                [id] => *id,
                _ => return Err(Error::AmbiguousStyle { id: name }),
            }
        };
        if id.is_empty() {
            return Err(Error::InvalidValue { what: "style id", value: String::new() });
        }
        self.resolve_style(id, StyleKind::Paragraph)?;
        Ok(id)
    }

    /// Inserts a table of contents as docx 9.21.0 writes it, before or after a body paragraph.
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
        self.check_structure_neighbour(anchor)?;
        // M1 (PR #814): after a paragraph holding the final sectPr the TOC would fall outside every section.
        let data = &self.stories[0].index;
        if after && anchor.index + 1 == data.paragraphs.len()
            && crate::document::ends_with_section_break(self.story_root_node(StoryIndex::MAIN), data)
        {
            return Err(Error::SectionBreakAtEnd);
        }
        map_text(&spec.alias)?;
        let instruction = spec.switches.instruction()?;
        let entries = match &spec.content {
            TocContent::Empty => &[][..],
            TocContent::Cached(entries) => entries.as_slice(),
        };
        let mut styles = [None; 9];
        for entry in entries {
            check_level(entry.level)?;
            map_text(&entry.title)?;
            if let Some(name) = &entry.href {
                // ADR-0011 add_bookmark syntax, without requiring an existing target.
                let mut chars = name.chars();
                if !chars.next().is_some_and(char::is_alphabetic)
                    || !chars.all(|c| c.is_alphanumeric() || c == '_')
                    || name.chars().count() > 40
                {
                    return Err(invalid("bookmark name", name));
                }
            }
            let style = &mut styles[usize::from(entry.level - 1)];
            if style.is_none() {
                *style = Some(self.toc_style(&spec.switches, entry.level)?);
            }
        }
        let index_link = self.styles().any(|s| s.id == "IndexLink");
        let mut xml = self.pkg.parsed_part(&self.stories[0].id.part).expect("parsed main").clone();
        let mut body = xml.lens_mut::<wml::Document>()?.into_child_at::<Body>(path[0])
            .ok_or(Error::NoSuchParagraph(anchor.index))?;
        let pos = if after { next_slot_sibling(body.node(), item) } else { item };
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
        let count = entries.len().max(2);
        for i in 0..count {
            let mut p = content.insert::<Paragraph>()?;
            let entry = entries.get(i);
            if let Some(e) = entry {
                let id = styles[usize::from(e.level - 1)].expect("validated level");
                properties(&mut p, id, e.level, spec.tab_leader)?;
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
                    cached_run(link.insert::<Run>()?, e, index_link)?;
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
        for i in anchor.index + usize::from(after)..n {
            self.bump(ParaRef::new(StoryIndex::MAIN, i));
        }
        Ok(())
    }
}

// table-of-contents.ts:197-215
fn properties(p: &mut LensMut<'_, Paragraph>, id: &str, level: u8, leader: TabLeader) -> Result<()> {
    let mut pr = p.insert::<ParagraphProperties>()?;
    pr.insert::<ParagraphStyleId>()?.set_attr(w("val"), id)?;
    let mut tabs = pr.insert::<Tabs>()?;
    let mut clear = tabs.insert::<TabStop>()?;
    clear.set_attr(w("val"), "clear")?;
    let pos = 9026 - (u16::from(level) - 1) * 240;
    clear.set_attr(w("pos"), pos.format_into(&mut NumBuffer::new()))?;
    let mut right = tabs.insert::<TabStop>()?;
    right.set_attr(w("val"), "right")?;
    right.set_attr(w("pos"), "9025")?;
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
