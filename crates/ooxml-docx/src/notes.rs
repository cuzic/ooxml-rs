//! Atomic insertion of footnotes and endnotes (ADR-0015 §4).

use std::{collections::{BTreeSet, HashSet}, fmt::NumBuffer};

use ooxml_core::value::parse_i32;
use ooxml_core::{
    ChildOf, ElementSpec, LensMut, NsDecl, PartNameRequest, QName, RegistryPlan, Target,
    XmlDocument,
};
use ooxml_schema::wml::*;

use crate::document::write_pieces;
use crate::structure::ParagraphPlan;
use crate::{NewParagraph, StyleKind};
use crate::names::descendants;
use crate::text::{Piece, map_text};
use crate::{Document, Error, Operation, ParaRef, Result, RunPosition, StoryKind};

const W: &[NsDecl<'_>] = &[NsDecl {
    prefix: "w",
    uri: NS_W,
}];
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CONTENT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

const fn w(local: &'static str) -> QName {
    QName::new(NS_W, local)
}

/// The id of a footnote or endnote, in its own kind's id space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteId(pub i32);

pub(crate) fn styled_run<'a>(
    p: &'a mut LensMut<'_, Paragraph>,
    after: Option<usize>,
    style: &str,
) -> Result<LensMut<'a, Run>> {
    let mut run = if let Some(after) = after {
        p.insert_at_with_ns::<Run>(after + 1, W)?
    } else {
        p.insert_with_ns::<Run>(W)?
    };
    run.insert::<RunProperties>()?
        .insert::<RunStyle>()?
        .set_attr(w("val"), style)?;
    Ok(run)
}

enum NoteInput<'a> {
    Plain(&'a [String]),
    Blocks(&'a [NewParagraph]),
}

enum NotePlan<'a> {
    Plain(Vec<Vec<Piece>>),
    Blocks(Vec<(Option<&'a str>, ParagraphPlan<'a>)>),
}

/// Appends one note to `root`: the first by a full insert, each next by item index `next` (no rescan of the notes).
fn make_note<R, N, M>(
    root: &mut LensMut<'_, R>,
    next: &mut Option<usize>,
    id: i32,
    paragraphs: &NotePlan<'_>,
    body_style: &str,
    reference_style: &str,
) -> Result<()>
where
    R: ElementSpec,
    N: ChildOf<R>,
    Paragraph: ChildOf<N>,
    M: ChildOf<Run>,
{
    let mut note = match *next {
        None => root.insert_with_ns::<N>(W)?,
        Some(index) => root.insert_at_with_ns::<N>(index, W)?,
    };
    *next = note.path().last().map(|i| i + 1);
    note.set_attr(w("id"), id.format_into(&mut NumBuffer::new()))?;
    match paragraphs {
        NotePlan::Plain(lines) => {
            for (index, pieces) in lines.iter().enumerate() {
                let mut p = note.insert::<Paragraph>()?;
                p.insert::<ParagraphProperties>()?
                    .insert::<ParagraphStyleId>()?
                    .set_attr(w("val"), body_style)?;
                if index == 0 {
                    styled_run(&mut p, None, reference_style)?.insert::<M>()?;
                }
                write_pieces(&mut p.insert::<Run>()?, pieces)?;
            }
        }
        NotePlan::Blocks(blocks) => {
            for (index, (style, plan)) in blocks.iter().enumerate() {
                let mut p = note.insert::<Paragraph>()?;
                if let Some(id) = style {
                    p.insert::<ParagraphProperties>()?
                        .insert::<ParagraphStyleId>()?
                        .set_attr(w("val"), id)?;
                }
                // ParagraphPlan inserts properties in schema order and appends runs.
                if index == 0 {
                    styled_run(&mut p, None, reference_style)?.insert::<M>()?;
                }
                plan.write(&mut p)?;
            }
        }
    }
    Ok(())
}

const SEPARATORS: [(&str, &str); 2] = [("separator", "-1"), ("continuationSeparator", "0")];

fn add_separators<R, N>(xml: &mut XmlDocument) -> Result<()>
where
    R: ElementSpec,
    N: ChildOf<R>,
    Paragraph: ChildOf<N>,
{
    let mut root = xml.lens_mut::<R>()?;
    for (kind, id) in SEPARATORS {
        let mut note = root.insert::<N>()?;
        note.set_attr(w("type"), kind)?;
        note.set_attr(w("id"), id)?;
        let mut p = note.insert::<Paragraph>()?;
        let mut r = p.insert::<Run>()?;
        if id == "-1" {
            r.insert::<SeparatorMark>()?;
        } else {
            r.insert::<ContinuationSeparatorMark>()?;
        }
    }
    Ok(())
}

/// Switches the batch path cache on; clears it on drop (also on unwind) and un-poisons the lock.
struct PathCacheGuard<'a>(&'a std::sync::Mutex<Option<crate::revisions::PathCache>>);

impl<'a> PathCacheGuard<'a> {
    fn new(m: &'a std::sync::Mutex<Option<crate::revisions::PathCache>>) -> Self {
        *m.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Default::default());
        Self(m)
    }
}

impl Drop for PathCacheGuard<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.0.clear_poison();
    }
}

impl Document {
    /// Adds a footnote in the document body at a paragraph boundary or after a direct text run.
    pub fn add_footnote(&mut self, at: RunPosition, paragraphs: Vec<String>) -> Result<NoteId> {
        self.add_note(at, NoteInput::Plain(&paragraphs), false)
    }

    /// Adds an endnote in the document body at a paragraph boundary or after a direct text run.
    pub fn add_endnote(&mut self, at: RunPosition, paragraphs: Vec<String>) -> Result<NoteId> {
        self.add_note(at, NoteInput::Plain(&paragraphs), true)
    }

    /// Adds a footnote with one or more formatted paragraphs. The first run
    /// displays the mark. No paragraph style or leading space is implied.
    pub fn add_footnote_blocks(&mut self, at: RunPosition, blocks: &[NewParagraph]) -> Result<NoteId> {
        self.add_note(at, NoteInput::Blocks(blocks), false)
    }

    /// Adds an endnote with the same paragraph rules as [Self::add_footnote_blocks].
    pub fn add_endnote_blocks(&mut self, at: RunPosition, blocks: &[NewParagraph]) -> Result<NoteId> {
        self.add_note(at, NoteInput::Blocks(blocks), true)
    }

    fn related_note_part(&self, name: &str) -> Result<Option<String>> {
        let rels = self.pkg.relationships(self.main_part_name())?;
        let rel_type = format!("{REL}/{name}");
        let mut candidates = rels.by_type(&rel_type);
        let Some(first) = candidates.next() else {
            return Ok(None);
        };
        if candidates.next().is_some() {
            return Err(Error::InvalidNotePart);
        }
        Ok(Some(
            rels.resolve(first)
                .filter(|name| self.pkg.contains(name))
                .ok_or(Error::InvalidNotePart)?,
        ))
    }

    pub(crate) fn new_wml_xml(&self, local: &str) -> Result<XmlDocument> {
        Ok(XmlDocument::parse_with(
            format!(r#"<w:{local} xmlns:w="{NS_W}"/>"#).as_bytes(),
            &self.pkg.parse_options(),
        )?)
    }

    pub(crate) fn stage_wml_part(
        &self,
        plan: &mut RegistryPlan,
        local: &str,
        part: Option<String>,
        xml: XmlDocument,
    ) -> Result<String> {
        self.stage_word_part(plan, local, part, xml, &format!("{REL}/{local}"))
    }

    pub(crate) fn stage_word_part(
        &self,
        plan: &mut RegistryPlan,
        local: &str,
        part: Option<String>,
        xml: XmlDocument,
        relationship: &str,
    ) -> Result<String> {
        if let Some(part) = part {
            plan.stage_part(&self.pkg, &part, xml)?;
            return Ok(part);
        }

        self.stage_new_word_part(plan, local, xml, relationship).map(|(part, _)| part)
    }

    pub(crate) fn stage_new_word_part(
        &self,
        plan: &mut RegistryPlan,
        local: &str,
        xml: XmlDocument,
        relationship: &str,
    ) -> Result<(String, String)> {
        let content_type = format!("{CONTENT}.{local}+xml");
        let name = match plan.add_part(
            &self.pkg,
            PartNameRequest::Exact(format!("word/{local}.xml")),
            &content_type,
            xml.clone(),
        ) {
            Err(ooxml_core::Error::RegistryRefused {
                reason: ooxml_core::RegistryRefusal::NameInUse { .. },
                ..
            }) => plan.add_part(
                &self.pkg,
                PartNameRequest::Numbered(format!("word/{local}{{}}.xml")),
                &content_type,
                xml,
            )?,
            result => result?,
        };
        let id = plan.add_relationship(
            &self.pkg,
            Some(self.main_part_name()),
            relationship,
            Target::Part(name.clone()),
        )?;
        Ok((name, id))
    }

    fn add_note(&mut self, at: RunPosition, input: NoteInput<'_>, endnote: bool) -> Result<NoteId> {
        match self.add_notes_inner(vec![(at, input, endnote)]) {
            Ok(ids) => Ok(ids[0]),
            Err(e) => Err(e.error),
        }
    }

    /// [`Self::add_notes_at`] without the index of a refusal.
    pub fn add_notes(&mut self, items: &[NoteItem<'_>]) -> Result<Vec<NoteId>> {
        self.add_notes_at(items).map_err(|e| e.error)
    }

    /// Adds the notes and their references with one re-index for the whole batch, so N notes cost
    /// O(N) (a loop of [`Self::add_footnote_blocks`] / [`Self::add_endnote_blocks`] is O(N^2): each
    /// call scans the package for the highest id and re-walks the story). The bytes, the ids (in
    /// item order, after the highest id of the kind) and the refusals are those of the one-by-one
    /// calls; nothing is written on `Err`, which names the item.
    ///
    /// Every position refers to the document before the batch. Items of one paragraph may be
    /// several `EndOf` (written in item order) and `After` distinct runs; two items `After` the
    /// same run are refused ([`Error::InvalidValue`]), since the one-by-one calls would shift
    /// the second.
    pub fn add_notes_at(&mut self, items: &[NoteItem<'_>]) -> std::result::Result<Vec<NoteId>, Box<NoteBatchError>> {
        let jobs = items.iter().map(|i| (i.at, NoteInput::Blocks(i.blocks), i.endnote)).collect();
        self.add_notes_inner(jobs)
    }

    fn add_notes_inner(&mut self, inputs: Vec<(RunPosition, NoteInput<'_>, bool)>) -> std::result::Result<Vec<NoteId>, Box<NoteBatchError>> {
        let mut cur = 0;
        self.write_notes_batch(inputs, &mut cur).map_err(|error| Box::new(NoteBatchError { index: cur, error }))
    }

    /// One note's checks and plan, against the document as it is.
    fn prepare_note<'a>(&self, at: RunPosition, input: NoteInput<'a>, endnote: bool) -> Result<NoteJob<'a>> {
        if let NoteInput::Blocks(blocks) = &input
            && blocks.iter().any(|b| b.list.is_some())
        {
            return Err(Error::InvalidValue { what: "list", value: "numbering is written only by append_paragraphs".into() });
        }
        self.write_gate_for(Operation::Structure)?;
        let para = at.para();
        self.check_structure_neighbour(para)?;
        if para.story != crate::StoryIndex::MAIN {
            return Err(Error::UnsupportedContext {
                ancestor: "a story outside w:body",
            });
        }
        let after = if let RunPosition::After(reference) = at {
            let run = self.run_at(reference).ok_or(Error::NoSuchRun {
                paragraph: para.index,
                run: reference.index(),
            })?;
            match run.check_settable() {
                Err(Error::InsideRevision { context: crate::RunContext::Direct }) if run.has_formatting_change() => {
                    return Err(Error::TrackedPropertyChange { element: "w:rPrChange" });
                }
                result => result?,
            }
            let run_path = self.stories[para.story.0].index.path(run.info.frame);
            let p = self
                .paragraph_at(para)
                .ok_or(Error::NoSuchParagraph(para.index))?;
            let para_path = self.stories[para.story.0].index.path(p.info.frame);
            if run_path.len() != para_path.len() + 1 {
                return Err(Error::NestedHyperlink);
            }
            run_path.last().copied()
        } else {
            None
        };

        let (mut path, item) = self.para_location(para)?;
        path.push(item);

        let content = match input {
            NoteInput::Plain(paragraphs) => {
                if paragraphs.is_empty() {
                    return Err(Error::InvalidValue {
                        what: "note paragraphs",
                        value: String::new(),
                    });
                }
                let lines = paragraphs
                    .iter()
                    .enumerate()
                    .map(|(index, text)| {
                        if index == 0 {
                            map_text(&format!(" {text}"))
                        } else {
                            map_text(text)
                        }
                    })
                    .collect::<Result<Vec<_>>>()?;
                NotePlan::Plain(lines)
            }
            NoteInput::Blocks(blocks) => {
                if blocks.is_empty() {
                    return Err(Error::InvalidValue { what: "note content", value: String::new() });
                }
                // The note declares w. Its mark always reaches depth six
                // (notes/note/p/r/rPr/rStyle), as deep as any formatted run.
                let limit = self.pkg.parse_options().max_depth;
                if limit < 6 {
                    return Err(ooxml_core::Error::TooDeep { limit, position: 0 }.into());
                }
                let mut plans = Vec::with_capacity(blocks.len());
                for block in blocks {
                    let style = block.style.as_deref();
                    if let Some(id) = style {
                        self.resolve_style(id, StyleKind::Paragraph)?;
                    }
                    let inherited = |el, attr| self.inherited_ppr_attr(style, el, attr);
                    let format = crate::format::plan_paragraph(None, &block.format, &inherited)?;
                    let runs = self.plan_new_runs(&block.runs)?;
                    plans.push((style, ParagraphPlan { format, runs }));
                }
                NotePlan::Blocks(plans)
            }
        };
        Ok(NoteJob { para, after, path, content, endnote })
    }

    fn write_notes_batch(&mut self, inputs: Vec<(RunPosition, NoteInput<'_>, bool)>, cur: &mut usize) -> Result<Vec<NoteId>> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let mut jobs: Vec<NoteJob<'_>> = Vec::with_capacity(inputs.len());
        let mut seen = HashSet::new();
        let _guard = PathCacheGuard::new(&self.path_cache);
        let prepared = (|| {
            for (i, (at, input, endnote)) in inputs.into_iter().enumerate() {
                *cur = i;
                let job = self.prepare_note(at, input, endnote)?;
                if job.after.is_some() && !seen.insert((job.para, job.after)) {
                    return Err(Error::InvalidValue { what: "note position", value: "two notes after the same run".into() });
                }
                jobs.push(job);
            }
            Ok(())
        })();
        drop(_guard);
        prepared?;
        *cur = 0;
        let target = self.stories[crate::StoryIndex::MAIN.0].id.part.clone();
        let mut source = self.pkg.xml_part(&target)?.clone();
        let mut parts = [
            self.related_note_part("footnotes")?,
            self.related_note_part("endnotes")?,
        ];
        for (part, expected) in parts.iter().zip([Footnotes::QNAME, Endnotes::QNAME]) {
            if let Some(part) = part
                && !self.pkg.xml_part(part)?.root().is(expected)
            {
                return Err(Error::InvalidNotePart);
            }
        }
        let mut used_kind = [false; 2];
        for job in &jobs {
            used_kind[usize::from(job.endnote)] = true;
        }
        let mut high = self.note_high_water;
        for (kind, (definition, reference)) in [("footnote", "footnoteReference"), ("endnote", "endnoteReference")].into_iter().enumerate() {
            if !used_kind[kind] {
                continue;
            }
            for part in self.registry_parts(&[])? {
                let root = self.pkg.xml_part(&part)?.root();
                for node in descendants(root) {
                    if (node.is(w(reference)) || node.is(w(definition)))
                        && let Some(id) = node.attr(w("id"))
                    {
                        high[kind] = high[kind].max(id.parse::<i32>().map_err(|_| Error::InvalidNotePart)?);
                    }
                }
            }
        }
        if self.styles_ambiguous {
            return Err(Error::AmbiguousStylesPart);
        }
        let styles_part = self.styles_part.clone();
        let mut styles = match &styles_part {
            Some(part) => self.pkg.xml_part(part)?.clone(),
            None => self.new_wml_xml("styles")?,
        };
        let mut used = self.used_style_ids()?;
        let mut styles_added = false;
        // Per job: id, body style, reference style. Ids follow item order.
        let mut named = Vec::with_capacity(jobs.len());
        for (i, job) in jobs.iter().enumerate() {
            *cur = i;
            let kind = usize::from(job.endnote);
            high[kind] = high[kind].checked_add(1).ok_or(Error::NoteIdsExhausted)?;
            let (body_name, ref_name, body_id, ref_id) = if job.endnote {
                ("endnote text", "endnote reference", "EndnoteText", "EndnoteReference")
            } else {
                ("footnote text", "footnote reference", "FootnoteText", "FootnoteReference")
            };
            let (body_style, body_added) = match job.content {
                NotePlan::Plain(_) => named_annotation_style(&mut styles, &mut used, body_name, body_id, "paragraph", None)?,
                NotePlan::Blocks(_) => (String::new(), false),
            };
            let (ref_style, ref_added) = named_annotation_style(&mut styles, &mut used, ref_name, ref_id, "character", None)?;
            styles_added |= body_added || ref_added;
            named.push((high[kind], body_style, ref_style));
        }

        // References: each in its paragraph, later anchors first so an earlier index holds.
        let mut order: Vec<usize> = (0..jobs.len()).collect();
        order.sort_by_key(|&i| (jobs[i].para.index, std::cmp::Reverse(jobs[i].after)));
        for i in order {
            *cur = i;
            let job = &jobs[i];
            let (id, _, ref_style) = &named[i];
            let mut p = source.lens_mut_at::<Paragraph>(&job.path)?;
            let mut run = styled_run(&mut p, job.after, ref_style)?;
            let mut num = NumBuffer::new();
            let id_text = id.format_into(&mut num);
            if job.endnote {
                run.insert::<EndnoteReference>()?.set_attr(w("id"), id_text)?;
            } else {
                run.insert::<FootnoteReference>()?.set_attr(w("id"), id_text)?;
            }
        }

        let mut note_docs = [None, None];
        for (i, local) in ["footnotes", "endnotes"].into_iter().enumerate() {
            if !used_kind[i] && parts[i].is_some() {
                continue;
            }
            let mut xml = match &parts[i] {
                Some(part) if *part == target => source.clone(),
                Some(part) => self.pkg.xml_part(part)?.clone(),
                None => {
                    let mut xml = self.new_wml_xml(local)?;
                    if i == 0 {
                        add_separators::<Footnotes, Footnote>(&mut xml)?;
                    } else {
                        add_separators::<Endnotes, Endnote>(&mut xml)?;
                    }
                    xml
                }
            };
            let mut next = None;
            if i == 1 {
                let mut root = xml.lens_mut::<Endnotes>()?;
                for (n, job) in jobs.iter().enumerate().filter(|(_, j)| j.endnote) {
                    *cur = n;
                    let (id, body_style, ref_style) = &named[n];
                    make_note::<Endnotes, Endnote, EndnoteReferenceMark>(&mut root, &mut next, *id, &job.content, body_style, ref_style)?;
                }
            } else {
                let mut root = xml.lens_mut::<Footnotes>()?;
                for (n, job) in jobs.iter().enumerate().filter(|(_, j)| !j.endnote) {
                    *cur = n;
                    let (id, body_style, ref_style) = &named[n];
                    make_note::<Footnotes, Footnote, FootnoteReferenceMark>(&mut root, &mut next, *id, &job.content, body_style, ref_style)?;
                }
            }
            note_docs[i] = Some(xml);
        }
        *cur = 0;

        let settings = if parts.iter().any(Option::is_none) {
            if self.settings_parts.len() > 1 {
                return Err(Error::AmbiguousSettings);
            }
            let part = self.settings_parts.first().cloned();
            let mut xml = match &part {
                Some(part) => self.pkg.xml_part(part)?.clone(),
                None => self.new_wml_xml("settings")?,
            };
            let separator_ids = |index: usize| {
                let Some(part) = &parts[index] else {
                    return SEPARATORS.map(|(_, id)| id).to_vec();
                };
                let root = self.pkg.parsed_part(part).expect("parsed note part").root();
                let name = if index == 0 { "footnote" } else { "endnote" };
                root.elements()
                    .filter(|node| {
                        node.is(w(name))
                            && matches!(
                                node.attr(w("type")),
                                Some("separator" | "continuationSeparator")
                            )
                    })
                    .filter_map(|node| node.attr(w("id")))
                    .collect()
            };
            let mut settings = xml.lens_mut::<Settings>()?;
            settings_separators::<FootnoteDocumentWideProperties, FootnoteSpecialReference>(
                &mut settings,
                &separator_ids(0),
            )?;
            settings_separators::<EndnoteDocumentWideProperties, EndnoteSpecialReference>(
                &mut settings,
                &separator_ids(1),
            )?;
            Some((part, xml))
        } else {
            None
        };

        let mut plan = RegistryPlan::new(&self.pkg);
        let note_in_target = jobs.iter().any(|j| parts[usize::from(j.endnote)].as_deref() == Some(&target));
        if !note_in_target {
            plan.stage_part(&self.pkg, &target, source)?;
        }
        for (i, local) in ["footnotes", "endnotes"].into_iter().enumerate() {
            if let Some(xml) = note_docs[i].take() {
                parts[i] = Some(self.stage_wml_part(&mut plan, local, parts[i].take(), xml)?);
            }
        }
        let styles_part = if styles_added {
            Some(self.stage_wml_part(&mut plan, "styles", styles_part, styles)?)
        } else {
            styles_part
        };
        let settings_part = settings
            .map(|(part, xml)| self.stage_wml_part(&mut plan, "settings", part, xml))
            .transpose()?;
        self.pkg.apply(plan)?;
        self.styles_part = styles_part;
        if self.settings_parts.is_empty() {
            self.settings_parts.extend(settings_part);
        }
        for (part, story_kind) in parts
            .into_iter()
            .zip([StoryKind::Footnotes, StoryKind::Endnotes])
        {
            self.refresh_note_story(story_kind, part.expect("both note parts staged"));
        }
        self.reindex(crate::StoryIndex::MAIN);
        for job in &jobs {
            self.bump(job.para);
        }
        self.note_high_water = high;
        Ok(named.iter().map(|(id, ..)| NoteId(*id)).collect())
    }
}

/// A prepared note of a batch.
struct NoteJob<'a> {
    para: ParaRef,
    after: Option<usize>,
    path: Vec<usize>,
    content: NotePlan<'a>,
    endnote: bool,
}

/// One note of [`Document::add_notes_at`]: a footnote or endnote with its reference at `at`.
#[derive(Clone, Copy, Debug)]
pub struct NoteItem<'a> {
    pub at: RunPosition,
    pub endnote: bool,
    pub blocks: &'a [NewParagraph],
}

/// A refusal of [`Document::add_notes_at`]: the item that refuses.
#[derive(Debug)]
pub struct NoteBatchError {
    pub index: usize,
    pub error: Error,
}

// Settings reference decimal IDs. Preserve lexical equality for tokens
// outside the note ID domain without conflating separate invalid values.
fn same_note_id(a: &str, b: &str) -> bool {
    parse_i32(a).zip(parse_i32(b)).map_or(a == b, |(a, b)| a == b)
}

fn settings_separators<P, S>(settings: &mut LensMut<'_, Settings>, ids: &[&str]) -> Result<()>
where
    P: ChildOf<Settings>,
    S: ChildOf<P>,
{
    let mut props = settings.get_or_insert_with_ns::<P>(W)?;
    for &id in ids {
        if !props
            .as_lens()
            .raw()
            .elements()
            .any(|node| node.is(S::QNAME) && node.attr(w("id")).is_some_and(|old| same_note_id(old, id)))
        {
            props.insert::<S>()?.set_attr(w("id"), id)?;
        }
    }
    Ok(())
}

pub(crate) fn named_annotation_style(
    xml: &mut XmlDocument,
    used: &mut BTreeSet<String>,
    name: &str,
    stem: &str,
    kind: &str,
    size: Option<&str>,
) -> Result<(String, bool)> {
    let mut styles = xml.lens_mut::<Styles>()?;
    let view = styles.as_lens();
    let existing = || view.raw().elements().filter(|node| node.is(Style::QNAME));
    let mut named = existing().filter(|node| {
        node.attr(w("type")).unwrap_or("paragraph") == kind
            && node.elements().any(|child| {
                child.is(StyleName::QNAME)
                    && child
                        .attr(w("val"))
                        .is_some_and(|value| value.eq_ignore_ascii_case(name))
            })
    });
    if let Some(style) = named.next() {
        let id = style
            .attr(w("styleId"))
            .filter(|id| !id.is_empty())
            .ok_or(Error::InvalidNotePart)?;
        if named.next().is_some()
            || existing()
                .filter(|node| {
                    node.attr(w("styleId"))
                        .is_some_and(|other| other.eq_ignore_ascii_case(id))
                })
                .count()
                != 1
        {
            return Err(Error::AmbiguousStyle { id: id.into() });
        }
        return Ok((id.into(), false));
    }
    drop(named);
    let id = std::iter::once(stem.to_owned())
        .chain((1..).map(|i| format!("{stem}{i}")))
        .find(|id| used.insert(id.to_ascii_lowercase()))
        .expect("finite registry");
    let mut style = styles.insert_with_ns::<Style>(W)?;
    style.set_attr(w("type"), kind)?;
    style.set_attr(w("styleId"), &id)?;
    style.insert::<StyleName>()?.set_attr(w("val"), name)?;
    if let Some(size) = size {
        let mut props = style.insert::<StyleRunProperties>()?;
        props.insert::<FontSize>()?.set_attr(w("val"), size)?;
        props.insert::<FontSizeComplexScript>()?.set_attr(w("val"), size)?;
    } else if kind == "character" {
        style
            .insert::<StyleRunProperties>()?
            .insert::<VerticalTextAlignment>()?
            .set_attr(w("val"), "superscript")?;
    }
    Ok((id, true))
}

#[cfg(test)]
mod tests {
    use super::same_note_id;
    use crate::{Document, Error, NewParagraph, NewRun, NoteItem, ParaRef, RunPiece, RunPosition, RunRef, StoryIndex};

    #[test]
    fn note_separator_id_comparison_preserves_lexical_fallback() {
        for (a, b) in [
            ("+0", "0"),
            (" -0\t", "00"),
            ("+2147483647", "2147483647"),
            ("-02147483648", "-2147483648"),
            ("bad", "bad"),
            ("2147483648", "2147483648"),
        ] {
            assert!(same_note_id(a, b), "{a:?}, {b:?}");
        }
        for (a, b) in [
            ("0", "1"),
            ("bad", "other"),
            ("bad", "0"),
            ("2147483648", "+2147483648"),
            ("-2147483649", "-02147483649"),
            ("\u{a0}0", "0"),
        ] {
            assert!(!same_note_id(a, b), "{a:?}, {b:?}");
        }
    }

    fn para(i: usize) -> ParaRef {
        ParaRef::new(StoryIndex::MAIN, i)
    }

    fn text(t: &str) -> NewParagraph {
        NewParagraph { runs: vec![NewRun { pieces: vec![RunPiece::Text(t.into())], ..Default::default() }], ..Default::default() }
    }

    fn doc(paragraphs: usize) -> Document {
        let body: String = (0..paragraphs).map(|i| format!("<w:p><w:r><w:t>a{i}</w:t></w:r><w:r><w:t>b{i}</w:t></w:r></w:p>")).collect();
        Document::from_bytes(crate::test_package::docx(&body, None)).unwrap()
    }

    /// (position, endnote) of a mixed batch: several `EndOf` in one paragraph, two distinct anchors in another.
    fn mixed() -> Vec<(RunPosition, bool)> {
        let run = |p, r| RunPosition::After(RunRef::new(para(p), r));
        vec![
            (RunPosition::EndOf(para(0)), false),
            (run(1, 0), false),
            (RunPosition::EndOf(para(0)), true),
            (run(1, 1), true),
            (RunPosition::EndOf(para(2)), false),
            (run(3, 0), true),
            (RunPosition::EndOf(para(1)), false),
        ]
    }

    /// The same notes one call at a time: a later anchor of a paragraph moves by the references before it.
    fn one_by_one(doc: &mut Document, items: &[(RunPosition, bool)], blocks: &[NewParagraph]) {
        let mut added: std::collections::HashMap<usize, Vec<usize>> = Default::default();
        for (n, (at, endnote)) in items.iter().enumerate() {
            let at = match at {
                RunPosition::After(r) => {
                    let shift = added.get(&r.para().index()).map_or(0, |a| a.iter().filter(|x| **x < r.index()).count());
                    RunPosition::After(RunRef::new(r.para(), r.index() + shift))
                }
                eo => *eo,
            };
            if let RunPosition::After(r) = items[n].0 {
                added.entry(r.para().index()).or_default().push(r.index());
            }
            let block = std::slice::from_ref(&blocks[n]);
            if *endnote { doc.add_endnote_blocks(at, block).unwrap() } else { doc.add_footnote_blocks(at, block).unwrap() };
        }
    }

    #[test]
    fn batch_writes_the_bytes_of_the_one_by_one_calls() {
        let items = mixed();
        let blocks: Vec<_> = (0..items.len()).map(|i| text(&format!("note {i}"))).collect();
        let batch: Vec<_> = items.iter().zip(&blocks).map(|((at, endnote), b)| NoteItem { at: *at, endnote: *endnote, blocks: std::slice::from_ref(b) }).collect();
        let (mut a, mut b) = (doc(4), doc(4));
        let ids = a.add_notes(&batch).unwrap();
        one_by_one(&mut b, &items, &blocks);
        assert_eq!(ids.iter().map(|i| i.0).collect::<Vec<_>>(), [1, 2, 1, 2, 3, 3, 4]);
        assert_eq!(a.to_bytes().unwrap(), b.to_bytes().unwrap());
        // A second batch on a document that has the parts: ids go on.
        let again = [NoteItem { at: RunPosition::EndOf(para(3)), endnote: false, blocks: &blocks[..1] }, NoteItem { at: RunPosition::EndOf(para(3)), endnote: false, blocks: &blocks[..1] }];
        let ids = a.add_notes(&again).unwrap();
        assert_eq!(ids.iter().map(|i| i.0).collect::<Vec<_>>(), [5, 6]);
        for _ in 0..2 {
            b.add_footnote_blocks(RunPosition::EndOf(para(3)), &blocks[..1]).unwrap();
        }
        assert_eq!(a.to_bytes().unwrap(), b.to_bytes().unwrap());
        assert!(a.add_notes(&[]).unwrap().is_empty());
    }

    #[test]
    fn batch_refusals_write_nothing_and_name_the_item() {
        let ok = text("n");
        let mut bad_style = text("n");
        bad_style.style = Some("NoSuchStyle".into());
        let listed = NewParagraph { list: Some((1, 0)), ..text("n") };
        let run = |p, r| RunPosition::After(RunRef::new(para(p), r));
        let item = |at, blocks: &'static [NewParagraph]| NoteItem { at, endnote: false, blocks };
        let (ok, bad_style, listed) = (&*Box::leak(Box::new([ok])), &*Box::leak(Box::new([bad_style])), &*Box::leak(Box::new([listed])));
        let cases: Vec<(Vec<NoteItem>, usize)> = vec![
            (vec![item(RunPosition::EndOf(para(0)), ok), item(RunPosition::EndOf(para(1)), bad_style)], 1),
            (vec![item(RunPosition::EndOf(para(0)), ok), item(RunPosition::EndOf(para(1)), ok), item(RunPosition::EndOf(para(2)), listed)], 2),
            (vec![item(run(0, 0), ok), item(run(0, 0), ok)], 1),
            (vec![item(RunPosition::EndOf(para(0)), ok), item(run(1, 9), ok)], 1),
            (vec![item(RunPosition::EndOf(para(0)), ok), item(RunPosition::EndOf(para(9)), ok)], 1),
            (vec![item(RunPosition::EndOf(para(0)), &[])], 0),
        ];
        for (items, index) in cases {
            let mut d = doc(3);
            let before = d.to_bytes().unwrap();
            let e = d.add_notes_at(&items).unwrap_err();
            assert_eq!(e.index, index, "{:?}", e.error);
            assert_eq!(d.to_bytes().unwrap(), before, "Err => byte-identical: {:?}", e.error);
        }
        let mut d = doc(3);
        let e = d.add_notes_at(&[item(run(0, 0), ok), item(run(0, 0), ok)]).unwrap_err();
        assert!(matches!(e.error, Error::InvalidValue { what: "note position", .. }));
    }

    /// The story is walked once for any number of notes (the one-by-one calls walk it once each).
    #[test]
    fn batch_walks_the_story_a_constant_number_of_times() {
        use crate::document::REINDEXES;
        let block = [text("n")];
        let walks = |n: usize, batch: bool| {
            let mut d = doc(n);
            let before = REINDEXES.with(|c| c.get());
            if batch {
                let items: Vec<_> = (0..n).map(|i| NoteItem { at: RunPosition::EndOf(para(i)), endnote: i % 2 == 0, blocks: &block }).collect();
                d.add_notes(&items).unwrap();
            } else {
                for i in 0..n {
                    d.add_footnote_blocks(RunPosition::EndOf(para(i)), &block).unwrap();
                }
            }
            REINDEXES.with(|c| c.get()) - before
        };
        assert_eq!(walks(200, true), walks(5, true));
        assert_eq!(walks(5, true), 1);
        assert_eq!(walks(200, false), 200);
    }

    /// Each ancestor's property revisions are scanned once per batch, not once per note (#997).
    #[test]
    fn batch_path_check_is_linear() {
        use crate::revisions::SIBLINGS_SCANNED;
        let block = [text("n")];
        let scanned = |n: usize| {
            let mut d = doc(n);
            let items: Vec<_> = (0..n).map(|i| NoteItem { at: RunPosition::After(RunRef::new(para(i), 1)), endnote: false, blocks: &block }).collect();
            let before = SIBLINGS_SCANNED.with(|c| c.get());
            d.add_notes(&items).unwrap();
            SIBLINGS_SCANNED.with(|c| c.get()) - before
        };
        let (small, large) = (scanned(100), scanned(400));
        assert!(large < small * 5, "{small} -> {large}");
    }

    /// Notes in paragraphs inside every wrapper kind: the batch refuses the item, with the error, that the
    /// single call does, and the cached check answers as `check_path` for every paragraph.
    #[test]
    fn cached_path_check_matches_the_plain_check() {
        let a = r#"w:id="1" w:author="a" w:date="2020-01-01T00:00:00Z""#;
        let run = "<w:r><w:t>x</w:t></w:r>";
        let mut body = String::new();
        for w in ["ins", "del", "moveFrom", "moveTo"] {
            body += &format!("<w:p><w:{w} {a}>{run}</w:{w}></w:p>");
        }
        body += &format!("<w:p><w:pPr><w:rPr><w:ins {a}/></w:rPr></w:pPr>{run}</w:p>");
        body += &format!("<w:p><w:pPr><w:pPrChange {a}><w:pPr/></w:pPrChange></w:pPr>{run}</w:p>");
        body += &format!("<w:sdt><w:sdtContent><w:p>{run}</w:p></w:sdtContent></w:sdt>");
        body += &format!("<w:customXml w:element=\"e\"><w:p>{run}</w:p></w:customXml>");
        body += &format!("<w:p><w:hyperlink w:anchor=\"b\">{run}</w:hyperlink></w:p>");
        body += &format!("<w:p><w:fldSimple w:instr=\" PAGE \">{run}</w:fldSimple></w:p>");
        body += &format!("<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>{run}<w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>");
        body += &format!("<w:tbl><w:tr><w:tc><w:p>{run}</w:p></w:tc></w:tr></w:tbl>");
        body += &format!("<w:tbl><w:tr><w:trPr><w:ins {a}/></w:trPr><w:tc><w:p>{run}</w:p></w:tc></w:tr></w:tbl>");
        body += &format!("<w:tbl><w:tr><w:tc><w:tcPr><w:cellIns {a}/></w:tcPr><w:p>{run}</w:p></w:tc></w:tr></w:tbl>");
        body += &format!("<w:p>{run}{run}</w:p>");
        let mk = || Document::from_bytes(crate::test_package::docx(&body, None)).unwrap();
        let probe = mk();
        let count = probe.stories[0].index.paragraphs.len();
        assert!(count >= 14, "{count}");
        // The cached verdict equals the plain one, asked twice and in any order.
        let mut cache = Default::default();
        for pass in 0..2 {
            for i in (0..count).rev() {
                let info = &probe.stories[0].index.paragraphs[i];
                let path = probe.stories[0].index.path(info.frame);
                let root = probe.story_root_node(StoryIndex::MAIN);
                let plain = crate::revisions::check_path(root, &path).map_err(|e| format!("{e:?}"));
                let cached = crate::revisions::check_path_cached(root, 0, &path, &mut cache).map_err(|e| format!("{e:?}"));
                assert_eq!(plain, cached, "paragraph {i}, pass {pass}");
            }
        }
        let block = [text("n")];
        let item = |i: usize, after: bool| NoteItem { at: if after { RunPosition::After(RunRef::new(para(i), 0)) } else { RunPosition::EndOf(para(i)) }, endnote: false, blocks: &block };
        let (mut ok, mut refused) = (0, 0);
        for after in [false, true] {
            let singles: Vec<_> = (0..count).map(|i| mk().add_notes_at(&[item(i, after)]).map(|_| ()).map_err(|e| format!("{:?}", e.error))).collect();
            ok += singles.iter().filter(|r| r.is_ok()).count();
            refused += singles.iter().filter(|r| r.is_err()).count();
            // Batch of every item: stops at the first refusal, with that item's single-call error.
            let items: Vec<_> = (0..count).map(|i| item(i, after)).collect();
            let mut d = mk();
            let before = d.to_bytes().unwrap();
            match (singles.iter().position(Result::is_err), d.add_notes_at(&items)) {
                (None, Ok(_)) => {}
                (Some(first), Err(e)) => {
                    assert_eq!((e.index, format!("{:?}", e.error)), (first, singles[first].clone().unwrap_err()));
                    assert_eq!(d.to_bytes().unwrap(), before);
                }
                (first, r) => panic!("{first:?} vs {:?}", r.map(|_| ())),
            }
            // Each ok item alone, as a batch of the ok items: same bytes as one-by-one.
            let oks: Vec<_> = (0..count).filter(|i| singles[*i].is_ok()).collect();
            let (mut x, mut y) = (mk(), mk());
            x.add_notes(&oks.iter().map(|i| item(*i, after)).collect::<Vec<_>>()).unwrap();
            for i in &oks {
                y.add_notes(&[item(*i, after)]).unwrap();
            }
            assert_eq!(x.to_bytes().unwrap(), y.to_bytes().unwrap());
        }
        assert!(ok > 0 && refused > 5, "{ok} ok, {refused} refused");
    }

    /// The path cache is off after a batch, Ok or Err (a stale cache would misjudge later edits).
    #[test]
    fn path_cache_is_cleared_after_a_batch() {
        let block = [text("n")];
        let mut d = doc(3);
        let ok = NoteItem { at: RunPosition::EndOf(para(0)), endnote: false, blocks: &block };
        d.add_notes_at(&[ok]).unwrap();
        assert!(d.path_cache.lock().unwrap().is_none());
        let bad = NoteItem { at: RunPosition::EndOf(para(99)), endnote: false, blocks: &block };
        assert!(d.add_notes_at(&[ok, bad]).is_err());
        assert!(d.path_cache.lock().unwrap().is_none());
    }
}
