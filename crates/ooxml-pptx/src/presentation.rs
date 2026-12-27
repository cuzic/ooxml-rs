//! `Presentation`: open/save, the slide list, lazy slide access (ADR-0005 §2).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use ooxml_core::{ElementSpec, Lens, Package, QName, XmlDocument};
use ooxml_schema::pml::{self, SlideId, SlideIdList, SlideIdView};

use crate::error::{Error, Result};
use crate::names::MODERN_COMMENTS_REL;
use crate::read::{Slide, SlideInfo};
use crate::refs::SlideRefs;
use crate::replace::{self, BodyCtx, FindOptions, Match, OnRefusal, ParaPlan, ReplaceOptions, ReplaceReport, Scope, TextLocation};
use crate::notes::{NotesMut, NotesRef};
use crate::slides::LayoutRef;
use crate::write::{EditPart, Guard, LayoutMut, SlideMut, node_at};

/// A part searched by `find`/`replace_all`: a slide or its notes slide.
#[derive(Clone, Debug)]
struct Unit {
    slide: usize,
    part: String,
    notes: bool,
}

/// (text body path, paragraph child index, location, plan) of one paragraph.
type PlannedParagraph = (Vec<usize>, usize, TextLocation, ParaPlan);

#[derive(Clone, Debug)]
pub(crate) struct SlideEntry {
    pub(crate) slide_id: u32,
    pub(crate) part: Option<String>,
}

/// An open PowerPoint package (`.pptx`, `.pptm`, `.ppsx`, `.potx`).
///
/// Every part that is not edited is written back with its original
/// compressed bytes (ADR-0001 Layer 1). Only slide parts are ever edited;
/// the presentation part is parsed read-only.
///
/// # Examples
///
/// ```no_run
/// use ooxml_pptx::Presentation;
///
/// let mut pres = Presentation::open("deck.pptx")?;
/// for i in 0..pres.slide_count() {
///     for shape in pres.slide(i)?.shapes() {
///         if let Some(body) = shape.text_body() {
///             println!("slide {i}, shape {:?}: {}", shape.name(), body.text());
///         }
///     }
/// }
/// if let Some(id) = pres.slide(0)?.placeholders().first().map(|p| p.id()).transpose()? {
///     pres.slide_mut(0)?.shape_mut_by_id(id)?.text_body_mut()?.set_text("New title")?;
///     pres.save("deck.pptx")?;
/// }
/// # Ok::<(), ooxml_pptx::Error>(())
/// ```
///
/// A complete, runnable version is `examples/replace_text.rs`.
#[derive(Debug)]
pub struct Presentation {
    pub(crate) pkg: Package,
    pub(crate) link_identity: std::sync::Arc<()>,
    pub(crate) slides: Vec<SlideEntry>,
    /// The presentation part (`ppt/presentation.xml`).
    pub(crate) main: String,
    /// Session high-water mark of `p:sldId@id`: the largest id seen,
    /// allocated or removed while this value lives (ADR-0012 §3, review
    /// m2/N6). Lost when the `Presentation` is dropped.
    pub(crate) slide_id_high_water: u32,
    /// Table edit state that outlives one `SlideMut` (deleted `a16` ids),
    /// by slide part (ADR-0013 §2: the session is the `Presentation`).
    tables: std::collections::BTreeMap<String, crate::write::TableSession>,
    pub(crate) comment_ids: std::collections::HashSet<String>,
    /// Built by `new`/`new_with` from the built-in template rather than
    /// opened from a file: the whole output counts as build output for
    /// [`Self::to_bytes_with_compression`] (ADR-0037 §6).
    pub(crate) from_template: bool,
}

impl Presentation {
    /// Opens a file (read fully into memory).
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::from_package(Package::open(path)?)
    }

    /// Opens a package from bytes.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        Self::from_package(Package::from_bytes(bytes)?)
    }

    pub(crate) fn from_package(mut pkg: Package) -> Result<Self> {
        let main = pkg.main_document_part().ok_or_else(|| Error::NotAPresentation("no officeDocument relationship".into()))?;
        if !pkg.contains(&main) {
            return Err(Error::NotAPresentation(format!("officeDocument target {main:?} does not exist")));
        }
        let slides = scan_slides(&mut pkg, &main)?;
        let slide_id_high_water = slides.iter().map(|e| e.slide_id).max().unwrap_or(0);
        Ok(Presentation { pkg, link_identity: Default::default(), slides, main, slide_id_high_water, tables: Default::default(), comment_ids: Default::default(), from_template: false })
    }

    /// Re-reads the slide list after a structural edit.
    pub(crate) fn rescan(&mut self) -> Result<()> {
        self.slides = scan_slides(&mut self.pkg, &self.main)?;
        self.tables.retain(|part, _| self.pkg.contains(part));
        Ok(())
    }

    /// Saves to `path` (temp file + rename; the same path is safe).
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        Ok(self.pkg.save(path)?)
    }

    /// The package as bytes.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(self.pkg.to_bytes()?)
    }

    /// The package as bytes with the ZIP compression method chosen per
    /// save (the `compression` option, ADR-0037 §6).
    ///
    /// A deck built by [`Self::new`]/[`Self::new_with`] counts as wholly
    /// built output, so every part uses the requested method. A deck
    /// opened from a file keeps the input's method (and bytes) for every
    /// part the session did not rewrite; only rewritten parts (edited,
    /// replaced, added) use the requested method. A rewritten directory
    /// entry stays `Stored` either way.
    pub fn to_bytes_with_compression(&self, compressed: bool) -> Result<Vec<u8>> {
        if self.from_template {
            Ok(self.pkg.to_bytes_with_compression(compressed)?)
        } else {
            Ok(self.pkg.to_bytes_with_fresh_compression(compressed)?)
        }
    }

    /// Saves to `path` like [`Self::save`] (temp file + rename; the same
    /// path is safe), choosing the ZIP compression method per save as in
    /// [`Self::to_bytes_with_compression`].
    pub fn save_with_compression(&self, path: impl AsRef<Path>, compressed: bool) -> Result<()> {
        Ok(ooxml_core::write_atomic(path, &self.to_bytes_with_compression(compressed)?)?)
    }

    /// The underlying package (read-only), e.g. to read other parts.
    pub fn package(&self) -> &Package {
        &self.pkg
    }

    /// Number of entries in `p:sldIdLst`.
    pub fn slide_count(&self) -> usize {
        self.slides.len()
    }

    pub(crate) fn entry(&self, index: usize) -> Result<(SlideInfo, String)> {
        let e = self.slides.get(index).ok_or(Error::SlideIndexOutOfRange { index, count: self.slides.len() })?;
        let part = e.part.clone().ok_or(Error::DanglingSlide { slide_id: e.slide_id })?;
        Ok((SlideInfo { index, slide_id: e.slide_id, part_name: part.clone() }, part))
    }

    /// Slides in `p:sldIdLst` order; an entry whose `r:id` does not resolve
    /// to an existing part is `Err(DanglingSlide)` (never skipped).
    pub fn slides(&self) -> impl Iterator<Item = Result<SlideInfo>> + '_ {
        (0..self.slides.len()).map(|i| self.entry(i).map(|(info, _)| info))
    }

    /// The `index`-th slide, parsed on first access. Never marks anything dirty.
    pub fn slide(&mut self, index: usize) -> Result<Slide<'_>> {
        let (info, part) = self.entry(index)?;
        let doc = self.pkg.xml_part(&part)?;
        Lens::<pml::Slide>::root(doc.root())?;
        Ok(Slide { doc, info })
    }

    /// The `index`-th slide for editing. Scans the slide's `p:timing` and
    /// its modern comment parts (read-only; they stay Raw) so that edits
    /// of referenced text can be refused (ADR-0005 §6).
    pub fn slide_mut(&mut self, index: usize) -> Result<SlideMut<'_>> {
        let (info, part) = self.entry(index)?;
        let mut refs = self.comment_refs(&part)?;
        let table_styles = self.table_style_ids();
        let tables = self.tables.entry(part.clone()).or_default();
        let doc = self.pkg.xml_part(&part)?;
        if !doc.root().is(pml::Slide::QNAME) {
            return Err(Lens::<pml::Slide>::root(doc.root()).unwrap_err().into());
        }
        refs.scan_timing(doc.root());
        let doc = EditPart::Package { package: &mut self.pkg, name: part, slides: &self.slides, link_identity: &self.link_identity };
        Ok(SlideMut { doc, info, refs, table_styles, tables })
    }

    /// The layout for editing (ADR-0036 §2): fixed objects, placeholders
    /// and the background. The layout's `p:timing` is scanned like a
    /// slide's (ADR-0005 §6); layouts have no comment anchors.
    ///
    /// Errors: [`Error::LayoutNotFound`] (not reachable from a listed
    /// master), parse errors.
    pub fn layout_mut(&mut self, layout: &LayoutRef) -> Result<LayoutMut<'_>> {
        if !self.layouts()?.iter().any(|l| l.part == layout.part) {
            return Err(Error::LayoutNotFound(layout.part.clone()));
        }
        let part = layout.part.clone();
        let mut refs = SlideRefs::default();
        let table_styles = self.table_style_ids();
        let tables = self.tables.entry(part.clone()).or_default();
        let doc = self.pkg.xml_part(&part)?;
        Lens::<pml::SlideLayout>::root(doc.root())?;
        refs.scan_timing(doc.root());
        let doc = EditPart::Package { package: &mut self.pkg, name: part, slides: &self.slides, link_identity: &self.link_identity };
        Ok(LayoutMut { doc, info: layout.clone(), refs, table_styles, tables })
    }

    /// The modern comment anchors of a slide part (ADR-0005 §6), scanned
    /// read-only; unreadable comment parts lock everything.
    pub(crate) fn comment_refs(&self, part: &str) -> Result<SlideRefs> {
        let mut refs = SlideRefs::default();
        let rels = self.pkg.relationships(part)?;
        for r in rels.by_type(MODERN_COMMENTS_REL) {
            // Fail closed: a comment part that cannot be located, read or
            // parsed — for whatever reason, including resource limits of the
            // XML layer — is `None`, and `scan_comments(None)` locks the text
            // of **every** shape of the slide (ADR-0005 §6). The error itself
            // is not propagated: the slide stays readable and editable
            // outside text (and its text edits are refused with
            // `CommentAnchoredText`).
            let doc = match rels.resolve(r).filter(|p| self.pkg.contains(p)) {
                None => None,
                Some(p) => match self.pkg.read_part(&p) {
                    Err(_) => None,
                    Ok(b) => XmlDocument::parse(&b).ok(),
                },
            };
            refs.scan_comments(doc.as_ref());
        }
        Ok(refs)
    }

    /// `a:tblStyle@styleId`s defined in the presentation's `tableStyles`
    /// part (found by relationship); empty when absent or unreadable.
    fn table_style_ids(&self) -> Vec<String> {
        use crate::write::table_style::{existing_part, style_ids};
        let Some(part) = existing_part(&self.pkg, &self.main).ok().flatten() else {
            return Vec::new();
        };
        let Ok(bytes) = self.pkg.read_part(&part) else {
            return Vec::new();
        };
        XmlDocument::parse_with(&bytes, &self.pkg.parse_options())
            .ok()
            .and_then(|doc| style_ids(&doc).ok())
            .unwrap_or_default()
    }

    /// Parses the whole deck once — every slide's layout, master and theme,
    /// the comment parts — and returns a read view (ADR-0008 §1.1, §5).
    /// Never marks anything dirty.
    pub fn deck(&mut self) -> Result<crate::Deck<'_>> {
        let main = self.pkg.main_document_part().ok_or_else(|| Error::NotAPresentation("no officeDocument relationship".into()))?;
        let entries: Vec<(u32, Option<String>)> = self.slides.iter().map(|e| (e.slide_id, e.part.clone())).collect();
        let crate::deck::Loaded { slides, rels, masters, layouts } = crate::deck::load(&mut self.pkg, &main, &entries)?;
        let pkg = &self.pkg;
        let pres_part = pkg.part_names().find(|n| *n == main).ok_or_else(|| Error::NotAPresentation(main.clone()))?;
        let pres = pkg.parsed_part(&main).ok_or_else(|| Error::NotAPresentation(main.clone()))?;
        Ok(crate::Deck { pkg, pres_part, pres, slides, rels, masters, layouts })
    }

    /// The notes slide part of slide `index` (`None` if it has none).
    fn notes_part_of(&self, index: usize) -> Result<(SlideInfo, Option<String>)> {
        let (info, part) = self.entry(index)?;
        let notes = crate::notes::notes_part(&self.pkg, &part)?;
        Ok((info, notes))
    }

    /// The notes slide of slide `index`, read-only (`None` if the slide has
    /// none; ADR-0008 §2). Never marks anything dirty.
    pub fn notes(&mut self, index: usize) -> Result<Option<NotesRef<'_>>> {
        let (slide, Some(part)) = self.notes_part_of(index)? else { return Ok(None) };
        let doc = self.pkg.xml_part(&part)?;
        Lens::<pml::NotesSlide>::root(doc.root())?;
        Ok(Some(NotesRef { doc, slide, part }))
    }

    /// The notes slide of slide `index` for editing ([`NotesMut::body_mut`]
    /// gives the Phase 0 text API on the notes body). Only the notes part
    /// becomes dirty.
    ///
    /// Returns [`Error::NoNotesSlide`] when notes are absent. Use
    /// [`Self::notes_mut_or_create`] to create them. Invalid slide indices,
    /// dangling slides and parse errors are also reported.
    pub fn notes_mut(&mut self, index: usize) -> Result<NotesMut<'_>> {
        let (slide, part) = self.notes_part_of(index)?;
        let part = part.ok_or(Error::NoNotesSlide { slide_id: slide.slide_id })?;
        // parse read-only first: a part that is not p:notes stays clean
        Lens::<pml::NotesSlide>::root(self.pkg.xml_part(&part)?.root())?;
        Ok(self.notes_handle(slide, part))
    }

    pub(crate) fn notes_handle(&mut self, slide: SlideInfo, part: String) -> NotesMut<'_> {
        let doc = EditPart::Package { package: &mut self.pkg, name: part.clone(), slides: &self.slides, link_identity: &self.link_identity };
        NotesMut { doc, slide, part }
    }

    /// The units searched by `scope`: slides, and notes bodies.
    fn scope_units(&self, scope: Scope) -> Result<Vec<Unit>> {
        let slide = |i: usize| -> Result<Unit> { Ok(Unit { slide: i, part: self.entry(i)?.1, notes: false }) };
        let notes = |i: usize, required: bool| -> Result<Option<Unit>> {
            let (info, part) = self.notes_part_of(i)?;
            match part {
                Some(part) => Ok(Some(Unit { slide: i, part, notes: true })),
                None if required => Err(Error::NoNotesSlide { slide_id: info.slide_id }),
                None => Ok(None),
            }
        };
        let mut out = Vec::new();
        match scope {
            Scope::Slides => {
                for i in 0..self.slides.len() {
                    out.push(slide(i)?);
                }
            }
            Scope::Slide(i) => out.push(slide(i)?),
            Scope::SlidesAndNotes => {
                let mut seen_notes = BTreeSet::new();
                for i in 0..self.slides.len() {
                    out.push(slide(i)?);
                    if let Some(unit) = notes(i, false)?
                        && seen_notes.insert(unit.part.clone())
                    {
                        out.push(unit);
                    }
                }
            }
            Scope::Notes(i) => out.extend(notes(i, true)?),
        }
        Ok(out)
    }

    /// The text bodies of a unit: every target of a slide; the notes body
    /// of a notes slide (none if it has no body, unless `required`).
    fn unit_targets(&mut self, u: &Unit, required: bool) -> Result<Vec<(replace::Target, Option<u32>)>> {
        let doc = self.pkg.xml_part(&u.part)?;
        if !u.notes {
            Lens::<pml::Slide>::root(doc.root())?;
            return Ok(replace::targets(doc).into_iter().map(|t| (t, None)).collect());
        }
        Lens::<pml::NotesSlide>::root(doc.root())?;
        match crate::notes::body_loc(doc) {
            Ok(l) => {
                let t = replace::Target { shape: l.shape, cell: None, body: l.body };
                // Some(id) marks an editable notes body; None one inside mc:AlternateContent
                Ok(vec![(t, (!l.in_ac).then_some(l.shape_id))])
            }
            Err(e) if required => Err(e),
            Err(_) => Ok(Vec::new()),
        }
    }

    /// Every literal match of `pattern` in the paragraphs of the slides in
    /// scope (ADR-0008 §4): text bodies of `p:sp` (groups included), table
    /// cells (merged ones too) and the representative shape of an
    /// `mc:AlternateContent`; with [`Scope::SlidesAndNotes`] /
    /// [`Scope::Notes`] also the notes body (§2). Matches never cross
    /// paragraphs; byte ranges refer to [`crate::ParagraphRef::text`].
    /// Never marks anything dirty.
    ///
    /// Errors: [`Error::InvalidPattern`], [`Error::DanglingSlide`],
    /// [`Error::SlideIndexOutOfRange`], [`Error::NoNotesSlide`] and
    /// [`Error::NoNotesBody`] for [`Scope::Notes`], parse errors.
    pub fn find(&mut self, pattern: &str, opts: &FindOptions) -> Result<Vec<Match>> {
        replace::check_pattern(pattern)?;
        let required = matches!(opts.scope, Scope::Notes(_));
        let mut out = Vec::new();
        for u in self.scope_units(opts.scope)? {
            let targets = self.unit_targets(&u, required)?;
            let doc = self.pkg.xml_part(&u.part)?;
            let root = doc.root();
            for (t, _) in targets {
                let body = node_at(root, &t.body).expect("target path");
                for (k, pc) in replace::paragraphs(body).into_iter().enumerate() {
                    let text = replace::paragraph_text(node_at(body, &[pc]).expect("paragraph"));
                    for range in replace::find_in(&text, pattern, opts.ascii_case_insensitive) {
                        out.push(Match { location: TextLocation { slide: u.slide, notes: u.notes, shape: t.shape.clone(), cell: t.cell, paragraph: k }, range });
                    }
                }
            }
        }
        Ok(out)
    }

    /// Replaces every match of `pattern` (as [`Self::find`]) with
    /// `replacement`, by the rules of ADR-0008 §4 (see the `replace`
    /// module): the run where a match starts keeps its format, covered runs
    /// are removed or trimmed, fields and line breaks inside a match are
    /// refused, a `\v` in the replacement becomes `a:br`. Every match of
    /// the scope is checked before the first change; refused matches are
    /// reported in [`ReplaceReport::skipped`] ([`OnRefusal::Skip`]) or stop
    /// the whole call without any change ([`OnRefusal::Abort`]).
    ///
    /// Errors (nothing changed): [`Error::InvalidPattern`],
    /// [`Error::LineBreakInParagraph`] and [`Error::InvalidXmlChar`] for the
    /// replacement, [`Error::DanglingSlide`], [`Error::SlideIndexOutOfRange`],
    /// [`Error::NoNotesSlide`] and [`Error::NoNotesBody`] for
    /// [`Scope::Notes`], parse errors.
    pub fn replace_all(&mut self, pattern: &str, replacement: &str, opts: &ReplaceOptions) -> Result<ReplaceReport> {
        replace::check_pattern(pattern)?;
        let segs: Vec<String> = replace::segments(replacement)?.into_iter().map(String::from).collect();
        let segs: Vec<&str> = segs.iter().map(String::as_str).collect();
        let required = matches!(opts.find.scope, Scope::Notes(_));
        let units = self.scope_units(opts.find.scope)?;
        let mut report = ReplaceReport::default();
        // (unit, [(body path, paragraph child, location, plan)])
        let mut plans: Vec<(Unit, Vec<PlannedParagraph>)> = Vec::new();
        for u in units {
            let mut unit_plans = Vec::new();
            let targets = self.unit_targets(&u, required)?;
            // guards: a slide's from its references (ADR-0005 §6); a notes
            // body has none (ADR-0008 §2)
            let guards: Vec<std::result::Result<Guard, Error>> = if u.notes {
                targets.iter().map(|(_, id)| id.map(Guard::unlocked).ok_or(Error::InsideAlternateContent)).collect()
            } else {
                let mut slide = self.slide_mut(u.slide)?;
                targets
                    .iter()
                    .map(|(t, _)| {
                        slide.shape_mut(&t.shape).and_then(|mut sh| match t.cell {
                            None => sh.text_body_mut().map(|b| b.guard().clone()),
                            Some((r, c)) => sh.table_cell_mut(r, c).map(|b| b.guard().clone()),
                        })
                    })
                    .collect()
            };
            let doc = self.pkg.xml_part(&u.part)?;
            let root = doc.root();
            for ((t, _), body_ctx) in targets.iter().zip(&guards) {
                let body = node_at(root, &t.body).expect("target path");
                let blocked_err = body_ctx.as_ref().err();
                let blocked = || blocked_err.expect("blocked").duplicate();
                for (k, pc) in replace::paragraphs(body).into_iter().enumerate() {
                    let ctx = BodyCtx {
                        blocked: blocked_err.map(|_| &blocked as &dyn Fn() -> Error),
                        guard: body_ctx.as_ref().ok(),
                    };
                    let para_path = [t.body.as_slice(), &[pc]].concat();
                    let plan = replace::plan_paragraph(doc, &para_path, pattern, &segs, opts, &ctx);
                    if plan.accepted.is_empty() && plan.refused.is_empty() {
                        continue;
                    }
                    let loc = TextLocation { slide: u.slide, notes: u.notes, shape: t.shape.clone(), cell: t.cell, paragraph: k };
                    unit_plans.push((t.body.clone(), pc, loc, plan));
                }
            }
            plans.push((u, unit_plans));
        }
        for (_, ps) in &mut plans {
            for (_, _, loc, plan) in ps.iter_mut() {
                for (range, e) in plan.refused.drain(..) {
                    report.skipped.push((Match { location: loc.clone(), range }, e));
                }
            }
        }
        if opts.on_refusal == OnRefusal::Abort && !report.skipped.is_empty() {
            report.aborted = true;
            return Ok(report);
        }
        // Apply. Every check ran above, so a failure here is a bug; it is
        // still made harmless (review #48 m4): each part's tree is cloned
        // before it is changed, and on any error every changed part is
        // restored, so `Err` leaves the package byte-identical.
        let mut backups: Vec<(String, XmlDocument)> = Vec::new();
        let mut failure = None;
        'apply: for (u, ps) in plans {
            if !ps.iter().any(|(_, _, _, p)| p.changes()) {
                continue;
            }
            match self.pkg.xml_part(&u.part) {
                Ok(doc) => backups.push((u.part.clone(), doc.clone())),
                Err(e) => {
                    failure = Some(e.into());
                    break 'apply;
                }
            }
            let doc = match self.pkg.xml_part_mut(&u.part) {
                Ok(d) => d,
                Err(e) => {
                    failure = Some(e.into());
                    break 'apply;
                }
            };
            for (body, pc, loc, plan) in ps {
                if let Err(e) = replace::apply_plan(doc, &body, pc, &plan) {
                    failure = Some(e);
                    break 'apply;
                }
                for range in plan.accepted {
                    report.replaced.push(Match { location: loc.clone(), range });
                }
            }
            #[cfg(test)]
            if fault::FAIL_AFTER_SLIDE.get() == Some(u.slide) {
                failure = Some(Error::UnsupportedContent("injected fault (test)".into()));
                break 'apply;
            }
        }
        if let Some(e) = failure {
            // Restore in reverse order so a shared part ends with its
            // original tree. Attempt every restore and return the apply error.
            for (part, doc) in backups.into_iter().rev() {
                match self.pkg.xml_part_mut(&part) {
                    Ok(d) => *d = doc,
                    Err(_) => core::hint::cold_path(),
                }
            }
            return Err(e);
        }
        Ok(report)
    }
}

/// The slide list of the presentation part (`p:sldIdLst`, `r:id`s resolved).
pub(crate) fn scan_slides(pkg: &mut Package, main: &str) -> Result<Vec<SlideEntry>> {
    let rels = pkg.relationships(main)?;
    let doc = pkg.xml_part(main)?;
    let pres = Lens::<pml::Presentation>::root(doc.root())
        .map_err(|_| Error::NotAPresentation(format!("{main:?} is not a p:presentation")))?;
    if pres.attr(QName::new("", "conformance")) == Some("strict") {
        return Err(Error::StrictConformance);
    }
    let mut ids = Vec::new();
    if let Some(list) = pres.child::<SlideIdList>() {
        for sld in list.children::<SlideId>() {
            let v = SlideIdView(sld);
            let slide_id = v.id()?.ok_or_else(|| Error::NotAPresentation("p:sldId without @id".into()))?;
            ids.push((slide_id, v.relationship_id().map(String::from)));
        }
    }
    let mut relationships_by_id = HashMap::new();
    for rel in rels.iter() {
        relationships_by_id.entry(rel.id.as_str()).or_insert(rel);
    }
    let entries: Vec<_> = ids
        .into_iter()
        .map(|(slide_id, rid)| {
            let target = rid
                .as_deref()
                .and_then(|id| relationships_by_id.get(id))
                .and_then(|rel| rels.resolve(rel));
            let stored = target.as_deref().and_then(|name| existing_part_name(pkg, name)).map(str::to_owned);
            let exact = target == stored;
            (slide_id, stored, exact)
        })
        .collect();
    let mut claims = BTreeMap::<&str, usize>::new();
    for (_, stored, _) in &entries {
        if let Some(stored) = stored {
            *claims.entry(stored).or_default() += 1;
        }
    }
    // Preserve the existing interpretation of exact targets. A spelling
    // alias must not introduce a second editable entry for the same part.
    let slides = entries
        .iter()
        .map(|(slide_id, stored, exact)| SlideEntry {
            slide_id: *slide_id,
            part: stored.as_ref().filter(|name| *exact || claims[name.as_str()] == 1).cloned(),
        })
        .collect();
    Ok(slides)
}

/// Resolve a relationship's target to an existing entry. Exact spellings
/// avoid the per-entry OPC canonicalization during normal slide scans.
pub(crate) fn existing_part_name<'a>(pkg: &'a Package, target: &'a str) -> Option<&'a str> {
    if pkg.contains(target) {
        Some(target)
    } else {
        pkg.part_name(target)
    }
}

#[cfg(test)]
pub(crate) mod fault {
    use std::cell::Cell;

    thread_local! {
        /// Fault injection for `replace_all`'s apply loop (review #48 m4).
        pub(crate) static FAIL_AFTER_SLIDE: Cell<Option<usize>> = const { Cell::new(None) };
    }

    #[test]
    fn a_failure_while_applying_restores_every_slide() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx/poi/sample.pptx");
        let input = std::fs::read(path).unwrap();
        let mut pres = super::Presentation::from_bytes(input).unwrap();
        let before = pres.to_bytes().unwrap(); // the package as written without any change
        // "e" occurs on both slides: slide 0 is changed, then the fault hits after slide 1
        FAIL_AFTER_SLIDE.set(Some(1));
        let r = pres.replace_all("e", "E", &crate::ReplaceOptions::default());
        FAIL_AFTER_SLIDE.set(None);
        assert!(r.is_err());
        assert_eq!(pres.to_bytes().unwrap(), before, "a failed replace_all must leave the package byte-identical");
        // and without the fault the same call changes both slides
        let rep = pres.replace_all("e", "E", &crate::ReplaceOptions::default()).unwrap();
        assert!(rep.replaced.iter().any(|m| m.location.slide == 0) && rep.replaced.iter().any(|m| m.location.slide == 1));
    }

    #[test]
    fn a_failure_restores_notes_too() {
        // ADR-0008 §2: notes parts changed by the same call are restored
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx/poi/sample.pptx");
        let mut pkg = ooxml_core::Package::from_bytes(std::fs::read(path).unwrap()).unwrap();
        const NOTES: &str = "ppt/notesSlides/notesSlide1.xml";
        let x = String::from_utf8(pkg.read_part(NOTES).unwrap()).unwrap();
        let y = x.replacen("<a:p><a:endParaRPr lang=\"en-US\"/></a:p>", "<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>see the notes</a:t></a:r></a:p>", 1);
        assert_ne!(x, y);
        pkg.set_part(NOTES, y.into_bytes()).unwrap();
        let mut pres = super::Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap();
        let before = pres.to_bytes().unwrap();
        let o = crate::ReplaceOptions::default().find(crate::FindOptions::default().scope(crate::Scope::SlidesAndNotes));
        FAIL_AFTER_SLIDE.set(Some(1));
        let r = pres.replace_all("e", "E", &o);
        FAIL_AFTER_SLIDE.set(None);
        assert!(r.is_err());
        assert_eq!(pres.to_bytes().unwrap(), before);
        let rep = pres.replace_all("e", "E", &o).unwrap();
        assert!(rep.replaced.iter().any(|m| m.location.notes));
        assert_eq!(pres.notes(0).unwrap().unwrap().text(), "sEE thE notEs");
    }

    #[test]
    fn a_failure_restores_a_notes_part_shared_by_two_slides() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx/poi/sample.pptx");
        let mut pkg = ooxml_core::Package::from_bytes(std::fs::read(path).unwrap()).unwrap();
        for (part, original, replacement) in [
            ("ppt/slides/_rels/slide2.xml.rels", "../notesSlides/notesSlide2.xml", "../notesSlides/notesSlide1.xml"),
            (
                "ppt/notesSlides/notesSlide1.xml",
                r#"<a:p><a:endParaRPr lang="en-US"/></a:p>"#,
                "<a:p><a:r><a:t>shared notes marker</a:t></a:r></a:p>",
            ),
        ] {
            let xml = String::from_utf8(pkg.read_part(part).unwrap()).unwrap();
            assert!(xml.contains(original));
            pkg.set_part(part, xml.replacen(original, replacement, 1).into_bytes()).unwrap();
        }
        let mut pres = super::Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap();
        let before = pres.to_bytes().unwrap();
        let find = crate::FindOptions::default().scope(crate::Scope::SlidesAndNotes);
        let matches = pres.find("shared notes marker", &find).unwrap();
        assert_eq!(matches.len(), 1);
        assert!(matches[0].location.notes);
        assert_eq!(matches[0].location.slide, 0);

        FAIL_AFTER_SLIDE.set(Some(0));
        let result = pres.replace_all("shared notes marker", "shared notes edited", &crate::ReplaceOptions::default().find(find));
        FAIL_AFTER_SLIDE.set(None);
        assert!(result.is_err());
        assert_eq!(pres.to_bytes().unwrap(), before);
    }
}
