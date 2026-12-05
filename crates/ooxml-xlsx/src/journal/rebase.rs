//! ADR-0024 C6a: the rebase after a save, by the ADR's named fallback
//! (§7.4 C6): reparse only the parts Layer 2 re-rendered from the output,
//! rebuild those sheets' census as at open, make the output the Package's
//! original, and keep what the save did not touch. It stays in `ooxml-xlsx`.
//!
//! What it keeps: the census slice, the context (merges, table headers) and
//! the row index of every sheet whose part the save did not re-render. What it
//! rebuilds: a fresh `Package` over the output (so every dirty flag is clear
//! and Layer 1 raw-copies from the output), the workbook-level state (sheet
//! list, names, calculation state, shared strings, as at open), the census
//! slice of each re-rendered sheet (from its reparsed tree), and those
//! sheets' contexts and indexes (lazily, as at open). The dependency graph is
//! dropped (rebuilt on first use) and the registries are inactive again.
//! `ooxml-core` has no way to hand a parsed tree to another `Package`, so a
//! kept sheet's tree is reparsed from the output, which keeps "a context
//! implies a parsed tree"; a sheet the session never parsed stays unparsed.
//!
//! Anything the rebase cannot show equals a fresh open of the output (a part
//! other than the sheets, the workbook, its relationships, `[Content_Types]`,
//! `styles` and `sharedStrings` was re-rendered; the part list or the sheet
//! list changed; the old census holds a block or a `bx` formula) is refused
//! with `Ok(None)`, and so is any error: the caller reopens the output.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ooxml_core::{Package, PartStateKind};

use crate::census::{Census, SheetEntry, SheetKind};
use crate::error::Result;
use crate::index::SheetIndex;
use crate::workbook::{REL_SHARED_STRINGS, SheetContext, Workbook};

const REL_STYLES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";

/// The census slices a rebase copies instead of scanning.
pub(crate) struct CensusReuse<'a> {
    pub(crate) old: &'a Census,
    pub(crate) old_sheets: &'a [SheetEntry],
    pub(crate) rerendered: &'a HashSet<String>,
    /// Test mutant: this re-rendered sheet is left out of the rebuilt census.
    pub(crate) skip: Option<usize>,
}

impl CensusReuse<'_> {
    /// The new sheet list names the same part, of the same kind, at every index.
    pub(crate) fn same_sheets(&self, sheets: &[SheetEntry]) -> bool {
        self.old_sheets.len() == sheets.len()
            && self
                .old_sheets
                .iter()
                .zip(sheets)
                .all(|(a, b)| a.part == b.part && a.kind == b.kind)
    }

    pub(crate) fn is_clean(&self, part: &str) -> bool {
        !self.rerendered.contains(part)
    }

    pub(crate) fn skipped(&self, sheet: usize) -> bool {
        self.skip == Some(sheet)
    }

    /// The old census of one sheet: its formula cells in id order, its `vm`
    /// cells and its implicit-reference flag.
    pub(crate) fn copy_sheet(&self, sheet: usize, census: &mut Census) {
        for (_, c) in self.old.alive().filter(|(_, c)| c.sheet == sheet) {
            census.push(c.clone());
        }
        census.vm_cells.extend(
            self.old
                .vm_cells
                .iter()
                .filter(|(s, _)| *s == sheet)
                .copied(),
        );
        if self.old.implicit_references.contains(&sheet) {
            census.implicit_references.insert(sheet);
        }
    }
}

/// Test switches inside the rebase (the mutants of the C6a ledger).
#[derive(Default)]
pub(crate) struct RebaseHooks {
    /// The first re-rendered sheet is left out of the census (a part the rebase skips).
    #[cfg(test)]
    pub(crate) skip_first_rerendered: bool,
    /// A census entry of the old shadow survives with a stale `has_cache`.
    #[cfg(test)]
    pub(crate) stale_census_entry: bool,
    /// The rebuild fails (the save must then fall back to the reopen).
    #[cfg(test)]
    pub(crate) fail: bool,
    /// A sheet's tree keeps a dirty flag.
    #[cfg(test)]
    pub(crate) keep_dirty: bool,
    /// The old `Package` stays the shadow's.
    #[cfg(test)]
    pub(crate) keep_old_package: bool,
}

/// A rebased workbook, before the kept sheets are moved over.
pub(crate) struct Rebased {
    wb: Workbook,
    /// The sheets whose context and index move from the old shadow.
    adopt: Vec<usize>,
    #[cfg(test)]
    keep_old_package: bool,
}

impl Rebased {
    pub(crate) fn workbook_mut(&mut self) -> &mut Workbook {
        &mut self.wb
    }
}

impl Workbook {
    /// The parts whose bytes in the next output are not their original
    /// entry's: a tree with a dirty node, replaced bytes, or a detached part.
    pub(crate) fn rerendered_parts(&self) -> HashSet<String> {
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

    /// Everything fallible about a rebase onto `output`, with `self` untouched.
    /// `Ok(None)` and `Err` both mean: reopen the output instead.
    pub(crate) fn rebase_build(
        &self,
        output: &Arc<[u8]>,
        rerendered: &HashSet<String>,
        hooks: &RebaseHooks,
    ) -> Result<Option<Rebased>> {
        #[cfg(test)]
        if hooks.fail {
            return Err(crate::error::Error::Malformed(
                "rebase: injected failure".into(),
            ));
        }
        // what the census slices were taken from must be the plain case
        if self.poisoned.is_some() || self.census.block.is_some() || self.census.bx_any {
            return Ok(None);
        }
        let mut pkg = Package::from_bytes(output.clone())?;
        // the save changed no part's name or place
        if !pkg.part_names().eq(self.pkg.part_names())
            || pkg.main_document_part().as_deref() != Some(self.workbook_part.as_str())
        {
            return Ok(None);
        }
        let rels = pkg.relationships(&self.workbook_part)?;
        let mut allowed: Vec<String> = vec![
            ooxml_core::opc::CONTENT_TYPES_PART.to_owned(),
            ooxml_core::opc::rels_part_name(None),
            self.workbook_part.clone(),
            ooxml_core::opc::rels_part_name(Some(&self.workbook_part)),
        ];
        for ty in [REL_STYLES, REL_SHARED_STRINGS] {
            if let Some(p) = rels.by_type(ty).next().and_then(|r| rels.resolve(r)) {
                allowed.push(pkg.part_name(&p).map_or(p, str::to_owned));
            }
        }
        let sheet_parts: HashSet<&str> = self
            .sheets
            .iter()
            .filter(|s| s.kind == SheetKind::Worksheet)
            .filter_map(|s| s.part.as_deref())
            .collect();
        let outside = |n: &String| {
            !(sheet_parts.contains(n.as_str()) || allowed.iter().any(|a| a.eq_ignore_ascii_case(n)))
        };
        if rerendered.iter().any(outside) {
            return Ok(None);
        }
        #[cfg(not(test))]
        let _ = hooks;
        #[cfg(test)]
        let skip = hooks
            .skip_first_rerendered
            .then(|| {
                self.sheets
                    .iter()
                    .position(|s| s.part.as_ref().is_some_and(|p| rerendered.contains(p)))
            })
            .flatten();
        #[cfg(not(test))]
        let skip = None;
        // the re-rendered sheets are parsed once: the census is read off the
        // tree and the index is built on it
        for s in &self.sheets {
            if let Some(p) = s
                .part
                .as_deref()
                .filter(|p| s.kind == SheetKind::Worksheet && rerendered.contains(*p))
            {
                pkg.xml_part(p)?;
            }
        }
        let reuse = CensusReuse {
            old: &self.census,
            old_sheets: &self.sheets,
            rerendered,
            skip,
        };
        let mut wb = Workbook::load_package_with(pkg, self.sheets.is_empty(), Some(&reuse))?;
        // a kept sheet's tree is reparsed, so a context never lacks its tree
        let mut adopt = Vec::new();
        for (i, s) in self.sheets.iter().enumerate() {
            let Some(part) = s.part.as_deref() else {
                continue;
            };
            let kept = self.contexts.contains_key(&i) && reuse.is_clean(part);
            if kept {
                wb.pkg.xml_part(part)?;
                adopt.push(i);
            }
        }
        if let Some(i) = wb.first_visible
            && !adopt.contains(&i)
        {
            wb.load_context(i)?;
        }
        #[cfg(test)]
        {
            let first = wb.census.alive().next().map(|(f, _)| f);
            if hooks.stale_census_entry
                && let Some(fid) = first
                && let Some(Some(c)) = wb.census.cells.get_mut(fid)
            {
                c.has_cache = !c.has_cache;
            }
            if hooks.keep_dirty
                && let Some(p) = wb.sheets.iter().find_map(|s| s.part.clone())
            {
                wb.pkg.xml_part_mut(&p)?.force_rerender();
            }
        }
        Ok(Some(Rebased {
            wb,
            adopt,
            #[cfg(test)]
            keep_old_package: hooks.keep_old_package,
        }))
    }

    /// Moves the kept sheets' contexts and indexes over; nothing here can fail.
    pub(crate) fn finish_rebase(&mut self, r: Rebased) -> Workbook {
        let Rebased {
            mut wb,
            adopt,
            #[cfg(test)]
            keep_old_package,
        } = r;
        let mut contexts: HashMap<usize, SheetContext> = std::mem::take(&mut self.contexts);
        let mut indexes: HashMap<usize, SheetIndex> = std::mem::take(&mut self.indexes);
        for i in adopt {
            if let Some(c) = contexts.remove(&i) {
                wb.contexts.insert(i, c);
            }
            if let Some(x) = indexes.remove(&i) {
                wb.indexes.insert(i, x);
            }
        }
        #[cfg(test)]
        if keep_old_package {
            std::mem::swap(&mut wb.pkg, &mut self.pkg);
        }
        wb
    }
}

#[cfg(test)]
thread_local! {
    /// `(rebased, fell back to a reopen)` saves on this thread.
    pub(crate) static OUTCOMES: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
}

#[cfg(test)]
pub(crate) fn note_outcome(rebased: bool) {
    OUTCOMES.with(|c| {
        let (a, b) = c.get();
        c.set(if rebased { (a + 1, b) } else { (a, b + 1) });
    });
}
