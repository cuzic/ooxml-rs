//! Word Phase2 tables (ADR-0011 §7): insert and delete rows, insert and
//! delete grid columns, merge cells. Every operation requires a consistent
//! grid, checks everything on the read model, dry-runs its first insert,
//! then writes.

use std::ops::Range;

use ooxml_core::{LensMut, QName, RawItem, RawNode, XmlDocument};
use ooxml_core::lens::Detached;
use ooxml_schema::wml::{
    Deleted, Inserted, GridAfter, GridBefore, GridColumn, GridSpan, NS_W, Paragraph as P, ParagraphProperties, TableCell,
    TableCellProperties, TableCellWidth, TableGrid, TablePropertyExceptions, TableRow, TableRowProperties,
    VerticalMerge,
};

use crate::document::{Document, node_at};
use crate::error::{Error, Result};
use crate::fields::Operation;
use crate::names::{ANCHORS, is};
use crate::replace::TextOptions;
use crate::story::{Story, StoryIndex};
use crate::revisions::{Marks, REVISION_NS, TrackedChanges, check_deletable_paragraph, check_path, delete_paragraph_runs, mark_paragraph, range_marker};

const fn w(local: &'static str) -> QName {
    QName::new(NS_W, local)
}
const VAL: QName = w("val");

/// A table of a story, in document order (nested tables included).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TableRef {
    story: StoryIndex,
    index: usize,
}

impl TableRef {
    /// Table `index` of `story` (checked on use).
    pub fn new(story: StoryIndex, index: usize) -> Self {
        TableRef { story, index }
    }

    /// The story.
    pub fn story(self) -> StoryIndex {
        self.story
    }

    /// The index among the story's tables.
    pub fn index(self) -> usize {
        self.index
    }
}

/// A table cell addressed by story, table, row and cell indices (ADR-0007 §3.3).
/// All indices are zero-based. Rows and cells in wrappers count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellRef {
    story: StoryIndex,
    table: usize,
    row: usize,
    cell: usize,
}

impl CellRef {
    /// Creates a reference, checked when used.
    pub fn new(story: StoryIndex, table: usize, row: usize, cell: usize) -> Self {
        Self { story, table, row, cell }
    }

    /// The cell's table.
    pub fn table(self) -> TableRef {
        TableRef::new(self.story, self.table)
    }

    /// The cell's row index.
    pub fn row(self) -> usize {
        self.row
    }

    /// The index within the row.
    pub fn index(self) -> usize {
        self.cell
    }
}

/// The state of a merge on one axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellMerge {
    /// The first cell of a merged region.
    Restart,
    /// A cell covered by the merged region.
    Continue,
}

/// A read-only table cell (ADR-0007 §3.3).
#[derive(Clone, Copy, Debug)]
pub struct Cell<'a> {
    reference: CellRef,
    node: &'a RawNode,
    column: usize,
    span: usize,
    vertical: Option<CellMerge>,
    horizontal: Option<CellMerge>,
}

impl<'a> Cell<'a> {
    /// This cell's document indices.
    pub fn cell_ref(&self) -> CellRef {
        self.reference
    }

    /// The source `w:tc`.
    pub fn raw(&self) -> &'a RawNode {
        self.node
    }

    /// The zero-based grid column, including omitted leading columns.
    pub fn grid_column(&self) -> usize {
        self.column
    }

    /// The number of grid columns spanned.
    pub fn grid_span(&self) -> usize {
        self.span
    }

    /// The state of the vertical merge, when present.
    pub fn vertical_merge(&self) -> Option<CellMerge> {
        self.vertical
    }

    /// The state of the legacy horizontal merge, when present.
    pub fn horizontal_merge(&self) -> Option<CellMerge> {
        self.horizontal
    }
}

/// A read-only table in a story (ADR-0007 §3.3).
#[derive(Clone, Copy, Debug)]
pub struct Table<'a> {
    reference: TableRef,
    node: &'a RawNode,
}

struct RowCells<'a> {
    row: &'a RawNode,
    wrapper: Option<&'static str>,
    cells: Vec<(&'a RawNode, Option<&'static str>)>,
}

impl<'a> Table<'a> {
    /// The index of this table in its story.
    pub fn table_ref(&self) -> TableRef {
        self.reference
    }

    /// The source `w:tbl`.
    pub fn raw(&self) -> &'a RawNode {
        self.node
    }

    /// Number of rows, including rows in wrappers.
    pub fn row_count(&self) -> usize {
        wrapped_children(self.node, w("tr")).len()
    }

    /// Number of cells in a row, including cells in wrappers.
    pub fn cell_count(&self, row: usize) -> Option<usize> {
        self.row_cells(row).map(|r| r.cells.len())
    }

    fn row_cells(&self, row: usize) -> Option<RowCells<'a>> {
        let (row, wrapper) = *wrapped_children(self.node, w("tr")).get(row)?;
        Some(RowCells { row, wrapper, cells: wrapped_children(row, w("tc")) })
    }

    /// Reads a cell and its geometry. Invalid geometry is reported as
    /// [`Error::InconsistentGrid`].
    pub fn cell(&self, row: usize, cell: usize) -> Result<Cell<'a>> {
        let missing = || Error::NoSuchCell { row, cell };
        let cells = self.row_cells(row).ok_or_else(missing)?;
        let (node, _) = *cells.cells.get(cell).ok_or_else(missing)?;
        let mut column = decimal(child(cells.row, "trPr").and_then(|n| child(n, "gridBefore")))?;
        for (prior, _) in &cells.cells[..cell] {
            column = column.checked_add(cell_span(prior)?).ok_or(Error::InconsistentGrid)?;
        }
        Ok(Cell {
            reference: CellRef::new(self.reference.story, self.reference.index, row, cell),
            node,
            column,
            span: cell_span(node)?,
            vertical: cell_merge(node, "vMerge"),
            horizontal: cell_merge(node, "hMerge"),
        })
    }
}

impl<'a> Story<'a> {
    /// Tables in document order, including nested tables.
    pub fn tables(&self) -> impl Iterator<Item = Table<'a>> + use<'a> {
        let story = self.index;
        let root = self.root;
        self.doc.table_paths(story).into_iter().enumerate()
            .map(move |(index, path)| Table { reference: TableRef::new(story, index), node: node_at(root, &path) })
    }
}

/// Index only the requested level. A nested table's rows belong to that
/// table, and SDT metadata belongs to the control itself.
fn wrapped_children(root: &RawNode, target: QName) -> Vec<(&RawNode, Option<&'static str>)> {
    let mut found = Vec::new();
    let mut stack = vec![(root.elements(), None)];
    while let Some((children, wrapper)) = stack.last_mut() {
        let Some(child_node) = children.next() else {
            stack.pop();
            continue;
        };
        let inherited = *wrapper;
        if child_node.is(target) {
            found.push((child_node, inherited));
        } else if child_node.is(w("customXml")) {
            stack.push((child_node.elements(), inherited.or(Some("w:customXml"))));
        } else if child_node.is(w("sdt"))
            && let Some(content) = child(child_node, "sdtContent")
        {
            stack.push((content.elements(), inherited.or(Some("w:sdt"))));
        }
    }
    found
}

fn cell_merge(cell: &RawNode, axis: &'static str) -> Option<CellMerge> {
    child(cell, "tcPr").and_then(|n| child(n, axis)).map(|merge| match merge.attr(VAL) {
        Some("restart") => CellMerge::Restart,
        _ => CellMerge::Continue,
    })
}

fn cell_span(cell: &RawNode) -> Result<usize> {
    decimal(child(cell, "tcPr").and_then(|n| child(n, "gridSpan"))).map(|span| span.max(1))
}

/// Which existing row a new row copies (ADR-0011 §7.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RowTemplate {
    /// The row above the insertion point (the first row when inserting at 0).
    #[default]
    Above,
    /// The row below the insertion point (the last row when appending).
    Below,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VMerge {
    Restart,
    Continue,
}

#[derive(Clone, Debug)]
struct CellModel {
    item: usize,
    start: usize,
    span: usize,
    vmerge: Option<VMerge>,
}

#[derive(Clone, Debug)]
struct RowModel {
    item: usize,
    before: usize,
    after: usize,
    cells: Vec<CellModel>,
}

impl RowModel {
    fn cell_at(&self, col: usize) -> Option<&CellModel> {
        self.cells.iter().find(|c| c.start <= col && col < c.start + c.span)
    }
}

/// The grid of a table (ADR-0011 §7: consistent grid).
#[derive(Clone, Debug)]
struct Grid {
    /// The `w:gridCol`s: item index in `w:tblGrid`, and `w:w`.
    cols: Vec<(usize, Option<String>)>,
    rows: Vec<RowModel>,
    hmerge: bool,
}

fn grid_width(col: &(usize, Option<String>)) -> Option<u64> {
    col.1.as_deref()?.trim().parse().ok()
}

/// Existing preferred width, adjustable only when it and the spanned grid use twips.
fn span_width(tc: &RawNode, cols: &[(usize, Option<String>)]) -> Option<u64> {
    let tcw = child(child(tc, "tcPr")?, "tcW")?;
    if tcw.attr(w("type")) != Some("dxa") || !cols.iter().all(|col| grid_width(col).is_some()) {
        return None;
    }
    tcw.attr(w("w"))?.trim().parse().ok()
}

/// `w:val` of an `ST_DecimalNumber` element (0 when absent).
fn decimal(n: Option<&RawNode>) -> Result<usize> {
    match n.and_then(|e| e.attr(VAL)) {
        None => Ok(0),
        Some(v) => v.trim().parse().map_err(|_| Error::InconsistentGrid),
    }
}

fn child<'a>(n: &'a RawNode, local: &'static str) -> Option<&'a RawNode> {
    n.elements().find(|e| e.is(w(local)))
}

fn read_grid(tbl: &RawNode) -> Result<Grid> {
    let (_, grid) = tbl.indexed_elements().find(|(_, e)| is::<TableGrid>(e)).ok_or(Error::InconsistentGrid)?;
    let cols: Vec<(usize, Option<String>)> = grid
        .indexed_elements()
        .filter(|(_, e)| is::<GridColumn>(e))
        .map(|(i, e)| (i, e.attr(w("w")).map(str::to_owned)))
        .collect();
    let mut rows = Vec::new();
    let mut hmerge = false;
    for (i, e) in tbl.indexed_elements() {
        if is::<TableRow>(e) {
            let trpr = e.elements().find(|x| is::<TableRowProperties>(x));
            let before = decimal(trpr.and_then(|t| child(t, "gridBefore")))?;
            let after = decimal(trpr.and_then(|t| child(t, "gridAfter")))?;
            let mut cells = Vec::new();
            let mut col = before;
            for (k, c) in e.indexed_elements() {
                if is::<TableCell>(c) {
                    let tcpr = c.elements().find(|x| is::<TableCellProperties>(x));
                    let span = match tcpr.and_then(|t| child(t, "gridSpan")) {
                        Some(g) => decimal(Some(g))?.max(1),
                        None => 1,
                    };
                    let vmerge = tcpr.and_then(|t| child(t, "vMerge")).map(|v| match v.attr(VAL) {
                        Some("restart") => VMerge::Restart,
                        _ => VMerge::Continue,
                    });
                    hmerge |= tcpr.is_some_and(|t| child(t, "hMerge").is_some());
                    cells.push(CellModel { item: k, start: col, span, vmerge });
                    col += span;
                } else if c.is(w("sdt")) || c.is(w("customXml")) {
                    return Err(Error::UnsupportedContext { ancestor: if c.is(w("sdt")) { "w:sdt" } else { "w:customXml" } });
                }
            }
            if col + after != cols.len() {
                return Err(Error::InconsistentGrid);
            }
            rows.push(RowModel { item: i, before, after, cells });
        } else if e.is(w("sdt")) || e.is(w("customXml")) {
            return Err(Error::UnsupportedContext { ancestor: if e.is(w("sdt")) { "w:sdt" } else { "w:customXml" } });
        }
    }
    Ok(Grid { cols, rows, hmerge })
}

/// Revision elements (ADR-0011 §7, review M6) anywhere in `n`.
const REVISIONS: &[&str] = &[
    "ins", "del", "moveFrom", "moveTo", "rPrChange", "pPrChange", "sectPrChange", "tblPrChange", "trPrChange",
    "tcPrChange", "tblGridChange", "tblPrExChange", "numberingChange", "cellIns", "cellDel", "cellMerge",
];

fn find_desc<'a>(n: &'a RawNode, pred: &dyn Fn(&RawNode) -> bool) -> Option<&'a RawNode> {
    let mut stack = vec![n];
    while let Some(x) = stack.pop() {
        if pred(x) {
            return Some(x);
        }
        stack.extend(x.elements());
    }
    None
}

fn row_revision(tr: &RawNode) -> Option<&RawNode> {
    tr.elements()
        .filter(|x| is::<TableRowProperties>(x))
        .flat_map(RawNode::elements)
        .find(|x| ["ins", "del", "trPrChange"].iter().any(|l| x.is(w(l))))
}

fn check_revisions(n: &RawNode) -> Result<()> {
    if let Some(x) = find_desc(n, &|x| x.name().ns() == NS_W && REVISIONS.contains(&x.name().local())) {
        return Err(Error::RevisionInRange { element: format!("w:{}", x.name().local()) });
    }
    Ok(())
}

/// Rewriting cell properties leaves the cell's paragraph content untouched.
fn check_cell_property_revisions(tc: &RawNode) -> Result<()> {
    let revision = tc.elements()
        .filter(|x| is::<TableCellProperties>(x))
        .flat_map(RawNode::elements)
        .find(|x| ["tcPrChange", "cellIns", "cellDel", "cellMerge"].iter().any(|l| x.is(w(l))));
    if let Some(x) = revision {
        return Err(Error::RevisionInRange { element: format!("w:{}", x.name().local()) });
    }
    Ok(())
}

/// Refusals for content a delete or merge would remove (ADR-0011 §7, M6).
fn check_removable(n: &RawNode) -> Result<()> {
    if find_desc(n, &|x| x.is(w("footnoteReference")) || x.is(w("endnoteReference"))).is_some() {
        return Err(Error::WouldRemoveNote);
    }
    check_revisions(n)?;
    if find_desc(n, &|x| x.is(w("fldChar")) || x.is(w("fldSimple"))).is_some() {
        return Err(Error::InsideField);
    }
    if find_desc(n, &|x| {
        x.is(w("commentRangeStart")) || x.is(w("commentRangeEnd")) || x.is(w("commentReference"))
    })
    .is_some()
    {
        return Err(Error::AnchorWouldBreak { marker: "w:commentRangeStart".into() });
    }
    Ok(())
}

/// Range markers (`bookmark*`, `perm*`, `moveFromRange*`, …) in `nodes` whose
/// partner is not among them (ADR-0011 §7.2).
fn check_anchor_pairs(nodes: &[&RawNode]) -> Result<()> {
    let mut starts: Vec<(String, String)> = Vec::new();
    let mut ends: Vec<(String, String)> = Vec::new();
    for n in nodes {
        let mut stack = vec![*n];
        while let Some(x) = stack.pop() {
            let l = x.name().local();
            let paired = ["bookmark", "perm", "moveFromRange", "moveToRange"]
                .iter()
                .any(|b| l.strip_prefix(b).is_some_and(|r| r == "Start" || r == "End"))
                || (l.starts_with("customXml") && (l.ends_with("RangeStart") || l.ends_with("RangeEnd")));
            if x.name().ns() == NS_W && paired
            {
                let id = x.attr(w("id")).unwrap_or_default().to_owned();
                let kind = l.trim_end_matches("Start").trim_end_matches("End").to_owned();
                if l.ends_with("Start") {
                    starts.push((kind, id));
                } else {
                    ends.push((kind, id));
                }
            }
            stack.extend(x.elements());
        }
    }
    for s in &starts {
        if !ends.contains(s) {
            return Err(Error::AnchorWouldBreak { marker: format!("w:{}Start", s.0) });
        }
    }
    for e in &ends {
        if !starts.contains(e) {
            return Err(Error::AnchorWouldBreak { marker: format!("w:{}End", e.0) });
        }
    }
    Ok(())
}

/// Is a cell empty for a merge or a column delete: exactly one paragraph,
/// holding nothing but its `w:pPr` (ADR-0011 §7.4, fail closed: no runs).
fn cell_is_empty(tc: &RawNode) -> bool {
    let content: Vec<&RawNode> = tc.elements().filter(|e| !is::<TableCellProperties>(e)).collect();
    matches!(content[..], [p] if is::<P>(p) && p.elements().all(is::<ParagraphProperties>))
        && tc.children().iter().all(|c| !matches!(c, RawItem::Text(t) if !t.is_whitespace()))
}

struct RowInsertion {
    path: Vec<usize>,
    pos: usize,
    trpr: Option<Detached<TableRowProperties>>,
    tblprex: Option<Detached<TablePropertyExceptions>>,
    cells: Vec<InsertedCell>,
}

struct InsertedCell {
    tcpr: Option<Detached<TableCellProperties>>,
    continue_merge: bool,
    ppr: Option<Detached<ParagraphProperties>>,
}

impl RowInsertion {
    fn write(&self, xml: &mut XmlDocument, count: usize, mut marks: Option<&mut Marks<'_>>) -> Result<()> {
        let mut table = xml.lens_mut_at::<ooxml_schema::wml::Table>(&self.path)?;
        table.check_insert_at::<TableRow>(self.pos)?;
        for offset in 0..count {
            let mut row = table.insert_at::<TableRow>(self.pos + offset)?;
            if let Some(copy) = &self.tblprex {
                row.insert_detached(copy)?;
            }
            if let Some(copy) = &self.trpr {
                row.insert_detached(copy)?;
            }
            if let Some(marks) = marks.as_deref_mut() {
                let mut trpr = row.get_or_insert::<TableRowProperties>()?;
                marks.write(trpr.insert_with_ns::<Inserted>(REVISION_NS)?)?;
            }
            for cell in &self.cells {
                let mut tc = row.insert::<TableCell>()?;
                if cell.tcpr.is_some() || cell.continue_merge {
                    let mut pr = match &cell.tcpr {
                        Some(copy) => tc.insert_detached(copy)?,
                        None => tc.insert::<TableCellProperties>()?,
                    };
                    if cell.continue_merge {
                        pr.insert::<VerticalMerge>()?;
                    }
                }
                let mut p = tc.insert::<P>()?;
                if let Some(copy) = &cell.ppr {
                    p.insert_detached(copy)?;
                }
                if let Some(marks) = marks.as_deref_mut() {
                    mark_paragraph::<Inserted>(&mut p, marks)?;
                }
            }
        }
        Ok(())
    }
}

impl Document {
    /// Paths (from the story root) of the story's tables in document order,
    /// nested ones included, and the story's paragraph index of each
    /// table's first paragraph (for re-indexing).
    fn table_paths(&self, story: StoryIndex) -> Vec<Vec<usize>> {
        let root = self.story_root_node(story);
        let mut out = Vec::new();
        let mut stack: Vec<(Vec<usize>, &RawNode)> = vec![(Vec::new(), root)];
        while let Some((path, n)) = stack.pop() {
            if n.is(w("tbl")) {
                out.push(path.clone());
            }
            let mut kids = Vec::new();
            for (i, c) in n.indexed_elements() {
                // block flow: body, cells, notes, comments, sdtContent, customXml, rows
                if c.name().ns() != NS_W {
                    continue;
                }
                let descend = matches!(
                    c.name().local(),
                    "body" | "tbl" | "tr" | "tc" | "sdt" | "sdtContent" | "customXml" | "footnote" | "endnote" | "comment"
                );
                if descend {
                    let mut p = path.clone();
                    p.push(i);
                    kids.push((p, c));
                }
            }
            stack.extend(kids.into_iter().rev());
        }
        out
    }

    /// Number of tables in a story (document order, nested included).
    pub fn table_count(&self, story: StoryIndex) -> usize {
        self.stories.get(story.0).map_or(0, |_| self.table_paths(story).len())
    }

    pub(crate) fn cell_reference(
        &self,
        story: StoryIndex,
        table: &RawNode,
        row: &RawNode,
        cell: &RawNode,
    ) -> Option<CellRef> {
        let root = self.story_root_node(story);
        let table_index = self.table_paths(story).iter().position(|path| std::ptr::eq(node_at(root, path), table))?;
        let row_index = wrapped_children(table, w("tr")).iter().position(|(node, _)| std::ptr::eq(*node, row))?;
        let cell_index = wrapped_children(row, w("tc")).iter().position(|(node, _)| std::ptr::eq(*node, cell))?;
        Some(CellRef::new(story, table_index, row_index, cell_index))
    }

    fn read_table(&self, reference: TableRef) -> Result<Table<'_>> {
        if self.stories.get(reference.story.0).is_none() {
            return Err(Error::NoSuchStory);
        }
        let path = self.table_paths(reference.story).into_iter().nth(reference.index).ok_or(Error::NoSuchTable(reference.index))?;
        Ok(Table { reference, node: node_at(self.story_root_node(reference.story), &path) })
    }

    /// Reads the cell addressed by `at`, including its grid position and
    /// merge state (ADR-0007 §3.3).
    pub fn cell_at(&self, at: CellRef) -> Result<Cell<'_>> {
        self.read_table(at.table())?.cell(at.row, at.cell)
    }

    /// Replaces the text of a simple cell's single paragraph (ADR-0007
    /// §3.3). Range markers and cell properties are kept.
    pub fn set_cell_text(&mut self, at: CellRef, text: &str, opts: &TextOptions) -> Result<()> {
        self.write_gate_for(Operation::Text)?;
        let table = self.read_table(at.table())?;
        let missing = || Error::NoSuchCell { row: at.row, cell: at.cell };
        let cells = table.row_cells(at.row).ok_or_else(missing)?;
        let (cell, cell_wrapper) = *cells.cells.get(at.cell).ok_or_else(missing)?;
        if let Some(ancestor) = cells.wrapper.or(cell_wrapper) {
            return Err(Error::UnsupportedContext { ancestor });
        }
        if [cell_merge(cell, "vMerge"), cell_merge(cell, "hMerge")].contains(&Some(CellMerge::Continue)) {
            return Err(Error::MergedContinuation);
        }
        let mut paragraphs = 0;
        let mut tables = 0;
        let mut paragraph = None;
        let mut unsupported = cell.children().iter().any(|item| matches!(item, RawItem::Text(text) if !text.is_whitespace()));
        for node in cell.elements() {
            if is::<P>(node) {
                paragraphs += 1;
                paragraph = Some(node);
            } else if node.is(w("tbl")) {
                tables += 1;
            } else if !(is::<TableCellProperties>(node) || node.name().ns() == NS_W && ANCHORS.contains(&node.name().local())) {
                unsupported = true;
            }
        }
        let not_simple = || Error::CellNotSimple { paragraphs, tables };
        if unsupported || paragraphs != 1 || tables != 0 {
            return Err(not_simple());
        }
        let paragraph = paragraph.expect("one paragraph");
        let story = self.stories().nth(at.story.0).expect("checked by read_table");
        let para = story.paragraphs().find(|p| std::ptr::eq(p.raw(), paragraph)).ok_or_else(not_simple)?.para_ref();
        self.set_paragraph_text(para, text, opts)
    }

    /// The table's row count (direct `w:tr` children).
    pub fn table_row_count(&self, t: TableRef) -> Option<usize> {
        let path = self.table_paths(t.story).get(t.index)?.clone();
        Some(node_at(self.story_root_node(t.story), &path).elements().filter(|e| is::<TableRow>(e)).count())
    }

    /// The table's grid column count (`w:tblGrid/w:gridCol`).
    pub fn table_grid_columns(&self, t: TableRef) -> Option<usize> {
        let path = self.table_paths(t.story).get(t.index)?.clone();
        let tbl = node_at(self.story_root_node(t.story), &path);
        Some(tbl.elements().filter(|e| is::<TableGrid>(e)).flat_map(|g| g.elements().filter(|e| is::<GridColumn>(e))).count())
    }

    fn locate_table(&self, t: TableRef, check_all_row_revisions: bool) -> Result<(Vec<usize>, Grid)> {
        if t.story.0 >= self.stories.len() {
            return Err(Error::NoSuchStory);
        }
        let path = self.table_paths(t.story).get(t.index).cloned().ok_or(Error::NoSuchTable(t.index))?;
        // tables reached only through tables, bodies and story roots (no content control)
        let root = self.story_root_node(t.story);
        let mut n = root;
        for &i in &path {
            n = n.children()[i].as_element().expect("element");
            if n.is(w("sdt")) || n.is(w("customXml")) || n.is(w("sdtContent")) {
                return Err(Error::UnsupportedContext { ancestor: "w:sdt" });
            }
        }
        for property in n.elements().filter(|n| n.is(w("tblPr")) || n.is(w("tblGrid"))) {
            check_revisions(property)?;
        }
        let grid = read_grid(n)?;
        if check_all_row_revisions {
            for tr in n.elements().filter(|x| is::<TableRow>(x)) {
                if let Some(revision) = row_revision(tr) {
                    return Err(Error::RevisionInRange { element: format!("w:{}", revision.name().local()) });
                }
            }
        }
        Ok((path, grid))
    }

    /// After a structural table edit: re-walk the story and give every
    /// paragraph from the table on a fresh generation.
    fn table_changed(&mut self, story: StoryIndex, table_path: &[usize]) {
        let first = {
            let data = &self.stories[story.0];
            data.index.paragraphs.iter().position(|p| data.index.path(p.frame).starts_with(table_path))
        };
        self.reindex_table_edit(story, first);
    }

    fn reindex_table_edit(&mut self, story: StoryIndex, first: Option<usize>) {
        self.reindex_counted(story);
        let n = self.stories[story.0].index.paragraphs.len();
        self.generations[story.0].resize(n, 0);
        let from = first.unwrap_or(n);
        for i in from..n {
            self.bump(crate::story::ParaRef::new(story, i));
        }
    }

    fn table_gate(&self) -> Result<()> {
        self.write_gate_for(Operation::Structure)
    }

    /// Inserts `count` rows at row index `at` (0..=row count; ADR-0011 §7.1).
    /// Each row copies the template row's `w:trPr` (without `w:tblHeader`)
    /// and `w:tblPrEx`, and per cell its `w:tcPr` (without `w:vMerge`) and
    /// one empty paragraph whose `w:pPr` copies the template cell's first
    /// paragraph's (without `w:sectPr`, `w:pPrChange`, `w:numPr`). A new
    /// cell continues a vertical merge (`w:vMerge`) only when the template
    /// cell is in one and the row below the insertion point continues it at
    /// that grid column. No `w14:paraId`, rsid or attribute of `w:tr` is
    /// copied.
    ///
    /// Errors, before any change: [`Self::write_gate_for`]
    /// ([`Operation::Structure`]); [`Error::NoSuchTable`];
    /// [`Error::InconsistentGrid`]; [`Error::UnsupportedContext`] (row- or
    /// cell-level content controls, a table in one); [`Error::InsideRevision`]
    /// / [`Error::TrackedPropertyChange`] (revision elements in the template
    /// row's properties or its cells' first paragraphs' marks);
    /// [`Error::InvalidValue`] (`at` out of range, `count` 0); dry-run
    /// failures.
    pub fn insert_rows(&mut self, t: TableRef, at: usize, count: usize, template: RowTemplate) -> Result<()> {
        self.table_gate()?;
        let plan = self.plan_insert_rows(t, at, count, template, false)?;
        let part = &self.stories[t.story.0].id.part;
        // A template property can refuse after the new row is inserted.
        let mut staged = self.pkg.parsed_part(part).expect("story part is parsed").clone();
        plan.write(&mut staged, count, None)?;
        *self.pkg.xml_part_mut(part)? = staged;
        self.table_changed(t.story, &plan.path);
        Ok(())
    }

    fn plan_insert_rows(&self, t: TableRef, at: usize, count: usize, template: RowTemplate, tracked: bool) -> Result<RowInsertion> {
        let (path, grid) = self.locate_table(t, false)?;
        let n = grid.rows.len();
        if at > n || count == 0 || n == 0 {
            return Err(Error::InvalidValue { what: "row position", value: format!("{at} (+{count}) of {n}") });
        }
        let ti = match template {
            RowTemplate::Above => at.saturating_sub(1),
            RowTemplate::Below => at.min(n - 1),
        };
        let part = self.stories[t.story.0].id.part.clone();
        let doc = self.pkg.parsed_part(&part).expect("story parts are parsed");
        let tbl = node_at(doc.root(), &path);
        let pos = grid.rows.get(at).map_or_else(|| tbl.children().len(), |r| r.item);
        let trow = &grid.rows[ti];
        let tr = tbl.children()[trow.item].as_element().expect("row");
        if row_revision(tr).is_some() {
            return Err(Error::TrackedPropertyChange { element: "w:trPr" });
        }
        let mut tpath = path.clone();
        tpath.push(trow.item);
        if tracked {
            let index = &self.stories[t.story.0].index;
            index.check_row_revision_range(&tpath)?;
            index.check_row_revision_range(&[path.as_slice(), &[pos]].concat())?;
            check_path(doc.root(), &tpath)?;
            check_revisions(tr)?;
            if find_desc(tr, &|node| range_marker(node).is_some()).is_some() {
                return Err(Error::InsideRevision { context: crate::RunContext::Direct });
            }
        }
        let copy_child = |i: usize, base: &[usize]| -> Vec<usize> { base.iter().copied().chain([i]).collect() };
        let trpr = match tr.indexed_elements().find(|(_, e)| is::<TableRowProperties>(e)) {
            Some((i, _)) => {
                let p = copy_child(i, &tpath);
                Some(doc.lens_at::<TableRowProperties>(&p)?.detach_as::<TableRowProperties>(&[w("tblHeader")])?)
            }
            None => None,
        };
        let tblprex = match tr.indexed_elements().find(|(_, e)| is::<TablePropertyExceptions>(e)) {
            Some((i, e)) => {
                if e.elements().any(|x| x.is(w("tblPrExChange"))) {
                    return Err(Error::TrackedPropertyChange { element: "w:tblPrExChange" });
                }
                let p = copy_child(i, &tpath);
                Some(doc.lens_at::<TablePropertyExceptions>(&p)?.detach_as::<TablePropertyExceptions>(&[])?)
            }
            None => None,
        };
        // the row below the insertion point, for vMerge continuation
        let below = grid.rows.get(at);
        let mut cells = Vec::new();
        for c in &trow.cells {
            let tc = tr.children()[c.item].as_element().expect("cell");
            let mut cpath = tpath.clone();
            cpath.push(c.item);
            let tcpr = match tc.indexed_elements().find(|(_, e)| is::<TableCellProperties>(e)) {
                Some((i, e)) => {
                    for l in ["tcPrChange", "cellIns", "cellDel", "cellMerge"] {
                        if e.elements().any(|x| x.is(w(l))) {
                            return Err(Error::TrackedPropertyChange { element: "w:tcPr" });
                        }
                    }
                    let p = copy_child(i, &cpath);
                    Some(doc.lens_at::<TableCellProperties>(&p)?.detach_as::<TableCellProperties>(&[w("vMerge")])?)
                }
                None => None,
            };
            let continue_merge = c.vmerge.is_some()
                && below.and_then(|b| b.cells.iter().find(|x| x.start == c.start)).is_some_and(|x| x.vmerge == Some(VMerge::Continue));
            let ppr = match tc.indexed_elements().find(|(_, e)| is::<P>(e)) {
                Some((pi, para)) => match para.indexed_elements().find(|(_, e)| is::<ParagraphProperties>(e)) {
                    Some((i, e)) => {
                        if e.elements().find(|x| x.is(w("rPr"))).is_some_and(|m| {
                            m.elements().any(|x| ["ins", "del", "moveFrom", "moveTo", "rPrChange"].iter().any(|l| x.is(w(l))))
                        }) {
                            return Err(Error::RevisionInRange { element: "w:rPr (paragraph mark)".into() });
                        }
                        let mut p = cpath.clone();
                        p.push(pi);
                        p.push(i);
                        Some(doc.lens_at::<ParagraphProperties>(&p)?.detach_as::<ParagraphProperties>(&[w("sectPr"), w("pPrChange"), w("numPr")])?)
                    }
                    None => None,
                },
                None => None,
            };
            cells.push(InsertedCell { tcpr, continue_merge, ppr });
        }
        Ok(RowInsertion { path, pos, trpr, tblprex, cells })
    }

    /// Deletes the rows `range` (ADR-0011 §7.2). A vertical merge whose
    /// `restart` is removed while the first kept row below continues it gets
    /// `restart` there.
    ///
    /// Errors, before any change: as [`Self::insert_rows`];
    /// [`Error::TableWouldBeEmpty`]; [`Error::WouldRemoveNote`];
    /// [`Error::RevisionInRange`]; [`Error::InsideField`];
    /// [`Error::AnchorWouldBreak`] (a range marker whose partner is outside
    /// the removed rows, or any comment anchor or reference).
    pub fn delete_rows(&mut self, t: TableRef, range: Range<usize>) -> Result<()> {
        self.table_gate()?;
        let (path, grid) = self.locate_table(t, false)?;
        let n = grid.rows.len();
        if range.is_empty() || range.end > n {
            return Err(Error::InvalidValue { what: "row range", value: format!("{range:?} of {n}") });
        }
        if range.len() == n {
            return Err(Error::TableWouldBeEmpty);
        }
        let kind = self.stories[t.story.0].id.kind;
        let part = self.stories[t.story.0].id.part.clone();
        let doc = self.pkg.parsed_part(&part).expect("parsed");
        let tbl = node_at(doc.root(), &path);
        let removed: Vec<&RawNode> = grid.rows[range.clone()].iter().map(|r| tbl.children()[r.item].as_element().expect("row")).collect();
        for r in &removed {
            check_removable(r)?;
        }
        check_anchor_pairs(&removed)?;
        let mut repairs = Vec::new();
        for (next, c) in merge_restarts_after_deletion(&grid, range.clone()) {
            let tr = tbl.children()[next.item].as_element().expect("row");
            if let Some(revision) = row_revision(tr) {
                return Err(Error::RevisionInRange { element: format!("w:{}", revision.name().local()) });
            }
            let tc = tr.children()[c.item].as_element().expect("cell");
            check_cell_property_revisions(tc)?;
            repairs.push((next.item, c.item));
        }
        // A later merge repair can refuse after an earlier one succeeds.
        let mut staged = doc.clone();
        let mut tl = crate::structure::table_lens(&mut staged, kind, &path)?.ok_or(Error::NoSuchTable(t.index))?;
        for (ri, ci) in &repairs {
            let mut r = tl.nth_child_mut::<TableRow>(grid.rows.iter().position(|x| x.item == *ri).expect("row")).expect("row");
            let cpos = r.node().children()[..*ci].iter().filter(|x| x.as_element().is_some_and(is::<TableCell>)).count();
            let mut c = r.nth_child_mut::<TableCell>(cpos).expect("cell");
            let mut pr = c.child_mut::<TableCellProperties>().expect("tcPr with vMerge");
            pr.child_mut::<VerticalMerge>().expect("vMerge").set_attr(VAL, "restart")?;
        }
        for r in grid.rows[range].iter().rev() {
            tl.remove_at(r.item);
        }
        *self.pkg.xml_part_mut(&part)? = staged;
        self.table_changed(t.story, &path);
        Ok(())
    }

    /// Inserts a grid column at `at_grid_col` (0..=column count; ADR-0011
    /// §7.3): a `w:gridCol` of `width` twips, and in each row a new cell at a
    /// cell boundary or the row's end, or a widened span (`gridSpan`,
    /// `gridBefore`, `gridAfter`) when the column falls inside one. The new
    /// cell's `w:tcPr` copies the left neighbour's (the right one's at
    /// column 0) without `gridSpan`, `vMerge`, `hMerge`; its `w:tcW` is the
    /// width. `w:tblW` is unchanged.
    ///
    /// Errors, before any change: as [`Self::insert_rows`];
    /// [`Error::UnsupportedContext`] (`w:hMerge`);
    /// [`Error::RevisionInRange`] (row properties or a widened cell).
    pub fn insert_column(&mut self, t: TableRef, at_grid_col: usize, width: u32) -> Result<()> {
        self.table_gate()?;
        let (path, grid) = self.locate_table(t, true)?;
        if grid.hmerge {
            return Err(Error::UnsupportedContext { ancestor: "w:hMerge" });
        }
        let ncols = grid.cols.len();
        if at_grid_col > ncols {
            return Err(Error::InvalidValue { what: "grid column", value: format!("{at_grid_col} of {ncols}") });
        }
        let kind = self.stories[t.story.0].id.kind;
        let part = self.stories[t.story.0].id.part.clone();
        let doc = self.pkg.parsed_part(&part).expect("parsed");
        let tbl = node_at(doc.root(), &path);
        enum RowEdit {
            NewCell { before_cell: Option<usize>, tcpr: Box<Option<ooxml_core::Detached<TableCellProperties>>>, ppr: Box<Option<ooxml_core::Detached<ParagraphProperties>>> },
            Widen { cell: usize, span: usize, width: Option<u64> },
            Before(usize),
            After(usize),
        }
        let mut edits = Vec::new();
        for row in &grid.rows {
            let tr = tbl.children()[row.item].as_element().expect("row");
            let end = ncols - row.after;
            let edit = if at_grid_col < row.before || (row.cells.is_empty() && at_grid_col <= row.before && row.before > 0) {
                RowEdit::Before(row.before + 1)
            } else if let Some(c) = row.cells.iter().find(|c| c.start < at_grid_col && at_grid_col < c.start + c.span) {
                let tc = tr.children()[c.item].as_element().expect("cell");
                check_cell_property_revisions(tc)?;
                let width = span_width(tc, &grid.cols[c.start..c.start + c.span])
                    .and_then(|old| old.checked_add(u64::from(width)));
                RowEdit::Widen { cell: c.item, span: c.span + 1, width }
            } else if at_grid_col > end {
                RowEdit::After(row.after + 1)
            } else {
                // a boundary: before the cell starting there, or at the row's end
                let next = row.cells.iter().find(|c| c.start == at_grid_col);
                let left = row.cells.iter().rev().find(|c| c.start + c.span == at_grid_col);
                let model = left.or(next).or(row.cells.first());
                let (tcpr, ppr) = match model {
                    Some(m) => {
                        let tc = tr.children()[m.item].as_element().expect("cell");
                        let mut cpath = path.clone();
                        cpath.extend([row.item, m.item]);
                        let tcpr = match tc.indexed_elements().find(|(_, e)| is::<TableCellProperties>(e)) {
                            Some((i, e)) => {
                                for l in ["tcPrChange", "cellIns", "cellDel", "cellMerge"] {
                                    if e.elements().any(|x| x.is(w(l))) {
                                        return Err(Error::TrackedPropertyChange { element: "w:tcPr" });
                                    }
                                }
                                let mut p = cpath.clone();
                                p.push(i);
                                Some(doc.lens_at::<TableCellProperties>(&p)?.detach_as::<TableCellProperties>(&[
                                    w("gridSpan"),
                                    w("vMerge"),
                                    w("hMerge"),
                                    w("tcW"),
                                ])?)
                            }
                            None => None,
                        };
                        let ppr = match tc.indexed_elements().find(|(_, e)| is::<P>(e)) {
                            Some((pi, para)) => match para.indexed_elements().find(|(_, e)| is::<ParagraphProperties>(e)) {
                                Some((i, e)) => {
                                    if e.elements().find(|x| x.is(w("rPr"))).is_some_and(|m| {
                                        m.elements().any(|x| ["ins", "del", "moveFrom", "moveTo", "rPrChange"].iter().any(|l| x.is(w(l))))
                                    }) {
                                        return Err(Error::RevisionInRange { element: "w:rPr (paragraph mark)".into() });
                                    }
                                    let mut p = cpath.clone();
                                    p.extend([pi, i]);
                                    Some(doc.lens_at::<ParagraphProperties>(&p)?.detach_as::<ParagraphProperties>(&[w("sectPr"), w("pPrChange"), w("numPr")])?)
                                }
                                None => None,
                            },
                            None => None,
                        };
                        (tcpr, ppr)
                    }
                    None => (None, None),
                };
                RowEdit::NewCell { before_cell: next.map(|c| c.item), tcpr: Box::new(tcpr), ppr: Box::new(ppr) }
            };
            edits.push((row.item, edit));
        }
        let grid_pos = grid.cols.get(at_grid_col).map(|(i, _)| *i);
        // Inserting a cell can refuse after the grid or earlier rows have
        // been edited. Commit the story only after every row succeeds.
        let xml = self.pkg.xml_part_mut(&part)?;
        let mut staged = xml.clone();
        let mut tl = crate::structure::table_lens(&mut staged, kind, &path)?.ok_or(Error::NoSuchTable(t.index))?;
        {
            let mut g = tl.nth_child_mut::<TableGrid>(0).expect("grid");
            let at = grid_pos.unwrap_or(g.node().children().len());
            g.insert_at::<GridColumn>(at)?.set_attr(w("w"), &width.to_string())?;
        }
        for (row_k, (_, edit)) in edits.into_iter().enumerate() {
            let mut row = tl.nth_child_mut::<TableRow>(row_k).expect("row");
            match edit {
                RowEdit::Before(v) => {
                    row.get_or_insert::<TableRowProperties>()?.get_or_insert::<GridBefore>()?.set_attr(VAL, &v.to_string())?;
                }
                RowEdit::After(v) => {
                    row.get_or_insert::<TableRowProperties>()?.get_or_insert::<GridAfter>()?.set_attr(VAL, &v.to_string())?;
                }
                RowEdit::Widen { cell, span, width } => {
                    let k = row.node().children()[..cell].iter().filter(|x| x.as_element().is_some_and(is::<TableCell>)).count();
                    let mut c = row.nth_child_mut::<TableCell>(k).expect("cell");
                    let mut pr = c.child_mut::<TableCellProperties>().expect("tcPr");
                    pr.child_mut::<GridSpan>().expect("gridSpan").set_attr(VAL, &span.to_string())?;
                    if let Some(width) = width {
                        pr.child_mut::<TableCellWidth>().expect("tcW").set_attr(w("w"), &width.to_string())?;
                    }
                }
                RowEdit::NewCell { before_cell, tcpr, ppr } => {
                    let pos = before_cell.unwrap_or_else(|| {
                        row.node().indexed_elements().filter(|(_, e)| is::<TableCell>(e)).last().map_or(row.node().children().len(), |(i, _)| i + 1)
                    });
                    let mut tc = row.insert_at::<TableCell>(pos)?;
                    let mut pr = match &*tcpr {
                        Some(d) => tc.insert_detached(d)?,
                        None => tc.insert::<TableCellProperties>()?,
                    };
                    let mut tcw = pr.get_or_insert::<TableCellWidth>()?;
                    tcw.set_attr(w("w"), &width.to_string())?;
                    tcw.set_attr(w("type"), "dxa")?;
                    let mut p = tc.insert::<P>()?;
                    if let Some(d) = &*ppr {
                        p.insert_detached(d)?;
                    }
                }
            }
        }
        *xml = staged;
        self.table_changed(t.story, &path);
        Ok(())
    }

    /// Deletes grid column `at_grid_col` (ADR-0011 §7.3): its `w:gridCol`,
    /// in each row the cell covering only that column (which must be empty:
    /// one paragraph with nothing but `w:pPr`), or one unit of the span,
    /// `gridBefore` or `gridAfter` covering it.
    ///
    /// Errors, before any change: as [`Self::insert_column`];
    /// [`Error::RevisionInRange`], [`Error::WouldRemoveNote`],
    /// [`Error::InsideField`], [`Error::AnchorWouldBreak`] (comment anchors);
    /// [`Error::CellNotEmpty`]; [`Error::RowWouldBeEmpty`];
    /// [`Error::TableWouldBeEmpty`] (the last grid column).
    pub fn delete_column(&mut self, t: TableRef, at_grid_col: usize) -> Result<()> {
        self.table_gate()?;
        let (path, grid) = self.locate_table(t, true)?;
        if grid.hmerge {
            return Err(Error::UnsupportedContext { ancestor: "w:hMerge" });
        }
        let ncols = grid.cols.len();
        if at_grid_col >= ncols {
            return Err(Error::InvalidValue { what: "grid column", value: format!("{at_grid_col} of {ncols}") });
        }
        if ncols == 1 {
            return Err(Error::TableWouldBeEmpty);
        }
        let kind = self.stories[t.story.0].id.kind;
        let part = self.stories[t.story.0].id.part.clone();
        let doc = self.pkg.parsed_part(&part).expect("parsed");
        let tbl = node_at(doc.root(), &path);
        enum RowEdit {
            Remove(usize),
            Narrow { cell: usize, span: usize, width: Option<u64> },
            Before(usize),
            After(usize),
        }
        let mut edits = Vec::new();
        for row in &grid.rows {
            let tr = tbl.children()[row.item].as_element().expect("row");
            let edit = if at_grid_col < row.before {
                RowEdit::Before(row.before - 1)
            } else if at_grid_col >= ncols - row.after {
                RowEdit::After(row.after - 1)
            } else {
                let c = row.cell_at(at_grid_col).expect("consistent grid");
                let tc = tr.children()[c.item].as_element().expect("cell");
                if c.span > 1 {
                    check_cell_property_revisions(tc)?;
                    let width = span_width(tc, &grid.cols[c.start..c.start + c.span])
                        .zip(grid_width(&grid.cols[at_grid_col]))
                        .and_then(|(old, removed)| old.checked_sub(removed));
                    RowEdit::Narrow { cell: c.item, span: c.span - 1, width }
                } else {
                    check_removable(tc)?;
                    if !cell_is_empty(tc) {
                        return Err(Error::CellNotEmpty);
                    }
                    if row.cells.len() == 1 {
                        return Err(Error::RowWouldBeEmpty);
                    }
                    RowEdit::Remove(c.item)
                }
            };
            edits.push(edit);
        }
        let xml = self.pkg.xml_part_mut(&part)?;
        let mut tl = crate::structure::table_lens(xml, kind, &path)?.ok_or(Error::NoSuchTable(t.index))?;
        {
            let mut g = tl.nth_child_mut::<TableGrid>(0).expect("grid");
            g.remove_at(grid.cols[at_grid_col].0);
        }
        for (k, edit) in edits.into_iter().enumerate() {
            let mut row = tl.nth_child_mut::<TableRow>(k).expect("row");
            let cell_k = |row: &LensMut<'_, TableRow>, item: usize| {
                row.node().children()[..item].iter().filter(|x| x.as_element().is_some_and(is::<TableCell>)).count()
            };
            match edit {
                RowEdit::Remove(item) => {
                    row.remove_at(item);
                }
                RowEdit::Narrow { cell, span, width } => {
                    let ck = cell_k(&row, cell);
                    let mut c = row.nth_child_mut::<TableCell>(ck).expect("cell");
                    let mut pr = c.child_mut::<TableCellProperties>().expect("tcPr");
                    if let Some(width) = width {
                        pr.child_mut::<TableCellWidth>().expect("tcW").set_attr(w("w"), &width.to_string())?;
                    }
                    if span == 1 {
                        pr.remove::<GridSpan>();
                    } else {
                        pr.child_mut::<GridSpan>().expect("gridSpan").set_attr(VAL, &span.to_string())?;
                    }
                }
                RowEdit::Before(v) | RowEdit::After(v) => {
                    let before = matches!(edit, RowEdit::Before(_));
                    let mut pr = row.child_mut::<TableRowProperties>().expect("trPr");
                    match (before, v) {
                        (true, 0) => drop(pr.remove::<GridBefore>()),
                        (true, v) => pr.child_mut::<GridBefore>().expect("gridBefore").set_attr(VAL, &v.to_string())?,
                        (false, 0) => drop(pr.remove::<GridAfter>()),
                        (false, v) => pr.child_mut::<GridAfter>().expect("gridAfter").set_attr(VAL, &v.to_string())?,
                    }
                }
            }
        }
        self.table_changed(t.story, &path);
        Ok(())
    }

    /// Merges the rectangle `rows` × `grid_cols` (ADR-0011 §7.4): in each
    /// row, the first cell gets `gridSpan` = the width and `w:tcW` = the sum
    /// of the grid columns (dxa); the row's other cells of the rectangle are
    /// removed; across rows, the first row's cell gets `vMerge="restart"`
    /// and the cells below `vMerge="continue"`. Every cell but the top-left
    /// must be empty (one paragraph with nothing but `w:pPr`).
    ///
    /// Errors, before any change: as [`Self::insert_column`];
    /// [`Error::MergeOverlaps`] (a cell or vertical merge crosses the
    /// rectangle's edge); [`Error::MergeNonEmpty`]; [`Error::RevisionInRange`],
    /// [`Error::WouldRemoveNote`], [`Error::InsideField`],
    /// [`Error::AnchorWouldBreak`] (comment anchors).
    pub fn merge_cells(&mut self, t: TableRef, rows: Range<usize>, grid_cols: Range<usize>) -> Result<()> {
        self.table_gate()?;
        let (path, grid) = self.locate_table(t, true)?;
        if grid.hmerge {
            return Err(Error::UnsupportedContext { ancestor: "w:hMerge" });
        }
        let (nrows, ncols) = (grid.rows.len(), grid.cols.len());
        if rows.is_empty() || grid_cols.is_empty() || rows.end > nrows || grid_cols.end > ncols || (rows.len() == 1 && grid_cols.len() == 1) {
            return Err(Error::InvalidValue { what: "merge rectangle", value: format!("{rows:?} × {grid_cols:?}") });
        }
        let kind = self.stories[t.story.0].id.kind;
        let part = self.stories[t.story.0].id.part.clone();
        let doc = self.pkg.parsed_part(&part).expect("parsed");
        let tbl = node_at(doc.root(), &path);
        let mut plan = Vec::new(); // per row: (first cell item, other cell items)
        for (k, row) in grid.rows[rows.clone()].iter().enumerate() {
            let tr = tbl.children()[row.item].as_element().expect("row");
            let inside: Vec<&CellModel> = row.cells.iter().filter(|c| c.start < grid_cols.end && c.start + c.span > grid_cols.start).collect();
            let aligned = inside.first().is_some_and(|c| c.start == grid_cols.start)
                && inside.last().is_some_and(|c| c.start + c.span == grid_cols.end)
                && inside.windows(2).all(|p| p[0].start + p[0].span == p[1].start);
            if !aligned {
                return Err(Error::MergeOverlaps);
            }
            // vertical merges crossing the rectangle's top or bottom edge
            for c in &inside {
                if k == 0 && c.vmerge == Some(VMerge::Continue) {
                    return Err(Error::MergeOverlaps);
                }
            }
            for (j, c) in inside.iter().enumerate() {
                let tc = tr.children()[c.item].as_element().expect("cell");
                if j > 0 {
                    check_removable(tc)?;
                } else {
                    check_cell_property_revisions(tc)?;
                    if k > 0 {
                        for ppr in tc.elements().filter(|p| is::<P>(p)).flat_map(RawNode::elements).filter(|ppr| is::<ParagraphProperties>(ppr)) {
                            check_revisions(ppr)?;
                        }
                    }
                }
                if (k, j) != (0, 0) && !cell_is_empty(tc) {
                    return Err(Error::MergeNonEmpty);
                }
            }
            plan.push((row.item, inside.iter().map(|c| c.item).collect::<Vec<_>>()));
        }
        if let Some(next) = grid.rows.get(rows.end)
            && next.cells.iter().any(|c| c.start < grid_cols.end && c.start + c.span > grid_cols.start && c.vmerge == Some(VMerge::Continue))
        {
            return Err(Error::MergeOverlaps);
        }
        let width = grid.cols[grid_cols.clone()].iter().try_fold(0u64, |sum, col| sum.checked_add(grid_width(col)?));
        let row_ks: Vec<usize> = rows.clone().collect();
        // Merging removes cells before writing properties that can refuse.
        let mut staged = doc.clone();
        let mut tl = crate::structure::table_lens(&mut staged, kind, &path)?.ok_or(Error::NoSuchTable(t.index))?;
        for (n, (row_k, (_, items))) in row_ks.iter().zip(plan.iter()).enumerate() {
            let mut row = tl.nth_child_mut::<TableRow>(*row_k).expect("row");
            for &item in items[1..].iter().rev() {
                row.remove_at(item);
            }
            let first_k = row.node().children()[..items[0]].iter().filter(|x| x.as_element().is_some_and(is::<TableCell>)).count();
            let mut c = row.nth_child_mut::<TableCell>(first_k).expect("cell");
            let mut pr = c.get_or_insert::<TableCellProperties>()?;
            if grid_cols.len() > 1 {
                if let Some(wd) = width {
                    let mut tcw = pr.get_or_insert::<TableCellWidth>()?;
                    tcw.set_attr(w("w"), &wd.to_string())?;
                    tcw.set_attr(w("type"), "dxa")?;
                }
                pr.get_or_insert::<GridSpan>()?.set_attr(VAL, &grid_cols.len().to_string())?;
            }
            if rows.len() > 1 {
                let mut v = pr.get_or_insert::<VerticalMerge>()?;
                if n == 0 {
                    v.set_attr(VAL, "restart")?;
                } else {
                    v.remove_attr(VAL)?;
                }
            }
        }
        *self.pkg.xml_part_mut(&part)? = staged;
        self.table_changed(t.story, &path);
        Ok(())
    }
}


impl TrackedChanges<'_> {
    /// Inserts template rows with row and paragraph-mark insertion revisions.
    pub fn insert_rows(&mut self, t: TableRef, at: usize, count: usize, template: RowTemplate) -> Result<()> {
        self.doc.tracked_write_gate(Operation::Structure)?;
        let plan = self.doc.plan_insert_rows(t, at, count, template, true)?;
        self.edit(t.story, |xml, marks| plan.write(xml, count, Some(marks)))?;
        self.doc.table_changed(t.story, &plan.path);
        Ok(())
    }

    /// Marks rows and their cell content as deleted. They remain in the table's read view.
    pub fn delete_rows(&mut self, t: TableRef, range: Range<usize>) -> Result<()> {
        self.doc.tracked_write_gate(Operation::Structure)?;
        let (path, grid) = self.doc.locate_table(t, false)?;
        let n = grid.rows.len();
        if range.is_empty() || range.end > n {
            return Err(Error::InvalidValue { what: "row range", value: format!("{range:?} of {n}") });
        }
        let root = self.doc.story_root_node(t.story);
        check_path(root, &path)?;
        let table = node_at(root, &path);
        let row_node = |row: &RowModel| table.children()[row.item].as_element().expect("row");
        if !grid.rows.iter().enumerate().any(|(i, row)| {
            !range.contains(&i) && !(Row { node: row_node(row) }).is_deleted()
        }) {
            return Err(Error::TableWouldBeEmpty);
        }
        if merge_restarts_after_deletion(&grid, range.clone()).next().is_some() {
            return Err(Error::TrackedPropertyChange { element: "w:vMerge" });
        }
        let rows = &grid.rows[range];
        let removed: Vec<_> = rows.iter().map(row_node).collect();
        check_anchor_pairs(&removed)?;
        let index = &self.doc.stories[t.story.get()].index;
        let mut paragraphs = Vec::new();
        let mut row_paths = Vec::new();
        for (grid_row, row) in rows.iter().zip(removed) {
            let row_path = [path.as_slice(), &[grid_row.item]].concat();
            check_removable(row)?;
            let mut nodes = vec![(row_path, row)];
            while let Some((path, node)) = nodes.pop() {
                for (i, child) in node.indexed_elements() {
                    let child_path = [path.as_slice(), &[i]].concat();
                    match child.name().local() {
                        "p" if is::<P>(child) => {
                            check_deletable_paragraph(child)?;
                            paragraphs.push(child_path);
                        }
                        "tbl" | "tr" | "tc" if child.name().ns() == NS_W => {
                            nodes.push((child_path, child));
                        }
                        "tcPr" | "trPr" | "tblPrEx" | "tblPr" | "tblGrid" if child.name().ns() == NS_W => {}
                        _ => return Err(Error::UnsupportedContext { ancestor: "non-paragraph table cell content" }),
                    }
                }
                if is::<TableRow>(node) {
                    index.check_row_revision_range(&path)?;
                    row_paths.push(path);
                }
            }
        }
        self.edit(t.story, |xml, marks| {
            for path in &paragraphs {
                delete_paragraph_runs(xml, path, marks)?;
                mark_paragraph::<Deleted>(&mut xml.lens_mut_at::<P>(path)?, marks)?;
            }
            // Adding an outer trPr shifts the paths into its cells.
            for row_path in row_paths.iter().rev() {
                let mut row = xml.lens_mut_at::<TableRow>(row_path)?;
                marks.write(row.get_or_insert::<TableRowProperties>()?.insert_with_ns::<Deleted>(REVISION_NS)?)?;
            }
            Ok(())
        })?;
        self.doc.table_changed(t.story, &path);
        Ok(())
    }
}

// Follow the original chain through the deleted rows. A gap or a
// different grid span ends the chain.
fn merge_restarts_after_deletion(
    grid: &Grid,
    range: Range<usize>,
) -> impl Iterator<Item = (&RowModel, &CellModel)> {
    grid.rows.get(range.end).into_iter().flat_map(move |next| {
        let removed = &grid.rows[range.clone()];
        next.cells.iter().filter_map(move |cell| {
            if cell.vmerge != Some(VMerge::Continue) {
                return None;
            }
            let boundary = removed.iter().rev().map(|row| {
                row.cell_at(cell.start)
                    .filter(|previous| previous.start == cell.start && previous.span == cell.span)
                    .and_then(|previous| previous.vmerge)
            }).find(|&merge| merge != Some(VMerge::Continue));
            (boundary == Some(Some(VMerge::Restart))).then_some((next, cell))
        })
    })
}

/// A row retained in a table's read view, including rows marked as deleted.
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    node: &'a RawNode,
}

impl Row<'_> {
    /// Whether this row carries a deletion revision.
    pub fn is_deleted(&self) -> bool {
        self.node.elements().filter(|n| is::<TableRowProperties>(n))
            .flat_map(RawNode::elements).any(is::<Deleted>)
    }
}

impl Document {
    /// Looks up a direct row of a table by its stored index.
    pub fn table_row(&self, table: TableRef, row: usize) -> Option<Row<'_>> {
        let paths = self.table_paths(table.story);
        let path = paths.get(table.index)?;
        let node = node_at(self.story_root_node(table.story), path)
            .elements().filter(|n| is::<TableRow>(n)).nth(row)?;
        Some(Row { node })
    }
}

use crate::story::ParaRef;
use crate::structure::{Container, Place, container_at, next_slot_sibling, on_container};
use ooxml_schema::wml;
use std::fmt::NumBuffer;

/// Preferred width or indentation. Dxa counts twips and Pct counts fiftieths
/// of one percent (5000 is 100%).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TableWidth {
    #[default]
    Auto,
    /// `type="auto"` with a nonzero `w:w` (docx-js writes its default table width as 100).
    AutoSized(u32),
    Nil,
    Dxa(u32),
    Pct(u32),
}

impl TableWidth {
    fn write(self, mut node: LensMut<'_, impl ooxml_core::ElementSpec>) -> Result<()> {
        let (kind, value) = match self {
            Self::Auto => ("auto", 0),
            Self::AutoSized(n) => ("auto", n),
            Self::Nil => ("nil", 0),
            Self::Dxa(n) => ("dxa", n),
            Self::Pct(n) => ("pct", n),
        };
        node.set_attr(w("type"), kind)?;
        node.set_attr(w("w"), value.format_into(&mut NumBuffer::new()))?;
        Ok(())
    }
}

/// Column layout algorithm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TableLayout {
    #[default]
    Autofit,
    Fixed,
}

impl TableLayout {
    fn token(self) -> &'static str {
        match self {
            Self::Autofit => "autofit",
            Self::Fixed => "fixed",
        }
    }
}

/// Horizontal alignment of the table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TableAlignment {
    #[default]
    Left,
    Center,
    Right,
}

impl TableAlignment {
    fn token(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }
}

/// How to interpret the row height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum RowHeightRule {
    #[default]
    Auto,
    AtLeast,
    Exact,
}

impl RowHeightRule {
    fn token(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::AtLeast => "atLeast",
            Self::Exact => "exact",
        }
    }
}

/// Vertical alignment within a cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CellVAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

impl CellVAlign {
    fn token(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Center => "center",
            Self::Bottom => "bottom",
        }
    }
}

use crate::format::{Border, Shading, border_attrs, shading_attrs};

/// Outer and interior table borders, in schema order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableBorders {
    pub top: Option<Border>,
    pub left: Option<Border>,
    pub bottom: Option<Border>,
    pub right: Option<Border>,
    pub inside_h: Option<Border>,
    pub inside_v: Option<Border>,
}

/// Cell borders including both diagonals, in schema order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellBorders {
    pub top: Option<Border>,
    pub left: Option<Border>,
    pub bottom: Option<Border>,
    pub right: Option<Border>,
    pub inside_h: Option<Border>,
    pub inside_v: Option<Border>,
    pub tl2br: Option<Border>,
    pub tr2bl: Option<Border>,
}

/// Default or per-cell margins on physical sides, in schema order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellMargins {
    pub top: Option<TableWidth>,
    pub left: Option<TableWidth>,
    pub bottom: Option<TableWidth>,
    pub right: Option<TableWidth>,
}

fn write_attrs(mut node: LensMut<'_, impl ooxml_core::ElementSpec>, attrs: Vec<(QName, String)>) -> Result<()> {
    for (name, value) in attrs {
        node.set_attr(name, &value)?;
    }
    Ok(())
}

impl TableBorders {
    fn write<E: ooxml_core::ElementSpec>(self, node: &mut LensMut<'_, E>) -> Result<()>
    where
        wml::TopBorder: ooxml_core::ChildOf<E>,
        wml::LeftBorder: ooxml_core::ChildOf<E>,
        wml::BottomBorder: ooxml_core::ChildOf<E>,
        wml::RightBorder: ooxml_core::ChildOf<E>,
        wml::InsideHorizontalBorder: ooxml_core::ChildOf<E>,
        wml::InsideVerticalBorder: ooxml_core::ChildOf<E>,
    {
        if let Some(value) = self.top {
            write_attrs(node.insert::<wml::TopBorder>()?, border_attrs(value))?;
        }
        if let Some(value) = self.left {
            write_attrs(node.insert::<wml::LeftBorder>()?, border_attrs(value))?;
        }
        if let Some(value) = self.bottom {
            write_attrs(node.insert::<wml::BottomBorder>()?, border_attrs(value))?;
        }
        if let Some(value) = self.right {
            write_attrs(node.insert::<wml::RightBorder>()?, border_attrs(value))?;
        }
        if let Some(value) = self.inside_h {
            write_attrs(node.insert::<wml::InsideHorizontalBorder>()?, border_attrs(value))?;
        }
        if let Some(value) = self.inside_v {
            write_attrs(node.insert::<wml::InsideVerticalBorder>()?, border_attrs(value))?;
        }
        Ok(())
    }
}

impl CellMargins {
    fn write<E: ooxml_core::ElementSpec>(self, node: &mut LensMut<'_, E>) -> Result<()>
    where
        wml::TopMargin: ooxml_core::ChildOf<E>,
        wml::LeftMargin: ooxml_core::ChildOf<E>,
        wml::BottomMargin: ooxml_core::ChildOf<E>,
        wml::RightMargin: ooxml_core::ChildOf<E>,
    {
        if let Some(value) = self.top {
            value.write(node.insert::<wml::TopMargin>()?)?;
        }
        if let Some(value) = self.left {
            value.write(node.insert::<wml::LeftMargin>()?)?;
        }
        if let Some(value) = self.bottom {
            value.write(node.insert::<wml::BottomMargin>()?)?;
        }
        if let Some(value) = self.right {
            value.write(node.insert::<wml::RightMargin>()?)?;
        }
        Ok(())
    }
}

impl CellBorders {
    fn write(self, mut node: LensMut<'_, wml::TableCellBorders>) -> Result<()> {
        let common = TableBorders {
            top: self.top, left: self.left, bottom: self.bottom, right: self.right,
            inside_h: self.inside_h, inside_v: self.inside_v,
        };
        common.write(&mut node)?;
        if let Some(b) = self.tl2br {
            write_attrs(node.insert::<wml::TopLeftToBottomRightCellBorder>()?, border_attrs(b))?;
        }
        if let Some(b) = self.tr2bl {
            write_attrs(node.insert::<wml::TopRightToBottomLeftCellBorder>()?, border_attrs(b))?;
        }
        Ok(())
    }
}

/// A rectangular grid. Supply at least one column (in twips) and one row.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct TableSpec {
    pub width: Option<TableWidth>,
    pub column_widths: Vec<u32>,
    pub layout: Option<TableLayout>,
    pub alignment: Option<TableAlignment>,
    pub indent: Option<TableWidth>,
    pub borders: Option<TableBorders>,
    pub shading: Option<Shading>,
    pub cell_margins: Option<CellMargins>,
    pub rows: Vec<RowSpec>,
}

/// One row of physical cells, with optional height in twips.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct RowSpec {
    pub height: Option<(u32, RowHeightRule)>,
    pub header: bool,
    pub cant_split: bool,
    pub cells: Vec<CellSpec>,
}

/// A cell spans one grid column by default. Vertical continuations
/// must cover the same columns as the merged cell immediately above.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CellSpec {
    pub width: Option<TableWidth>,
    pub span: u32,
    pub v_merge: Option<CellMerge>,
    pub borders: Option<CellBorders>,
    pub shading: Option<Shading>,
    pub margins: Option<CellMargins>,
    pub v_align: Option<CellVAlign>,
}

impl CellSpec {
    fn has_sides(&self) -> bool {
        self.borders.is_some_and(|b| b != CellBorders::default())
            || self.margins.is_some_and(|m| m != CellMargins::default())
    }

    fn has_properties(&self) -> bool {
        self.has_sides() || self.shading.is_some()
            || self.width.is_some() || self.span > 1 || self.v_merge.is_some() || self.v_align.is_some()
    }
}

impl Default for CellSpec {
    fn default() -> Self {
        Self { width: None, span: 1, v_merge: None, borders: None, shading: None, margins: None, v_align: None }
    }
}

/// The table and each physical cell's empty paragraph at insertion time.
/// Adding paragraphs in the same story shifts indices. Fill cells from
/// last to first or look them up again with [`crate::Paragraph::cell_ref`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct InsertedTable {
    pub table: TableRef,
    pub cells: Vec<Vec<ParaRef>>,
}

impl Default for InsertedTable {
    fn default() -> Self {
        Self { table: TableRef::new(StoryIndex::MAIN, 0), cells: Vec::new() }
    }
}

/// Writes the content of cell (row, cell) into its lens.
pub(crate) type CellContent<'a> = dyn FnMut(usize, usize, &mut LensMut<'_, TableCell>) -> Result<()> + 'a;

impl TableSpec {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.rows.is_empty() || self.column_widths.is_empty() {
            return Err(Error::InvalidValue { what: "table rows or columns", value: "0".into() });
        }
        let mut above = std::collections::BTreeMap::new();
        for row in &self.rows {
            if row.cells.is_empty() {
                return Err(Error::InvalidValue { what: "row cells", value: "0".into() });
            }
            let mut current = std::collections::BTreeMap::new();
            let mut col = 0usize;
            for cell in &row.cells {
                if cell.span == 0 {
                    return Err(Error::InvalidValue { what: "gridSpan", value: "0".into() });
                }
                if cell.v_merge == Some(CellMerge::Continue) && above.get(&col) != Some(&cell.span) {
                    return Err(Error::InconsistentGrid);
                }
                if cell.v_merge.is_some() {
                    current.insert(col, cell.span);
                }
                col = col.checked_add(cell.span as usize).ok_or(Error::InconsistentGrid)?;
            }
            // A row may be shorter than the grid (ADR-0038: upstream writes ragged rows as given).
            if col > self.column_widths.len() {
                return Err(Error::InconsistentGrid);
            }
            above = current;
        }
        Ok(())
    }

    fn write(&self, tbl: LensMut<'_, wml::Table>) -> Result<()> {
        self.write_with(tbl, &mut |_, _, tc| tc.insert::<P>().map(drop).map_err(Error::from))
    }

    /// [`Self::write`] with the content of each cell (row, cell index) left to `cell`, which gets the
    /// cell after its properties.
    pub(crate) fn write_with(&self, mut tbl: LensMut<'_, wml::Table>, cell_content: &mut CellContent<'_>) -> Result<()> {
        let mut pr = tbl.insert::<wml::TableProperties>()?;
        if let Some(width) = self.width {
            width.write(pr.insert::<wml::TableWidth>()?)?;
        }
        if let Some(jc) = self.alignment {
            pr.insert::<wml::TableJustification>()?.set_attr(VAL, jc.token())?;
        }
        if let Some(indent) = self.indent {
            indent.write(pr.insert::<wml::TableIndentation>()?)?;
        }
        if let Some(b) = self.borders.filter(|b| *b != TableBorders::default()) {
            b.write(&mut pr.insert::<wml::TableBorders>()?)?;
        }
        if let Some(shd) = self.shading {
            write_attrs(pr.insert::<wml::Shading>()?, shading_attrs(shd))?;
        }
        if let Some(layout) = self.layout {
            pr.insert::<wml::TableLayout>()?.set_attr(w("type"), layout.token())?;
        }
        if let Some(m) = self.cell_margins.filter(|m| *m != CellMargins::default()) {
            m.write(&mut pr.insert::<wml::TableCellMarginDefault>()?)?;
        }
        let mut buf = NumBuffer::new();
        let mut grid = tbl.insert::<TableGrid>()?;
        for width in &self.column_widths {
            grid.insert::<GridColumn>()?.set_attr(w("w"), width.format_into(&mut buf))?;
        }
        for (r, row) in self.rows.iter().enumerate() {
            let mut tr = tbl.insert::<TableRow>()?;
            if row.cant_split || row.header || row.height.is_some() {
                let mut pr = tr.insert::<TableRowProperties>()?;
                if row.cant_split {
                    pr.insert::<wml::CantSplit>()?;
                }
                if let Some((height, rule)) = row.height {
                    let mut h = pr.insert::<wml::TableRowHeight>()?;
                    h.set_attr(VAL, height.format_into(&mut buf))?;
                    h.set_attr(w("hRule"), rule.token())?;
                }
                if row.header {
                    pr.insert::<wml::TableHeader>()?;
                }
            }
            for (c, cell) in row.cells.iter().enumerate() {
                let mut tc = tr.insert::<TableCell>()?;
                if cell.has_properties() {
                    let mut pr = tc.insert::<TableCellProperties>()?;
                    if let Some(width) = cell.width {
                        width.write(pr.insert::<TableCellWidth>()?)?;
                    }
                    if cell.span > 1 {
                        pr.insert::<GridSpan>()?.set_attr(VAL, cell.span.format_into(&mut buf))?;
                    }
                    if let Some(merge) = cell.v_merge {
                        let mut m = pr.insert::<VerticalMerge>()?;
                        if merge == CellMerge::Restart {
                            m.set_attr(VAL, "restart")?;
                        }
                    }
                    if let Some(b) = cell.borders.filter(|b| *b != CellBorders::default()) {
                        b.write(pr.insert::<wml::TableCellBorders>()?)?;
                    }
                    if let Some(shd) = cell.shading {
                        write_attrs(pr.insert::<wml::Shading>()?, shading_attrs(shd))?;
                    }
                    if let Some(m) = cell.margins.filter(|m| *m != CellMargins::default()) {
                        m.write(&mut pr.insert::<wml::TableCellMargin>()?)?;
                    }
                    if let Some(align) = cell.v_align {
                        pr.insert::<wml::TableCellVerticalAlignment>()?.set_attr(VAL, align.token())?;
                    }
                }
                cell_content(r, c, &mut tc)?;
            }
        }
        Ok(())
    }
}

impl Document {
    /// The depth check of a table whose container is `depth` elements deep.
    pub(crate) fn check_table_depth(&self, spec: &TableSpec, depth: usize) -> Result<()> {
        // The deepest possible element is tbl/tr/tc/tcPr/{tcBorders,tcMar}/<side>.
        let extra = spec.rows.iter().flat_map(|r| &r.cells)
            .map(|c| usize::from(c.has_properties()) + usize::from(c.has_sides()))
            .max().unwrap_or(0);
        let limit = self.pkg.parse_options().max_depth;
        if depth + 5 + extra > limit {
            return Err(Error::Core(ooxml_core::Error::TooDeep { limit, position: 0 }));
        }
        Ok(())
    }

    /// Inserts a table beside a paragraph under the structure gate.
    /// Outside `w:body`, a table inserted as the last block is followed by an empty paragraph.
    /// Refuses unsupported neighbours, placement after the final section
    /// break, empty dimensions, zero spans and inconsistent grids or merges.
    pub fn insert_table(&mut self, place: Place, spec: &TableSpec) -> Result<InsertedTable> {
        self.table_gate()?;
        let (anchor, after) = match place {
            Place::Before(p) => (p, false),
            Place::After(p) => (p, true),
        };
        let story = anchor.story;
        let (mut path, item) = self.para_location(anchor)?;
        self.check_structure_neighbour(anchor)?;
        let data = &self.stories[story.0];
        if after && story == StoryIndex::MAIN && anchor.index + 1 == data.index.paragraphs.len()
            && crate::document::ends_with_section_break(self.story_root_node(story), &data.index)
        {
            return Err(Error::SectionBreakAtEnd);
        }
        spec.validate()?;
        let root = self.story_root_node(story);
        let container = node_at(root, &path);
        let pos = if after { next_slot_sibling(container, item) } else { item };
        let trailing_p = !container.is(w("body"))
            && !container.indexed_elements().any(|(i, e)| {
                i >= pos && e.name().ns() == NS_W
                    && matches!(e.name().local(), "p" | "tbl" | "sdt" | "customXml" | "altChunk")
            });
        // All descendants use the same namespace. The deepest possible
        // element is tbl/tr/tc/tcPr/{tcBorders,tcMar}/<side>.
        if !crate::format::wml_prefix_in_scope(root, &path) {
            return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
        }
        self.check_table_depth(spec, path.len())?;
        let xml = self.pkg.xml_part_mut(&data.id.part)?;
        let c = container_at(xml, data.id.kind, &path)?.ok_or(Error::NoSuchParagraph(anchor.index))?;
        on_container!(c, mut parent => {
            parent.check_insert_at::<wml::Table>(pos)?;
            if trailing_p {
                parent.check_insert_at::<P>(pos)?;
            }
            spec.write(parent.insert_at::<wml::Table>(pos)?)?;
            if trailing_p {
                parent.insert_at::<P>(pos + 1)?;
            }
        });
        path.push(pos);
        let index = self.table_paths(story).iter().position(|p| *p == path).expect("inserted table");
        let mut next = anchor.index + usize::from(after);
        self.reindex_table_edit(story, Some(next));
        let cells = spec.rows.iter().map(|row| {
            row.cells.iter().map(|_| {
                let p = ParaRef::new(story, next);
                next += 1;
                p
            }).collect()
        }).collect();
        Ok(InsertedTable { table: TableRef::new(story, index), cells })
    }
}
