//! ADR-0024 C6c: the xlsx half of `rebase_after_save` (§7.2 step 7, §7.4 C6).
//!
//! `ooxml-core` makes the output of a save the package's original and the
//! parse source of every tree it re-rendered, keeps every parsed tree and
//! clears every dirty flag ([`ooxml_core::Package::rebase_after_save`]). What
//! this module adds is the workbook's own state: after the rebase it equals a
//! fresh open of the output (the white-box oracle compares them field by field,
//! `crates/ooxml-xlsx-oracles/src/journal/rebase.rs`).
//!
//! Which state is **rebuilt** and which is **kept** follows one rule: state read
//! from a part is rebuilt when the save re-rendered that part, and kept when it
//! did not (the part is the output's byte for byte, so the state is what a
//! fresh open reads).
//!
//! * Rebuilt from the output, as at open: the workbook part's sheet list,
//!   defined names, calculation state and calcChain name; the census slice of
//!   each sheet an edit removed or added a formula entry of, or whose bytes the
//!   save replaced (scanned from the output; ids renumbered densely in sheet
//!   order); the shared-string cache when the `sst` part was re-rendered.
//! * Kept (the edits maintain them against the tree, which a rebase does not
//!   change): every parsed tree, every sheet's context and row index, and the
//!   census slice of every other sheet, with the session's `results_stripped`
//!   marks cleared (a scan reads false).
//! * Kept because the save's own steps leave them equal to a fresh build: the
//!   registries (R4's compaction re-activates them from the output's tree), and,
//!   while no sheet's census was scanned again, the dependency graph.
//! * Reset to a fresh open's value: the comment, table and object bookkeeping,
//!   the deleted sheet ids, the `style_sensitive` memo and the graph otherwise.
//!
//! A save that re-rendered a part this module cannot vouch for (anything but
//! the sheets, the workbook part and its relationships, `[Content_Types].xml`,
//! the package relationships, `styles`, `sharedStrings`, and the parts named by
//! the rules below: `metadata`, chart sheets, hyperlink, comment, table and
//! drawing relationships and the comment, table, drawing and image parts they
//! name, each only when the part has the content type its relationship promises), or
//! a census with a block or a `bx` formula, takes the **full rebuild** (ADR-0029 §1,
//! outcome 2): the core rebase still runs, and the rebased package then goes
//! through [`Workbook::from_package`], so every piece of derived state is built as
//! `open` builds it. Only a package the core declines is not rebased: the Journal
//! fails the save (ADR-0029 §1, outcome 3).

use std::collections::HashSet;
use std::sync::Arc;

use ooxml_core::{Package, PartStateKind, Rebase, RebaseDeclined};

use crate::census::{Census, SheetEntry, SheetKind};
use crate::error::{Error, Result};
use crate::comments::{NOTES_TYPE, threads, vml};
use crate::images::DRAWING_TYPE;
use crate::tables::TABLE_TYPE;
use crate::workbook::{REL_METADATA, REL_SHARED_STRINGS, REL_TABLE, Workbook};

const REL_STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const REL_DRAWING: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing";
const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const REL_CHART: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
const REL_HYPERLINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const REL_NOTES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
const REL_VML: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing";
const REL_THREADED: &str = "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";
const REL_PERSON: &str = "http://schemas.microsoft.com/office/2017/10/relationships/person";
/// The relationship types a worksheet's rels part may gain, lose or change
/// without the rebase declining (C6g hyperlinks, C6h notes and threads, C6i tables,
/// C6j the worksheet's drawing).
const SHEET_REL_FAMILY: [&str; 6] = [REL_HYPERLINK, REL_NOTES, REL_VML, REL_THREADED, REL_TABLE, REL_DRAWING];

fn is_family_rel(ty: &str) -> bool {
    SHEET_REL_FAMILY.contains(&ty)
}

/// The census slices a rebase copies instead of scanning.
pub struct CensusReuse<'a> {
    pub(crate) old: &'a Census,
    pub(crate) old_sheets: &'a [SheetEntry],
    /// Sheet parts whose bytes the save replaced: their formulas are not the
    /// census's to vouch for, so they are scanned.
    pub(crate) replaced: &'a HashSet<String>,
    /// Keep the session's `results_stripped` (test mutant).
    pub(crate) keep_results_stripped: bool,
    /// Copy sheets whose entries an edit removed or added (test mutant).
    pub(crate) ignore_disturbed: bool,
    /// The `sst` part is the output's byte for byte: its cache is kept.
    pub(crate) keep_shared_strings: bool,
    /// Test mutant: this re-rendered sheet is left out of the rebuilt census.
    pub(crate) skip: Option<usize>,
    /// Test mutant: the `cm` blocks the old census was read against are used
    /// again, the metadata part is not read.
    pub(crate) stale_dynamic_cms: Option<HashSet<u32>>,
    /// A structural op that changed the sheet list (ADR-0024 C6f follow-up 5): for
    /// each new sheet index, the old index of the same sheet (`None`: a sheet the op
    /// added). `None`: the sheet list is the old one, index for index (a rebase).
    pub(crate) old_of: Option<&'a [Option<usize>]>,
    /// ADR-0033 R1: a row op's edited sheet, whose slice is moved from the old one.
    pub(crate) moved: Option<&'a crate::sheet_ops::grid::RowMove>,
}

impl CensusReuse<'_> {
    /// The new sheet list names the same part, of the same kind, at every index.
    pub(crate) fn same_sheets(&self, sheets: &[SheetEntry]) -> bool {
        self.old_sheets.len() == sheets.len()
            && self.old_sheets.iter().zip(sheets).all(|(a, b)| a.part == b.part && a.kind == b.kind)
    }

    /// The old index of the sheet at new index `sheet`.
    fn old_index(&self, sheet: usize) -> Option<usize> {
        match self.old_of {
            None => Some(sheet),
            Some(map) => map.get(sheet).copied().flatten(),
        }
    }

    /// The new sheet list is the old one under the op's map: every old sheet the map names
    /// appears once, with the same part and kind, the others are the sheets the op added,
    /// and an old sheet the map does not name (a delete) left the list with its part.
    pub fn maps_sheets(&self, sheets: &[SheetEntry]) -> bool {
        let Some(map) = self.old_of else { return self.same_sheets(sheets) };
        let mut seen = vec![false; self.old_sheets.len()];
        map.len() == sheets.len()
            && map.iter().zip(sheets).all(|(old, new)| match old {
                None => true,
                Some(o) => {
                    let ok = self.old_sheets.get(*o).is_some_and(|a| a.part == new.part && a.kind == new.kind) && !seen[*o];
                    seen[*o] = true;
                    ok
                }
            })
            && seen.iter().zip(self.old_sheets).all(|(s, a)| *s || a.part.as_ref().is_none_or(|p| sheets.iter().all(|n| n.part.as_ref() != Some(p))))
    }

    /// The sheet's census slice is what a scan of the output reads, in the same
    /// order: its part is the output's byte for byte and no edit removed or
    /// added one of its entries (a restored cell has a new, later id).
    pub(crate) fn is_clean(&self, sheet: usize, part: &str) -> bool {
        let Some(old) = self.old_index(sheet) else { return false };
        #[cfg(any(test, feature = "test-support"))]
        if self.old_of.is_some() && crate::workbook::NARROW_MUTANT.with(std::cell::Cell::get) == crate::workbook::NarrowMutant::CopyTouchedCensus {
            return !self.old.disturbed.contains(&old);
        }
        !self.replaced.contains(part) && (self.ignore_disturbed || !self.old.disturbed.contains(&old))
    }

    pub(crate) fn skipped(&self, sheet: usize) -> bool {
        self.skip == Some(sheet)
    }

    /// The old census of one sheet: its formula cells in id order, its `vm`
    /// cells and its implicit-reference flag.
    pub(crate) fn copy_sheet(&self, sheet: usize, census: &mut Census) {
        let Some(old) = self.old_index(sheet) else { return };
        for (_, c) in self.old.alive().filter(|(_, c)| c.sheet == old) {
            let mut c = c.clone();
            #[cfg(any(test, feature = "test-support"))]
            let keep_old = crate::workbook::NARROW_MUTANT.with(std::cell::Cell::get) == crate::workbook::NarrowMutant::CensusKeepsOldIndex;
            #[cfg(not(any(test, feature = "test-support")))]
            let keep_old = false;
            if !keep_old {
                c.sheet = sheet;
            }
            // a strip's mark on an array anchor is the session's: a scan reads false
            c.results_stripped = c.results_stripped && self.keep_results_stripped;
            // a strip removed the cached value `spill_error` was read from; a scan reads false
            // (the other fields come from `f` and `cm`, which a strip leaves alone)
            #[cfg(any(test, feature = "test-support"))]
            let keep_spill = crate::workbook::NARROW_MUTANT.with(std::cell::Cell::get) == crate::workbook::NarrowMutant::CensusKeepsSpill;
            #[cfg(not(any(test, feature = "test-support")))]
            let keep_spill = false;
            if !keep_spill {
                c.spill_error &= c.has_cache;
            }
            census.push(c);
        }
        census.vm_cells.extend(self.old.vm_cells.iter().filter(|(s, _)| *s == old).map(|(_, at)| (sheet, *at)));
        if self.old.implicit_references.contains(&old) {
            census.implicit_references.insert(sheet);
        }
    }
}

/// Test switches inside the rebase (the mutants of the C6c ledger).
#[derive(Clone, Copy, Debug, Default)]
pub struct RebaseHooks {
    /// The first re-rendered sheet is left out of the census.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) skip_first_rerendered: bool,
    /// A census entry of the old shadow survives with a stale `has_cache`.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) stale_census_entry: bool,
    /// The session's `results_stripped` marks survive.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_results_stripped: bool,
    /// Sheets with removed or added census entries are copied, not scanned.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) ignore_disturbed: bool,
    /// The dependency graph is kept although the census ids changed.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_graph_always: bool,
    /// The rebuild fails (the save must then fail and change nothing).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fail: bool,
    /// A `full` plan fails just before `from_package`, after the core rebase (PR #623 n2).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fail_full: bool,
    /// A sheet's tree keeps a dirty flag.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_dirty: bool,
    /// The package is not rebased: the old original and spans stay.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_old_package: bool,
    /// The registries stay as the session left them (active, with their lookups).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_registries: bool,
    /// The census keeps the old shadow's `cm` blocks (a stale cm index).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_stale_cm_set: bool,
    /// The metadata part is not read again: sheets scanned afresh read their
    /// `cm` against the old blocks.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) skip_metadata_rebuild: bool,
    /// The deleted sheet ids stay (the next sheet id would skip them).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_removed_sheet_ids: bool,
    /// The comment GUIDs, the VML block high-water mark and the object
    /// bookkeeping stay as the session left them (C6h).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_comment_state: bool,
    /// The table id high-water mark and the table-name registry stay as the
    /// session left them (C6i).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_table_registry: bool,
    /// The media (dedupe) index and the shape-id marks stay as the session left
    /// them (C6j).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) keep_object_state: bool,
    /// ADR-0029 R1 mutant: a `full` plan is applied as a vouched one (the census
    /// reuse of `rebuild_derived`, no `from_package`).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) full_as_vouched: bool,
}

/// What [`Workbook::to_bytes_rebasable`] prepared: the core's rebase and the
/// parts the save re-rendered.
pub struct WorkbookRebase {
    rebase: Rebase,
    rerendered: HashSet<String>,
    replaced: HashSet<String>,
    /// ADR-0029 §1 outcome 2: the derived state cannot be vouched for, so it is built
    /// again by [`Workbook::from_package`] after the core rebase.
    pub(crate) full: bool,
    /// The detached worksheets taken as edited, not replaced ([`Workbook::views_only_original`]).
    #[cfg(any(test, feature = "test-support"))]
    views: HashSet<String>,
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Every rebase that took a views-only worksheet as edited also scans it and compares the
    /// census with the copied one (on in tests).
    pub static VERIFY_VIEWS_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Rebases that took a views-only worksheet as edited.
    pub static VIEWS_REBASED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// ADR-0029 §5: every plan is `full` (the full rebuild forced on every save that rebases).
    pub static FORCE_FULL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl WorkbookRebase {
    /// The output's archive id (ADR-0032 §3), which the rebase installs.
    pub(crate) fn archive_id(&self) -> ooxml_core::ArchiveId {
        self.rebase.archive_id()
    }
}

/// A save's output plan: the rebase, or the core's decline (the save then fails, ADR-0029).
pub(crate) type RebasePlan = std::result::Result<WorkbookRebase, RebaseDeclined>;

impl Workbook {
    /// A detached worksheet whose tree is the one `select_tab` alone staged from its original
    /// entry's parse (`views_only`, keyed by the tree's identity, ADR-0032 §5): its tree's source
    /// is the original text and only `sheetView/@tabSelected` and tracked edits differ, so the
    /// rebase takes it as an edited part, not a replaced one. A restage replaces the tree and a
    /// fork clones it (a new identity), and the core rebase gives the (dirty) tree a new identity
    /// too. `is_detached` is a safety net on top (a rebased part is not detached).
    pub fn views_only_original(&self, name: &str) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        let by_name = crate::mutant_hooks::on(crate::mutant_hooks::Hook::ViewsOnlyByName);
        #[cfg(not(any(test, feature = "test-support")))]
        let by_name = false;
        self.pkg.is_detached(name)
            && self.views_only.get(name).is_some_and(|id| self.pkg.parsed_part(name).is_some_and(|d| by_name || d.tree_id() == *id))
    }

    /// The parts whose bytes in the next output are not their original
    /// entry's: a tree with a dirty node, replaced bytes, or a detached part.
    pub fn rerendered_parts(&self) -> HashSet<String> {
        self.pkg
            .part_names()
            .filter(|n| match self.pkg.state(n) {
                Some(PartStateKind::Raw) | None => false,
                Some(PartStateKind::Parsed { dirty }) => dirty || self.pkg.is_detached(n),
                Some(PartStateKind::Replaced) => true,
            })
            .map(str::to_owned)
            .collect()
    }

    /// [`Self::to_bytes`] that also prepares [`Self::rebase_after_save`]: the
    /// same bytes, and the rebase or the core's [`RebaseDeclined`] (the caller
    /// fails the save then, ADR-0029 §4). A plan this module cannot vouch for is `full`
    /// (ADR-0029 §1). Changes nothing.
    ///
    /// `base` is the package's original bytes (the Journal's Base): a
    /// worksheet's relationships part that the save re-renders is vouched for
    /// when it differs from the Base's only in hyperlink relationships (C6g);
    /// without it such a part is not.
    pub fn to_bytes_rebasable_against(&self, base: Option<&Arc<[u8]>>) -> Result<(Arc<[u8]>, RebasePlan)> {
        self.check_poisoned()?;
        let rerendered = self.rerendered_parts();
        let (bytes, rebase) = self.pkg.to_bytes_rebasable()?;
        let replaced = self
            .pkg
            .part_names()
            .filter(|n| matches!(self.pkg.state(n), Some(PartStateKind::Replaced)) || (self.pkg.is_detached(n) && !self.views_only_original(n)))
            .map(str::to_owned)
            .collect();
        #[cfg(any(test, feature = "test-support"))]
        let views = self.pkg.part_names().filter(|n| self.views_only_original(n)).map(str::to_owned).collect();
        #[cfg(any(test, feature = "test-support"))]
        {
            use crate::journal::rebase::{Reason, note_reason};
            match &rebase {
                Err(_) => note_reason(Reason::CoreDeclined),
                Ok(_) if !self.can_rebase(&rerendered, base) => {
                    note_reason(Reason::CannotVouch);
                    let unvouched = self.unvouched_parts(&rerendered, base);
                    // the saves a worksheet's rels part alone kept from the rebase
                    if let [only] = unvouched.as_slice()
                        && only.contains("/_rels/sheet")
                    {
                        crate::journal::rebase::note_part("sheet rels alone");
                    }
                    crate::journal::rebase::note_set(&unvouched);
                    for n in unvouched {
                        crate::journal::rebase::note_part(&n);
                    }
                }
                Ok(_) => {}
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        let forced = FORCE_FULL.get();
        #[cfg(not(any(test, feature = "test-support")))]
        let forced = false;
        let plan = rebase.map(|rebase| WorkbookRebase {
            full: forced || !self.can_rebase(&rerendered, base),
            rebase,
            rerendered,
            replaced,
            #[cfg(any(test, feature = "test-support"))]
            views,
        });
        Ok((bytes, plan))
    }

    /// [`Self::to_bytes_rebasable_against`] with no Base.
    #[cfg(any(test, feature = "test-support"))]
    pub fn to_bytes_rebasable(&self) -> Result<(Arc<[u8]>, RebasePlan)> {
        self.to_bytes_rebasable_against(None)
    }

    /// Whether the state rebuilt for `rerendered` plus the state kept is what a
    /// fresh open of the output reads.
    fn can_rebase(&self, rerendered: &HashSet<String>, base: Option<&Arc<[u8]>>) -> bool {
        // what the census slices were taken from must be the plain case
        if self.poisoned.is_some() || self.census.block.is_some() || self.census.bx_any {
            return false;
        }
        self.unvouched_parts(rerendered, base).is_empty()
    }

    /// The re-rendered parts the rebase has no rebuilt state for (empty: all
    /// are known).
    fn unvouched_parts(&self, rerendered: &HashSet<String>, base: Option<&Arc<[u8]>>) -> Vec<String> {
        let Ok(rels) = self.pkg.relationships(&self.workbook_part) else {
            return rerendered.iter().cloned().collect();
        };
        let mut allowed: Vec<String> = vec![
            ooxml_core::opc::CONTENT_TYPES_PART.to_owned(),
            ooxml_core::opc::rels_part_name(None),
            self.workbook_part.clone(),
            ooxml_core::opc::rels_part_name(Some(&self.workbook_part)),
        ];
        for ty in [REL_STYLES, REL_SHARED_STRINGS] {
            if let Some(p) = rels.by_type(ty).next().and_then(|r| rels.resolve(r)) {
                allowed.push(self.pkg.part_name(&p).map_or(p, str::to_owned));
            }
        }
        // `xl/metadata.xml`: the census reads each `cm` against the part's
        // dynamic-array blocks. The part is known, and the census slices kept,
        // while every block the census was built against is still one in the
        // output (the edits only append blocks). Checked when the part or the
        // relationship that names it was re-rendered.
        let metadata = self.metadata_part(&rels);
        let rels_part = ooxml_core::opc::rels_part_name(Some(&self.workbook_part));
        let mut declined: Vec<String> = Vec::new();
        if metadata.as_ref().is_some_and(|m| rerendered.contains(m)) || rerendered.contains(&rels_part) {
            match &metadata {
                Some(m) if self.metadata_blocks_kept(Some(m)) => allowed.push(m.clone()),
                Some(m) => declined.push(m.clone()),
                None if self.metadata_blocks_kept(None) => {}
                None => declined.push(rels_part),
            }
        }
        // The chart-sheet bundle (C6f): a chart sheet, its drawing, the charts
        // the drawing holds and their relationships. Nothing derived reads them.
        allowed.extend(self.chartsheet_bundle());
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::VOUCH_EVERY_DRAWING.with(std::cell::Cell::get) {
            allowed.extend(rerendered.iter().filter(|n| n.starts_with("xl/drawings/") || n.starts_with("xl/charts/")).cloned());
        }
        // A worksheet's relationships part (C6g): only the hyperlink relationships
        // changed. Nothing derived reads them (the context reads the table,
        // pivot and query-table relationships, which are the Base's).
        allowed.extend(self.hyperlink_only_sheet_rels(rerendered, base));
        // The comment parts (C6h): the notes, the VML drawing, the threaded
        // comments and the persons. Nothing derived reads them (the comment,
        // shape and object bookkeeping is reset by every rebase).
        allowed.extend(self.comment_parts(&rels));
        // The table parts (C6i): the parts the worksheets' `table` relationships
        // name. The state read from them (the sheet contexts' table headers, the
        // id and name registry) is kept in step by the table edits, or reset by
        // every rebase, and equals a fresh open's.
        allowed.extend(self.table_parts());
        // The worksheets' drawings (C6j): the drawing a worksheet's `drawing`
        // relationship names, its relationships, and the media its `image`
        // relationships name. The state read from them (the media index, the
        // shape-id marks) is reset by every rebase and read again on first use.
        allowed.extend(self.drawing_parts());
        let sheet_parts: HashSet<&str> =
            self.sheets.iter().filter(|s| s.kind == SheetKind::Worksheet).filter_map(|s| s.part.as_deref()).collect();
        let mut out: Vec<String> = rerendered
            .iter()
            .filter(|n| !(sheet_parts.contains(n.as_str()) || allowed.iter().any(|a| a.eq_ignore_ascii_case(n))))
            .cloned()
            .collect();
        out.extend(declined);
        out
    }

    /// The relationships parts of worksheets that this save re-renders and
    /// whose relationships differ from the Base's only among those of type
    /// `hyperlink` (any hyperlink may be added, or gone; every other
    /// relationship is the Base's, Id, type, target and mode). A worksheet with no
    /// relationships part in the Base has the empty set there. Empty when the
    /// Base is unknown or unreadable, or a relationships part cannot be read.
    fn hyperlink_only_sheet_rels(&self, rerendered: &HashSet<String>, base: Option<&Arc<[u8]>>) -> Vec<String> {
        let Some(base) = base else { return Vec::new() };
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::NO_HYPERLINK_RELS.with(std::cell::Cell::get) {
            return Vec::new();
        }
        #[cfg(any(test, feature = "test-support"))]
        let vouch_any = crate::journal::rebase::VOUCH_ANY_SHEET_RELS.with(std::cell::Cell::get);
        #[cfg(not(any(test, feature = "test-support")))]
        let vouch_any = false;
        let mut out = Vec::new();
        let mut base_pkg: Option<Option<ooxml_core::Package>> = None;
        for part in self.sheets.iter().filter(|s| s.kind == SheetKind::Worksheet).filter_map(|s| s.part.as_deref()) {
            let rels_name = ooxml_core::opc::rels_part_name(Some(part));
            let Some(stored) = rerendered.iter().find(|n| n.eq_ignore_ascii_case(&rels_name)) else { continue };
            if vouch_any {
                out.push(stored.clone());
                continue;
            }
            let opened = base_pkg.get_or_insert_with(|| ooxml_core::Package::from_bytes_with(Arc::clone(base), self.pkg.parse_options()).ok());
            let Some(opened) = opened.as_ref() else { return Vec::new() };
            let (Ok(before), Ok(now)) = (opened.relationships(part), self.pkg.relationships(part)) else { continue };
            #[cfg(any(test, feature = "test-support"))]
            let before = if crate::journal::rebase::BASE_RELS_EMPTY.with(std::cell::Cell::get) {
                ooxml_core::opc::Relationships::empty(Some(part))
            } else {
                before
            };
            let others = |r: &ooxml_core::opc::Relationships| {
                let mut v: Vec<_> = r.iter().filter(|r| !is_family_rel(&r.rel_type)).cloned().collect();
                v.sort_by(|a, b| a.id.cmp(&b.id));
                v
            };
            if others(&before) == others(&now) {
                out.push(stored.clone());
            }
        }
        out
    }

    /// The comment parts as the output holds them: what each worksheet's
    /// `comments`, `vmlDrawing` and `threadedComment` relationships name, and
    /// the workbook's `person` part (`workbook_rels`), each only when the part
    /// has the content type its relationship promises (a relationship alone
    /// names no comment part: PR #546 review m1). A relationship that does not
    /// resolve to a part of the package names nothing.
    fn comment_parts(&self, workbook_rels: &ooxml_core::opc::Relationships) -> Vec<String> {
        let mut out = Vec::new();
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::NO_COMMENT_PARTS.with(std::cell::Cell::get) {
            return out;
        }
        let mut name = |rels: &ooxml_core::opc::Relationships, types: &[(&str, &str)]| {
            for (ty, content_type) in types {
                out.extend(self.named_parts(rels, ty, content_type));
            }
        };
        name(workbook_rels, &[(REL_PERSON, threads::PERSON_TYPE)]);
        for part in self.sheets.iter().filter(|s| s.kind == SheetKind::Worksheet).filter_map(|s| s.part.as_deref()) {
            if let Ok(rels) = self.pkg.relationships(part) {
                name(&rels, &[(REL_NOTES, NOTES_TYPE), (REL_VML, vml::CONTENT_TYPE), (REL_THREADED, threads::TYPE)]);
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::VOUCH_EVERY_OBJECT_PART.with(std::cell::Cell::get) {
            out.extend(self.pkg.part_names().filter(|n| n.starts_with("xl/drawings/")).map(str::to_owned));
        }
        out
    }

    /// The parts `rels` names by relationships of type `ty` that exist in the
    /// package and have content type `content_type`, under their stored names.
    fn named_parts(&self, rels: &ooxml_core::opc::Relationships, ty: &str, content_type: &str) -> Vec<String> {
        rels.by_type(ty)
            .filter_map(|r| rels.resolve(r))
            .filter(|p| self.pkg.contains(p))
            .filter(|p| self.content_type_matches(p, content_type))
            .map(|p| self.pkg.part_name(&p).map_or(p, str::to_owned))
            .collect()
    }

    fn content_type_matches(&self, part: &str, content_type: &str) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::IGNORE_CONTENT_TYPES.with(std::cell::Cell::get) {
            return true;
        }
        self.pkg.content_type(part) == Some(content_type)
    }

    /// The table parts as the output holds them: what each worksheet's `table`
    /// relationships name, when the part has the table content type.
    fn table_parts(&self) -> Vec<String> {
        let mut out = Vec::new();
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::NO_TABLE_PARTS.with(std::cell::Cell::get) {
            return out;
        }
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::VOUCH_EVERY_TABLE_PART.with(std::cell::Cell::get) {
            return self.pkg.part_names().filter(|n| n.starts_with("xl/tables/")).map(str::to_owned).collect();
        }
        for part in self.sheets.iter().filter(|s| s.kind == SheetKind::Worksheet).filter_map(|s| s.part.as_deref()) {
            if let Ok(rels) = self.pkg.relationships(part) {
                out.extend(self.named_parts(&rels, REL_TABLE, TABLE_TYPE));
            }
        }
        out
    }

    /// The worksheets' drawings as the output holds them: the drawing each
    /// worksheet's `drawing` relationship names (when it has the drawing content
    /// type), that drawing's relationships part, and the media (parts of an
    /// `image/*` content type) its `image` relationships name. A relationship
    /// that does not resolve to a part of the package names nothing. A chart a
    /// drawing holds is not vouched (a worksheet's chart takes the full rebuild), nor
    /// is a media part only a VML drawing (a header picture) or a sheet's
    /// background `image` relationship names.
    fn drawing_parts(&self) -> Vec<String> {
        let mut out = Vec::new();
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::NO_DRAWING_PARTS.with(std::cell::Cell::get) || std::env::var_os("OOXML_NO_DRAWING_PARTS").is_some() {
            return out;
        }
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::VOUCH_EVERY_MEDIA_PART.with(std::cell::Cell::get) {
            out.extend(self.pkg.part_names().filter(|n| n.starts_with("xl/media/")).map(str::to_owned));
        }
        for part in self.sheets.iter().filter(|s| s.kind == SheetKind::Worksheet).filter_map(|s| s.part.as_deref()) {
            let Ok(rels) = self.pkg.relationships(part) else { continue };
            for drawing in self.named_parts(&rels, REL_DRAWING, DRAWING_TYPE) {
                if let Ok(drels) = self.pkg.relationships(&drawing) {
                    out.push(ooxml_core::opc::rels_part_name(Some(&drawing)));
                    out.extend(
                        drels
                            .by_type(REL_IMAGE)
                            .filter_map(|r| drels.resolve(r))
                            .filter(|p| self.pkg.contains(p))
                            .filter(|p| self.is_image_part(p))
                            .map(|p| self.pkg.part_name(&p).map_or(p, str::to_owned)),
                    );
                }
                out.push(drawing);
            }
        }
        out
    }

    fn is_image_part(&self, part: &str) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::IGNORE_CONTENT_TYPES.with(std::cell::Cell::get) {
            return true;
        }
        self.pkg.content_type(part).and_then(|ty| ty.split_once('/')).is_some_and(|(kind, _)| kind.eq_ignore_ascii_case("image"))
    }

    /// The parts of the chart sheets' bundles, as the output holds them: each
    /// chart sheet's part and relationships, the drawing its `drawing`
    /// relationship names and that drawing's relationships, and the charts the
    /// drawing's `chart` relationships name. A relationship part that cannot be
    /// read leaves the rest of that sheet's bundle out (so it stays unvouched).
    fn chartsheet_bundle(&self) -> Vec<String> {
        let mut out = Vec::new();
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::NO_CHARTSHEET_BUNDLE.with(std::cell::Cell::get) {
            return out;
        }
        for s in self.sheets.iter().filter(|s| s.kind == SheetKind::Chartsheet) {
            let Some(sheet) = s.part.as_deref() else { continue };
            let Ok(rels) = self.pkg.relationships(sheet) else { continue };
            out.push(sheet.to_owned());
            out.push(ooxml_core::opc::rels_part_name(Some(sheet)));
            for drawing in rels.by_type(REL_DRAWING).filter_map(|r| rels.resolve(r)).filter(|d| self.pkg.contains(d)) {
                let Ok(drels) = self.pkg.relationships(&drawing) else { continue };
                out.push(ooxml_core::opc::rels_part_name(Some(&drawing)));
                out.extend(drels.by_type(REL_CHART).filter_map(|r| drels.resolve(r)).filter(|c| self.pkg.contains(c)));
                out.push(drawing);
            }
        }
        out
    }

    /// The part the workbook's `sheetMetadata` relationship names, as a fresh
    /// open resolves it (the first such relationship, when the part exists).
    fn metadata_part(&self, rels: &ooxml_core::opc::Relationships) -> Option<String> {
        rels.by_type(REL_METADATA)
            .next()
            .and_then(|r| rels.resolve(r))
            .filter(|p| self.pkg.contains(p))
            .map(|p| self.pkg.part_name(&p).map_or(p, str::to_owned))
    }

    /// Whether every `cm` block the census was read against is still a
    /// dynamic-array block of the part `m` as the output will hold it (and the
    /// part reads at all). Then each census entry's `dynamic` flag is what a
    /// scan of the output reads; a block that was removed or changed would
    /// make a kept slice stale.
    fn metadata_blocks_kept(&self, m: Option<&str>) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if crate::journal::rebase::SKIP_METADATA_CHECK.with(std::cell::Cell::get) {
            return true;
        }
        let Some(m) = m else {
            return self.census.dynamic_cms.is_empty();
        };
        let Ok(bytes) = self.pkg.read_part(m) else {
            return false;
        };
        crate::census::dynamic_array_cms(&bytes).is_ok_and(|now| self.census.dynamic_cms.is_subset(&now))
    }

    /// Makes the output of [`Self::to_bytes_rebasable`] the workbook's original
    /// and brings the derived state to what a fresh open of it reads (see the
    /// module doc).
    ///
    /// A `full` plan (ADR-0029 §1, outcome 2) builds the derived state with
    /// [`Workbook::from_package`] on the rebased package, as `open` does.
    ///
    /// # Errors
    ///
    /// An error before the core rebase changes nothing. An error after it
    /// poisons the workbook (the package and the derived state may disagree):
    /// the caller replaces it (the Journal fails the save and replays the old Base).
    pub fn rebase_after_save(&mut self, plan: WorkbookRebase, hooks: &RebaseHooks) -> Result<()> {
        #[cfg(any(test, feature = "test-support"))]
        let WorkbookRebase { rebase, rerendered, replaced, full, views } = plan;
        #[cfg(not(any(test, feature = "test-support")))]
        let WorkbookRebase { rebase, rerendered, replaced, full } = plan;
        #[cfg(any(test, feature = "test-support"))]
        if hooks.fail {
            return Err(Error::Malformed("rebase: injected failure".into()));
        }
        #[cfg(any(test, feature = "test-support"))]
        let skip_core = hooks.keep_old_package;
        #[cfg(not(any(test, feature = "test-support")))]
        let skip_core = false;
        if !skip_core {
            self.pkg.rebase_after_save(rebase)?;
        }
        #[cfg(any(test, feature = "test-support"))]
        let full = full && !hooks.full_as_vouched;
        if full {
            #[cfg(any(test, feature = "test-support"))]
            if hooks.fail_full {
                return self.rebuild_from_package(true);
            }
            return self.rebuild_from_package(false);
        }
        #[cfg(any(test, feature = "test-support"))]
        let r = self.rebuild_derived(&rerendered, &replaced, &views, hooks);
        #[cfg(not(any(test, feature = "test-support")))]
        let r = self.rebuild_derived(&rerendered, &replaced, hooks);
        if let Err(e) = r {
            let why = format!("rebuilding after a save failed: {e}");
            self.poisoned = Some(why.clone());
            return Err(Error::Poisoned(why));
        }
        Ok(())
    }

    /// ADR-0029 §1 outcome 2: the workbook becomes `from_package` of its rebased
    /// package. The package is moved out behind a placeholder (the blank template);
    /// on an error the workbook is poisoned, so the placeholder is never edited or
    /// saved, and the Journal replaces the whole shadow. `fail` is a test fault
    /// just before `from_package`.
    fn rebuild_from_package(&mut self, fail: bool) -> Result<()> {
        let r = Package::from_bytes(crate::workbook::TEMPLATE).map_err(Error::from).and_then(|placeholder| {
            let pkg = std::mem::replace(&mut self.pkg, placeholder);
            if fail {
                return Err(Error::Malformed("rebase: injected failure before from_package".into()));
            }
            Workbook::from_package(pkg)
        });
        match r {
            Ok(mut wb) => {
                // ADR-0032 §3: the memo moves to the rebuilt workbook (its texts are the same)
                wb.text_memo = std::mem::take(&mut self.text_memo);
                *self = wb;
                Ok(())
            }
            Err(e) => {
                let why = format!("rebuilding after a save failed: {e}");
                self.poisoned = Some(why.clone());
                Err(Error::Poisoned(why))
            }
        }
    }

    fn rebuild_derived(
        &mut self,
        rerendered: &HashSet<String>,
        replaced: &HashSet<String>,
        #[cfg(any(test, feature = "test-support"))] views: &HashSet<String>,
        hooks: &RebaseHooks,
    ) -> Result<()> {
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = hooks;
        let rels = self.pkg.relationships(&self.workbook_part)?;
        let sst_part = rels
            .by_type(REL_SHARED_STRINGS)
            .next()
            .and_then(|r| rels.resolve(r))
            .filter(|p| self.pkg.contains(p))
            .map(|p| self.pkg.part_name(&p).map_or(p, str::to_owned));
        // `keep_shared_strings = false` rereads the cache from the output. Keeping
        // it when `sst` was re-rendered would be equivalent today (review pr534
        // m2): `compact_sst` and the apply path maintain the cache to what the
        // output holds. It would matter if a re-render of `sst` changed an entry
        // those two do not track (the cache would then disagree with a fresh open).
        let keep_shared_strings = sst_part.as_ref().is_none_or(|p| !rerendered.contains(p));
        #[cfg(any(test, feature = "test-support"))]
        let skip = hooks
            .skip_first_rerendered
            .then(|| self.sheets.iter().position(|s| s.part.as_ref().is_some_and(|p| rerendered.contains(p))))
            .flatten();
        #[cfg(not(any(test, feature = "test-support")))]
        let skip = None;
        #[cfg(any(test, feature = "test-support"))]
        let (keep_results_stripped, ignore_disturbed) = (hooks.keep_results_stripped, hooks.ignore_disturbed);
        #[cfg(not(any(test, feature = "test-support")))]
        let (keep_results_stripped, ignore_disturbed) = (false, false);
        // the census ids stay what they were (so the graph stays valid) when
        // no sheet was scanned again.
        // `!sheet_replaced` is defensive and equivalent today (review pr534 m1,
        // round 2): the graph can be alive together with a replaced sheet (it is
        // rebuilt lazily by `graph()` after a structural op, and a later value
        // write leaves `replaced` set, the graph alive and `disturbed` empty).
        // It is still harmless to keep, because `rebuild_with_empty` took the
        // census again in document order with dense ids, and with `disturbed`
        // empty nothing changed it since, so the rescan below assigns the same
        // order and the same ids and the graph's ids stay valid. It would matter
        // once something changed the census without marking `disturbed`.
        let sheet_replaced = self.sheets.iter().any(|s| s.part.as_deref().is_some_and(|p| replaced.contains(p)));
        #[cfg(any(test, feature = "test-support"))]
        let keep_graph_always = hooks.keep_graph_always;
        #[cfg(not(any(test, feature = "test-support")))]
        let keep_graph_always = false;
        let keep_graph = keep_graph_always || (self.census.disturbed.is_empty() && !sheet_replaced);
        #[cfg(any(test, feature = "test-support"))]
        let old_cms = self.census.dynamic_cms.clone();
        #[cfg(any(test, feature = "test-support"))]
        let stale_dynamic_cms = hooks.skip_metadata_rebuild.then(|| old_cms.clone());
        #[cfg(not(any(test, feature = "test-support")))]
        let stale_dynamic_cms = None;
        let reuse = CensusReuse {
            old: &self.census,
            old_sheets: &self.sheets,
            replaced,
            keep_results_stripped,
            ignore_disturbed,
            keep_shared_strings,
            skip,
            stale_dynamic_cms,
            old_of: None,
            moved: None,
        };
        let l = crate::workbook::Loaded::load(&mut self.pkg, self.sheets.is_empty(), Some(&reuse))?;
        // the census the views-only worksheets were copied into equals one that scans them
        #[cfg(any(test, feature = "test-support"))]
        if !views.is_empty() {
            VIEWS_REBASED.set(VIEWS_REBASED.get() + 1);
        }
        #[cfg(any(test, feature = "test-support"))]
        if !views.is_empty() && VERIFY_VIEWS_ONLY.get() {
            let all: HashSet<String> = replaced.union(views).cloned().collect();
            let scanned = crate::workbook::Loaded::load(&mut self.pkg, self.sheets.is_empty(), Some(&CensusReuse { replaced: &all, ..reuse }))?;
            let (a, b) = (format!("{:?}", l.census.cells), format!("{:?}", scanned.census.cells));
            assert!(a == b, "a views-only sheet's copied census differs from a scan:\n copied:  {a}\n scanned: {b}");
            let (a, b) = (crate::workbook::census_dump(&l.census), crate::workbook::census_dump(&scanned.census));
            assert!(a == b, "a views-only sheet's copied census index differs from a scan:\n copied:  {a}\n scanned: {b}");
        }
        self.workbook_part = l.workbook_part;
        self.sheets = l.sheets;
        self.first_visible = l.first_visible;
        if !keep_shared_strings {
            self.shared_strings = l.shared_strings;
        }
        self.census = l.census;
        #[cfg(any(test, feature = "test-support"))]
        if hooks.keep_stale_cm_set {
            self.census.dynamic_cms = old_cms;
        }
        self.env = l.env;
        self.calc = l.calc;
        self.calc_chain = l.calc_chain;
        // what a fresh open starts with
        #[cfg(any(test, feature = "test-support"))]
        let keep_comment_state = hooks.keep_comment_state;
        #[cfg(not(any(test, feature = "test-support")))]
        let keep_comment_state = false;
        let kept_comments = keep_comment_state.then(|| (self.comment_guids.clone(), self.vml_block_high, self.objects.clone()));
        self.comment_guids.clear();
        self.comment_guids_scanned = false;
        self.vml_block_high = None;
        self.scalar_guard_cache = Default::default();
        if !keep_graph {
            self.graph = None;
        }
        // The registries are what `compact_sst` and `compact_styles` left: each
        // is a fresh activation of the output (their contract, oracles 12 and
        // 13), so they are kept, and a scan of every sheet is not paid again by
        // the next session's first write (the white-box comparison checks the
        // lookups against a fresh open's).
        #[cfg(any(test, feature = "test-support"))]
        if hooks.keep_registries
            && let Ok(Some(mut reg)) = crate::registry::strings::SharedStrings::activate(self)
        {
            reg.poison_lookup();
            self.registries.strings = Some(reg);
        }
        self.style_sensitive = None;
        self.structural_calc = None;
        #[cfg(any(test, feature = "test-support"))]
        let keep_removed = hooks.keep_removed_sheet_ids;
        #[cfg(not(any(test, feature = "test-support")))]
        let keep_removed = false;
        if !keep_removed {
            self.removed_sheet_ids.clear();
        }
        #[cfg(any(test, feature = "test-support"))]
        let kept_tables = hooks.keep_table_registry.then(|| (self.table_high_water, self.table_names.clone()));
        // an accumulator a fresh open starts at 0; the names are read again (a new generation)
        self.table_high_water = 0;
        #[cfg(any(test, feature = "test-support"))]
        if let Some((high, names)) = kept_tables {
            (self.table_high_water, self.table_names) = (high, names);
        }
        #[cfg(any(test, feature = "test-support"))]
        let kept_objects = hooks.keep_object_state.then(|| self.objects.clone());
        self.objects = Default::default();
        #[cfg(any(test, feature = "test-support"))]
        if let Some(objects) = kept_objects {
            self.objects = objects;
        }
        if let Some((guids, high, objects)) = kept_comments {
            (self.comment_guids, self.vml_block_high, self.objects) = (guids, high, objects);
        }
        if let Some(i) = self.first_visible {
            self.load_context(i)?;
        }
        #[cfg(any(test, feature = "test-support"))]
        {
            let first = self.census.alive().next().map(|(f, _)| f);
            if hooks.stale_census_entry
                && let Some(fid) = first
                && let Some(Some(c)) = self.census.cells.get_mut(fid)
            {
                c.has_cache = !c.has_cache;
            }
            if hooks.keep_dirty
                && let Some(p) = self.sheets.iter().find_map(|s| s.part.clone())
            {
                self.pkg.xml_part_mut(&p)?.force_rerender();
            }
        }
        Ok(())
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl WorkbookRebase {
    #[doc(hidden)]
    pub fn ts_full(&self) -> bool {
        self.full
    }
    #[doc(hidden)]
    pub fn ts_full_mut(&mut self) -> &mut bool {
        &mut self.full
    }
}

// ADR-0040 D3.3: constructor for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl<'a> CensusReuse<'a> {
    #[doc(hidden)]
    #[expect(clippy::too_many_arguments)]
    pub fn ts_new(old: &'a Census, old_sheets: &'a [SheetEntry], replaced: &'a HashSet<String>, keep_results_stripped: bool, ignore_disturbed: bool, keep_shared_strings: bool, skip: Option<usize>, stale_dynamic_cms: Option<HashSet<u32>>, old_of: Option<&'a [Option<usize>]>, moved: Option<&'a crate::sheet_ops::grid::RowMove>) -> Self {
        Self { old, old_sheets, replaced, keep_results_stripped, ignore_disturbed, keep_shared_strings, skip, stale_dynamic_cms, old_of, moved }
    }
}
