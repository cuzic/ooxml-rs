//! A per-sheet index of `sheetData`: row number → item position, and per
//! row column → item position. Built once per worksheet (one pass, with the
//! same validation `locate` used to repeat on every call) and kept valid by
//! the only code that changes a sheet's structure: the target write of an
//! edit (`edit.rs` apply step v), which reports the row or cell it inserted.
//! Stripping cached values and the shared-formula hand-off change no
//! positions. Lookups are binary searches: O(log rows + log cells-in-row).
//! Inserting a row shifts the item positions of the rows after it, and
//! inserting a cell those of the cells after it in its row: the same order of
//! work as the tree's own `Vec::insert` (appending is O(1)).
//!
//! `mc:AlternateContent` is recorded separately from the structure, so the
//! target cell's reads and writes refuse it (Phase0 review F6/N3) while
//! stripping dependents' caches in the same sheet or another sheet does not
//! (it only removes children of cells it can locate, as before the index:
//! PR #29 review m1).

use std::sync::OnceLock;

use ooxml_core::{Content, ElementSpec, RawNode, XmlDocument};
use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_schema::sml;

use crate::error::{Error, Result};
use crate::reference::CellIndex;

/// The kept column span. It is derived data: `Debug` shows nothing, so a
/// comparison of two indexes by their `Debug` text (the Journal's fast-path
/// tests) does not depend on which of them has run a pass.
#[derive(Clone, Default)]
struct ColumnSpan(OnceLock<Option<(u32, u32)>>);

impl std::fmt::Debug for ColumnSpan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("..")
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Full passes of [`SheetIndex::stored_columns`] on this thread (a
    /// regression test counts them; a plan must not run one per cell).
    pub(crate) static STORED_COLUMN_PASSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Why the whole sheet cannot be located (the first problem, in document
/// order, as a full scan of the rows finds it).
#[derive(Clone, Debug)]
pub(crate) enum SheetErr {
    MissingRowR,
    BadRowR(String),
    RowsOutOfOrder,
}

/// Why one row's cells cannot be located.
#[derive(Clone, Debug)]
pub(crate) enum RowErr {
    MissingCellR,
    BadCellR(String),
    WrongRow(String),
    CellsOutOfOrder,
}

#[derive(Clone, Debug)]
pub(crate) struct RowEntry {
    /// 1-based row number.
    pub(crate) row: u32,
    /// Item index of the `row` in `sheetData`.
    pub(crate) item: usize,
    /// The row has an `mc:AlternateContent` child.
    pub(crate) alternate: bool,
    /// Where a cell after the last one goes: before the first listed
    /// non-cell child (`extLst`) after the last cell, else at the end
    /// (`insert_by`'s placement).
    pub(crate) cells_end: usize,
    /// A listed non-cell child comes before a cell (out of schema order):
    /// inserting a cell is refused, as `insert_by` would refuse it.
    pub(crate) misordered: bool,
    /// (0-based column, item index in the row), ascending.
    pub(crate) cells: std::result::Result<Vec<(u32, usize)>, RowErr>,
}

#[derive(Clone, Debug)]
pub(crate) struct SheetIndex {
    /// `sheetData` exists.
    pub(crate) sheet_data: bool,
    /// Number of child items of `sheetData` (the append position).
    pub(crate) sd_len: usize,
    /// An `mc:AlternateContent` child of `sheetData`.
    alternate: bool,
    /// A grid element appears outside its expected parent, or there are multiple grids.
    wrapped_grid: bool,
    pub(crate) rows: std::result::Result<Vec<RowEntry>, SheetErr>,
    /// The lowest and highest stored column over all rows (`None`: no cell),
    /// once a full pass has found every row readable. Kept up to date by
    /// `cell_inserted`; any removal drops it (see [`Self::stored_columns`]).
    columns: ColumnSpan,
}

#[cfg(any(test, feature = "test-support"))]
impl SheetIndex {
    /// Everything but the lazily cached column span (a read may fill it, the
    /// state does not depend on it): what a rebase must leave equal to a
    /// fresh build (ADR-0024 C6c).
    pub(crate) fn dump(&self) -> String {
        format!("{} {} {} {} {:?}", self.sheet_data, self.sd_len, self.alternate, self.wrapped_grid, self.rows)
    }
}

/// Where a cell is (or would go) in `sheetData`; computed read-only.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Located {
    /// Item index of the `row` in `sheetData`, if it exists.
    pub(crate) row: Option<usize>,
    /// Item index of the `c` in the row, if it exists.
    pub(crate) cell: Option<usize>,
    /// Where a new row goes (item index in `sheetData`) if `row` is `None`.
    pub(crate) row_insert_at: usize,
    /// Where a new cell goes (item index in the row) if `cell` is `None`
    /// (0 in a new row).
    pub(crate) cell_insert_at: usize,
}

fn has_ac(n: &RawNode) -> bool {
    n.elements().any(|c| c.is(MC_ALTERNATE_CONTENT))
}

/// Scan the worksheet for grid elements the index cannot reach.
fn contains_wrapped_grid(parent: &RawNode) -> bool {
    // The position-specific checks already handle AlternateContent at these two levels.
    let skip_ac = parent.is(sml::SheetData::QNAME) || parent.is(sml::Row::QNAME);
    parent.elements().filter(|child| !(skip_ac && child.is(MC_ALTERNATE_CONTENT))).any(|child| {
        let expected = match child {
            n if n.is(sml::SheetData::QNAME) => Some(sml::Worksheet::QNAME),
            n if n.is(sml::Row::QNAME) => Some(sml::SheetData::QNAME),
            n if n.is(sml::Cell::QNAME) => Some(sml::Row::QNAME),
            _ => None,
        };
        expected.is_some_and(|name| !parent.is(name)) || contains_wrapped_grid(child)
    })
}

/// `(cells_end, misordered)` of a row (see [`RowEntry`]).
fn row_tail(row: &RawNode) -> (usize, bool) {
    let Content::Slots(slots) = sml::Row::CONTENT else { return (row.children().len(), true) };
    let listed_other = |n: &RawNode| !n.is(sml::Cell::QNAME) && slots.iter().any(|s| s.names.iter().any(|q| n.is(*q)));
    let (mut end, mut misordered, mut other_seen) = (None, false, false);
    for (i, n) in row.indexed_elements() {
        if n.is(sml::Cell::QNAME) {
            misordered |= other_seen;
            end = None;
        } else if listed_other(n) {
            other_seen = true;
            end = end.or(Some(i));
        }
    }
    (end.unwrap_or(row.children().len()), misordered)
}

fn row_cells(row: &RawNode, row_no: u32) -> std::result::Result<Vec<(u32, usize)>, RowErr> {
    let mut out: Vec<(u32, usize)> = Vec::new();
    for (i, c) in row.indexed_elements().filter(|(_, n)| n.is(sml::Cell::QNAME)) {
        let r = c.attr(sml::Cell::ATTR_R).ok_or(RowErr::MissingCellR)?;
        let idx = CellIndex::parse(r).map_err(|_| RowErr::BadCellR(r.to_owned()))?;
        if idx.row + 1 != row_no {
            return Err(RowErr::WrongRow(r.to_owned()));
        }
        if out.last().is_some_and(|&(p, _)| idx.col <= p) {
            return Err(RowErr::CellsOutOfOrder);
        }
        out.push((idx.col, i));
    }
    Ok(out)
}

impl SheetIndex {
    /// One pass over the sheet (ADR-0002 §4.2 rules, Phase0 review F6/N3
    /// alternate-content refusals).
    pub(crate) fn build(doc: &XmlDocument) -> Self {
        #[cfg(any(test, feature = "test-support"))]
        crate::read_counts::note(crate::read_counts::Read::Index);
        let root = doc.root();
        let mut grids = root.elements().filter(|e| e.is(sml::SheetData::QNAME));
        let sd = grids.next();
        let wrapped_grid = grids.next().is_some() || contains_wrapped_grid(root);
        let Some(sd) = sd else {
            return SheetIndex { sheet_data: false, sd_len: 0, alternate: false, wrapped_grid, rows: Ok(Vec::new()), columns: ColumnSpan::default() };
        };
        let sd_len = sd.children().len();
        let alternate = has_ac(sd);
        let mut rows: Vec<RowEntry> = Vec::new();
        for (i, n) in sd.indexed_elements().filter(|(_, n)| n.is(sml::Row::QNAME)) {
            let Some(r) = n.attr(sml::Row::ATTR_R) else {
                return SheetIndex { sheet_data: true, sd_len, alternate, wrapped_grid, rows: Err(SheetErr::MissingRowR), columns: ColumnSpan::default() };
            };
            let Some(r) = ooxml_core::value::parse_u32(r).filter(|r| *r >= 1) else {
                return SheetIndex { sheet_data: true, sd_len, alternate, wrapped_grid, rows: Err(SheetErr::BadRowR(r.to_owned())), columns: ColumnSpan::default() };
            };
            if rows.last().is_some_and(|e| r <= e.row) {
                return SheetIndex { sheet_data: true, sd_len, alternate, wrapped_grid, rows: Err(SheetErr::RowsOutOfOrder), columns: ColumnSpan::default() };
            }
            let (cells_end, misordered) = row_tail(n);
            rows.push(RowEntry { row: r, item: i, alternate: has_ac(n), cells_end, misordered, cells: row_cells(n, r) });
        }
        SheetIndex { sheet_data: true, sd_len, alternate, wrapped_grid, rows: Ok(rows), columns: ColumnSpan::default() }
    }

    /// Refuses operations that require a complete grid index.
    pub(crate) fn check_edit(&self) -> Result<()> {
        if self.wrapped_grid {
            return Err(ooxml_core::Error::UnresolvedSibling(sml::SheetData::QNAME).into());
        }
        Ok(())
    }

    fn sheet_error(e: &SheetErr, part: &str) -> Error {
        match e {
            SheetErr::MissingRowR => Error::MissingReference { part: part.to_owned(), what: "row".into() },
            SheetErr::BadRowR(r) => Error::InvalidReference(r.clone()),
            SheetErr::RowsOutOfOrder => Error::OutOfOrder(format!("rows in {part}")),
        }
    }

    fn row_error(e: &RowErr, part: &str, row: u32) -> Error {
        match e {
            RowErr::MissingCellR => Error::MissingReference { part: part.to_owned(), what: format!("cell in row {row}") },
            RowErr::BadCellR(r) => Error::InvalidReference(r.clone()),
            RowErr::WrongRow(r) => Error::InvalidReference(format!("{r} in row {row}")),
            RowErr::CellsOutOfOrder => Error::OutOfOrder(format!("cells in row {row} of {part}")),
        }
    }

    /// All rows, or the sheet-level structural error. Ignores
    /// `mc:AlternateContent` (for stripping dependents; see the module doc).
    /// The first error is the first in document order among the rows; a
    /// row-level error of a visited row comes after it (a full scan would
    /// report whichever it meets first: PR #29 review m2).
    pub(crate) fn rows(&self, part: &str) -> Result<&[RowEntry]> {
        self.rows.as_deref().map_err(|e| Self::sheet_error(e, part))
    }

    /// The cells of a row, or its structural error; ignores
    /// `mc:AlternateContent` as [`Self::rows`] does.
    pub(crate) fn cells<'a>(&self, entry: &'a RowEntry, part: &str) -> Result<&'a [(u32, usize)]> {
        entry.cells.as_deref().map_err(|e| Self::row_error(e, part, entry.row))
    }

    /// [`Self::rows`] for operations that need to locate rows or cells.
    /// Refuses wrapped grid elements and `mc:AlternateContent` children of
    /// `sheetData` that could affect row positions. Worksheet siblings that
    /// wrap no grid elements are checked by the lens when inserting
    /// `sheetData` (ADR-0020 §9).
    pub(crate) fn target_rows(&self, part: &str) -> Result<&[RowEntry]> {
        if self.alternate {
            return Err(ooxml_core::Error::UnresolvedSibling(sml::SheetData::QNAME).into());
        }
        self.check_edit()?;
        self.rows(part)
    }

    /// [`Self::cells`] for reading or writing a cell of the row: first
    /// refuses an `mc:AlternateContent` child of the row.
    pub(crate) fn target_cells<'a>(&self, entry: &'a RowEntry, part: &str) -> Result<&'a [(u32, usize)]> {
        if entry.alternate {
            return Err(ooxml_core::Error::UnresolvedSibling(sml::Row::QNAME).into());
        }
        self.cells(entry, part)
    }

    /// The lowest and highest stored column over all rows (`None` when no row
    /// has a cell), refusing as a pass over every row's cells does: the first
    /// row, in order, whose cells cannot be read is the error. Rows hold their
    /// cells in ascending column order, so a row's first and last cell bound
    /// it. The full pass runs once and is then kept by [`Self::cell_inserted`]
    /// (a removal drops it): a plan of many cells asks for it once, not once
    /// per cell. Errors are not cached.
    pub(crate) fn stored_columns(&self, part: &str) -> Result<Option<(u32, u32)>> {
        let rows = self.target_rows(part)?;
        if let Some(span) = self.columns.0.get() {
            return Ok(*span);
        }
        #[cfg(any(test, feature = "test-support"))]
        STORED_COLUMN_PASSES.with(|n| n.set(n.get() + 1));
        let mut span: Option<(u32, u32)> = None;
        for row in rows {
            let cells = self.target_cells(row, part)?;
            if let (Some(&(first, _)), Some(&(last, _))) = (cells.first(), cells.last()) {
                span = Some(span.map_or((first, last), |(low, high)| (low.min(first), high.max(last))));
            }
        }
        let _ = self.columns.0.set(span);
        Ok(span)
    }

    /// Finds the row and cell (same rules and errors as a full scan for the
    /// target cell), plus the insertion positions of a new row or cell. The
    /// cell's own `mc:AlternateContent` checks are done by the caller on the
    /// node.
    pub(crate) fn locate(&self, part: &str, at: CellIndex) -> Result<Located> {
        let rows = self.target_rows(part)?;
        let row_no = at.row + 1;
        match rows.binary_search_by_key(&row_no, |e| e.row) {
            Err(k) => {
                let row_insert_at = rows.get(k).map_or(self.sd_len, |e| e.item);
                Ok(Located { row: None, cell: None, row_insert_at, cell_insert_at: 0 })
            }
            Ok(k) => {
                let e = &rows[k];
                let cells = self.target_cells(e, part)?;
                let (cell, cell_insert_at) = match cells.binary_search_by_key(&at.col, |c| c.0) {
                    Ok(i) => (Some(cells[i].1), cells[i].1),
                    // before the next cell, or after the last one (cells
                    // are the only listed children before `extLst`)
                    Err(i) => (None, cells.get(i).map_or_else(|| e.cells_end, |c| c.1)),
                };
                Ok(Located { row: Some(e.item), cell, row_insert_at: e.item, cell_insert_at })
            }
        }
    }

    /// `sheetData` was inserted (empty) by a write.
    pub(crate) fn sheet_data_created(&mut self) {
        self.sheet_data = true;
        self.sd_len = 0;
        self.alternate = false;
        self.rows = Ok(Vec::new());
        self.columns = ColumnSpan::default();
    }

    /// A row was inserted at item `item` of `sheetData`.
    pub(crate) fn row_inserted(&mut self, row_no: u32, item: usize) {
        self.sd_len += 1;
        if let Ok(rows) = &mut self.rows {
            // rows are ascending in item order too: only the tail shifts
            let from = rows.partition_point(|e| e.item < item);
            for e in &mut rows[from..] {
                e.item += 1;
            }
            let k = rows.partition_point(|e| e.row < row_no);
            rows.insert(k, RowEntry { row: row_no, item, alternate: false, cells_end: 0, misordered: false, cells: Ok(Vec::new()) });
        }
    }

    /// The row at item `item` of `sheetData` was removed (the inverse of
    /// [`Self::row_inserted`]).
    pub(crate) fn row_removed(&mut self, row_no: u32, item: usize) {
        self.sd_len -= 1;
        self.columns = ColumnSpan::default();
        if let Ok(rows) = &mut self.rows {
            if let Ok(k) = rows.binary_search_by_key(&row_no, |e| e.row) {
                rows.remove(k);
            }
            let from = rows.partition_point(|e| e.item < item);
            for e in &mut rows[from..] {
                e.item -= 1;
            }
        }
    }

    /// Every row and every row's cells were read without an error (ADR-0033 R1: only such an
    /// index is moved by a row op).
    pub(crate) fn rows_readable(&self) -> bool {
        self.rows.as_ref().is_ok_and(|rows| rows.iter().all(|e| e.cells.is_ok()))
    }

    /// A grid element outside its expected parent (a fresh build after a row op may read it
    /// otherwise: ADR-0033 R1 does not move such an index).
    pub(crate) fn wrapped_grid(&self) -> bool {
        self.wrapped_grid
    }

    /// ADR-0033 R1: whole rows moved by a row op. `row_after` maps a 0-based row to its new
    /// 0-based row (`None`: deleted); `lower(item)` is how many `sheetData` items the op removed
    /// before `item`, `removed` how many it removed in all. A row's cells do not change. A
    /// delete drops the kept column span (`drop_columns`), as the other removals do.
    pub(crate) fn rows_moved(&mut self, row_after: impl Fn(u32) -> Option<u32>, lower: impl Fn(usize) -> usize, removed: usize, drop_columns: bool) {
        self.sd_len -= removed;
        if drop_columns {
            self.columns = ColumnSpan::default();
        }
        if let Ok(rows) = &mut self.rows {
            rows.retain_mut(|e| match row_after(e.row - 1) {
                None => false,
                Some(to) => {
                    e.row = to + 1;
                    e.item -= lower(e.item);
                    true
                }
            });
        }
    }

    /// The kept column span, if a pass has filled it (`VERIFY_ROW_SHIFT`).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn kept_columns(&self) -> Option<Option<(u32, u32)>> {
        self.columns.0.get().copied()
    }

    /// The cell at item `item` of the row `row_no` was removed (the inverse
    /// of [`Self::cell_inserted`]).
    pub(crate) fn cell_removed(&mut self, row_no: u32, col: u32, item: usize) {
        self.columns = ColumnSpan::default();
        if let Ok(rows) = &mut self.rows
            && let Ok(k) = rows.binary_search_by_key(&row_no, |e| e.row)
        {
            let e = &mut rows[k];
            if e.cells_end > item {
                e.cells_end -= 1;
            }
            let Ok(cells) = &mut e.cells else { return };
            if let Ok(j) = cells.binary_search_by_key(&col, |c| c.0) {
                cells.remove(j);
            }
            let from = cells.partition_point(|c| c.1 < item);
            for c in &mut cells[from..] {
                c.1 -= 1;
            }
        }
    }

    /// A cell was inserted at item `item` of the row `row_no`.
    pub(crate) fn cell_inserted(&mut self, row_no: u32, col: u32, item: usize) {
        if let Ok(rows) = &mut self.rows
            && let Ok(k) = rows.binary_search_by_key(&row_no, |e| e.row)
        {
            let e = &mut rows[k];
            if e.cells_end >= item {
                e.cells_end += 1;
            }
            let Ok(cells) = &mut e.cells else { return };
            let from = cells.partition_point(|c| c.1 < item);
            for c in &mut cells[from..] {
                c.1 += 1;
            }
            let j = cells.partition_point(|c| c.0 < col);
            cells.insert(j, (col, item));
            if let Some(span) = self.columns.0.get_mut() {
                *span = Some(span.map_or((col, col), |(low, high)| (low.min(col), high.max(col))));
            }
        }
    }
}

/// The `sheetData` element of a worksheet tree.
pub(crate) fn sheet_data(doc: &XmlDocument) -> Option<&RawNode> {
    doc.root().elements().find(|e| e.is(sml::SheetData::QNAME))
}

/// The `c` element at a located position.
pub(crate) fn located_cell<'d>(doc: &'d XmlDocument, loc: &Located) -> Option<&'d RawNode> {
    let (Some(ri), Some(ci)) = (loc.row, loc.cell) else { return None };
    sheet_data(doc)?.children()[ri].as_element()?.children()[ci].as_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

    #[test]
    fn index_matches_the_tree_and_follows_inserts() {
        let xml = format!(r#"<worksheet {NS}><sheetData><row r="2"><c r="A2"/><c r="C2"/></row> <row r="5"/></sheetData></worksheet>"#);
        let doc = XmlDocument::parse(xml.as_bytes()).unwrap();
        let mut ix = SheetIndex::build(&doc);
        let a = |s| CellIndex::parse(s).unwrap();
        let l = ix.locate("p", a("C2")).unwrap();
        assert_eq!((l.row, l.cell), (Some(0), Some(1)));
        assert_eq!(ix.locate("p", a("A1")).unwrap().row_insert_at, 0);
        assert_eq!(ix.locate("p", a("A3")).unwrap().row_insert_at, 2);
        assert_eq!(ix.locate("p", a("A9")).unwrap().row_insert_at, 3);
        ix.row_inserted(3, 2);
        assert_eq!(ix.locate("p", a("A5")).unwrap().row, Some(3));
        ix.cell_inserted(2, 1, 1);
        let l = ix.locate("p", a("C2")).unwrap();
        assert_eq!(l.cell, Some(2));
        assert_eq!(ix.locate("p", a("B2")).unwrap().cell, Some(1));
    }

    #[test]
    fn errors_as_a_full_scan() {
        let bad = |sd: &str| {
            let xml = format!(r#"<worksheet {NS}><sheetData>{sd}</sheetData></worksheet>"#);
            SheetIndex::build(&XmlDocument::parse(xml.as_bytes()).unwrap()).locate("p", CellIndex::parse("A1").unwrap())
        };
        assert!(matches!(bad(r#"<row/>"#), Err(Error::MissingReference { .. })));
        assert!(matches!(bad(r#"<row r="2"/><row r="1"/>"#), Err(Error::OutOfOrder(_))));
        assert!(matches!(bad(r#"<row r="1"><c r="A2"/></row>"#), Err(Error::InvalidReference(_))));
        assert!(matches!(bad(r#"<row r="1"><c/></row>"#), Err(Error::MissingReference { .. })));
        assert!(bad(r#"<row r="1"/><row r="2"><c/></row>"#).is_ok(), "another row's problem does not matter");
    }

    /// The kept column span equals a fresh pass after inserts and removals.
    #[test]
    fn stored_columns_follow_inserts_and_removals() {
        let xml = format!(r#"<worksheet {NS}><sheetData><row r="2"><c r="C2"/><c r="E2"/></row><row r="4"/></sheetData></worksheet>"#);
        let mut ix = SheetIndex::build(&XmlDocument::parse(xml.as_bytes()).unwrap());
        assert_eq!(ix.stored_columns("p").unwrap(), Some((2, 4)));
        ix.cell_inserted(2, 0, 0);
        assert_eq!(ix.stored_columns("p").unwrap(), Some((0, 4)));
        ix.row_inserted(9, 2);
        ix.cell_inserted(9, 30, 0);
        assert_eq!(ix.stored_columns("p").unwrap(), Some((0, 30)));
        ix.cell_removed(9, 30, 0);
        assert_eq!(ix.stored_columns("p").unwrap(), Some((0, 4)), "a removal drops the kept span");
        ix.row_removed(2, 0);
        assert_eq!(ix.stored_columns("p").unwrap(), None);
        let passes = STORED_COLUMN_PASSES.with(std::cell::Cell::get);
        ix.stored_columns("p").unwrap();
        assert_eq!(STORED_COLUMN_PASSES.with(std::cell::Cell::get), passes, "kept: no new pass");
    }

    #[test]
    fn stored_columns_refuse_as_a_pass_over_every_row() {
        let xml = format!(r#"<worksheet {NS}><sheetData><row r="1"><c r="A1"/></row><row r="2"><c/></row></sheetData></worksheet>"#);
        let ix = SheetIndex::build(&XmlDocument::parse(xml.as_bytes()).unwrap());
        assert!(matches!(ix.stored_columns("p"), Err(Error::MissingReference { .. })));
        assert!(matches!(ix.stored_columns("p"), Err(Error::MissingReference { .. })), "errors are not kept");
    }
}
