//! Word Phase2, part 1 (ADR-0011): new paragraphs (§9.1), section breaks
//! (§6) and hyperlinks (§4).
//!
//! Operations that add relationships follow ADR-0011 §1: the Layer 2 dry
//! run first (which may call `xml_part_mut`), then the registry plan for new
//! relationships, then `Package::apply`, then the tree edits, which cannot
//! fail after the dry run.

use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{ChildOf, Detached, ElementSpec, LensMut, NsDecl, QName, RawNode, RegistryPlan, Target, XmlDocument};
use ooxml_schema::wml::{
    self, Body, Comment, Comments, Endnote, Endnotes, Footer, FooterReference, Footnote, Footnotes, Header,
    HeaderReference, Hyperlink, LineNumberType, NS_R, NS_W, PageNumberType, Paragraph as P, ParagraphProperties,
    ParagraphStyleId, Run as R, RunProperties, RunStyle, SectionProperties, SectionType, Table, TableCell, TableRow,
};

use crate::body::Wrapper;
use crate::document::{Document, ends_with_section_break, node_at, write_pieces};
use crate::error::{Error, Result};
use crate::fields::Operation;
use crate::format::{Kind, Planner, Prop, apply_section};
use crate::names::is;
use crate::replace::mark_run_properties;
use crate::story::{HeaderFooterType, ParaRef, RunRef, StoryIndex, StoryKind};
use crate::styles::StyleKind;
use crate::text::{Piece, map_text};
use crate::format::{ContainerPlan, ParagraphFormat, RunFormat, apply_ppr, apply_rpr, plan_paragraph, plan_run};

/// A break within a run (w:br).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BreakKind {
    /// Continue on the next line.
    Line,
    /// Continue on the next page.
    Page,
    /// Continue in the next column.
    Column,
}

/// Ordered content of a new run.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RunPiece {
    /// Nonempty text. Tabs and newlines become tab and line break elements.
    Text(String),
    /// An explicit tab.
    Tab,
    /// An explicit break.
    Break(BreakKind),
}

/// A run to insert with optional character style and direct formatting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewRun {
    /// At least one piece is required.
    pub pieces: Vec<RunPiece>,
    /// Existing character style id.
    pub style: Option<String>,
    /// Direct run properties.
    pub format: RunFormat,
}

/// A paragraph to insert, empty by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewParagraph {
    /// Existing paragraph style id.
    pub style: Option<String>,
    /// Direct paragraph properties.
    pub format: ParagraphFormat,
    /// Runs in document order.
    pub runs: Vec<NewRun>,
    /// Existing list instance and zero-based level (0 through 8), written like
    /// [`Document::apply_list`] after the runs.
    pub list: Option<(crate::NumId, u8)>,
}

enum Content {
    Plain(Piece),
    TypedBreak(&'static str),
}

pub(crate) struct PlannedRun<'a> {
    style: Option<&'a str>,
    format: ContainerPlan,
    content: Vec<Content>,
}

impl PlannedRun<'_> {
    fn write(&self, mut run: LensMut<'_, R>) -> Result<()> {
        if self.style.is_some() || !self.format.props.is_empty() {
            let mut props = run.insert::<RunProperties>()?;
            if let Some(id) = self.style {
                props.insert::<RunStyle>()?.set_attr(w("val"), id)?;
            }
            for op in &self.format.props {
                apply_rpr(&mut props, op)?;
            }
        }
        for piece in &self.content {
            match piece {
                Content::Plain(piece) => crate::document::append_piece(&mut run, piece)?,
                Content::TypedBreak(kind) => run.insert::<wml::Break>()?.set_attr(wml::Break::ATTR_W_TYPE, kind)?,
            }
        }
        Ok(())
    }
}

pub(crate) struct ParagraphPlan<'a> {
    pub(crate) format: ContainerPlan,
    pub(crate) runs: Vec<PlannedRun<'a>>,
}

impl ParagraphPlan<'_> {
    pub(crate) fn write(&self, p: &mut LensMut<'_, P>) -> Result<()> {
        if !self.format.props.is_empty() {
            let mut props = p.get_or_insert::<ParagraphProperties>()?;
            for op in &self.format.props {
                apply_ppr(&mut props, op)?;
            }
        }
        // The first run is a full insert; each next one follows it by item index (no rescan).
        let mut next = None;
        for run in &self.runs {
            let lens = match next {
                None => p.insert::<R>()?,
                Some(index) => p.insert_at::<R>(index)?,
            };
            next = lens.path().last().map(|i| i + 1);
            run.write(lens)?;
        }
        Ok(())
    }
}

/// A block for [`Document::append_blocks`].
#[derive(Clone, Debug)]
pub enum NewBlock {
    Paragraph(NewParagraph),
    /// A table; `cells` are `(row, cell, blocks)` of the cells that hold blocks (the others keep
    /// their one empty paragraph, as do those given no blocks).
    Table { spec: crate::tables::TableSpec, cells: Vec<(usize, usize, Vec<NewBlock>)> },
}

enum Planned<'a> {
    Paragraph(ParagraphSpec, ParagraphPlan<'a>, Option<(crate::NumId, u8)>),
    Table(&'a crate::tables::TableSpec, std::collections::HashMap<(usize, usize), Vec<Planned<'a>>>),
}

/// Writes the blocks at the end of `parent` (before its `w:sectPr` for the body): the first insert is a full
/// insert (it validates the container), each next one follows it by item index. A table last in its
/// container gets an empty paragraph after it, as `insert_table` gives a table before the last paragraph.
fn write_planned<E: ElementSpec>(parent: &mut LensMut<'_, E>, blocks: &[Planned<'_>]) -> Result<()>
where
    P: ChildOf<E>,
    Table: ChildOf<E>,
{
    let mut next = None;
    for block in blocks {
        match block {
            Planned::Paragraph(spec, plan, list) => {
                let mut p = match next {
                    None => parent.insert::<P>()?,
                    Some(index) => parent.insert_at::<P>(index)?,
                };
                next = p.path().last().map(|i| i + 1);
                write_paragraph_properties(&mut p, spec, None)?;
                plan.write(&mut p)?;
                if let Some((num, level)) = *list {
                    crate::numbering::write_num_props(&mut p, num, Some(level))?;
                }
            }
            Planned::Table(spec, cells) => {
                let t = match next {
                    None => parent.insert::<Table>()?,
                    Some(index) => parent.insert_at::<Table>(index)?,
                };
                next = t.path().last().map(|i| i + 1);
                spec.write_with(t, &mut |r, c, tc| match cells.get(&(r, c)) {
                    Some(blocks) if !blocks.is_empty() => write_planned::<TableCell>(tc, blocks),
                    _ => tc.insert::<P>().map(drop).map_err(Error::from),
                })?;
            }
        }
    }
    if let (Some(Planned::Table(..)), Some(index)) = (blocks.last(), next) {
        parent.insert_at::<P>(index)?;
    }
    Ok(())
}

/// The step of one item that [`Document::append_paragraphs_at`] refused (the calls of the
/// one-by-one sequence: append, set style, format, insert runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchStep {
    Append,
    Style,
    Format,
    Runs,
    /// The list of the item (the `apply_list` call).
    List,
}

/// A refusal of [`Document::append_paragraphs_at`]: the item and the step that refuse.
#[derive(Debug)]
pub struct BatchError {
    pub index: usize,
    pub step: BatchStep,
    pub error: Error,
}

impl Document {
    pub(crate) fn plan_new_runs<'a>(&self, runs: &'a [NewRun]) -> Result<Vec<PlannedRun<'a>>> {
        let mut plans = Vec::with_capacity(runs.len());
        for run in runs {
            if run.pieces.is_empty() {
                return Err(Error::InvalidValue { what: "run pieces", value: String::new() });
            }
            if let Some(id) = &run.style {
                self.resolve_style(id, StyleKind::Character)?;
            }
            let mut content = Vec::new();
            for piece in &run.pieces {
                match piece {
                    RunPiece::Text(text) => {
                        if text.is_empty() {
                            return Err(Error::InvalidValue { what: "run text", value: String::new() });
                        }
                        content.extend(map_text(text)?.into_iter().map(Content::Plain));
                    }
                    RunPiece::Tab => content.push(Content::Plain(Piece::Tab)),
                    RunPiece::Break(BreakKind::Line) => content.push(Content::Plain(Piece::Br)),
                    RunPiece::Break(BreakKind::Page) => content.push(Content::TypedBreak("page")),
                    RunPiece::Break(BreakKind::Column) => content.push(Content::TypedBreak("column")),
                }
            }
            plans.push(PlannedRun { style: run.style.as_deref(), format: plan_run(None, &run.format)?, content });
        }
        Ok(plans)
    }

    // New containers have no existing slots or namespace overrides. Check
    // the deepest descendant and any attribute prefix at the insertion site.
    fn check_new_content(&self, story: StoryIndex, path: &[usize], runs: &[PlannedRun<'_>], props: Option<&ContainerPlan>) -> Result<()> {
        self.check_new_content_at(story, path, 0, runs, props)
    }

    /// [`Self::check_new_content`] for a container `below` elements deeper than `path` (not written yet).
    fn check_new_content_at(&self, story: StoryIndex, path: &[usize], below: usize, runs: &[PlannedRun<'_>], props: Option<&ContainerPlan>) -> Result<()> {
        let formatted = runs.iter().any(|r| r.style.is_some() || !r.format.props.is_empty());
        for plan in props.into_iter().chain(runs.iter().map(|r| &r.format)) {
            self.check_prefixes(story, path, None, plan)?;
        }
        let attributes = runs.iter().any(|r| {
            r.style.is_some() || r.content.iter().any(|c| matches!(c, Content::TypedBreak(_)))
        });
        if attributes && !crate::format::wml_prefix_in_scope(self.story_root_node(story), path) {
            return Err(ooxml_core::Error::NamespaceNotInScope(NS_W.into()).into());
        }
        let paragraph_depth = path.len() + below + 1 + usize::from(props.is_some());
        let extra = if formatted || props.is_some_and(ContainerPlan::has_nested_children) {
            3
        } else if !runs.is_empty() || props.is_some_and(|p| !p.props.is_empty()) {
            2
        } else {
            0
        };
        let limit = self.pkg.parse_options().max_depth;
        if paragraph_depth + extra > limit {
            return Err(ooxml_core::Error::TooDeep { limit, position: 0 }.into());
        }
        Ok(())
    }

    /// Inserts a formatted paragraph with the placement and structural
    /// checks of [Self::insert_paragraph]. An empty paragraph is allowed.
    ///
    /// `p.list` is not written here (only [`Self::append_paragraphs_at`] numbers a paragraph):
    /// `Some` is refused with [`Error::InvalidValue`] before any change.
    pub fn insert_paragraph_with(&mut self, place: Place, p: &NewParagraph) -> Result<ParaRef> {
        if p.list.is_some() {
            return Err(Error::InvalidValue { what: "list", value: "numbering is written only by append_paragraphs".into() });
        }
        let spec = p.style.clone().map_or(ParagraphSpec::Plain, ParagraphSpec::Style);
        self.insert_paragraph_inner(place, "", &spec, Some(p))
    }

    /// True when [`Self::append_paragraphs_at`] can place a batch: the main story has a body,
    /// no `mc:AlternateContent` child of the body (the batch places by item index, which an
    /// alternate-content sibling can make ambiguous) and does not end in a section break
    /// (each append would move it). Otherwise append one paragraph at a time (quadratic).
    pub fn can_append_paragraphs(&self) -> bool {
        let index = &self.stories[0].index;
        let root = self.story_root_node(StoryIndex::MAIN);
        index.body.and_then(|b| root.children()[b].as_element()).is_some_and(|body| !body.elements().any(|e| e.is(MC_ALTERNATE_CONTENT)))
            && !ends_with_section_break(root, index)
    }

    /// [`Self::append_paragraphs_at`] without the position of a refusal.
    pub fn append_paragraphs(&mut self, items: &[NewParagraph]) -> Result<usize> {
        self.append_paragraphs_at(items).map_err(|e| e.error)
    }

    /// Appends the paragraphs at the end of the main story with one re-index for the whole
    /// batch, so N paragraphs cost O(N) (a loop of [`Self::append_paragraph`],
    /// [`Self::set_paragraph_style`], [`Self::format_paragraph`] and [`Self::insert_runs`] is
    /// O(N^2): each call re-walks the story). Returns the index of the first new paragraph.
    ///
    /// Every refusal is decided before the first write (nothing is written on `Err`), and names
    /// the item and the step of the one-by-one sequence that refuses: [`BatchStep::Append`]
    /// (the Append gate, [`Error::NoBody`], [`Error::InsideField`], [`Error::SectionBreakAtEnd`],
    /// and for a body with `mc:AlternateContent` [`ooxml_core::Error::UnresolvedSibling`]; see
    /// [`Self::can_append_paragraphs`]), [`BatchStep::Style`] (the style gate and lookup),
    /// [`BatchStep::Format`] (the Format gate and the paragraph format) and [`BatchStep::Runs`]
    /// (the Text gate, or the Structure gate for a page or column break, and the runs). The gate
    /// of a step is looked at only when an item needs it.
    pub fn append_paragraphs_at(&mut self, items: &[NewParagraph]) -> std::result::Result<usize, Box<BatchError>> {
        let first = self.stories[0].index.paragraphs.len();
        if items.is_empty() {
            return Ok(first);
        }
        let fail = |index, step, error: Error| Box::new(BatchError { index, step, error });
        self.write_gate_for(Operation::Append).map_err(|e| fail(0, BatchStep::Append, e))?;
        let index = &self.stories[0].index;
        let b = index.body.ok_or_else(|| fail(0, BatchStep::Append, Error::NoBody))?;
        if index.open_fields_at_end > 0 {
            return Err(fail(0, BatchStep::Append, Error::InsideField));
        }
        if ends_with_section_break(self.story_root_node(StoryIndex::MAIN), index) {
            return Err(fail(0, BatchStep::Append, Error::SectionBreakAtEnd));
        }
        if !self.can_append_paragraphs() {
            return Err(fail(0, BatchStep::Append, Error::Core(ooxml_core::Error::UnresolvedSibling(Body::QNAME))));
        }
        let limit = self.pkg.parse_options().max_depth;
        let mut plans = Vec::with_capacity(items.len());
        let mut known_num = None;
        let mut num_part = None;
        for (i, item) in items.iter().enumerate() {
            if let Some(id) = &item.style {
                let style = || -> Result<()> {
                    self.write_gate()?;
                    if self.styles_ambiguous {
                        return Err(Error::AmbiguousStylesPart);
                    }
                    self.resolve_style(id, StyleKind::Paragraph)?;
                    if !crate::format::wml_prefix_in_scope(self.story_root_node(StoryIndex::MAIN), &[b]) {
                        return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
                    }
                    if [b].len() + 4 > limit {
                        return Err(Error::Core(ooxml_core::Error::TooDeep { limit, position: 0 }));
                    }
                    Ok(())
                };
                style().map_err(|e| fail(i, BatchStep::Style, e))?;
            }
            self.write_gate_for(Operation::Format).map_err(|e| fail(i, BatchStep::Format, e))?;
            let inherited = |el, attr| self.inherited_ppr_attr(item.style.as_deref(), el, attr);
            let format = plan_paragraph(None, &item.format, &inherited).map_err(|e| fail(i, BatchStep::Format, e))?;
            let runs_step = if item.runs.is_empty() { BatchStep::Format } else { BatchStep::Runs };
            if !item.runs.is_empty() {
                let structural = item.runs.iter().flat_map(|r| &r.pieces).any(|piece| matches!(piece, RunPiece::Break(BreakKind::Page | BreakKind::Column)));
                self.write_gate_for(if structural { Operation::Structure } else { Operation::Text }).map_err(|e| fail(i, BatchStep::Runs, e))?;
            }
            let runs = self.plan_new_runs(&item.runs).map_err(|e| fail(i, runs_step, e))?;
            self.check_new_content(StoryIndex::MAIN, &[b], &runs, Some(&format)).map_err(|e| fail(i, runs_step, e))?;
            let spec = item.style.clone().map_or(ParagraphSpec::Plain, ParagraphSpec::Style);
            if let Some((num, level)) = item.list {
                let mut list = || -> Result<()> {
                    self.check_batch_list(num, level, &mut known_num, &mut num_part)?;
                    // The position check of `apply_list`: the new paragraph lands in an open range.
                    if self.stories[0].index.in_revision_range_at_end {
                        return Err(Error::InsideRevision { context: crate::RunContext::Direct });
                    }
                    if !crate::format::wml_prefix_in_scope(self.story_root_node(StoryIndex::MAIN), &[b]) {
                        return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
                    }
                    Ok(())
                };
                list().map_err(|e| fail(i, BatchStep::List, e))?;
            }
            plans.push((spec, ParagraphPlan { format, runs }, item.list));
        }
        let part = self.main_part_name().to_owned();
        let mut write = || -> Result<()> {
            let mut body = self.pkg.xml_part_mut(&part)?.lens_mut::<wml::Document>()?.into_child_at::<Body>(b).ok_or(Error::NoBody)?;
            // The first paragraph is a full insert (it validates the body), each next one
            // follows it by item index. No alternate content and the neighbours of the first
            // insert are the neighbours of every next one, so only the first can refuse.
            let mut next = None;
            for (spec, plan, list) in &plans {
                let mut p = match next {
                    None => body.insert::<P>()?,
                    Some(index) => body.insert_at::<P>(index)?,
                };
                next = p.path().last().map(|i| i + 1);
                write_paragraph_properties(&mut p, spec, None)?;
                plan.write(&mut p)?;
                if let Some((num, level)) = *list {
                    crate::numbering::write_num_props(&mut p, num, Some(level))?;
                }
            }
            Ok(())
        };
        write().map_err(|e| fail(0, BatchStep::Append, e))?;
        self.reindex_counted(StoryIndex::MAIN);
        let n = self.stories[0].index.paragraphs.len();
        self.generations[0].resize(n, 0);
        for i in first..n {
            self.bump(ParaRef::new(StoryIndex::MAIN, i));
        }
        Ok(first)
    }

    /// Appends paragraphs and tables (with the blocks of their cells) at the end of the main story
    /// with one re-index for the whole batch, as a loop of [`Self::append_paragraph`],
    /// [`Self::insert_table`] and [`Self::insert_paragraph_with`] would place them (the same bytes):
    /// a table is followed by the next block, or by an empty paragraph when it is the last block of
    /// its container. Returns the index of the first new paragraph.
    ///
    /// Every refusal is decided before the first write (nothing is written on `Err`). The batch is
    /// at least as strict as the loop (it refuses whatever the loop refuses) but does not name the
    /// step: on `Err` run the loop to get its error. It also refuses what the loop would accept but
    /// the batch does not reproduce: a list on a paragraph in a table cell, a cell given twice or
    /// outside the grid, a body that [`Self::can_append_paragraphs`] refuses, and one that ends in
    /// an open revision range.
    pub fn append_blocks(&mut self, blocks: &[NewBlock]) -> Result<usize> {
        let first = self.stories[0].index.paragraphs.len();
        if blocks.is_empty() {
            return Ok(first);
        }
        for op in [Operation::Append, Operation::Structure, Operation::Format] {
            self.write_gate_for(op)?;
        }
        let index = &self.stories[0].index;
        let b = index.body.ok_or(Error::NoBody)?;
        if index.open_fields_at_end > 0 {
            return Err(Error::InsideField);
        }
        if ends_with_section_break(self.story_root_node(StoryIndex::MAIN), index) {
            return Err(Error::SectionBreakAtEnd);
        }
        if !self.can_append_paragraphs() {
            return Err(Error::Core(ooxml_core::Error::UnresolvedSibling(Body::QNAME)));
        }
        if index.in_revision_range_at_end {
            return Err(Error::InsideRevision { context: crate::RunContext::Direct });
        }
        let mut lists = (None, None);
        let plans = self.plan_blocks(blocks, b, 1, &mut lists)?;
        let part = self.main_part_name().to_owned();
        let mut body = self.pkg.xml_part_mut(&part)?.lens_mut::<wml::Document>()?.into_child_at::<Body>(b).ok_or(Error::NoBody)?;
        write_planned(&mut body, &plans)?;
        self.reindex_counted(StoryIndex::MAIN);
        let n = self.stories[0].index.paragraphs.len();
        self.generations[0].resize(n, 0);
        for i in first..n {
            self.bump(ParaRef::new(StoryIndex::MAIN, i));
        }
        Ok(first)
    }

    /// The checks of every block, for a container `depth` elements deep (the body is 1).
    fn plan_blocks<'a>(&mut self, blocks: &'a [NewBlock], b: usize, depth: usize, lists: &mut (Option<crate::NumId>, Option<Option<String>>)) -> Result<Vec<Planned<'a>>> {
        let limit = self.pkg.parse_options().max_depth;
        let mut out = Vec::with_capacity(blocks.len());
        for block in blocks {
            out.push(match block {
                NewBlock::Paragraph(item) => {
                    if let Some(id) = &item.style {
                        self.write_gate()?;
                        if self.styles_ambiguous {
                            return Err(Error::AmbiguousStylesPart);
                        }
                        self.resolve_style(id, StyleKind::Paragraph)?;
                        if !crate::format::wml_prefix_in_scope(self.story_root_node(StoryIndex::MAIN), &[b]) {
                            return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
                        }
                        if depth + 4 > limit {
                            return Err(Error::Core(ooxml_core::Error::TooDeep { limit, position: 0 }));
                        }
                    }
                    let inherited = |el, attr| self.inherited_ppr_attr(item.style.as_deref(), el, attr);
                    let format = plan_paragraph(None, &item.format, &inherited)?;
                    if !item.runs.is_empty() {
                        let structural = item.runs.iter().flat_map(|r| &r.pieces).any(|piece| matches!(piece, RunPiece::Break(BreakKind::Page | BreakKind::Column)));
                        self.write_gate_for(if structural { Operation::Structure } else { Operation::Text })?;
                    }
                    let runs = self.plan_new_runs(&item.runs)?;
                    self.check_new_content_at(StoryIndex::MAIN, &[b], depth - 1, &runs, Some(&format))?;
                    if let Some((num, level)) = item.list {
                        if depth != 1 {
                            return Err(Error::InvalidValue { what: "list", value: "in a table cell".into() });
                        }
                        self.check_batch_list(num, level, &mut lists.0, &mut lists.1)?;
                        if !crate::format::wml_prefix_in_scope(self.story_root_node(StoryIndex::MAIN), &[b]) {
                            return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
                        }
                    }
                    let spec = item.style.clone().map_or(ParagraphSpec::Plain, ParagraphSpec::Style);
                    Planned::Paragraph(spec, ParagraphPlan { format, runs }, item.list)
                }
                NewBlock::Table { spec, cells } => {
                    spec.validate()?;
                    if !crate::format::wml_prefix_in_scope(self.story_root_node(StoryIndex::MAIN), &[b]) {
                        return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
                    }
                    self.check_table_depth(spec, depth)?;
                    let mut planned = std::collections::HashMap::new();
                    for (r, c, children) in cells {
                        if spec.rows.get(*r).and_then(|row| row.cells.get(*c)).is_none() {
                            return Err(Error::InvalidValue { what: "table cell", value: format!("{r},{c}") });
                        }
                        // The tr and tc and the table itself sit between the container and the cell's blocks.
                        let blocks = self.plan_blocks(children, b, depth + 3, lists)?;
                        if planned.insert((*r, *c), blocks).is_some() {
                            return Err(Error::InvalidValue { what: "table cell", value: format!("{r},{c} twice") });
                        }
                    }
                    Planned::Table(spec, planned)
                }
            });
        }
        Ok(out)
    }

    /// Inserts a nonempty sequence of runs and returns the first new run.
    /// Page and column breaks require the structure gate, other runs the
    /// text gate. Empty pieces or text return [Error::InvalidValue].
    pub fn insert_runs(&mut self, at: RunPosition, runs: &[NewRun]) -> Result<RunRef> {
        let structural = runs.iter().flat_map(|r| &r.pieces)
            .any(|piece| matches!(piece, RunPiece::Break(BreakKind::Page | BreakKind::Column)));
        self.write_gate_for(if structural { Operation::Structure } else { Operation::Text })?;
        if runs.is_empty() {
            return Err(Error::InvalidValue { what: "runs", value: String::new() });
        }
        let para = at.para();
        let (path, slot, first) = self.run_insertion_point(at)?;
        let plans = self.plan_new_runs(runs)?;
        self.check_new_content(para.story, &path, &plans, None)?;
        let id = &self.stories[para.story.0].id;
        let mut p = para_lens(self.pkg.xml_part_mut(&id.part)?, id.kind, &path)?;
        p.check_insert_by::<R>(before_slot_child(slot))?;
        // The first run goes through insert_by (it validates the whole paragraph); each next run
        // follows the previous one by item index, which checks only its neighbours, not every
        // child again. The place is the same: right before the slot child, or at the end.
        let mut next = None;
        for plan in &plans {
            let run = match next {
                None => p.insert_by::<R>(before_slot_child(slot))?,
                Some(index) => p.insert_at::<R>(index)?,
            };
            next = run.path().last().map(|i| i + 1);
            plan.write(run)?;
        }
        self.reindex(para.story);
        self.bump(para);
        Ok(RunRef::new(para, first))
    }
}


const fn w(local: &'static str) -> QName {
    QName::new(NS_W, local)
}
const R_ID: QName = QName::new(NS_R, "id");
const HYPERLINK_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";

/// Where a new paragraph goes relative to an existing one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// Right before the paragraph.
    Before(ParaRef),
    /// Right after the paragraph.
    After(ParaRef),
}

/// The properties of a new paragraph (ADR-0011 §9.1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParagraphSpec {
    /// No `w:pPr`: the default paragraph style.
    #[default]
    Plain,
    /// A copy of the neighbour's `w:pPr` without `w:sectPr` and
    /// `w:pPrChange`; `w:numPr` is kept, so a list continues.
    LikeNeighbour,
    /// `w:pPr/w:pStyle` with an existing paragraph style id (ADR-0007 §5).
    Style(String),
}

/// How a section starts (`w:sectPr/w:type`, ADR-0011 §6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SectionBreak {
    /// `nextPage`
    NextPage,
    /// `continuous`
    Continuous,
    /// `evenPage`
    EvenPage,
    /// `oddPage`
    OddPage,
}

impl SectionBreak {
    fn as_str(self) -> &'static str {
        match self {
            Self::NextPage => "nextPage",
            Self::Continuous => "continuous",
            Self::EvenPage => "evenPage",
            Self::OddPage => "oddPage",
        }
    }
}

/// Where a run-level insertion goes (ADR-0011 §3, §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RunPosition {
    /// At the end of the paragraph's content.
    EndOf(ParaRef),
    /// Right after this run (a direct child of its paragraph).
    After(RunRef),
}

impl RunPosition {
    pub(crate) fn para(self) -> ParaRef {
        match self {
            Self::EndOf(p) => p,
            Self::After(r) => r.para(),
        }
    }
}

/// A hyperlink's target (ADR-0011 §4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HyperlinkTarget {
    /// An absolute URI (`scheme:…`), stored as given: one new external
    /// relationship per hyperlink. The caller percent-encodes.
    External(String),
    /// An existing bookmark of the document (`w:anchor`), compared ignoring case.
    Bookmark(String),
}

// ---------------------------------------------------------------------
// The containers a paragraph can be inserted into
// ---------------------------------------------------------------------

/// A mutable lens on a paragraph container.
pub(crate) enum Container<'a> {
    Body(LensMut<'a, Body>),
    Cell(LensMut<'a, TableCell>),
    Header(LensMut<'a, Header>),
    Footer(LensMut<'a, Footer>),
    Footnote(LensMut<'a, Footnote>),
    Endnote(LensMut<'a, Endnote>),
    Comment(LensMut<'a, Comment>),
}

macro_rules! on_container {
    ($c:expr, mut $l:ident => $e:expr) => {
        match $c {
            Container::Body(mut $l) => $e,
            Container::Cell(mut $l) => $e,
            Container::Header(mut $l) => $e,
            Container::Footer(mut $l) => $e,
            Container::Footnote(mut $l) => $e,
            Container::Endnote(mut $l) => $e,
            Container::Comment(mut $l) => $e,
        }
    };
    ($c:expr, $l:ident => $e:expr) => {
        match $c {
            Container::Body($l) => $e,
            Container::Cell($l) => $e,
            Container::Header($l) => $e,
            Container::Footer($l) => $e,
            Container::Footnote($l) => $e,
            Container::Endnote($l) => $e,
            Container::Comment($l) => $e,
        }
    };
}

pub(crate) use on_container;

/// `c` itself when `rest` is empty, else the cell reached through
/// `tbl/tr/tc` triples.
fn container_below<'a, E>(c: LensMut<'a, E>, rest: &[usize], wrap: fn(LensMut<'a, E>) -> Container<'a>) -> Option<Container<'a>>
where
    E: ElementSpec,
    Table: ChildOf<E>,
{
    let [t, r, k, more @ ..] = rest else {
        return rest.is_empty().then(|| wrap(c));
    };
    let mut cell = c.into_child_at::<Table>(*t)?.into_child_at::<TableRow>(*r)?.into_child_at::<TableCell>(*k)?;
    let mut more = more;
    while let [t, r, k, tail @ ..] = more {
        cell = cell.into_child_at::<Table>(*t)?.into_child_at::<TableRow>(*r)?.into_child_at::<TableCell>(*k)?;
        more = tail;
    }
    more.is_empty().then_some(Container::Cell(cell))
}

/// The container at `path` (from the story root), when it is a body,
/// header, footer, note, comment or table cell.
pub(crate) fn container_at<'a>(xml: &'a mut XmlDocument, kind: StoryKind, path: &[usize]) -> Result<Option<Container<'a>>> {
    Ok(match kind {
        StoryKind::Main => {
            let Some((&b, rest)) = path.split_first() else { return Ok(None) };
            match xml.lens_mut::<wml::Document>()?.into_child_at::<Body>(b) {
                Some(body) => container_below(body, rest, Container::Body),
                None => None,
            }
        }
        StoryKind::Header => container_below(xml.lens_mut::<Header>()?, path, Container::Header),
        StoryKind::Footer => container_below(xml.lens_mut::<Footer>()?, path, Container::Footer),
        StoryKind::Footnotes => {
            let Some((&n, rest)) = path.split_first() else { return Ok(None) };
            match xml.lens_mut::<Footnotes>()?.into_child_at::<Footnote>(n) {
                Some(c) => container_below(c, rest, Container::Footnote),
                None => None,
            }
        }
        StoryKind::Endnotes => {
            let Some((&n, rest)) = path.split_first() else { return Ok(None) };
            match xml.lens_mut::<Endnotes>()?.into_child_at::<Endnote>(n) {
                Some(c) => container_below(c, rest, Container::Endnote),
                None => None,
            }
        }
        StoryKind::Comments => {
            let Some((&n, rest)) = path.split_first() else { return Ok(None) };
            match xml.lens_mut::<Comments>()?.into_child_at::<Comment>(n) {
                Some(c) => container_below(c, rest, Container::Comment),
                None => None,
            }
        }
    })
}

// ---------------------------------------------------------------------
// The operations
// ---------------------------------------------------------------------

pub(crate) struct ParagraphCopies {
    paragraph: Option<Detached<ParagraphProperties>>,
    run: Option<Detached<RunProperties>>,
}

impl Document {
    /// `revisions::check_path` of a story path; memoised while a batch has `path_cache` set.
    pub(crate) fn check_path_at(&self, story: crate::StoryIndex, path: &[usize]) -> Result<()> {
        let root = self.story_root_node(story);
        match self.path_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
            Some(cache) => crate::revisions::check_path_cached(root, story.0, path, cache),
            None => crate::revisions::check_path(root, path),
        }
    }

    /// The item index of a paragraph in its parent, the parent's path, and
    /// the wrappers between the story container and the paragraph.
    pub(crate) fn para_location(&self, at: ParaRef) -> Result<(Vec<usize>, usize)> {
        let data = self.stories.get(at.story.0).ok_or(Error::NoSuchStory)?;
        let info = data.index.paragraphs.get(at.index).ok_or(Error::NoSuchParagraph(at.index))?;
        if let Some(w) = data.index.wrappers(info.frame).into_iter().next() {
            return Err(Error::UnsupportedContext { ancestor: w.qname() });
        }
        let mut path = data.index.path(info.frame);
        let i = path.pop().expect("a paragraph has a parent");
        Ok((path, i))
    }

    /// ADR-0007 §4's paragraph targets (no field, no tracked mark, no
    /// property revision), for a neighbour or a paragraph being split.
    pub(crate) fn check_structure_neighbour(&self, at: ParaRef) -> Result<()> {
        let p = self.paragraph_at(at).ok_or(Error::NoSuchParagraph(at.index))?;
        self.check_paragraph_mark(at, &p, true)
    }

    /// [`Self::check_structure_neighbour`] for a block inserted at a boundary beside `at` (#1017): a neighbour
    /// that holds a whole field is fine, only a boundary inside a field (the paragraph after it starts in one) is refused.
    pub(crate) fn check_boundary_neighbour(&self, at: ParaRef, after: bool) -> Result<()> {
        let p = self.paragraph_at(at).ok_or(Error::NoSuchParagraph(at.index))?;
        let next = at.index + usize::from(after);
        if self.stories[at.story.0].index.paragraphs.get(next).is_some_and(|i| i.starts_in_field) {
            return Err(Error::InsideField);
        }
        self.check_paragraph_mark_with(at, &p, true, false)
    }

    pub(crate) fn check_paragraph_mark(&self, at: ParaRef, p: &crate::Paragraph<'_>, structural: bool) -> Result<()> {
        self.check_paragraph_mark_with(at, p, structural, structural)
    }

    fn check_paragraph_mark_with(&self, at: ParaRef, p: &crate::Paragraph<'_>, structural: bool, fields: bool) -> Result<()> {
        if p.in_separator_note() {
            let ancestor = if self.stories[at.story.0].id.kind == StoryKind::Endnotes {
                "w:endnote (separator)"
            } else {
                "w:footnote (separator)"
            };
            return Err(Error::UnsupportedContext { ancestor });
        }
        let info = &self.stories[at.story.0].index.paragraphs[at.index];
        if fields && (info.starts_in_field || p.runs().any(|r| r.in_field())) {
            return Err(Error::InsideField);
        }
        if let Some(ppr) = p.raw().elements().find(|e| is::<ParagraphProperties>(e)) {
            if structural && ppr.elements().any(|e| e.is(w("pPrChange"))) {
                return Err(Error::TrackedPropertyChange { element: "w:pPrChange" });
            }
            if let Some(mark) = ppr.elements().find(|e| e.is(w("rPr"))) {
                for (l, ctx) in [
                    ("ins", crate::RunContext::Inserted),
                    ("del", crate::RunContext::Deleted),
                    ("moveFrom", crate::RunContext::MovedFrom),
                    ("moveTo", crate::RunContext::MovedTo),
                ] {
                    if mark.elements().any(|e| e.is(w(l))) {
                        return Err(Error::InsideRevision { context: ctx });
                    }
                }
                if mark.elements().any(|e| e.is(w("rPrChange"))) {
                    return Err(Error::TrackedPropertyChange { element: "w:rPrChange" });
                }
            }
        }
        if structural {
            if info.in_revision_range {
                return Err(Error::InsideRevision { context: crate::RunContext::Direct });
            }
            self.check_path_at(at.story, &self.stories[at.story.0].index.path(info.frame))?;
        }
        Ok(())
    }

    /// Inserts a paragraph with `text` before or after an existing one, in
    /// the same container (body, header, footer, note, comment or table
    /// cell; ADR-0011 §9.1). `\t` and `\n` in `text` become `w:tab` and
    /// `w:br`. With [`ParagraphSpec::LikeNeighbour`] and nonempty text, the
    /// new run also copies the neighbour's paragraph mark formatting under
    /// ADR-0007 §3.2. The mark-copy checks can refuse before any change.
    /// Inserting after a section-ending paragraph places the new paragraph
    /// in the next section. If the final paragraph carries the document's
    /// final `w:sectPr`, it moves to the new paragraph as in
    /// [`Self::append_paragraph`], which can refuse with
    /// [`Error::SectionBreakAtEnd`] when the anchor is inside a wrapper or table.
    /// Returns the new paragraph. Every later paragraph of the story moves
    /// up by one and gets a new [`Self::generation`].
    ///
    /// Errors, before any change: [`Self::write_gate_for`]
    /// ([`Operation::Structure`]); [`Error::UnsupportedContext`] (the
    /// neighbour is in a block-level content control, custom XML or a
    /// separator note);
    /// [`Error::InsideField`], [`Error::InsideRevision`],
    /// [`Error::TrackedPropertyChange`] (the neighbour); the style checks
    /// of [`Self::set_paragraph_style`] for [`ParagraphSpec::Style`];
    /// `Core(NotDetachable)` for a `w:pPr` that cannot be copied;
    /// [`Error::InvalidXmlChar`]; dry-run failures (`UnresolvedSibling`, …).
    /// Copying mark properties also applies the refusals in ADR-0007 §3.2,
    /// including [`Error::MarkHidden`], [`Error::UnsupportedMarkProperties`],
    /// [`Error::DuplicateProperty`] and [`Error::InsideRevision`] for
    /// tracked mark conflicts.
    pub fn insert_paragraph(&mut self, place: Place, text: &str, spec: &ParagraphSpec) -> Result<ParaRef> {
        self.insert_paragraph_inner(place, text, spec, None)
    }

    fn insert_paragraph_inner(&mut self, place: Place, text: &str, spec: &ParagraphSpec, rich: Option<&NewParagraph>) -> Result<ParaRef> {
        self.write_gate_for(Operation::Structure)?;
        let (anchor, before) = match place {
            Place::Before(p) => (p, true),
            Place::After(p) => (p, false),
        };
        let move_section = !before && anchor.story == StoryIndex::MAIN && {
            let index = &self.stories[0].index;
            index.paragraphs.len().checked_sub(1) == Some(anchor.index)
                && ends_with_section_break(self.story_root_node(StoryIndex::MAIN), index)
        };
        let (parent_path, item) = match self.para_location(anchor) {
            Err(Error::UnsupportedContext { .. }) if move_section => return Err(Error::SectionBreakAtEnd),
            result => result?,
        };
        // Reject a nested final paragraph before validating the neighbour and insertion spec.
        if move_section && parent_path.len() != 1 {
            return Err(Error::SectionBreakAtEnd);
        }
        self.check_structure_neighbour(anchor)?;
        let pieces = map_text(text)?;
        if let ParagraphSpec::Style(id) = spec {
            self.resolve_style(id, StyleKind::Paragraph)?;
            if !crate::format::wml_prefix_in_scope(self.story_root_node(anchor.story), &parent_path) {
                return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
            }
        }
        let plan = if let Some(p) = rich {
            let inherited = |el, attr| self.inherited_ppr_attr(p.style.as_deref(), el, attr);
            let format = plan_paragraph(None, &p.format, &inherited)?;
            let runs = self.plan_new_runs(&p.runs)?;
            self.check_new_content(anchor.story, &parent_path, &runs, Some(&format))?;
            Some(ParagraphPlan { format, runs })
        } else {
            None
        };
        let kind = self.stories[anchor.story.0].id.kind;
        let part = self.stories[anchor.story.0].id.part.clone();
        // Prepare both copies from the neighbour before touching the story.
        let doc = self.pkg.parsed_part(&part).expect("story parts are parsed");
        let copies = if matches!(spec, ParagraphSpec::LikeNeighbour) {
            let mut path = parent_path.clone();
            path.push(item);
            let paragraph = doc.lens_at::<P>(&path)?;
            let copy = paragraph
                .child::<ParagraphProperties>()
                .map(|ppr| ppr.detach_as::<ParagraphProperties>(&[w("sectPr"), w("pPrChange")]))
                .transpose()?;
            let run_props = if pieces.is_empty() {
                None
            } else {
                mark_run_properties(&paragraph)?
            };
            Some(ParagraphCopies { paragraph: copy, run: run_props })
        } else {
            None
        };
        if move_section {
            let index = self.append_moving_section(&pieces, spec, copies.as_ref(), plan.as_ref())?;
            return Ok(ParaRef::new(StoryIndex::MAIN, index));
        }
        let copy = copies.as_ref().and_then(|copies| copies.paragraph.as_ref());
        let run_props = copies.as_ref().and_then(|copies| copies.run.as_ref());
        if let Some(copy) = copy {
            copy.check_insert_under(doc, &parent_path, 1)?;
        }
        if let Some(run_props) = run_props {
            run_props.check_insert_under(doc, &parent_path, 2)?;
        }
        // Dry-run the outer paragraph and the depth of its new children.
        let depth_limit = self.pkg.parse_options().max_depth;
        let xml = self.pkg.xml_part_mut(&part)?;
        let mut c = container_at(xml, kind, &parent_path)?.ok_or(Error::NoSuchParagraph(anchor.index))?;
        let target = item;
        on_container!(&mut c, l => {
            let pos = if before { target } else { next_slot_sibling(l.node(), target) };
            l.check_insert_at::<P>(pos)?;
        });
        // Text and explicit style each need two levels below the paragraph.
        if (!pieces.is_empty() || matches!(spec, ParagraphSpec::Style(_))) && parent_path.len() + 4 > depth_limit {
            return Err(Error::Core(ooxml_core::Error::TooDeep { limit: depth_limit, position: 0 }));
        }
        // write
        on_container!(c, mut l => {
            let pos = if before { target } else { next_slot_sibling(l.node(), target) };
            let mut p = l.insert_at::<P>(pos)?;
            write_paragraph_properties(&mut p, spec, copy)?;
            if let Some(plan) = &plan {
                plan.write(&mut p)?;
            }
            write_paragraph_text(&mut p, &pieces, run_props)?;
        });
        let new = ParaRef::new(anchor.story, if before { anchor.index } else { anchor.index + 1 });
        self.paragraph_inserted(new);
        Ok(new)
    }

    /// Splits the section that holds body paragraph `after` there (ADR-0011
    /// §6). The earlier half ends at `after` with a copy of the section's
    /// `w:sectPr` (header and footer references written again, restart
    /// settings kept); the later half, the section's original `w:sectPr`,
    /// gets `w:type` = `kind`, loses `w:pgNumType/@w:start` (page numbers
    /// continue) and has `w:lnNumType/@w:restart="newSection"` set to
    /// `continuous`. `w:titlePg` stays on both halves, and footnote numbering
    /// restarts (`numRestart`) apply to both *(u)*.
    ///
    /// Errors, before any change: [`Self::write_gate_for`]
    /// ([`Operation::Structure`]); [`Error::UnsupportedContext`] (not a
    /// paragraph directly in the main story's body); [`Error::AlreadySectionEnd`]
    /// (there is no paragraph left in the second half of the section);
    /// [`Error::NoSectionProperties`] (the section has no `w:sectPr`);
    /// [`Error::TrackedPropertyChange`] (`w:sectPrChange`, or a neighbour
    /// check); `Core(NotDetachable)` (e.g. `w:printerSettings r:id`);
    /// [`Error::RelIdReferenced`] (a header/footer reference whose `r:id`
    /// is not a relationship of the part); `Core(NamespaceNotInScope)` (no
    /// prefixed binding of the relationships namespace for `r:id`);
    /// dry-run failures.
    pub fn insert_section_break(&mut self, after: ParaRef, kind: SectionBreak) -> Result<()> {
        self.write_gate_for(Operation::Structure)?;
        if after.story != StoryIndex::MAIN {
            return Err(Error::UnsupportedContext { ancestor: "a story other than the main body" });
        }
        let (parent_path, item) = self.para_location(after)?;
        if parent_path.len() != 1 {
            return Err(Error::UnsupportedContext { ancestor: "w:tbl" });
        }
        self.check_structure_neighbour(after)?;
        let body_index = parent_path[0];
        let part = self.main_part_name().to_owned();
        let doc = self.pkg.parsed_part(&part).expect("main part parsed");
        let body = node_at(doc.root(), &parent_path);
        // the paragraph must not end a section; S is the next sectPr at or after it
        let sect_of = |n: &RawNode| -> Option<usize> {
            n.indexed_elements().find(|(_, e)| is::<ParagraphProperties>(e)).and_then(|(i, ppr)| {
                ppr.elements().any(is::<SectionProperties>).then_some(i)
            })
        };
        let p_node = body.children()[item].as_element().expect("paragraph");
        if sect_of(p_node).is_some() {
            return Err(Error::AlreadySectionEnd);
        }
        // S: path (from the root) of the w:sectPr that ends the section
        let mut s_path: Option<Vec<usize>> = None;
        for (i, e) in body.indexed_elements().filter(|(i, _)| *i > item) {
            if is::<P>(e)
                && let Some(ppr_i) = sect_of(e)
            {
                let ppr = e.children()[ppr_i].as_element().expect("pPr");
                let si = ppr.indexed_elements().find(|(_, x)| is::<SectionProperties>(x)).map(|(k, _)| k).expect("sectPr");
                s_path = Some(vec![body_index, i, ppr_i, si]);
                break;
            }
            if is::<SectionProperties>(e) {
                s_path = Some(vec![body_index, i]);
                break;
            }
        }
        // paragraphs inside tables after `after` may end sections too: they are
        // not body-level, and such files are refused rather than guessed
        let tables_between = body.indexed_elements().any(|(i, e)| {
            i > item && s_path.as_ref().is_some_and(|s| i < s[1]) && !is::<P>(e) && !is::<SectionProperties>(e)
                && descendant_sectpr(e)
        });
        if tables_between {
            return Err(Error::UnsupportedContext { ancestor: "a section break inside a table" });
        }
        let s_path = s_path.ok_or(Error::NoSectionProperties)?;
        let index = &self.stories[after.story.0].index;
        if s_path.len() == 2
            && !index.paragraphs.get(after.index + 1).is_some_and(|p| index.path(p.frame)[1] < s_path[1])
        {
            return Err(Error::AlreadySectionEnd);
        }
        let later = (s_path.len() == 4).then(|| {
            index.paragraphs.iter().enumerate().skip(after.index + 1)
                .find(|(_, p)| index.path(p.frame) == s_path[..2])
                .map(|(i, _)| ParaRef::new(StoryIndex::MAIN, i))
                .expect("section-ending body paragraph is indexed")
        });
        let s_node = node_at(doc.root(), &s_path);
        if s_node.elements().any(|e| e.is(w("sectPrChange"))) {
            return Err(Error::TrackedPropertyChange { element: "w:sectPrChange" });
        }
        // references to write again, checked against the part's relationships
        let rels = self.pkg.relationships(&part)?;
        let mut refs: Vec<(bool, Option<String>, String)> = Vec::new();
        for e in s_node.elements() {
            let header = e.is(HeaderReference::QNAME);
            if !(header || e.is(FooterReference::QNAME)) {
                continue;
            }
            let id = e.attr(R_ID).unwrap_or_default().to_owned();
            if rels.by_id(&id).is_none() {
                return Err(Error::RelIdReferenced { id });
            }
            refs.push((header, e.attr(w("type")).map(str::to_owned), id));
        }
        if !refs.is_empty() && !crate::format::prefix_in_scope(doc.root(), &[body_index, item], NS_R) {
            return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_R.into())));
        }
        let copy = doc
            .lens_at::<SectionProperties>(&s_path)?
            .detach_as::<SectionProperties>(&[HeaderReference::QNAME, FooterReference::QNAME, w("sectPrChange")])?;
        // dry run: pPr in p (or sectPr in its existing pPr), w:type in S
        let has_ppr = p_node.elements().any(is::<ParagraphProperties>);
        let s_has_type = s_node.elements().any(|e| e.is(SectionType::QNAME));
        // The detached copy and the later half can still refuse after the
        // slot checks. Keep both edits off the live tree until they succeed.
        let mut xml = doc.clone();
        {
            let doc_lens = xml.lens_mut::<wml::Document>()?;
            let body = doc_lens.into_child_at::<Body>(body_index).ok_or(Error::NoBody)?;
            let p = body.into_child_at::<P>(item).ok_or(Error::NoSuchParagraph(after.index))?;
            if has_ppr {
                let ppr = p.into_child_by::<ParagraphProperties>(|_| true).expect("pPr");
                let idx = crate::format::slot_index::<ParagraphProperties>(ppr.node(), SectionProperties::QNAME);
                ppr.check_insert_at::<SectionProperties>(idx)?;
            } else {
                let idx = crate::format::slot_index::<P>(p.node(), ParagraphProperties::QNAME);
                p.check_insert_at::<ParagraphProperties>(idx)?;
            }
        }
        if !s_has_type {
            let s = sect_lens(&mut xml, &s_path)?;
            let idx = crate::format::slot_index::<SectionProperties>(s.node(), SectionType::QNAME);
            s.check_insert_at::<SectionType>(idx)?;
        }
        // write: the earlier half
        {
            let doc_lens = xml.lens_mut::<wml::Document>()?;
            let body = doc_lens.into_child_at::<Body>(body_index).ok_or(Error::NoBody)?;
            let mut p = body.into_child_at::<P>(item).ok_or(Error::NoSuchParagraph(after.index))?;
            let mut ppr = p.get_or_insert::<ParagraphProperties>()?;
            let mut sect = ppr.insert_detached(&copy)?;
            write_refs(&mut sect, &refs)?;
        }
        // the later half: S (its path is unchanged: S comes after p)
        {
            let mut s = sect_lens(&mut xml, &s_path)?;
            s.get_or_insert::<SectionType>()?.set_attr(w("val"), kind.as_str())?;
            if let Some(mut pg) = s.child_mut::<PageNumberType>() {
                pg.remove_attr(w("start"))?;
            }
            if let Some(mut ln) = s.child_mut::<LineNumberType>()
                && ln.node().attr(w("restart")) == Some("newSection")
            {
                ln.set_attr(w("restart"), "continuous")?;
            }
        }
        let mut plan = RegistryPlan::new(&self.pkg);
        plan.stage_part(&self.pkg, &part, xml)?;
        self.pkg.apply(plan)?;
        self.reindex(StoryIndex::MAIN);
        self.bump(after);
        if let Some(later) = later {
            self.bump(later);
        }
        Ok(())
    }

    /// Inserts a hyperlink holding one run with `text` (ADR-0011 §4), at the
    /// end of a paragraph or after a run that is a direct child of its
    /// paragraph. The run gets the character style named "Hyperlink" when
    /// the document has one (found by name, ADR-0007 §5), else no `w:rPr`.
    /// An external target gets a new `…/hyperlink` relationship
    /// (`TargetMode="External"`) of its own; `w:hyperlink` is inserted with
    /// `NsDecl(r)`, declaring `xmlns:r` only when no prefixed binding is in
    /// scope.
    ///
    /// Errors, before any change: [`Self::write_gate_for`]
    /// ([`Operation::Text`]); the paragraph checks of
    /// [`Self::insert_paragraph`]; [`Error::NestedHyperlink`] (the run is
    /// inside a hyperlink); [`Error::UnsupportedContext`];
    /// [`Error::InvalidValue`] (a URI without a scheme);
    /// [`Error::UnknownBookmark`]; [`Error::RelIdReferenced`] (the new
    /// relationship id is already used by an `r:` attribute of the part);
    /// core registry refusals (`InvalidTarget`, …); dry-run failures.
    pub fn insert_hyperlink(&mut self, at: RunPosition, text: &str, target: &HyperlinkTarget) -> Result<RunRef> {
        self.write_gate_for(Operation::Text)?;
        let para = at.para();
        let (parent_path, item) = self.para_location(para)?;
        self.check_structure_neighbour(para)?;
        let pieces = map_text(text)?;
        let p = self.paragraph_at(para).ok_or(Error::NoSuchParagraph(para.index))?;
        // the item index in w:p after which the hyperlink goes (None = end)
        let after_item: Option<usize> = match at {
            RunPosition::EndOf(_) => None,
            RunPosition::After(r) => {
                let run = p.run(r.index()).ok_or(Error::NoSuchRun { paragraph: para.index, run: r.index() })?;
                let ws = run.wrappers();
                if ws.contains(&Wrapper::Hyperlink) {
                    return Err(Error::NestedHyperlink);
                }
                if let Some(w) = ws.first() {
                    return Err(Error::UnsupportedContext { ancestor: w.qname() });
                }
                let rpath = self.stories[para.story.0].index.path(run.info.frame);
                Some(*rpath.last().expect("run path"))
            }
        };
        match target {
            HyperlinkTarget::External(uri) => {
                let scheme = uri.split_once(':').map(|(s, _)| s);
                let ok = scheme.is_some_and(|s| {
                    s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                });
                if !ok {
                    return Err(Error::InvalidValue { what: "absolute URI", value: uri.clone() });
                }
            }
            HyperlinkTarget::Bookmark(name) => {
                let want: String = name.chars().flat_map(char::to_lowercase).collect();
                let found = self.stories().any(|s| {
                    let mut stack = vec![s.raw()];
                    while let Some(n) = stack.pop() {
                        if n.is(w("bookmarkStart"))
                            && n.attr(w("name")).is_some_and(|v| v.chars().flat_map(char::to_lowercase).collect::<String>() == want)
                        {
                            return true;
                        }
                        stack.extend(n.elements());
                    }
                    false
                });
                if !found {
                    return Err(Error::UnknownBookmark { name: name.clone() });
                }
            }
        }
        let style = self
            .styles()
            .find(|s| s.kind == StyleKind::Character && s.name.is_some_and(|n| n.eq_ignore_ascii_case("hyperlink")))
            .map(|s| s.id.to_owned());
        let kind = self.stories[para.story.0].id.kind;
        let part = self.stories[para.story.0].id.part.clone();
        // r:* values of the part (for the rId check, review N4)
        let r_values: Vec<String> = {
            let doc = self.pkg.parsed_part(&part).expect("story parts are parsed");
            let mut out = Vec::new();
            let mut stack = vec![doc.root()];
            while let Some(n) = stack.pop() {
                out.extend(n.attrs().iter().filter(|a| a.name().ns() == NS_R).map(|a| a.value().to_ascii_lowercase()));
                stack.extend(n.elements());
            }
            out
        };
        let mut ppath = parent_path.clone();
        ppath.push(item);
        let decls = [NsDecl { prefix: "r", uri: NS_R }];
        // in-slot index of the content child the hyperlink goes before, and the
        // index the new run will have among the paragraph's runs
        let (slot_k, new_run) = {
            let p_node = p.raw();
            // The position counts element children across slots (ADR-0020 §4.4).
            if p_node.elements().any(|n| n.is(ooxml_core::name::MC_ALTERNATE_CONTENT)) {
                return Err(ooxml_core::Error::UnresolvedSibling(P::QNAME).into());
            }
            let k = after_item.map(|a| p_node.indexed_elements().filter(|(i, e)| *i <= a && !is::<ParagraphProperties>(e)).count());
            let runs_before = p
                .runs()
                .filter(|run| {
                    let rp = self.stories[para.story.0].index.path(run.info.frame);
                    after_item.is_none_or(|a| rp[ppath.len()] <= a)
                })
                .count();
            (k, runs_before)
        };
        // 1. dry run
        {
            // depth bound (review R3-2): the paragraph's depth + w:hyperlink/w:r/w:rPr/w:rStyle
            let limit = self.pkg.parse_options().max_depth;
            if ppath.len() + 1 + 4 > limit {
                return Err(Error::Core(ooxml_core::Error::TooDeep { limit, position: 0 }));
            }
            let xml = self.pkg.xml_part_mut(&part)?;
            let p = para_lens(xml, kind, &ppath)?;
            p.check_insert_by_with_ns::<Hyperlink>(before_slot_child(slot_k), &decls)?;
        }
        // 2. plan, 3. apply
        let rid = match target {
            HyperlinkTarget::External(uri) => {
                let mut plan = RegistryPlan::new(&self.pkg);
                let id = plan.add_relationship(&self.pkg, Some(&part), HYPERLINK_REL, Target::External(uri.clone()))?;
                if r_values.contains(&id.to_ascii_lowercase()) {
                    return Err(Error::RelIdReferenced { id });
                }
                self.pkg.apply(plan)?;
                Some(id)
            }
            HyperlinkTarget::Bookmark(_) => None,
        };
        // 4. tree edits
        let xml = self.pkg.xml_part_mut(&part)?;
        let mut p = para_lens(xml, kind, &ppath)?;
        let mut h = p.insert_by_with_ns::<Hyperlink>(before_slot_child(slot_k), &decls)?;
        match (target, &rid) {
            (HyperlinkTarget::External(_), Some(id)) => h.set_attr(R_ID, id)?,
            (HyperlinkTarget::Bookmark(name), _) => h.set_attr(w("anchor"), name)?,
            _ => unreachable!("an external target has an id"),
        }
        h.set_attr(w("history"), "1")?;
        let mut r = h.insert::<R>()?;
        if let Some(id) = &style {
            r.insert::<RunProperties>()?.insert::<RunStyle>()?.set_attr(w("val"), id)?;
        }
        write_pieces(&mut r, &pieces)?;
        self.reindex(para.story);
        self.bump(para);
        Ok(RunRef::new(para, new_run))
    }
}

impl Document {
    /// `append_paragraph` when the body ends with a paragraph whose `w:pPr`
    /// holds the last section's `w:sectPr` (ADR-0004 A2, lifted by ADR-0011
    /// §6): the new paragraph is appended and the `w:sectPr` moves to it.
    pub(crate) fn append_moving_section(
        &mut self,
        pieces: &[crate::text::Piece],
        spec: &ParagraphSpec,
        copies: Option<&ParagraphCopies>,
        plan: Option<&ParagraphPlan<'_>>,
    ) -> Result<usize> {
        let index = &self.stories[0].index;
        let last = index.paragraphs.last().expect("A2 implies a last paragraph");
        if !index.wrappers(last.frame).is_empty() {
            return Err(Error::SectionBreakAtEnd);
        }
        let ppath = index.path(last.frame);
        let [body_index, item] = ppath[..] else { return Err(Error::SectionBreakAtEnd) };
        let part = self.main_part_name().to_owned();
        let doc = self.pkg.parsed_part(&part).expect("main part parsed");
        let p_node = node_at(doc.root(), &ppath);
        let (ppr_i, ppr) = p_node.indexed_elements().find(|(_, e)| is::<ParagraphProperties>(e)).expect("A2: pPr");
        let (s_i, s_node) = ppr.indexed_elements().find(|(_, e)| is::<SectionProperties>(e)).expect("A2: sectPr");
        if ppr.elements().any(|e| e.is(w("pPrChange"))) {
            return Err(Error::TrackedPropertyChange { element: "w:pPrChange" });
        }
        if s_node.elements().any(|e| e.is(w("sectPrChange"))) {
            return Err(Error::TrackedPropertyChange { element: "w:sectPrChange" });
        }
        let s_path = vec![body_index, item, ppr_i, s_i];
        let rels = self.pkg.relationships(&part)?;
        let mut refs: Vec<(bool, Option<String>, String)> = Vec::new();
        for e in s_node.elements() {
            let header = e.is(HeaderReference::QNAME);
            if !(header || e.is(FooterReference::QNAME)) {
                continue;
            }
            let id = e.attr(R_ID).unwrap_or_default().to_owned();
            if rels.by_id(&id).is_none() {
                return Err(Error::RelIdReferenced { id });
            }
            refs.push((header, e.attr(w("type")).map(str::to_owned), id));
        }
        if !refs.is_empty() && !crate::format::prefix_in_scope(doc.root(), &[body_index], NS_R) {
            return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_R.into())));
        }
        if refs.iter().any(|(_, kind, _)| kind.is_some()) && !crate::format::wml_prefix_in_scope(doc.root(), &[body_index]) {
            return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
        }
        let copy = doc
            .lens_at::<SectionProperties>(&s_path)?
            .detach_as::<SectionProperties>(&[HeaderReference::QNAME, FooterReference::QNAME])?;
        copy.check_insert_under(doc, &[body_index], 2)?;
        let properties = copies.and_then(|copies| copies.paragraph.as_ref());
        let run_props = copies.and_then(|copies| copies.run.as_ref());
        if let Some(properties) = properties {
            properties.check_insert_under(doc, &[body_index], 1)?;
        }
        if let Some(run_props) = run_props {
            run_props.check_insert_under(doc, &[body_index], 2)?;
        }
        // dry run: the new paragraph in the body
        let xml = self.pkg.xml_part_mut(&part)?;
        {
            let body = xml.lens_mut::<wml::Document>()?.into_child_at::<Body>(body_index).ok_or(Error::NoBody)?;
            let at = next_slot_sibling(body.node(), item);
            body.check_insert_at::<P>(at)?;
            if properties.is_some() {
                let source = body.into_child_at::<P>(item)
                    .and_then(|p| p.into_child_at::<ParagraphProperties>(ppr_i))
                    .expect("A2: pPr");
                // Slot validation runs before the existing sectPr is reported.
                // The detached copy keeps this order and omits that sectPr.
                match source.check_insert::<SectionProperties>() {
                    Err(ooxml_core::Error::AlreadyPresent(q)) if q == SectionProperties::QNAME => {}
                    result => result?,
                }
            }
        }
        // write: the new paragraph with the moved sectPr, then remove the old one
        {
            let mut body = xml.lens_mut::<wml::Document>()?.into_child_at::<Body>(body_index).ok_or(Error::NoBody)?;
            let at = next_slot_sibling(body.node(), item);
            let mut p = body.insert_at::<P>(at)?;
            write_paragraph_properties(&mut p, spec, properties)?;
            if let Some(plan) = plan {
                plan.write(&mut p)?;
            }
            {
                let mut ppr = p.get_or_insert::<ParagraphProperties>()?;
                let mut sect = ppr.insert_detached(&copy)?;
                write_refs(&mut sect, &refs)?;
            }
            write_paragraph_text(&mut p, pieces, run_props)?;
        }
        {
            let body = xml.lens_mut::<wml::Document>()?.into_child_at::<Body>(body_index).ok_or(Error::NoBody)?;
            let mut ppr = body
                .into_child_at::<P>(item)
                .and_then(|p| p.into_child_at::<ParagraphProperties>(ppr_i))
                .ok_or(Error::NoBody)?;
            ppr.remove_at(s_i);
        }
        let n = self.stories[0].index.paragraphs.len();
        self.paragraph_inserted(ParaRef::new(StoryIndex::MAIN, n));
        self.bump(ParaRef::new(StoryIndex::MAIN, n - 1));
        Ok(n)
    }
}

fn write_paragraph_properties(
    p: &mut LensMut<'_, P>,
    spec: &ParagraphSpec,
    copy: Option<&Detached<ParagraphProperties>>,
) -> Result<()> {
    match spec {
        ParagraphSpec::Plain => {}
        ParagraphSpec::LikeNeighbour => {
            if let Some(copy) = copy {
                p.insert_detached(copy)?;
            }
        }
        ParagraphSpec::Style(id) => {
            p.insert::<ParagraphProperties>()?.insert::<ParagraphStyleId>()?.set_attr(w("val"), id)?;
        }
    }
    Ok(())
}

fn write_paragraph_text(
    paragraph: &mut LensMut<'_, P>,
    pieces: &[crate::text::Piece],
    run_props: Option<&Detached<RunProperties>>,
) -> Result<()> {
    if pieces.is_empty() {
        return Ok(());
    }
    let mut run = paragraph.insert::<R>()?;
    if let Some(run_props) = run_props {
        run.insert_detached(run_props)?;
    }
    write_pieces(&mut run, pieces)
}

/// Writes header/footer references (type, id) into a new `w:sectPr`.
fn write_refs(sect: &mut LensMut<'_, SectionProperties>, refs: &[(bool, Option<String>, String)]) -> Result<()> {
    for (header, ty, id) in refs {
        if *header {
            let mut r = sect.insert::<HeaderReference>()?;
            if let Some(t) = ty {
                r.set_attr(w("type"), t)?;
            }
            r.set_attr(R_ID, id)?;
        } else {
            let mut r = sect.insert::<FooterReference>()?;
            if let Some(t) = ty {
                r.set_attr(w("type"), t)?;
            }
            r.set_attr(R_ID, id)?;
        }
    }
    Ok(())
}

/// Does `e` (any element) contain a paragraph-level `w:sectPr` (inside a
/// table or a content control)?
fn descendant_sectpr(e: &RawNode) -> bool {
    let mut stack = vec![e];
    while let Some(n) = stack.pop() {
        if is::<ParagraphProperties>(n) && n.elements().any(is::<SectionProperties>) {
            return true;
        }
        stack.extend(n.elements());
    }
    false
}

/// Item index right after child `item` of the same slot: the next element
/// sibling, or the end.
pub(crate) fn next_slot_sibling(parent: &RawNode, item: usize) -> usize {
    parent.indexed_elements().find(|(i, _)| *i > item).map_or(parent.children().len(), |(i, _)| i)
}

/// The `before` predicate of `insert_by` that puts a new child of `w:p`'s
/// content slot before the slot child with in-slot index `k` (`None`: at the
/// end of the slot).
fn before_slot_child(k: Option<usize>) -> impl FnMut(usize, &RawNode) -> bool {
    move |i, _| Some(i) == k
}

/// A mutable lens on the main part's `w:sectPr` at `path`.
fn sect_lens<'a>(xml: &'a mut XmlDocument, path: &[usize]) -> Result<LensMut<'a, SectionProperties>> {
    let doc = xml.lens_mut::<wml::Document>()?;
    let body = doc.into_child_at::<Body>(path[0]).ok_or(Error::NoBody)?;
    match path {
        [_, s] => body.into_child_at::<SectionProperties>(*s),
        [_, p, ppr, s] => body
            .into_child_at::<P>(*p)
            .and_then(|p| p.into_child_at::<ParagraphProperties>(*ppr))
            .and_then(|ppr| ppr.into_child_at::<SectionProperties>(*s)),
        _ => None,
    }
    .ok_or(Error::NoSectionProperties)
}

/// A mutable lens on the table at `path` (from the story root), when its
/// parent is a body, header, footer, note, comment or table cell.
pub(crate) fn table_lens<'a>(xml: &'a mut XmlDocument, kind: StoryKind, path: &[usize]) -> Result<Option<LensMut<'a, Table>>> {
    let Some((item, parent)) = path.split_last() else { return Ok(None) };
    let Some(c) = container_at(xml, kind, parent)? else { return Ok(None) };
    Ok(on_container!(c, l => l.into_child_at::<Table>(*item)))
}

/// A mutable lens on the paragraph at `path` (from the story root).
pub(crate) fn para_lens<'a>(xml: &'a mut XmlDocument, kind: StoryKind, path: &[usize]) -> Result<LensMut<'a, P>> {
    let (parent, item) = path.split_at(path.len() - 1);
    let c = container_at(xml, kind, parent)?.ok_or(Error::NoSuchParagraph(0))?;
    on_container!(c, l => l.into_child_at::<P>(item[0]).ok_or(Error::NoSuchParagraph(0)))
}


#[test]
fn rich_depth_boundary() {
    use ooxml_core::{Error as CoreError, Package};
    use std::assert_matches;

    let input = crate::test_package::docx("<w:p/>", None);
    let mut run = NewRun::default();
    run.format.bold = crate::Prop::Set(true);
    run.pieces.push(RunPiece::Text("bold".into()));
    let spec = NewParagraph { runs: vec![run], ..Default::default() };
    let anchor = ParaRef::new(StoryIndex::MAIN, 0);
    let at = RunPosition::EndOf(anchor);
    let place = Place::Before(anchor);

    // document/body/p/r/rPr/b reaches depth 6, while document/body/p/r/t only needs 5.
    for max_depth in [6, 5] {
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        let mut options = doc.pkg.parse_options();
        options.max_depth = max_depth;
        doc.pkg = Package::from_bytes_with(input.clone(), options).unwrap();
        doc.pkg.xml_part("word/document.xml").unwrap();
        doc.pkg.xml_part("word/settings.xml").unwrap();
        if max_depth == 6 {
            doc.insert_runs(at, &spec.runs).unwrap();
            doc.insert_paragraph_with(place, &spec).unwrap();
            Package::from_bytes_with(doc.to_bytes().unwrap(), options).unwrap().xml_part("word/document.xml").unwrap();
        } else {
            assert_matches!(doc.insert_runs(at, &spec.runs), Err(Error::Core(CoreError::TooDeep { .. })));
            assert!(doc.to_bytes().unwrap() == input, "insert_runs changed the input");
            assert_matches!(doc.insert_paragraph_with(place, &spec), Err(Error::Core(CoreError::TooDeep { .. })));
            assert!(doc.to_bytes().unwrap() == input, "insert_paragraph_with changed the input");
        }
    }
}

/// Page orientation, independent of the supplied width and height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Landscape,
}

/// Page dimensions in twips. No automatic swapping for landscape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageSize {
    pub width: u32,
    pub height: u32,
    /// None removes the explicit orientation.
    pub orientation: Option<Orientation>,
}

/// All seven required page margins in twips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageMargins {
    pub top: i32,
    pub right: u32,
    pub bottom: i32,
    pub left: u32,
    pub header: u32,
    pub footer: u32,
    pub gutter: u32,
}

/// Width and optional following gap in twips for one explicit column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub width: u32,
    pub space: Option<u32>,
}

/// Section columns. Supply one width per column only for unequal widths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Columns {
    pub count: u16,
    /// Default gap in twips.
    pub space: Option<u32>,
    pub separator: bool,
    pub equal_width: bool,
    pub widths: Vec<Column>,
}

/// Independent page number restart and display format.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageNumbering {
    pub start: Prop<u32>,
    pub format: Prop<crate::NumberFormat>,
}

/// Direct section properties. Unspecified fields retain their values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SectionFormat {
    pub page_size: Prop<PageSize>,
    pub margins: Prop<PageMargins>,
    /// Clearing the type restores the next-page default.
    pub kind: Prop<SectionBreak>,
    /// Use a different header and footer on the first page.
    pub title_page: Prop<bool>,
    /// Set replaces the entire w:cols element.
    pub columns: Prop<Columns>,
    pub page_numbering: PageNumbering,
}

/// A numbered section in the main body.
#[derive(Clone, Copy, Debug)]
pub struct Section<'a> {
    index: usize,
    raw: &'a RawNode,
}

impl<'a> Section<'a> {
    /// Zero-based position in document order.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The section's terminating w:sectPr.
    pub fn raw(&self) -> &'a RawNode {
        self.raw
    }

    /// The section's direct properties as [SectionFormat] (the inverse of
    /// [Document::format_section]). Read-only. An absent attribute or element
    /// is `Prop::Keep`; so is a value that cannot be read (non-numeric, an
    /// unknown enum word, or a group that lacks a required field, such as a
    /// `w:pgMar` without all seven margins). Never panics, never `Prop::Clear`.
    pub fn format(&self) -> SectionFormat {
        let child = |n: &'static str| self.raw.elements().find(|e| e.is(w(n)));
        let num = |e: &RawNode, a: &'static str| e.attr(w(a)).and_then(|v| v.trim().parse::<i64>().ok());
        let page_size = child("pgSz").and_then(|e| {
            Some(PageSize {
                width: num(e, "w")?.try_into().ok()?,
                height: num(e, "h")?.try_into().ok()?,
                orientation: match e.attr(w("orient")) {
                    Some("portrait") => Some(Orientation::Portrait),
                    Some("landscape") => Some(Orientation::Landscape),
                    _ => None,
                },
            })
        });
        let margins = child("pgMar").and_then(|e| {
            Some(PageMargins {
                top: num(e, "top")?.try_into().ok()?,
                right: num(e, "right")?.try_into().ok()?,
                bottom: num(e, "bottom")?.try_into().ok()?,
                left: num(e, "left")?.try_into().ok()?,
                header: num(e, "header")?.try_into().ok()?,
                footer: num(e, "footer")?.try_into().ok()?,
                gutter: num(e, "gutter")?.try_into().ok()?,
            })
        });
        let kind = child("type").and_then(|e| match e.attr(w("val"))? {
            "nextPage" => Some(SectionBreak::NextPage),
            "continuous" => Some(SectionBreak::Continuous),
            "evenPage" => Some(SectionBreak::EvenPage),
            "oddPage" => Some(SectionBreak::OddPage),
            _ => None,
        });
        let columns = child("cols").and_then(|e| {
            let flag = |a: &'static str, default: bool| e.attr(w(a)).map_or(Some(default), ooxml_core::value::parse_on_off);
            let widths = e.elements().filter(|c| c.is(w("col"))).map(|c| {
                Some(Column { width: num(c, "w")?.try_into().ok()?, space: num(c, "space").and_then(|s| s.try_into().ok()) })
            }).collect::<Option<Vec<_>>>()?;
            Some(Columns {
                count: if e.attr(w("num")).is_none() { 1 } else { num(e, "num")?.try_into().ok()? },
                space: num(e, "space").and_then(|s| s.try_into().ok()),
                separator: flag("sep", false)?,
                equal_width: flag("equalWidth", true)?,
                widths,
            })
        });
        let numbering = child("pgNumType");
        fn prop<T>(v: Option<T>) -> Prop<T> {
            v.map_or(Prop::Keep, Prop::Set)
        }
        SectionFormat {
            page_size: prop(page_size),
            margins: prop(margins),
            kind: prop(kind),
            title_page: prop(child("titlePg").and_then(|e| e.attr(w("val")).map_or(Some(true), ooxml_core::value::parse_on_off))),
            columns: prop(columns),
            page_numbering: PageNumbering {
                start: prop(numbering.and_then(|e| num(e, "start")?.try_into().ok())),
                format: prop(numbering.and_then(|e| crate::NumberFormat::parse(e.attr(w("fmt"))?))),
            },
        }
    }
}

// i64 covers both signed margins and the full unsigned twips range.
// Keep the original spelling even when another attribute changes.
fn changed_twips(section: &RawNode, child: QName, values: &[(QName, i64)]) -> Vec<(QName, String)> {
    let existing = section.elements().find(|e| e.is(child));
    let mut buf = core::fmt::NumBuffer::new();
    let mut set = Vec::new();
    for &(name, value) in values {
        let old = existing
            .and_then(|e| e.attr(name))
            .and_then(|s| s.trim_matches([' ', '\t', '\r', '\n']).parse::<i64>().ok());
        if old != Some(value) {
            set.push((name, value.format_into(&mut buf).into()));
        }
    }
    set
}

impl SectionFormat {
    fn plan(&self, node: &RawNode) -> Result<crate::format::ContainerPlan> {
        if node.elements().any(|e| e.is(w("sectPrChange"))) {
            return Err(Error::TrackedPropertyChange { element: "w:sectPrChange" });
        }
        // Header and footer references may repeat. Check even kept singletons.
        if let ooxml_core::Content::Slots(slots) = SectionProperties::CONTENT {
            for slot in slots.iter().filter(|s| s.max_each == Some(1)) {
                for &q in slot.names {
                    if node.elements().filter(|e| e.is(q)).nth(1).is_some() {
                        return Err(Error::DuplicateProperty { name: format!("w:{}", q.local) });
                    }
                }
            }
        }
        let mut planner = Planner::new(Some(node));
        planner.val(Kind::SectType, match self.kind {
            Prop::Keep => Prop::Keep,
            Prop::Clear => Prop::Clear,
            Prop::Set(k) => Prop::Set(k.as_str().into()),
        }, &[])?;
        match self.page_size {
            Prop::Keep => {}
            Prop::Clear => planner.clear(Kind::PgSz)?,
            Prop::Set(size) => {
                let mut set = changed_twips(node, w("pgSz"), &[
                    (w("w"), size.width.into()),
                    (w("h"), size.height.into()),
                ]);
                let mut remove = vec![];
                match size.orientation {
                    Some(Orientation::Portrait) => set.push((w("orient"), "portrait".into())),
                    Some(Orientation::Landscape) => set.push((w("orient"), "landscape".into())),
                    None => remove.push(w("orient")),
                }
                planner.attrs(Kind::PgSz, set, remove)?;
            }
        }
        match self.margins {
            Prop::Keep => {}
            Prop::Clear => planner.clear(Kind::PgMar)?,
            Prop::Set(m) => {
                let set = changed_twips(node, w("pgMar"), &[
                    (w("top"), m.top.into()),
                    (w("right"), m.right.into()),
                    (w("bottom"), m.bottom.into()),
                    (w("left"), m.left.into()),
                    (w("header"), m.header.into()),
                    (w("footer"), m.footer.into()),
                    (w("gutter"), m.gutter.into()),
                ]);
                planner.attrs(Kind::PgMar, set, vec![])?;
            }
        }
        let mut buf = core::fmt::NumBuffer::new();
        let mut set = vec![];
        let mut remove = vec![];
        match self.page_numbering.start {
            Prop::Keep => {}
            Prop::Clear => remove.push(w("start")),
            Prop::Set(n) => {
                let value = n.format_into(&mut buf);
                if n > i32::MAX as u32 {
                    return Err(Error::InvalidValue { what: "page number start", value: value.into() });
                }
                set.push((w("start"), value.into()));
            }
        }
        match self.page_numbering.format {
            Prop::Keep => {}
            Prop::Clear => remove.push(w("fmt")),
            Prop::Set(fmt) => set.push((w("fmt"), fmt.as_str().into())),
        }
        planner.attrs(Kind::PgNumType, set, remove)?;
        match &self.columns {
            Prop::Keep => {}
            Prop::Clear => planner.clear(Kind::Cols)?,
            Prop::Set(c) => {
                let len = c.widths.len();
                if c.count == 0 {
                    return Err(Error::InvalidValue { what: "column count", value: "0".into() });
                }
                // CT_Columns limits explicit w:col children, not w:num.
                if len > 45 || (c.equal_width && len != 0) || (!c.equal_width && len != usize::from(c.count)) {
                    return Err(Error::InvalidValue { what: "column widths", value: len.format_into(&mut core::fmt::NumBuffer::new()).into() });
                }
                let mut attrs = vec![(w("num"), c.count.format_into(&mut core::fmt::NumBuffer::new()).into())];
                if let Some(space) = c.space {
                    attrs.push((w("space"), space.format_into(&mut buf).into()));
                }
                if c.separator {
                    attrs.push((w("sep"), "1".into()));
                }
                attrs.push((w("equalWidth"), if c.equal_width { "1" } else { "0" }.into()));
                let widths = c.widths.iter().map(|col| {
                    let mut attrs = vec![(w("w"), col.width.format_into(&mut buf).into())];
                    if let Some(space) = col.space {
                        attrs.push((w("space"), space.format_into(&mut buf).into()));
                    }
                    attrs
                }).collect();
                planner.columns(attrs, widths)?;
            }
        }
        planner.on_off(Kind::TitlePg, &self.title_page)?;
        Ok(planner.plan)
    }
}

impl Document {
    fn section_paths(&self) -> Result<Vec<Vec<usize>>> {
        let root = self.story_root_node(StoryIndex::MAIN);
        let (bi, body) = root.indexed_elements().find(|(_, e)| is::<Body>(e)).ok_or(Error::NoBody)?;
        let mut paths = Vec::new();
        let mut last = None;
        for (i, child) in body.indexed_elements() {
            if is::<SectionProperties>(child) {
                last = Some(vec![bi, i]);
            } else if is::<P>(child) {
                for (j, e) in child.indexed_elements() {
                    if is::<ParagraphProperties>(e) {
                        for (k, s) in e.indexed_elements() {
                            if is::<SectionProperties>(s) {
                                paths.push(vec![bi, i, j, k]);
                            }
                        }
                    } else if descendant_sectpr(e) {
                        return Err(Error::UnsupportedContext { ancestor: "a nested section break" });
                    }
                }
            } else if descendant_sectpr(child) {
                return Err(Error::UnsupportedContext { ancestor: "a section break inside a table or content control" });
            }
        }
        paths.extend(last);
        Ok(paths)
    }

    /// Does the body end, before its final `w:sectPr`, in a paragraph (range markers aside)? A loader
    /// that puts a section break into that paragraph keeps everything after it out of the section.
    /// Anything else (`w:altChunk`, `mc:AlternateContent`, a table, a content control, no body) is false.
    pub fn body_ends_in_paragraph(&self) -> bool {
        let root = self.story_root_node(StoryIndex::MAIN);
        let Some((_, body)) = root.indexed_elements().find(|(_, e)| is::<Body>(e)) else { return false };
        body.elements()
            .filter(|e| !is::<SectionProperties>(e) && !(crate::names::ANCHORS.contains(&e.name().local()) || is_w(e, "proofErr")))
            .last()
            .is_some_and(is::<P>)
    }

    /// Number of explicit body sections, zero for unsupported nested breaks.
    pub fn section_count(&self) -> usize {
        self.section_paths().map_or(0, |paths| paths.len())
    }

    /// A paragraph section in body order or the final body section.
    /// Returns None for missing sections or unsupported nested breaks.
    pub fn section(&self, i: usize) -> Option<Section<'_>> {
        let paths = self.section_paths().ok()?;
        Some(Section { index: i, raw: node_at(self.story_root_node(StoryIndex::MAIN), paths.get(i)?) })
    }

    /// Formats one explicit section under the structure gate (ADR-0011 §6).
    pub fn format_section(&mut self, i: usize, f: &SectionFormat) -> Result<()> {
        self.write_gate_for(Operation::Structure)?;
        let paths = self.section_paths()?;
        let Some(path) = paths.get(i) else {
            if i == paths.len() && paths.last().is_none_or(|p| p.len() != 2) {
                return Err(Error::NoSectionProperties);
            }
            return Err(Error::NoSuchSection(i));
        };
        let part = self.main_part_name().to_owned();
        let doc = self.pkg.parsed_part(&part).expect("main part parsed");
        let section = node_at(doc.root(), path);
        let plan = f.plan(section)?;
        if plan.props.is_empty() {
            return Ok(());
        }
        self.check_prefixes(StoryIndex::MAIN, &path[..path.len() - 1], Some(section), &plan)?;
        let mut xml = doc.clone();
        apply_section(&mut sect_lens(&mut xml, path)?, &plan)?;
        let mut changes = RegistryPlan::new(&self.pkg);
        changes.stage_part(&self.pkg, &part, xml)?;
        self.pkg.apply(changes)?;
        self.reindex(StoryIndex::MAIN);
        self.bump_section_paragraph(path);
        Ok(())
    }

    fn bump_section_paragraph(&mut self, path: &[usize]) {
        let index = &self.stories[StoryIndex::MAIN.0].index;
        if path.len() == 4
            && let Some(p) = index.paragraphs.iter().position(|p| index.path(p.frame) == path[..2])
        {
            self.bump(ParaRef::new(StoryIndex::MAIN, p));
        }
    }
}

// ADR-0038 G5. Work on a clone of the main part so even a failed
// namespace or slot check leaves both the tree and registries untouched.
fn write_story_reference<C: ChildOf<SectionProperties>>(
    mut sect: LensMut<'_, SectionProperties>,
    existing: Option<usize>,
    ty: &str,
    id: &str,
    decls: &[NsDecl<'_>],
) -> Result<()> {
    if let Some(i) = existing {
        sect.into_child_at::<C>(i).expect("matched reference").set_attr(R_ID, id)?;
    } else {
        let mut reference = sect.insert_with_ns::<C>(decls)?;
        reference.set_attr(w("type"), ty)?;
        reference.set_attr(R_ID, id)?;
    }
    Ok(())
}

impl Document {
    /// Adds a header with one empty paragraph at index zero. Later sections
    /// inherit it until another header of this kind is specified. Replacing
    /// a direct reference keeps the old part and relationship even if unused.
    /// First and even headers require titlePg and evenAndOddHeaders respectively
    /// for display. Neither setting is changed.
    pub fn add_header(&mut self, section: usize, kind: HeaderFooterType) -> Result<StoryIndex> {
        self.add_header_footer(section, kind, StoryKind::Header)
    }

    /// Adds a footer with one empty paragraph at index zero. Later sections
    /// inherit it until another footer of this kind is specified. Replacing
    /// a direct reference keeps the old part and relationship even if unused.
    /// As with [Self::add_header], display settings are left unchanged.
    pub fn add_footer(&mut self, section: usize, kind: HeaderFooterType) -> Result<StoryIndex> {
        self.add_header_footer(section, kind, StoryKind::Footer)
    }

    fn add_header_footer(&mut self, section: usize, kind: HeaderFooterType, story: StoryKind) -> Result<StoryIndex> {
        self.write_gate_for(Operation::Structure)?;
        let paths = self.section_paths()?;
        let Some(path) = paths.get(section) else {
            if section == paths.len() && paths.last().is_none_or(|p| p.len() != 2) {
                return Err(Error::NoSectionProperties);
            }
            return Err(Error::NoSuchSection(section));
        };
        let (local, root, reference) = match story {
            StoryKind::Header => ("header", "hdr", HeaderReference::QNAME),
            StoryKind::Footer => ("footer", "ftr", FooterReference::QNAME),
            _ => unreachable!(),
        };
        let ty = match kind {
            HeaderFooterType::Default => "default",
            HeaderFooterType::First => "first",
            HeaderFooterType::Even => "even",
        };
        let main = self.main_part_name();
        let doc = self.pkg.parsed_part(main).expect("main part parsed");
        let sect = node_at(doc.root(), path);
        if sect.elements().any(|e| e.is(w("sectPrChange"))) {
            return Err(Error::TrackedPropertyChange { element: "w:sectPrChange" });
        }
        let mut refs = sect.indexed_elements().filter(|(_, e)| {
            e.is(reference) && e.attr(w("type")).unwrap_or("default") == ty
        });
        let existing = refs.next();
        if refs.next().is_some() {
            return Err(Error::DuplicateProperty { name: format!("w:{local}Reference") });
        }
        drop(refs);
        if let Some((_, r)) = existing {
            let id = r.attr(R_ID).unwrap_or_default();
            if self.pkg.relationships(main)?.by_id(id).is_none() {
                return Err(Error::RelIdReferenced { id: id.to_owned() });
            }
        }
        let mut xml = self.new_wml_xml(root)?;
        if story == StoryKind::Header {
            xml.lens_mut::<Header>()?.insert::<P>()?;
        } else {
            xml.lens_mut::<Footer>()?.insert::<P>()?;
        }
        let mut plan = RegistryPlan::new(&self.pkg);
        let (part, id) = self.stage_new_word_part(&mut plan, local, xml, &format!("{NS_R}/{local}"))?;
        check_story_id(doc.root(), &id)?;
        let decls: &[NsDecl<'_>] = if crate::format::prefix_in_scope(doc.root(), path, NS_R) {
            &[]
        } else {
            &[NsDecl { prefix: "r", uri: NS_R }]
        };
        let mut edited = doc.clone();
        let lens = sect_lens(&mut edited, path)?;
        let i = existing.map(|(i, _)| i);
        if story == StoryKind::Header {
            write_story_reference::<HeaderReference>(lens, i, ty, &id, decls)?;
        } else {
            write_story_reference::<FooterReference>(lens, i, ty, &id, decls)?;
        }
        plan.stage_part(&self.pkg, main, edited)?;
        self.pkg.apply(plan)?;
        self.bump_section_paragraph(path);
        Ok(self.append_header_footer_story(story, part))
    }
}

fn check_story_id(root: &RawNode, id: &str) -> Result<()> {
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.attrs().iter().any(|a| a.name().ns() == NS_R && a.value().eq_ignore_ascii_case(id)) {
            return Err(Error::RelIdReferenced { id: id.to_owned() });
        }
        stack.extend(n.elements());
    }
    Ok(())
}

// Core already skips these values when allocating an id. Exercise the
// defensive check with a deliberately conflicting candidate.
#[test]
fn conflicting_story_id() {
    let body = format!(r#"<w:p xmlns:r="{NS_R}" r:embed="RID1"/><w:sectPr/>"#);
    let input = crate::test_package::docx(&body, None);
    let doc = Document::from_bytes(input.clone()).unwrap();
    let root = doc.story_root_node(StoryIndex::MAIN);
    std::assert_matches!(check_story_id(root, "rId1"), Err(Error::RelIdReferenced { .. }));
    assert_eq!(doc.to_bytes().unwrap(), input);
}

/// #859: a batch walks the story once, whatever its size (a per-paragraph or per-run walk would
/// be N walks, the cause of the quadratic build). Counted, not timed, so a loaded CI cannot flake.
#[test]
fn bulk_insert_walks_the_story_a_constant_number_of_times() {
    use crate::document::REINDEXES;
    let text = |i: usize| NewRun { pieces: vec![RunPiece::Text(format!("t{i}"))], style: None, format: Default::default() };
    let walks = |n: usize| {
        let mut doc = Document::from_bytes(crate::test_package::docx("<w:p/>", None)).unwrap();
        let items: Vec<NewParagraph> = (0..n).map(|i| NewParagraph { runs: vec![text(i)], ..Default::default() }).collect();
        let before = REINDEXES.with(|c| c.get());
        doc.append_paragraphs_at(&items).unwrap();
        let after_paragraphs = REINDEXES.with(|c| c.get());
        let runs: Vec<NewRun> = (0..n).map(text).collect();
        doc.insert_runs(RunPosition::EndOf(ParaRef::new(StoryIndex::MAIN, 0)), &runs).unwrap();
        (after_paragraphs - before, REINDEXES.with(|c| c.get()) - after_paragraphs)
    };
    assert_eq!(walks(10), (1, 1));
    assert_eq!(walks(1000), (1, 1));
}

/// dg15: numbered items need a constant number of re-indexes, like plain ones.
#[test]
fn bulk_numbered_insert_walks_the_story_a_constant_number_of_times() {
    use crate::document::REINDEXES;
    let walks = |n: usize| {
        let mut doc = Document::from_bytes(crate::test_package::docx("<w:p/>", None)).unwrap();
        let level = crate::LevelSpec { level: 0, format: crate::NumberFormat::Decimal, text: "%1.".into(), start: None, alignment: None, suffix: None, is_legal: false, paragraph: Default::default(), run: Default::default() };
        let abs = doc.add_abstract_numbering(&[level]).unwrap();
        let num = doc.add_numbering_instance(abs, &[]).unwrap();
        let items: Vec<NewParagraph> = (0..n).map(|_| NewParagraph { list: Some((num, 0)), ..Default::default() }).collect();
        let before = REINDEXES.with(|c| c.get());
        doc.append_paragraphs_at(&items).unwrap();
        REINDEXES.with(|c| c.get()) - before
    };
    assert_eq!(walks(10), 1);
    assert_eq!(walks(1000), 1);
}

fn is_w(e: &RawNode, local: &str) -> bool {
    e.name().local() == local
}
