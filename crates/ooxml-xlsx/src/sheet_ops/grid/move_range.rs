//! `Worksheet::move_range` (ADR-0041 § 1, § 2, § 5): move a block of cells, and let every
//! reference to the moved cells follow them, as Excel's cut and paste does.
//!
//! One plan, as ADR-0018 § 2.1: every refusal comes before any change (`Err ⇒ byte-identical`),
//! the edits are staged in clones (`Change`), then one `commit`.

use std::collections::{BTreeMap, HashMap, HashSet};

use ooxml_core::{ElementSpec, QName, XmlDocument};
use ooxml_schema::sml;

use super::move_ref::{Blk, Class, MoveSpec, Moved, Rewriter};
use super::{
    Band, Change, FormulaContext, FormulaEdit, FormulaEdits, StructuralEditReport, apply_formulas, attr, features,
    formula_paths, locate_formula, names_lens, position_dependent, record, same_name, tag, translate_from, xml_cell,
    xml_row,
};
use crate::census::{FKind, SheetKind};
use crate::comments::{self, NoteFate};
use crate::defined_names::raw_defined_names;
use crate::edit::strip_cells;
use crate::formula::lexer::Prefix;
use crate::formula::precedents::Rect;
use crate::formula::structural::{Axis, Shift};
use crate::{CellIndex, CellRange, Error, MoveReason, Result, RewrittenLocation, Workbook, Worksheet};

use super::super::NthAt;

/// What a move did (ADR-0041 § 1.5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoveReport {
    /// `(from, to)` of every cell that moved.
    pub moved: Vec<(CellIndex, CellIndex)>,
    /// The places outside the block whose references were rewritten.
    pub rewritten: Vec<RewrittenLocation>,
}

impl<'wb> Worksheet<'wb> {
    /// Moves the cells of `range` by `rows` and `cols` (ADR-0041). The destination block becomes
    /// the source block cell by cell; references to the moved cells, anywhere, follow them. With
    /// `translate`, a moved formula's other references are also shifted by the offset (openpyxl's
    /// `Translator`). `rows == cols == 0` changes nothing.
    pub fn move_range(&mut self, range: CellRange, rows: i32, cols: i32, translate: bool) -> Result<MoveReport> {
        self.wb.edit_move(self.sheet, range, rows, cols, translate)
    }
}

fn refuse(reason: MoveReason) -> Error {
    Error::MoveRefused { reason }
}

/// What the walk of the moved sheet's `sheetData` found in `S ∪ D`.
#[derive(Default)]
struct SheetScan {
    /// `(row item, cell item)` of every formula cell of `S`.
    moving_formulas: Vec<(usize, usize)>,
    /// Whether `S ∪ D` holds a formula cell.
    formulas: bool,
    /// `t="s"` cells of `D \ S`, which the move overwrites.
    overwritten_strings: i64,
    /// Every cell of `S ∪ D`: the positions § 1.5 counts as written, which `dimension` covers too.
    present: Vec<CellIndex>,
}

fn scan_sheet(doc: &XmlDocument, part: &str, spec: &MoveSpec) -> Result<SheetScan> {
    let mut scan = SheetScan::default();
    let root = doc.root();
    for place in root.elements() {
        let local = place.name().local();
        if place.is(QName::new(crate::SML_NS, "sheetData")) {
            continue;
        }
        if place.name().ns() == crate::SML_NS && matches!(local, "scenarios" | "dataConsolidate" | "webPublishItems")
            || local == "AlternateContent"
        {
            return Err(Error::StructureBlocked { part: part.into(), place: local.into() });
        }
    }
    let Some((_, data)) = root.indexed_elements().find(|(_, n)| n.is(tag("sheetData"))) else {
        return Ok(scan);
    };
    if data.elements().any(super::is_alternate_content) {
        return Err(Error::StructureBlocked { part: part.into(), place: "alternate sheetData content".into() });
    }
    for (ri, row) in data.indexed_elements().filter(|(_, n)| n.is(tag("row"))) {
        if row.elements().any(super::is_alternate_content) {
            return Err(Error::StructureBlocked { part: part.into(), place: "alternate row content".into() });
        }
        let number = xml_row(row, part)?;
        if !(spec.s.r1..=spec.s.r2).contains(&number) && !(spec.d.r1..=spec.d.r2).contains(&number) {
            continue;
        }
        for (ci, cell) in row.indexed_elements().filter(|(_, n)| n.is(tag("c"))) {
            let at = xml_cell(cell, part)?;
            if at.row != number {
                return Err(Error::Malformed(format!("cell {at} disagrees with row {}", number + 1)));
            }
            let in_s = spec.s.has(at);
            let in_d = spec.d.has(at);
            if !in_s && !in_d {
                continue;
            }
            scan.present.push(at);
            if cell.attr(attr("vm")).is_some() {
                return Err(refuse(MoveReason::RichValue(at.to_string())));
            }
            if cell.attr(attr("cm")).is_some() {
                return Err(refuse(MoveReason::Array(format!("{at} (cell metadata)"))));
            }
            if cell.elements().any(|n| n.is(tag("f"))) {
                scan.formulas = true;
                if in_s {
                    scan.moving_formulas.push((ri, ci));
                }
            }
            if in_d && !in_s && cell.attr(attr("t")).is_some_and(|t| t.trim() == "s") {
                scan.overwritten_strings += 1;
            }
        }
    }
    Ok(scan)
}

/// The hyperlinks of the moved sheet: `(item, new ref)` for those that move, the items that go.
struct LinkPlan {
    moves: Vec<(usize, CellIndex)>,
    deletions: Vec<usize>,
    total: usize,
}

fn plan_links(doc: &XmlDocument, spec: &MoveSpec) -> Result<LinkPlan> {
    let mut plan = LinkPlan { moves: Vec::new(), deletions: Vec::new(), total: 0 };
    let Some(group) = doc.root().elements().find(|n| n.is(sml::Hyperlinks::QNAME)) else {
        return Ok(plan);
    };
    for (index, link) in group.indexed_elements().filter(|(_, n)| n.is(sml::Hyperlink::QNAME)) {
        plan.total += 1;
        let Some(range) = link.attr(attr("ref")).and_then(|r| CellRange::parse(r).ok()) else { continue };
        if range.first != range.last {
            if spec.meets(Blk::of(range)) {
                return Err(refuse(MoveReason::MultiCellHyperlink(range.to_string())));
            }
        } else if spec.s.has(range.first) {
            let to = CellIndex {
                row: (i64::from(range.first.row) + spec.dr) as u32,
                col: (i64::from(range.first.col) + spec.dc) as u32,
            };
            plan.moves.push((index, to));
        } else if spec.d.has(range.first) {
            plan.deletions.push(index);
        }
    }
    Ok(plan)
}

/// The attribute `name` of a start tag, replaced by `value` (text surgery on a tag, not on a tree).
fn replace_attribute(tag_text: &str, name: &str, value: &str) -> Option<String> {
    let b = tag_text.as_bytes();
    let mut i = tag_text.find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')?;
    loop {
        while b.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        if matches!(b.get(i), None | Some(b'>' | b'/')) {
            return None;
        }
        let name_start = i;
        while b.get(i).is_some_and(|c| !c.is_ascii_whitespace() && *c != b'=') {
            i += 1;
        }
        let found = &tag_text[name_start..i];
        while b.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        if b.get(i) != Some(&b'=') {
            return None;
        }
        i += 1;
        while b.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let quote = *b.get(i).filter(|q| matches!(q, b'"' | b'\''))?;
        let value_start = i + 1;
        let value_end = value_start + tag_text[value_start..].find(quote as char)?;
        if found == name {
            return Some(format!("{}{}{}", &tag_text[..value_start], value, &tag_text[value_end..]));
        }
        i = value_end + 1;
    }
}

/// The part's new text and the `(from, to)` of each moved cell.
type MovedSheetData = (String, Vec<(CellIndex, CellIndex)>);

/// The moved sheet's `sheetData` after the move, as text, with the `(from, to)` of each cell:
/// every other byte of the part is kept. `None` when there is nothing to move.
fn move_cells(doc: &XmlDocument, spec: &MoveSpec, part: &str) -> Result<Option<MovedSheetData>> {
    let src = doc.source();
    let Some(data) = doc.root().elements().find(|n| n.is(tag("sheetData"))) else {
        return Ok(None);
    };
    let span = data.span().expect("parsed sheetData");
    let Some((data_close, _)) = span.close else {
        return Ok(None);
    };
    let malformed = || Error::Malformed(format!("{part}: sheetData cannot be edited as text"));
    // the cells that arrive, by target row
    let mut arrivals: BTreeMap<u32, Vec<(u32, String)>> = BTreeMap::new();
    let mut moved = Vec::new();
    let mut existing = HashSet::new();
    for row in data.elements().filter(|n| n.is(tag("row"))) {
        let number = xml_row(row, part)?;
        existing.insert(number);
        if !(spec.s.r1..=spec.s.r2).contains(&number) {
            continue;
        }
        for cell in row.elements().filter(|n| n.is(tag("c"))) {
            let at = xml_cell(cell, part)?;
            if !spec.s.has(at) {
                continue;
            }
            let to = CellIndex { row: (i64::from(at.row) + spec.dr) as u32, col: (i64::from(at.col) + spec.dc) as u32 };
            let cs = cell.span().ok_or_else(malformed)?;
            let start_tag = &src[cs.start..cs.open_end];
            let retargeted = replace_attribute(start_tag, "r", &to.to_string()).ok_or_else(malformed)?;
            let text = format!("{retargeted}{}", &src[cs.open_end..cs.end()]);
            arrivals.entry(to.row).or_default().push((to.col, text));
            moved.push((at, to));
        }
    }
    for cells in arrivals.values_mut() {
        cells.sort_by_key(|(col, _)| *col);
    }
    let prefix = data.name().prefix().map(|p| format!("{p}:")).unwrap_or_default();
    let mut new_rows: Vec<(u32, String)> = arrivals
        .iter()
        .filter(|(row, _)| !existing.contains(row))
        .map(|(row, cells)| {
            let body: String = cells.iter().map(|(_, text)| text.as_str()).collect();
            (*row, format!("<{prefix}row r=\"{}\">{body}</{prefix}row>", row + 1))
        })
        .collect();
    new_rows.reverse();
    let mut out = String::with_capacity(src.len());
    let mut pos = span.open_end;
    for row in data.elements().filter(|n| n.is(tag("row"))) {
        let number = xml_row(row, part)?;
        let rs = row.span().ok_or_else(malformed)?;
        out.push_str(&src[pos..rs.start]);
        while new_rows.last().is_some_and(|(r, _)| *r < number) {
            out.push_str(&new_rows.pop().expect("checked").1);
        }
        pos = rs.end();
        let touched = (spec.s.r1..=spec.s.r2).contains(&number)
            || (spec.d.r1..=spec.d.r2).contains(&number)
            || arrivals.contains_key(&number);
        if !touched {
            out.push_str(&src[rs.start..rs.end()]);
            continue;
        }
        let mut arriving = arrivals.remove(&number).unwrap_or_default().into_iter().peekable();
        let mut content = String::new();
        let mut cursor = rs.open_end;
        let mut kept = 0;
        let mut other_children = false;
        for child in row.elements() {
            let cs = child.span().ok_or_else(malformed)?;
            content.push_str(&src[cursor..cs.start]);
            cursor = cs.end();
            if !child.is(tag("c")) {
                // CT_Row is `c*, extLst?`: every arriving cell goes before the first other child
                for (_, text) in arriving.by_ref() {
                    content.push_str(&text);
                    kept += 1;
                }
                other_children = true;
                content.push_str(&src[cs.start..cs.end()]);
                continue;
            }
            let at = xml_cell(child, part)?;
            while arriving.peek().is_some_and(|(col, _)| *col < at.col) {
                content.push_str(&arriving.next().expect("peeked").1);
                kept += 1;
            }
            if !spec.s.has(at) && !spec.d.has(at) {
                content.push_str(&src[cs.start..cs.end()]);
                kept += 1;
            }
        }
        for (_, text) in arriving {
            content.push_str(&text);
            kept += 1;
        }
        let own_attributes = row.attrs().iter().any(|a| {
            let n = a.name();
            !(n.ns().is_empty() && matches!(n.local(), "r" | "spans")) && n.ns() != "http://www.w3.org/2000/xmlns/"
        });
        if kept == 0 && !other_children && !own_attributes {
            // a row left with no cells and nothing of its own goes
            continue;
        }
        match rs.close {
            Some((close, _)) => {
                content.push_str(&src[cursor..close]);
                out.push_str(&src[rs.start..rs.open_end]);
                out.push_str(&content);
                out.push_str(&src[close..rs.end()]);
            }
            None => {
                let open = src[rs.start..rs.open_end].trim_end_matches("/>").trim_end();
                let name = &open[1..open.find(|c: char| c.is_ascii_whitespace()).unwrap_or(open.len())];
                out.push_str(&format!("{open}>{content}</{name}>"));
            }
        }
    }
    out.push_str(&src[pos..data_close]);
    while let Some((_, text)) = new_rows.pop() {
        out.push_str(&text);
    }
    let mut full = String::with_capacity(src.len() + out.len());
    full.push_str(&src[..span.open_end]);
    // `out` starts after the open tag and ends before the close tag
    full.push_str(&out);
    full.push_str(&src[data_close..]);
    Ok(Some((full, moved)))
}

impl Workbook {
    pub(super) fn edit_move(
        &mut self,
        sheet: usize,
        range: CellRange,
        rows: i32,
        cols: i32,
        translate: bool,
    ) -> Result<MoveReport> {
        MoveSpec::check_range(range)?;
        self.structural_calc = None;
        if rows == 0 && cols == 0 {
            return Ok(MoveReport::default());
        }
        let spec = MoveSpec::new(range, rows, cols)?;
        self.structural_guard()?;
        if self.pkg.part_names().any(|p| self.pkg.content_type(p).is_some_and(|ct| ct.starts_with(super::super::CT_ACTIVEX))) {
            return Err(Error::BinaryReferencesPossible);
        }
        let part = self.sheets[sheet].part.clone().expect("worksheet part");
        let worksheets: Vec<_> = self
            .sheets
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| (entry.kind == SheetKind::Worksheet).then_some((i, entry.part.clone()?)))
            .collect();
        for (index, name) in &worksheets {
            self.pkg.xml_part(name)?;
            self.ensure_index(*index)?;
        }
        // rows out of order are refused as a cell write refuses them (the Journal reads the block through the index)
        self.indexes[&sheet].target_rows(&part)?;
        self.load_context(sheet)?;

        // ---- refusals of § 1.4 that need only the sheet and its context ----
        let context = self.contexts[&sheet].clone();
        for merge in &context.merges {
            if spec.meets(Blk::of(*merge)) {
                return Err(refuse(MoveReason::Merge(merge.to_string())));
            }
        }
        for table in &context.tables {
            if spec.meets(Blk::of(table.range)) {
                return Err(refuse(MoveReason::Table(format!("{} {}", table.name, table.range))));
            }
        }
        if let Some(query) = &context.query_table {
            return Err(refuse(MoveReason::Table(format!("query table {query}"))));
        }
        for pivot in &context.pivots {
            let location = self
                .pkg
                .xml_part(pivot)?
                .root()
                .elements()
                .find(|n| n.is(tag("location")))
                .and_then(|n| n.attr(attr("ref")).map(str::to_owned));
            match location.as_deref().map(CellRange::parse) {
                Some(Ok(area)) if !spec.meets(Blk::of(area)) => {}
                _ => return Err(refuse(MoveReason::Pivot(format!("{pivot} {}", location.unwrap_or_default())))),
            }
        }
        for (_, c) in self.census.alive().filter(|(_, c)| c.sheet == sheet) {
            let block = match c.kind {
                FKind::Array | FKind::DataTable => c.range.map_or(Blk::of(single(c.at)), Blk::of),
                _ if c.dynamic => c.range.map_or(Blk::of(single(c.at)), Blk::of),
                _ => continue,
            };
            if spec.meets(block) {
                return Err(refuse(MoveReason::Array(format!("{} formula", c.at))));
            }
        }
        if let Some(&(_, at)) = self.census.vm_cells.iter().find(|(s, at)| *s == sheet && spec.meets(Blk::of(single(*at)))) {
            return Err(refuse(MoveReason::RichValue(at.to_string())));
        }
        let doc = self.pkg.xml_part(&part)?;
        let scan = scan_sheet(doc, &part, &spec)?;
        let links = plan_links(doc, &spec)?;
        if !links.deletions.is_empty() {
            crate::hyperlink::check_hyperlink_edit(doc, links.deletions.len() == links.total)?;
        }
        if let Some(&at) = comments::thread_cells(&self.pkg, &part)?.iter().find(|at| spec.meets(Blk::of(single(**at)))) {
            return Err(refuse(MoveReason::ThreadedComment(at.to_string())));
        }
        let note_move = comments::plan_note_move(&mut self.pkg, &part, |at| {
            if spec.s.has(at) {
                NoteFate::MoveTo(CellIndex { row: (i64::from(at.row) + spec.dr) as u32, col: (i64::from(at.col) + spec.dc) as u32 })
            } else if spec.d.has(at) {
                NoteFate::Remove
            } else {
                NoteFate::Stay
            }
        })?;

        // ---- the places that follow (§ 2) ----
        let sheet_names: Vec<_> = self.sheets.iter().map(|entry| entry.name.clone()).collect();
        let ctx = FormulaContext {
            sheets: &sheet_names,
            edited: sheet,
            // unused under a move
            band: Band::new(Axis::Row, Shift::Insert { at: 0, count: 1 }).expect("a band"),
            mv: Some(&spec),
        };
        let mut change = Change::default();
        let mut report = StructuralEditReport::default();
        let book = self.workbook_part.clone();
        let moved_name = &sheet_names[sheet];
        let applies_sheet = |prefix: &Prefix| matches!(prefix, Prefix::Sheet(name) if same_name(name, moved_name));
        let mut updated_names = Vec::new();
        for (i, raw) in raw_defined_names(self.pkg.xml_part(&book)?) {
            if raw.name == "_xlnm._FilterDatabase" {
                continue;
            }
            let location = format!("defined name {}", raw.name);
            let rewriter = Rewriter { spec: &spec, applies: &applies_sheet, intersection: false, chart: false, name: true, moved: None };
            if let Some(new) = rewriter.rewrite(&raw.text).map_err(|e| e.at(32, &book, &location))? {
                record(&mut report, &book, location, &raw.text, &new);
                updated_names.push((i, new));
            }
        }
        for (i, new) in updated_names {
            let mut names = names_lens(change.doc(&mut self.pkg, &book)?)?.expect("defined names");
            names.nth_child_mut_at::<sml::DefinedName>(i).expect("defined name").set_text(&new)?;
        }
        let (mut formulas, mut seeds) = plan_cell_formulas(self, &spec, sheet, &sheet_names, translate, &mut report)?;
        let mut patches = Vec::new();
        for (index, name) in &worksheets {
            let doc = self.pkg.xml_part(name)?;
            let formula = formula_paths(doc, *index, &mut formulas);
            let planned = features::plan(doc, name, *index, &ctx, &self.env, &mut report)?;
            if !formula.is_empty() || !planned.is_empty() {
                patches.push((name.clone(), formula, planned));
            }
        }
        if !formulas.is_empty() {
            return Err(Error::Malformed("move formula has no editable cell".into()));
        }
        features::objects(self, &part, &ctx, &mut change, &mut report)?;
        features::completeness(self, &ctx, &part)?;
        for patch in &note_move.patches {
            if change.docs.contains_key(&patch.part) || change.bytes.contains_key(&patch.part) {
                return Err(Error::StructureBlocked { part: patch.part.clone(), place: "note part also rewritten".into() });
            }
        }

        // ---- calc (§ 1.5): the dependents of what changed lose their cached values ----
        let in_union: Vec<usize> = self
            .census
            .alive()
            .filter(|(_, c)| c.sheet == sheet && spec.meets(Blk::of(single(c.at))))
            .map(|(fid, _)| fid)
            .collect();
        seeds.extend(in_union);
        seeds.sort_unstable();
        seeds.dedup();
        let rect = |b: Blk| Rect { sheet, r1: b.r1, c1: b.c1, r2: b.r2, c2: b.c2 };
        let inv = self.invalidate(&mut change, &seeds, vec![rect(spec.s), rect(spec.d)], &[])?;

        // ---- stage: formula text and features first (paths of the unmoved tree), then the move ----
        for (name, formula, planned) in &patches {
            let doc = change.doc(&mut self.pkg, name)?;
            apply_formulas(doc, formula)?;
            planned.rewrite(doc)?;
        }
        {
            let doc = change.doc(&mut self.pkg, &part)?;
            // a moved formula keeps no cached value (ADR-0003: what a formula write strips)
            strip_cells(doc, &scan.moving_formulas, false)?;
            if !links.moves.is_empty() || !links.deletions.is_empty() {
                let mut worksheet = doc.lens_mut::<sml::Worksheet>()?;
                let mut group = worksheet.child_mut::<sml::Hyperlinks>().expect("planned hyperlinks");
                for (index, to) in &links.moves {
                    let mut link = group.nth_child_mut_at::<sml::Hyperlink>(*index).expect("planned hyperlink");
                    link.preserve_attribute_spelling();
                    link.set_attr(attr("ref"), &to.to_string())?;
                }
                drop(group);
                drop(worksheet);
                if !links.deletions.is_empty() {
                    crate::hyperlink::apply_hyperlink_deletions(doc, &links.deletions, links.total)?;
                }
            }
        }
        let mut report_moved = Vec::new();
        {
            let current = change.doc(&mut self.pkg, &part)?;
            let staged = XmlDocument::parse_with(current.serialize().as_bytes(), &self.pkg.parse_options())?;
            if let Some((text, moved)) = move_cells(&staged, &spec, &part)? {
                let mut next = XmlDocument::parse_with(text.as_bytes(), &self.pkg.parse_options())?;
                // `dimension` follows the rule of a cell write: it grows, it does not shrink
                // (a cleared position and a moved-from one are written cells too, as the Journal's changed set holds them)
                let corner = |pick: fn(u32, u32) -> u32| {
                    moved.iter().map(|(_, to)| *to).chain(scan.present.iter().copied()).reduce(|a, b| CellIndex { row: pick(a.row, b.row), col: pick(a.col, b.col) })
                };
                let dimension = next
                    .root()
                    .elements()
                    .find(|n| n.is(tag("dimension")))
                    .and_then(|n| n.attr(attr("ref")))
                    .and_then(|r| CellRange::parse(r).ok());
                if let (Some(low), Some(high), Some(old)) = (corner(u32::min), corner(u32::max), dimension) {
                    let grown = old.union(low).union(high);
                    if grown != old {
                        let mut worksheet = sml::WorksheetViewMut(next.lens_mut::<sml::Worksheet>()?);
                        worksheet.sheet_dimension_mut().expect("planned with a dimension").set_reference(&grown.to_string())?;
                    }
                }
                change.docs.insert(part.clone(), next);
                report_moved = moved;
            }
        }
        for patch in &note_move.patches {
            change.bytes.insert(patch.part.clone(), patch.bytes.clone());
        }
        change.removed_shared_refs += scan.overwritten_strings;
        let deferred = self.policy == crate::CalcPolicy::Deferred;
        // the record carries the flag under every policy (the Journal's save applies it, ADR-0024 §4.2)
        let chain = scan.formulas;
        let chain_part = self.calc_chain.clone().filter(|_| chain && !deferred);
        self.commit(change, |plan, pkg| {
            if let Some(name) = &chain_part {
                plan.remove_parts(pkg, &[name.as_str()], &[crate::workbook::REL_CALC_CHAIN])?;
            }
            Ok(())
        })?;
        for id in &note_move.retired {
            crate::images::record_shape(self, &part, *id);
        }
        self.record_structural(inv, chain, scan.overwritten_strings);
        let mut rewritten = report.rewritten;
        for patch in note_move.patches {
            rewritten.extend(patch.rewritten);
        }
        Ok(MoveReport { moved: report_moved, rewritten })
    }
}

fn single(at: CellIndex) -> CellRange {
    CellRange { first: at, last: at }
}

/// The cell formulas of every sheet under § 2.1 (rule I for plain formulas), the moved ones under
/// § 2.3, the shared groups under § 2.4, and the data-table input cells (L6). Keyed by the
/// position the cell has now: the text move comes after.
fn plan_cell_formulas(
    wb: &Workbook,
    spec: &MoveSpec,
    sheet: usize,
    sheets: &[String],
    translate: bool,
    report: &mut StructuralEditReport,
) -> Result<(FormulaEdits, Vec<usize>)> {
    let moved_name = &sheets[sheet];
    let is_name = |name: &str| wb.env.is_name(name);
    let mut edits: FormulaEdits = HashMap::new();
    let mut seeds = Vec::new();
    let mut groups: BTreeMap<(usize, u32), Vec<&crate::census::FCell>> = BTreeMap::new();
    let mut masters = HashMap::new();
    for (_, cell) in wb.census.alive() {
        if let FKind::Shared { si, master: true } = cell.kind {
            masters.entry((cell.sheet, si)).or_insert(cell);
        }
    }
    let rewrite = |cell: &crate::census::FCell, text: &str, at: CellIndex, part: &str| -> Result<Option<String>> {
        let in_s = cell.sheet == sheet && spec.s.has(at);
        let own = cell.sheet;
        let applies = |prefix: &Prefix| match prefix {
            Prefix::None => own == sheet,
            Prefix::Sheet(name) => same_name(name, moved_name),
            _ => false,
        };
        let plain = !matches!(cell.kind, FKind::Array | FKind::DataTable) && !cell.dynamic;
        Rewriter {
            spec,
            applies: &applies,
            intersection: plain,
            chart: false,
            name: false,
            moved: in_s.then_some(Moved { translate, is_name: &is_name }),
        }
        .rewrite(text)
        .map_err(|e| e.at(4, part, &format!("{at} formula")))
    };
    for (fid, cell) in wb.census.alive() {
        let own = cell.sheet == sheet;
        let part = wb.sheets[cell.sheet].part.as_deref().expect("formula part");
        if own && spec.d.has(cell.at) && !spec.s.has(cell.at) {
            continue; // overwritten
        }
        if let FKind::Shared { si, .. } = cell.kind {
            groups.entry((cell.sheet, si)).or_default().push(cell);
            continue;
        }
        if own && cell.kind == FKind::DataTable {
            plan_data_table(wb, spec, cell, part, &mut edits)?;
        }
        if cell.text.is_empty() || !own && !super::super::names::mentions_prefix(&cell.text, moved_name) {
            continue;
        }
        if let Some(text) = rewrite(cell, &cell.text, cell.at, part)? {
            record(report, part, format!("{} formula", cell.at), &cell.text, &text);
            edits.entry((cell.sheet, cell.at)).or_default().text = Some(text);
            seeds.push(fid);
        }
        if own && spec.s.has(cell.at) && position_dependent(&cell.text) {
            seeds.push(fid);
        }
    }
    for ((gs, si), mut group) in groups {
        let own = gs == sheet;
        let part = wb.sheets[gs].part.as_deref().expect("formula part");
        let Some(master) = masters.get(&(gs, si)).copied().filter(|_| group.iter().all(|c| !c.ambiguous_group)) else {
            if own && group.iter().any(|c| spec.meets(Blk::of(single(c.at)))) {
                return Err(refuse(MoveReason::SharedFormula(format!("shared formula {si}"))));
            }
            continue;
        };
        let touches = own || super::super::names::mentions_prefix(&master.text, moved_name);
        if !touches {
            continue;
        }
        group.sort_by_key(|c| c.at);
        let mut survivors = Vec::new();
        let mut leaving = Vec::new();
        for cell in group {
            let own_text = translate_from(wb, &master.text, master.at, cell.at, part)?;
            if own && spec.s.has(cell.at) {
                leaving.push((cell, rewrite(cell, &own_text, cell.at, part)?.unwrap_or(own_text)));
            } else if own && spec.d.has(cell.at) {
                // overwritten: it vanishes with its cell
            } else {
                let text = rewrite(cell, &own_text, cell.at, part)?.unwrap_or_else(|| own_text.clone());
                survivors.push((cell, text));
            }
        }
        for (cell, text) in &leaving {
            let was_master = cell.at == master.at;
            record(report, part, format!("{} formula", cell.at), &cell.text, text);
            edits.insert(
                (gs, cell.at),
                FormulaEdit {
                    text: Some(text.clone()),
                    detach_shared: true,
                    reference: (was_master && cell.range.is_some()).then_some(None),
                    ..FormulaEdit::default()
                },
            );
        }
        let Some(&(candidate, _)) = survivors.iter().find(|(c, _)| c.at == master.at).or(survivors.first()) else {
            continue;
        };
        let new_master = survivors.iter().find(|(c, _)| c.at == candidate.at).expect("candidate").1.clone();
        let mut retained = HashSet::new();
        let mut bounds = CellRange { first: candidate.at, last: candidate.at };
        for (cell, text) in &survivors {
            if translate_from(wb, &new_master, candidate.at, cell.at, part).is_ok_and(|expected| expected == *text) {
                retained.insert(cell.at);
                bounds = bounds.union(cell.at);
            }
        }
        for (cell, text) in &survivors {
            let stays = retained.len() > 1 && retained.contains(&cell.at);
            let is_master = stays && cell.at == candidate.at;
            let was_master = cell.at == master.at;
            let new_text = if !stays || is_master { text.clone() } else { String::new() };
            let new_ref = is_master.then(|| bounds.to_string());
            let old_ref = cell.range.map(|range| range.to_string());
            let change_ref = new_ref != old_ref;
            if new_text != cell.text || change_ref || !stays || is_master != was_master {
                if new_text != cell.text {
                    record(report, part, format!("{} formula", cell.at), &cell.text, &new_text);
                    seeds.push(wb.census.at(gs, cell.at).expect("alive"));
                }
                edits.insert(
                    (gs, cell.at),
                    FormulaEdit {
                        text: (new_text != cell.text).then_some(new_text),
                        detach_shared: !stays,
                        reference: change_ref.then_some(new_ref),
                        ..FormulaEdit::default()
                    },
                );
            }
        }
    }
    Ok((edits, seeds))
}

/// L6: a data table's input cells that move follow them; one that is overwritten refuses.
fn plan_data_table(
    wb: &Workbook,
    spec: &MoveSpec,
    cell: &crate::census::FCell,
    part: &str,
    edits: &mut FormulaEdits,
) -> Result<()> {
    let Some(doc) = wb.pkg.parsed_part(part) else { return Ok(()) };
    let Some(node) = locate_formula(doc, wb, cell.sheet, cell.at) else { return Ok(()) };
    let mut inputs = Vec::new();
    for input in ["r1", "r2"] {
        let Some(before) = node.attr(attr(input)) else { continue };
        let old = CellIndex::parse(before)?;
        match spec.classify(Blk::of(single(old))) {
            Class::Unchanged => {}
            Class::Follow => {
                let new = CellIndex { row: (i64::from(old.row) + spec.dr) as u32, col: (i64::from(old.col) + spec.dc) as u32 };
                inputs.push((input, new.to_string()));
            }
            _ => {
                return Err(refuse(MoveReason::AttributeRef(format!("L6 {part} {} formula/@{input}: {before}", cell.at))));
            }
        }
    }
    if !inputs.is_empty() {
        edits.entry((cell.sheet, cell.at)).or_default().inputs = inputs;
    }
    Ok(())
}
