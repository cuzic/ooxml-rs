//! ADR-0033 R1: after a row op, the edited sheet's census slice and row index are moved by the
//! band and updated from the op's plan instead of read again from the tree.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::{Band, FormulaEdit};
use crate::census::{Census, FCell, FKind};
use crate::index::SheetIndex;
use crate::{CellIndex, CellRange};

/// A test switch of `mutant_hooks` (always off outside tests).
macro_rules! mutant {
    ($h:ident) => {{
        #[cfg(any(test, feature = "test-support"))]
        let on = crate::mutant_hooks::on(crate::mutant_hooks::Hook::$h);
        #[cfg(not(any(test, feature = "test-support")))]
        let on = false;
        on
    }};
}
pub(super) use mutant;

/// The moved census slice of the edited sheet, and its `vm` cells.
pub(crate) type MovedSlice = (Vec<FCell>, Vec<(usize, CellIndex)>);

/// What a row op hands to the narrowed rebuild for its edited sheet (`Narrow::rows`).
pub(crate) struct RowMove {
    /// The edited sheet (the sheet list does not change).
    pub(crate) sheet: usize,
    pub(super) band: Band,
    /// The plan's formula edits on the edited sheet, by old position. Taken by the census move.
    pub(super) edits: std::cell::Cell<HashMap<CellIndex, FormulaEdit>>,
    /// The old positions on the edited sheet whose cached values the strip removed.
    pub(super) stripped: HashSet<CellIndex>,
    /// The `sheetData` item ranges the delete removed, ascending (empty for an insert).
    pub(super) removed: Vec<Range<usize>>,
    /// The removed rows' item positions (the mutant `WhitespaceNotCounted` lowers by these).
    pub(super) removed_rows: Vec<usize>,
}

impl RowMove {
    fn delete(&self) -> bool {
        matches!(self.band.shift, crate::formula::structural::Shift::Delete { .. })
    }

    fn after(&self, at: CellIndex) -> Option<CellIndex> {
        // `validate` already refused a cell the band shifts off the sheet, so `Err` is unreachable
        debug_assert!(self.band.cell(at).is_ok());
        self.band.cell(at).ok().flatten()
    }

    /// The edited sheet's census slice: the old entries moved by the band, the deleted ones
    /// dropped, the plan's edits and the strip applied, in document order. `None` when an edit
    /// cannot be read back as a scan reads it (the caller scans the sheet instead).
    pub(crate) fn census_slice(&self, old: &Census) -> Option<MovedSlice> {
        let s = self.sheet;
        let mut edits = self.edits.take();
        let mut slice = Vec::new();
        let mut skip_one = mutant!(RowShiftSkipsOne);
        for (_, c) in old.alive().filter(|(_, c)| c.sheet == s) {
            let Some(to) = self.after(c.at) else { continue };
            let edit = edits.remove(&c.at);
            let (mut text, mut range, mut kind) = (None, c.range, c.kind);
            if let Some(e) = &edit {
                text = e.text.clone().filter(|_| !mutant!(RowCensusTextKept));
                if let Some(r) = &e.reference {
                    range = match r {
                        Some(r) => Some(CellRange::parse(r).ok()?),
                        None => None,
                    };
                }
                if e.detach_shared {
                    kind = FKind::Normal;
                }
            }
            let text = text.unwrap_or_else(|| c.text.clone());
            // the scan's rule (`census::finish_cell`), for the entries the plan edited
            if edit.is_some()
                && !mutant!(RowKindNotDerived)
                && let FKind::Shared { si, .. } = kind
            {
                kind = FKind::Shared { si, master: range.is_some() && !text.is_empty() };
            }
            let stripped = self.stripped.contains(&c.at) && !mutant!(RowStripCacheKept);
            let at = if skip_one && c.at != to {
                skip_one = false;
                c.at
            } else {
                to
            };
            slice.push(FCell {
                at,
                kind,
                range,
                text,
                has_cache: c.has_cache && !stripped,
                spill_error: c.spill_error && !stripped,
                // a scan never sets it
                results_stripped: c.results_stripped && mutant!(RowStrippedFlagKept),
                ..*c
            });
        }
        // a slice the session disturbed is not in document order; the index vouched that the rows
        // and each row's cells ascend, so document order is position order
        if !mutant!(RowDisturbedOrderKept) {
            slice.sort_by_key(|c| (c.at.row, c.at.col));
        }
        let vm = old
            .vm_cells
            .iter()
            .filter(|(vs, _)| *vs == s)
            .filter_map(|&(_, at)| if mutant!(RowVmCellsKept) { Some(self.after(at).unwrap_or(at)) } else { self.after(at) })
            .map(|at| (s, at))
            .collect();
        Some((slice, vm))
    }

    /// The edited sheet's row index, moved.
    pub(crate) fn move_index(&self, index: &mut SheetIndex) {
        let lower = |item: usize| -> usize {
            if mutant!(RowIndexItemsKept) {
                0
            } else if mutant!(RowWhitespaceNotCounted) {
                self.removed_rows.iter().filter(|&&r| r < item).count()
            } else {
                self.removed.iter().filter(|r| r.end <= item).map(|r| r.len()).sum()
            }
        };
        let removed = self.removed.iter().map(Range::len).sum();
        let drop_columns = self.delete() && !mutant!(RowColumnsKept);
        let band = self.band;
        let row_after = |row: u32| band.cell(CellIndex { row, col: 0 }).ok().flatten().map(|c| c.row);
        index.rows_moved(row_after, lower, removed, drop_columns);
    }
}

/// The census slices moved into `census` in the order a whole load pushes them.
pub(crate) fn push_slice(census: &mut Census, (slice, vm): MovedSlice) {
    for c in slice {
        census.push(c);
    }
    census.vm_cells.extend(vm);
}
