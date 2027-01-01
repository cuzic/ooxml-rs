//! Phase3 sheet operations on opened workbooks (ADR-0009): add, move,
//! hide/unhide, tab colour, rename, delete.
//!
//! Every operation is **one** `ooxml-core` registry transaction
//! ([`RegistryPlan`]): each part it changes is a staged clone carrying all of
//! that part's changes (sheet list, names, views, Phase1 cache stripping,
//! `calcPr`, rewritten formulas), together with the part additions and the
//! closed-set removal. Nothing in the package changes until the plan is
//! applied; a refusal leaves it byte-identical. After apply, every index
//! (census, sheet list, names) is rebuilt from the package; a failed rebuild
//! poisons the workbook (ADR-0009 §2).

mod app_xml;
pub mod copy_sheet;
pub mod grid;
mod names;
mod name_edit;

mod scan;
#[cfg(any(test, feature = "test-support"))]
pub use scan::prefilter_mode;
mod rename_spelling;
mod table_rename;
mod vba;
#[cfg(test)]
mod structural_calc_tests;
#[cfg(test)]
mod scan_prefilter_tests;
#[cfg(test)]
mod delete_prefilter_tests;
#[cfg(test)]
mod select_tab_tests;
#[cfg(test)]
mod copy_sheet_tests;
#[cfg(test)]
mod drop_emptied_rows_tests;

/// The one sheet-prefix quoting rule (ADR-0009 §6 "Quoting"), shared by
/// every writer of `Sheet!` prefixes (issue #112).
pub(crate) use names::quote_sheet;

use std::collections::{BTreeMap, HashSet};

use ooxml_core::opc::TargetMode;
use ooxml_core::{ElementSpec, LensMut, Package, PartNameRequest, RegistryPlan, Target, XmlDocument};
use ooxml_schema::sml::{self, SheetStateValues};

use crate::census::{FKind, SheetKind};
use crate::charts::{CHARTSHEET_ROOT, Chart, ChartSheet};
use crate::defined_names::{is_builtin, raw_defined_names};
use crate::CellIndex;
use crate::edit::{set_full_calc_on_load, strip_cells};
use crate::error::{Error, Result};
use crate::formula::lexer::{Prefix, TokKind, lex};
use crate::formula::precedents::{Rect, fold};
use crate::reference::{MAX_COLS, MAX_ROWS};
use crate::workbook::{CalcPolicy, REL_CALC_CHAIN, REL_CHARTSHEET, REL_WORKSHEET, Workbook};
use app_xml::Listed;
use names::{PrefixEdit, Unrewritable, rewrite_formula, rewrite_location, validate_sheet_name};
use crate::locations::{self, PartKind, Rule, Syntax};
use scan::scan_part;

const CT_CHARTSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml";
const CT_WORKSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const REL_REVISIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/revisionHeaders";
const CT_CHART: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const CT_ACTIVEX: &str = "application/vnd.ms-office.activeX";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A new worksheet's content (the embedded template's sheet, not selected).
const NEW_SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><dimension ref="A1"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="{h}"/><sheetData/><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#;

/// Relationship types (last URI segment) a deleted worksheet's parts may
/// have and that go with it (ADR-0009 §5 cascade table).
const CASCADE: &[&str] = &[
    "printerSettings",
    "comments",
    "vmlDrawing",
    "threadedComment",
    "table",
    "tableSingleCells",
    "customProperty",
    "image",
    "drawing",
    "chart",
    "chartStyle",
    "chartColorStyle",
    "chartUserShapes",
];

/// A sheet's visibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetState {
    /// Shown as a tab.
    Visible,
    /// Hidden; the user can unhide it.
    Hidden,
    /// Hidden; only code can unhide it.
    VeryHidden,
}

/// One place a rename or delete rewrote (returned for auditing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewrittenLocation {
    /// The part.
    pub part: String,
    /// Where in it (`B2 formula`, `definedName Foo`, `hyperlink A1`,
    /// `relationship rId3`).
    pub location: String,
    /// The text before.
    pub before: String,
    /// The text after.
    pub after: String,
}

/// What one structural op decided about calculation state, handed back for
/// the Journal's save to apply once (ADR-0024 §4.2 `StructuralCalc`, C3c).
/// Recorded under every policy by [`Workbook::take_structural_calc`]'s
/// producers (the row/column ops and `add_sheet`, `move_sheet`,
/// `rename_sheet`, `delete_sheet`, `copy_sheet`); `Err` and no-op calls
/// record nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StructuralCalc {
    /// The cells the op's own ADR strips sequentially (ADR-0018 §3.7;
    /// ADR-0009 §12), as (sheet, cell) in the coordinates **before** the
    /// op: the cells `plan_strip` finds holding a cache. Empty under
    /// `KeepStaleCaches` without `validate_strips` (no plan runs there).
    /// `delete_sheet` leaves out the deleted sheet's own cells.
    /// The `copy_sheet` record omits new-sheet cells, which have no pre-op
    /// coordinates. The copy plan strips their caches directly.
    pub(crate) strips: Vec<(usize, CellIndex)>,
    /// The op meets its ADR's condition for removing `calcChain.xml`: a
    /// formula cell moved or deleted (ADR-0018 §3.7), or `delete_sheet`.
    /// `copy_sheet` also invalidates the chain when it adds formula cells.
    pub(crate) removes_calc_chain: bool,
    /// The op meets its ADR's `fullCalcOnLoad` condition: any formula among
    /// its dependents, cached or not. Raw: manual mode and an already-set
    /// flag are applied at the save.
    pub(crate) needs_full_calc: bool,
    /// `t="s"` cells the op deleted (`sst/@count`, R4).
    pub(crate) sst_cells_removed: u64,
    /// `copy_sheet` only: the strips on the new sheet, in its coordinates
    /// (ADR-0031 §6.2). Empty for every other op.
    pub(crate) copy_strips: Vec<CellIndex>,
}

/// What [`Workbook::invalidate`] decided.
#[derive(Default)]
struct Invalidated {
    strips: Vec<(usize, CellIndex)>,
    needs_full_calc: bool,
}

impl Workbook {
    /// Takes the record of the last successful structural op (ADR-0024 C3c),
    /// leaving `None`. The next structural op starts from `None`, so a
    /// refused call never leaves a record behind. Last-record semantics: a
    /// caller must take the record after **every** structural op, or an
    /// untaken one is lost when the next op starts.
    pub fn take_structural_calc(&mut self) -> Option<StructuralCalc> {
        self.structural_calc.take()
    }

    /// Whether a structural op plans its strip (for validity and the
    /// record): every policy but plain `KeepStaleCaches`.
    pub(crate) fn plans_structural_strip(&self) -> bool {
        self.policy != CalcPolicy::KeepStaleCaches || self.validate_strips
    }

    fn record_structural(&mut self, inv: Invalidated, removes_calc_chain: bool, sst_cells_removed: i64) {
        self.structural_calc = Some(StructuralCalc {
            strips: inv.strips,
            removes_calc_chain,
            needs_full_calc: inv.needs_full_calc,
            sst_cells_removed: u64::try_from(sst_cells_removed).unwrap_or(0),
            copy_strips: Vec::new(),
        });
    }
}

/// Which registries an op's `rebuild` carries over (ADR-0024 C6f follow-up). The
/// default drops both, as `Workbook::rebuild` does: the next write or R4 scans
/// every worksheet to activate them again. An op sets what it can *show* equal
/// to a fresh activation of the new package, and [`Change::keep_effective`]
/// takes the string registry back when the op stripped `t="s"` cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Keep {
    pub(crate) strings: bool,
    pub(crate) styles: bool,
}

impl Keep {
    pub(crate) const NONE: Keep = Keep { strings: false, styles: false };
    pub(crate) const ALL: Keep = Keep { strings: true, styles: true };

    /// The style registry's activation reads, from every XML part of the package,
    /// the text after `numFmtId`, `dxfId` and `DxfId` (`registry::styles::scan_ids`);
    /// an edit that adds or removes such text (a sheet name, a defined name, a table
    /// name that contains one) changes what a scan finds, so the style registry is
    /// dropped when any of `texts` has one.
    pub(crate) fn unless_style_scan_text(mut self, texts: &[&str]) -> Self {
        #[cfg(any(test, feature = "test-support"))]
        if STYLE_SCAN_TEXT_IGNORED.with(std::cell::Cell::get) {
            return self;
        }
        if texts.iter().any(|t| has_style_scan_text(t)) {
            self.styles = false;
        }
        self
    }
}

/// Whether `text` has a name `scan_ids` looks for (a superset of what it matches).
pub(crate) fn has_style_scan_text(text: &str) -> bool {
    ["numFmtId", "dxfId", "DxfId"].iter().any(|needle| text.contains(needle))
}

/// The staged clones of one operation, one per part.
#[derive(Default)]
struct Change {
    /// The filter is a Phase4 range edit applied by a structural transaction.
    filter_edit: bool,
    /// The registries to carry over the op's rebuild (default: none).
    keep: Keep,
    /// The op deletes cells or sheets (the test mutant `DELETING_OPS_KEEP`).
    #[cfg(any(test, feature = "test-support"))]
    deleting: bool,
    /// The part of `removed_shared_refs` that is the deleted sheet's own cells (the test
    /// mutant `DELETE_FORGETS_STRIPPED_USES` subtracts no more).
    #[cfg(any(test, feature = "test-support"))]
    deleted_refs: i64,
    /// The op changed only the sheet list (and the parts it staged): for each new sheet
    /// index, the old index of the same sheet (`None`: added by the op). The rebuild then
    /// moves the state of the sheets the op left alone instead of reading it again
    /// (ADR-0024 C6f follow-up 5).
    narrow: Option<Vec<Option<usize>>>,
    /// The parts the op staged (a trees' or bytes' name), noted when they are staged.
    touched: HashSet<String>,
    docs: BTreeMap<String, XmlDocument>,
    /// Parts rewritten at the byte level (charts: only the `c:f` text
    /// changes, every other byte is kept).
    bytes: BTreeMap<String, Vec<u8>>,
    rewritten: Vec<RewrittenLocation>,
    removed_shared_refs: i64,
    added_shared_refs: i64,
    preserve_cache_attr_spelling: bool,
    allow_empty: bool,
    /// What the op removes that a style scan reads: with `keep.styles`, the style registry is
    /// kept when none of it reaches a maximum the registry holds (a delete, ADR-0024 C6f
    /// follow-up 4). `commit` adds the old text of every part the op stages.
    style_removal: Option<crate::registry::styles::StyleUses>,
    /// `commit` adds the old text of every part the op stages to `style_removal` (a delete).
    scan_staged_for_styles: bool,
    /// ADR-0032 §5, M6's check: the census sheets' revisions when the op commits (`finish`, or an
    /// op that rebuilds past it). `None` with `narrow` fails the check (PR #644 M1).
    #[cfg(any(test, feature = "test-support"))]
    revs_before: Option<crate::workbook::CensusRevs>,
    /// The worksheets `select_tab` alone staged (`commit_with_views`), for the check.
    #[cfg(any(test, feature = "test-support"))]
    views: HashSet<String>,
}

impl Change {
    /// What the rebuild may carry over. `removed_shared_refs` is the exact number of
    /// `t="s"` cells that leave the census sheets' scan (a delete counts its own cells and
    /// its strips, a strip clears `t` and `<v>` of cells that stay, never `s`), so the
    /// string registry is kept with `refs` lowered by it ([`Workbook::lower_kept_refs`],
    /// ADR-0024 C6f follow-ups 3 and 4) and the style registry is unaffected by a strip.
    fn keep_effective(&self, styles: Option<&crate::registry::styles::Styles>) -> Keep {
        #[cfg(any(test, feature = "test-support"))]
        if STRUCTURAL_DROPS_REGISTRIES.with(std::cell::Cell::get) {
            return Keep::NONE;
        }
        #[cfg(any(test, feature = "test-support"))]
        if DELETING_OPS_KEEP.with(std::cell::Cell::get) && self.keep == Keep::ALL && self.deleting {
            return Keep::ALL;
        }
        let mut keep = self.keep;
        if keep.styles
            && let (Some(removal), Some(styles)) = (&self.style_removal, styles)
        {
            keep.styles = styles.survives_removal(removal);
        }
        keep
    }

    /// How much the kept string registry's `refs` goes down (#656 U3: a copy's own `t="s"` cells
    /// raise it).
    fn refs_to_lower(&self) -> i64 {
        #[allow(unused_mut)]
        let mut by = self.removed_shared_refs - self.added_shared_refs;
        #[cfg(any(test, feature = "test-support"))]
        {
            if STRUCTURAL_KEEPS_STRIPPED_STRINGS.with(std::cell::Cell::get) || DELETING_OPS_KEEP.with(std::cell::Cell::get) && self.deleting {
                by = 0;
            }
            if DELETE_FORGETS_STRIPPED_USES.with(std::cell::Cell::get) {
                by = self.deleted_refs;
            }
            if DELETE_SUBTRACTS_TWICE.with(std::cell::Cell::get) {
                by *= 2;
            }
        }
        by
    }

    fn stage(mut self, pkg: &Package, plan: &mut RegistryPlan) -> Result<Self> {
        self.touched.extend(self.docs.keys().chain(self.bytes.keys()).cloned());
        for (part, doc) in std::mem::take(&mut self.docs) {
            plan.stage_part(pkg, &part, doc)?;
        }
        for (part, bytes) in std::mem::take(&mut self.bytes) {
            plan.stage_part(pkg, &part, bytes)?;
        }
        Ok(self)
    }

    fn doc(&mut self, pkg: &mut Package, part: &str) -> Result<&mut XmlDocument> {
        if !self.docs.contains_key(part) {
            let d = pkg.xml_part(part)?.clone();
            self.docs.insert(part.to_owned(), d);
        }
        Ok(self.docs.get_mut(part).expect("inserted"))
    }
}

/// OPC part-name equivalence (ASCII case-insensitive, percent-decoded).
fn same_name(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> Vec<u8> {
        let b = s.trim_start_matches('/').as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%'
                && let Some(v) = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v.to_ascii_lowercase());
                i += 3;
                continue;
            }
            out.push(b[i].to_ascii_lowercase());
            i += 1;
        }
        out
    }
    norm(a) == norm(b)
}

fn malformed(what: &str) -> Error {
    Error::Malformed(what.into())
}

fn last_segment(rel_type: &str) -> &str {
    rel_type.rsplit('/').next().unwrap_or(rel_type)
}

/// Child indices of the `sheet` elements in `<sheets>`.
fn sheet_children(doc: &XmlDocument) -> Result<Vec<usize>> {
    let sheets = doc.root().elements().find(|e| e.is(sml::Sheets::QNAME)).ok_or_else(|| malformed("no <sheets>"))?;
    Ok(sheets.indexed_elements().filter(|(_, e)| e.is(sml::Sheet::QNAME)).map(|(i, _)| i).collect())
}

fn sheets_lens(doc: &mut XmlDocument) -> Result<LensMut<'_, sml::Sheets>> {
    let wb = doc.lens_mut::<sml::Workbook>()?;
    wb.into_child_by::<sml::Sheets>(|_| true).ok_or_else(|| malformed("no <sheets>"))
}

fn names_lens(doc: &mut XmlDocument) -> Result<Option<LensMut<'_, sml::DefinedNames>>> {
    let wb = doc.lens_mut::<sml::Workbook>()?;
    Ok(wb.into_child_by::<sml::DefinedNames>(|_| true))
}

impl Workbook {
    /// Deprecated: use [`Workbook::defined_names`] instead.
    ///
    /// Reads the workbook's defined names, including local and built-in names.
    #[deprecated(note = "use defined_names")]
    pub fn defined_name_nodes(&mut self) -> Result<Vec<ooxml_core::RawNode>> {
        let document = self.pkg.xml_part(&self.workbook_part)?;
        let workbook = document.lens::<sml::Workbook>()?;
        Ok(workbook.child::<sml::DefinedNames>().map(|names| {
            names.raw().elements().filter(|node| node.is(sml::DefinedName::QNAME)).cloned().collect()
        }).unwrap_or_default())
    }

    /// Returns workbook-wide user-defined names and their formula text in document order.
    pub fn global_defined_names(&mut self) -> Result<Vec<(String, String)>> {
        let document = self.pkg.xml_part(&self.workbook_part)?;
        Ok(raw_defined_names(document)
            .into_iter()
            .filter(|(_, raw)| raw.local_id().is_none() && !is_builtin(&raw.name))
            .map(|(_, raw)| (raw.name, raw.text))
            .collect())
    }

    /// Returns formula text for an exact workbook-wide user-defined name.
    pub fn global_defined_name_formulas(&mut self, name: &str) -> Result<Vec<String>> {
        let document = self.pkg.xml_part(&self.workbook_part)?;
        Ok(raw_defined_names(document)
            .into_iter()
            .filter(|(_, raw)| raw.local_id().is_none() && !is_builtin(&raw.name) && raw.name == name)
            .map(|(_, raw)| raw.text)
            .collect())
    }

    /// Updates a workbook-wide name, or removes it when the formula is empty.
    /// See [Self::set_defined_names] for validation on creation.
    pub fn set_global_defined_name(&mut self, name: &str, formula: &str) -> Result<()> {
        self.set_defined_name(name, formula, None, None)
    }

    /// Updates a defined name with an optional zero-based worksheet scope.
    /// See [Self::set_defined_names] for validation on creation.
    pub fn set_defined_name(&mut self, name: &str, formula: &str, sheet: Option<u32>, comment: Option<&str>) -> Result<()> {
        self.set_defined_names([(name, formula, sheet, comment)])
    }

    /// Applies workbook-wide name additions, updates, and removals in order.
    /// See [Self::set_defined_names] for validation on creation.
    pub fn set_global_defined_names<'a>(&mut self, edits: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<()> {
        self.set_defined_names(edits.into_iter().map(|(name, formula)| (name, formula, None, None)))
    }

    /// Applies defined name edits with their optional scopes and comments in order.
    ///
    /// Creating a name that fails lexical validation returns [Error::InvalidName].
    /// Changes invalidate dependent caches under the workbook's calculation policy.
    /// A use outside the formula census returns [Error::NameInUse].
    /// Existing names can still be updated or removed. Validation refusals
    /// leave the workbook unchanged.
    pub fn set_defined_names<'a>(&mut self, edits: impl IntoIterator<Item = (&'a str, &'a str, Option<u32>, Option<&'a str>)>) -> Result<()> {
        self.set_defined_names_staged(edits.into_iter().map(|(n, f, s, c)| (n, f, s, c, None, false))).map(drop)
    }

    /// [`Self::set_defined_names`], returning whether it changed the workbook (`false`: every
    /// edit was a no-op and nothing was staged; the Journal logs nothing, ADR-0031 §3).
    pub(crate) fn set_defined_names_staged<'a>(
        &mut self, edits: impl IntoIterator<Item = (&'a str, &'a str, Option<u32>, Option<&'a str>, Option<bool>, bool)>,
    ) -> Result<bool> {
        self.check_editable()?;
        let part = self.workbook_part.clone();
        let doc = self.pkg.xml_part(&part)?;
        check_defined_name_edit(doc)?;
        let mut staged = None;
        // the workbook part as it is, and every text the edits bring: the style scan reads text
        let mut texts: Vec<&str> = Vec::new();
        let before_text = doc.serialize();
        for (name, formula, sheet, comment, hidden, clear_comment) in edits {
            texts.extend([name, formula]);
            texts.extend(comment);
            if sheet.is_some_and(|index| index as usize >= self.sheets.len()) {
                return Err(Error::invalid_argument(None, "defined name sheet is outside the workbook".into()));
            }
            let old = raw_defined_names(staged.as_ref().unwrap_or(doc))
                .into_iter()
                .find(|(_, raw)| raw.name.eq_ignore_ascii_case(name) && raw.local_id() == sheet);
            if (old.is_none() && formula.is_empty()) ||
                old.as_ref().is_some_and(|(_, raw)| {
                    !formula.is_empty() && comment.is_none() && raw.text == formula && hidden.is_none_or(|h| h == raw.hidden)
                        && (!clear_comment || raw.comment.is_none())
                }) {
                continue;
            }
            let old_index = old.map(|(index, _)| index);
            if old_index.is_none() {
                validate_new_defined_name(name)?;
            }
            let staged = staged.get_or_insert_with(|| doc.clone());
            let mut root = staged.lens_mut::<sml::Workbook>()?;
            let mut names = root.get_or_insert::<sml::DefinedNames>()?;
            if formula.is_empty() {
                if let Some(index) = old_index {
                    names.remove_at(index);
                }
                if names.node().elements().next().is_none() {
                    let index = root.node().indexed_elements()
                        .find(|(_, node)| node.is(sml::DefinedNames::QNAME)).map(|(index, _)| index);
                    if let Some(index) = index {
                        root.remove_at(index);
                    }
                }
            } else if let Some(index) = old_index {
                let mut node = sml::DefinedNameViewMut(names.into_child_at::<sml::DefinedName>(index).expect("planned"));
                node.set_text(formula)?;
                if let Some(comment) = comment {
                    node.set_comment(comment)?;
                } else if clear_comment {
                    node.remove_comment()?;
                }
                match hidden {
                    Some(true) => node.set_hidden(true)?,
                    // `Some(false)` removes the attribute (the schema default is false)
                    Some(false) => drop(node.remove_hidden()?),
                    None => {}
                }
            } else {
                let mut node = sml::DefinedNameViewMut(names.insert::<sml::DefinedName>()?);
                node.set_name(name)?;
                if let Some(sheet) = sheet {
                    node.set_local_sheet_id(sheet)?;
                }
                node.set_text(formula)?;
                if let Some(comment) = comment {
                    node.set_comment(comment)?;
                }
                if hidden == Some(true) {
                    node.set_hidden(true)?;
                }
            }
        }
        let Some(staged) = staged else { return Ok(false) };
        texts.push(&before_text);
        let keep = Keep::ALL.unless_style_scan_text(&texts);
        self.commit_name_edit(staged, None, keep, false).map(|()| true)
    }

}

fn check_defined_name_edit(doc: &XmlDocument) -> Result<()> {
    let root = doc.lens::<sml::Workbook>()?;
    crate::worksheet::refuse_alternate_content(root.raw(), sml::DefinedNames::QNAME)?;
    if let Some(names) = root.child::<sml::DefinedNames>() {
        crate::worksheet::refuse_alternate_content(names.raw(), sml::DefinedName::QNAME)?;
    }
    Ok(())
}

fn validate_new_defined_name(name: &str) -> Result<()> {
    let invalid = |reason| Error::InvalidName { name: name.to_owned(), reason };
    if !(1..=255).contains(&name.encode_utf16().count()) {
        return Err(invalid("expected 1 to 255 UTF-16 units"));
    }

    let mut chars = name.chars();
    let first = chars.next().expect("nonempty name");
    if first.is_ascii() && !first.is_ascii_alphabetic() && !matches!(first, '_' | '\\') {
        return Err(invalid("invalid first character"));
    }
    if first.is_whitespace() || first.is_control() || chars.any(|ch| {
        if ch.is_ascii() {
            !ch.is_ascii_alphanumeric() && !matches!(ch, '.' | '_' | '\\' | '?')
        } else {
            ch.is_whitespace() || ch.is_control()
        }
    }) {
        return Err(invalid("invalid character"));
    }
    Ok(())
}

/// The attributes [`Workbook::set_tab_color`] writes for `rgb` (the Journal's form shares them).
pub(crate) fn tab_color_rgb(rgb: Option<u32>) -> Vec<(&'static str, String)> {
    rgb.map(|value| ("rgb", format!("FF{:06X}", value & 0xFF_FFFF))).into_iter().collect()
}

impl crate::Worksheet<'_> {
    /// Returns the sheet-local built-in print references.
    pub fn print_references(&self, titles: bool) -> Vec<String> {
        let name = if titles { "_xlnm.Print_Titles" } else { "_xlnm.Print_Area" };
        self.wb.pkg.parsed_part(&self.wb.workbook_part).map(raw_defined_names)
            .unwrap_or_default().into_iter()
            .filter(|(_, raw)| raw.name == name && raw.local_id() == Some(self.sheet as u32))
            .map(|(_, raw)| raw.text).collect()
    }

    /// Replaces a sheet-local print reference list, preserving the input order.
    /// Validation refusals leave the workbook unchanged.
    ///
    /// Like [`crate::Workbook::set_defined_name`], it invalidates the cached values of the
    /// formulas that read the changed `Print_Area` / `Print_Titles` (under the calc policy) and
    /// sets `fullCalcOnLoad`. Where that invalidation would refuse (iterative calculation, a
    /// macro sheet or rich-value dependent, an unreadable part), it changes only the print
    /// references, as before, and the caches stay: it refuses nothing it did not refuse before.
    pub fn set_print_references(&mut self, titles: bool, formulas: &[String]) -> Result<()> {
        self.set_print_references_staged(titles, formulas).map(drop)
    }

    /// [`Self::set_print_references`], returning whether it changed the workbook (`false`: the
    /// list is already the sheet's; nothing was staged).
    pub(crate) fn set_print_references_staged(&mut self, titles: bool, formulas: &[String]) -> Result<bool> {
        self.wb.check_editable()?;
        let name = if titles { "_xlnm.Print_Titles" } else { "_xlnm.Print_Area" };
        let sheet = self.sheet as u32;
        let part = self.wb.workbook_part.clone();
        let doc = self.wb.pkg.xml_part(&part)?;
        check_defined_name_edit(doc)?;
        let doc_text = doc.serialize();
        let matches: Vec<_> = raw_defined_names(doc).into_iter().filter(|(_, raw)| {
            raw.name == name && raw.local_id() == Some(sheet)
        }).collect();
        if matches.iter().map(|(_, raw)| &raw.text).eq(formulas.iter()) {
            return Ok(false);
        }

        let mut staged = doc.clone();
        let mut root = staged.lens_mut::<sml::Workbook>()?;
        let mut names = root.get_or_insert::<sml::DefinedNames>()?;
        for (index, _) in matches.into_iter().rev() {
            names.remove_at(index);
        }
        for formula in formulas {
            let mut node = sml::DefinedNameViewMut(names.insert::<sml::DefinedName>()?);
            node.set_name(name)?;
            node.set_local_sheet_id(sheet)?;
            node.set_text(formula)?;
        }
        if names.node().elements().next().is_none() {
            let index = root.node().indexed_elements()
                .find(|(_, node)| node.is(sml::DefinedNames::QNAME))
                .map(|(index, _)| index);
            if let Some(index) = index {
                root.remove_at(index);
            }
        }
        let keep = Keep::ALL.unless_style_scan_text(
            &std::iter::once(doc_text.as_str()).chain(formulas.iter().map(String::as_str)).collect::<Vec<_>>(),
        );
        // as a name edit: strips the dependents' caches and records them (#628)
        self.wb.commit_name_edit(staged, None, keep, true).map(|()| true)
    }
}

/// Remaps `definedName/@localSheetId` (positions); `None` removes the name.
fn remap_local_names(doc: &mut XmlDocument, map: &dyn Fn(u32) -> Option<u32>) -> Result<()> {
    let names = raw_defined_names(doc);
    let Some(mut dn) = names_lens(doc)? else { return Ok(()) };
    let mut removes = Vec::new();
    for (i, raw) in &names {
        let Some(old) = raw.local_id() else { continue };
        match map(old) {
            None => removes.push(*i),
            Some(new) if new != old => {
                let n = dn.nth_child_mut_at(*i).ok_or_else(|| malformed("definedName"))?;
                sml::DefinedNameViewMut(n).set_local_sheet_id(new)?;
            }
            Some(_) => {}
        }
    }
    for i in removes.into_iter().rev() {
        dn.remove_at(i);
    }
    Ok(())
}

/// Lens on the child element at item index `i` (any type the parent allows).
trait NthAt<'a, E: ElementSpec> {
    fn nth_child_mut_at<C: ooxml_core::ChildOf<E>>(&mut self, i: usize) -> Option<LensMut<'_, C>>;
}

impl<'a, E: ElementSpec> NthAt<'a, E> for LensMut<'a, E> {
    fn nth_child_mut_at<C: ooxml_core::ChildOf<E>>(&mut self, i: usize) -> Option<LensMut<'_, C>> {
        let k = self.node().children()[..i].iter().filter(|c| c.as_element().is_some_and(|e| e.is(C::QNAME))).count();
        self.nth_child_mut::<C>(k)
    }
}

impl Workbook {
    /// Refusals common to every structural operation.
    fn structural_guard(&mut self) -> Result<()> {
        self.check_editable()?;
        let rels = self.pkg.relationships(&self.workbook_part)?;
        if rels.by_type(REL_REVISIONS).next().is_some() {
            return Err(Error::SharedWorkbook);
        }
        Ok(())
    }

    fn sheet_structure_guard(&mut self, operation: &'static str) -> Result<()> {
        self.structural_guard()?;
        let workbook = self.pkg.xml_part(&self.workbook_part)?;
        if workbook.root().elements().any(|node| {
            node.is(sml::WorkbookProtection::QNAME)
                && node.attr(ooxml_core::QName::new("", "lockStructure")).is_some_and(|value| matches!(value.trim(), "1" | "true"))
        }) {
            return Err(Error::Protected { scope: "workbook", operation });
        }
        Ok(())
    }

    fn sheet_pos(&self, name: &str) -> Result<usize> {
        if let Some(i) = self.sheets.iter().position(|s| s.name == name) {
            return Ok(i);
        }
        let f = fold(name);
        let mut it = self.sheets.iter().enumerate().filter(|(_, s)| fold(&s.name) == f).map(|(i, _)| i);
        match (it.next(), it.next()) {
            (Some(i), None) => Ok(i),
            _ => Err(Error::NoSuchSheet(name.to_owned())),
        }
    }

    fn check_new_name(&self, name: &str, except: Option<usize>) -> Result<()> {
        validate_sheet_name(name)?;
        let f = fold(name);
        if self.sheets.iter().enumerate().any(|(i, s)| Some(i) != except && fold(&s.name) == f) {
            return Err(Error::DuplicateSheetName(name.to_owned()));
        }
        if self.env.is_name(name) {
            return Err(Error::InvalidSheetName { name: name.to_owned(), reason: "equals a defined name" });
        }
        Ok(())
    }

    /// Formula ids whose text (or whose shared master's text) satisfies
    /// `pred`, members of matching shared groups included. A defined name
    /// whose text satisfies it seeds every formula (any could use it).
    fn formulas_where(&self, pred: &dyn Fn(&str) -> bool) -> Vec<usize> {
        if self.env_texts().iter().any(|t| pred(t)) {
            return self.census.alive().map(|(i, _)| i).collect();
        }
        let mut groups = HashSet::new();
        let mut out = Vec::new();
        for (i, c) in self.census.alive() {
            if !c.text.is_empty() && pred(&c.text) {
                out.push(i);
                if let FKind::Shared { si, .. } = c.kind {
                    groups.insert((c.sheet, si));
                }
            }
        }
        for (i, c) in self.census.alive() {
            if let FKind::Shared { si, master: false } = c.kind
                && groups.contains(&(c.sheet, si))
            {
                out.push(i);
            }
        }
        out
    }

    fn env_texts(&self) -> Vec<String> {
        self.pkg
            .parsed_part(&self.workbook_part)
            .map(|d| raw_defined_names(d).into_iter().map(|(_, raw)| raw.text).collect())
            .unwrap_or_default()
    }

    /// ADR-0003 invalidation for a structural edit: dependents of the seeds
    /// (and every `Everything` formula) lose their cached values in the
    /// staged clones, and `calcPr/@fullCalcOnLoad` is set; ADR-0003 §5
    /// guards apply (ADR-0009 §12). Sheets in `gone` are skipped.
    fn invalidate(&mut self, change: &mut Change, fids: &[usize], rects: Vec<Rect>, gone: &[usize]) -> Result<Invalidated> {
        let deps = self.dependents_of_seeds(fids, rects);
        let live: Vec<usize> = deps.formulas.iter().copied().filter(|f| self.census.get(*f).is_some_and(|c| !gone.contains(&c.sheet))).collect();
        for &fid in &live {
            let c = self.census.get(fid).expect("alive");
            if matches!(self.sheets[c.sheet].kind, SheetKind::MacroSheet | SheetKind::DialogSheet) {
                return Err(Error::MacroSheetDependent { sheet: self.sheets[c.sheet].name.clone(), cell: c.at.to_string() });
            }
        }
        if let Some(&(_, c)) = deps.cells.iter().filter(|(s, _)| !gone.contains(s)).find(|k| self.census.vm_cells.contains(k)) {
            return Err(Error::RichValueCell { cell: c.to_string() });
        }
        if live.is_empty() {
            return Ok(Invalidated::default());
        }
        if self.calc.iterate {
            return Err(Error::IterativeCalculation);
        }
        // C3c: the plan runs under Deferred too (validity, so the refusals
        // equal the sequential ones, and the record); only the strip policy
        // applies it.
        let mut strips = Vec::new();
        if self.plans_structural_strip() {
            let strip = self.plan_strip(&deps, &HashSet::new())?;
            if self.policy != CalcPolicy::StripDependentCaches && strip.shared_refs != 0 {
                // validity only: sequential reads the shared-string part to
                // lower its count, so an unreadable one refuses there too
                let mut scratch = Change { removed_shared_refs: strip.shared_refs, ..Change::default() };
                self.stage_shared_string_count(&mut scratch)?;
            }
            let gone_part = |part: &str| gone.iter().any(|&g| self.sheets[g].part.as_deref() == Some(part));
            strips = strip.cells.iter().copied().filter(|(s, _)| !gone.contains(s)).collect();
            if self.policy == CalcPolicy::StripDependentCaches {
                let preserve = change.preserve_cache_attr_spelling;
                let skip: Vec<bool> = strip.sheets.iter().map(|(part, _)| gone_part(part)).collect();
                for ((part, positions), skip) in strip.sheets.iter().zip(skip) {
                    if skip {
                        continue;
                    }
                    // the cached values a strip clears are text a style scan reads too
                    let mut cleared = crate::registry::styles::StyleUses::default();
                    cleared.add_stripped(change.doc(&mut self.pkg, part)?, positions);
                    change.style_removal.get_or_insert_with(Default::default).merge(&cleared);
                    change.removed_shared_refs += strip_cells(change.doc(&mut self.pkg, part)?, positions, preserve)?;
                }
            }
        }
        // C3: Deferred sets nothing at write (the record carries the flag).
        if self.policy != CalcPolicy::Deferred && !self.calc.manual && !self.calc.full_calc_on_load {
            let wb_part = self.workbook_part.clone();
            set_full_calc_on_load(change.doc(&mut self.pkg, &wb_part)?)?;
        }
        Ok(Invalidated { strips, needs_full_calc: true })
    }

    /// Updates the optional count in the same plan as the sheet changes.
    fn stage_shared_string_count(&mut self, change: &mut Change) -> Result<()> {
        let delta = change.added_shared_refs - change.removed_shared_refs;
        if delta == 0 {
            return Ok(());
        }
        let rels = self.pkg.relationships(&self.workbook_part)?;
        let Some(part) = rels.by_type(crate::workbook::REL_SHARED_STRINGS).next().and_then(|r| rels.resolve(r)) else {
            return Ok(());
        };
        let count = ooxml_core::QName::new("", "count");
        if !self.pkg.contains(&part) || self.pkg.xml_part(&part)?.root().attr(count).is_none() {
            return Ok(());
        }
        let mut refs = 0;
        for p in crate::registry::census_sheet_parts(self) {
            refs += crate::registry::shared_in_part(&self.pkg, &p)?.0 as i64;
        }
        let remaining = refs + delta;
        let mut sst = change.doc(&mut self.pkg, &part)?.lens_mut::<sml::SharedStringTable>()?;
        sst.preserve_attribute_spelling();
        sst.set_attr(count, &remaining.to_string())?;
        Ok(())
    }

    /// [`Workbook::rebuild`] (with `allow_empty` as `rebuild_with_empty` takes it) that
    /// puts back the registries `keep` names: a rebuild resets them, and an op that
    /// shows they equal a fresh activation of the new package saves the next write
    /// or save a scan of every worksheet. A failed rebuild poisons the workbook as
    /// before (the registries are not restored). With `narrow`, the narrowed update of
    /// [`Workbook::rebuild_narrow`].
    pub(crate) fn rebuild_keeping_with(&mut self, allow_empty: bool, keep: Keep, narrow: Option<crate::workbook::Narrow<'_>>) -> Result<()> {
        if keep == Keep::NONE {
            return self.rebuild_narrow(allow_empty, narrow);
        }
        let mut old = std::mem::take(&mut self.registries);
        self.rebuild_narrow(allow_empty, narrow)?;
        if keep.strings {
            self.registries.strings = old.strings.take();
        }
        if keep.styles {
            self.registries.styles = old.styles.take();
        }
        Ok(())
    }

    /// [`Self::rebuild_keeping_with`] with the narrowed update of [`Workbook::rebuild_narrow`]
    /// when the op's `change` names the sheet map.
    fn rebuild_keeping_narrow(&mut self, allow_empty: bool, keep: Keep, change: Option<&Change>) -> Result<()> {
        let narrow = change.and_then(|c| {
            c.narrow.as_deref().map(|old_of| crate::workbook::Narrow {
                old_of,
                touched: &c.touched,
                #[cfg(any(test, feature = "test-support"))]
                before: c.revs_before.as_ref().map(|r| (r, &c.views)),
                rows: None,
            })
        });
        self.rebuild_keeping_with(allow_empty, keep, narrow)
    }

    /// The kept string registry counts `t="s"` cells (`refs`): the change takes `by` of them
    /// off, so the registry equals a scan of the new package (the file's `@count` was staged
    /// by the op).
    fn lower_kept_refs(&mut self, by: i64, keep: Keep) {
        if !keep.strings {
            return;
        }
        if let Some(reg) = self.registries.strings.as_mut() {
            reg.refs -= by;
        }
    }

    /// Stages the change's clones and runs `steps`, applies, rebuilds.
    fn commit(&mut self, change: Change, steps: impl FnOnce(&mut RegistryPlan, &Package) -> Result<()>) -> Result<Vec<RewrittenLocation>> {
        self.commit_with_views(change, &HashSet::new(), steps)
    }

    /// [`Workbook::commit`], with the worksheets `select_tab` alone staged (its return value,
    /// passed straight here so that nothing restages them in between): no census entry, row
    /// index or context reads `sheetView/@tabSelected`, so they are not `touched` for the
    /// narrowed rebuild.
    fn commit_with_views(&mut self, mut change: Change, views_only: &HashSet<String>, steps: impl FnOnce(&mut RegistryPlan, &Package) -> Result<()>) -> Result<Vec<RewrittenLocation>> {
        let mut plan = RegistryPlan::new(&self.pkg);
        // staged content first: the removals' reference scans read it
        self.stage_shared_string_count(&mut change)?;
        // the text of every part the op stages is read as it is now: what it replaces is
        // removed text for a style scan (a delete)
        if change.scan_staged_for_styles && let Some(mut removal) = change.style_removal.take() {
            for (part, doc) in &change.docs {
                removal.add_replaced(self, part, Some(&|| doc.serialize().into_bytes()));
            }
            for (part, bytes) in &change.bytes {
                removal.add_replaced(self, part, Some(&|| bytes.clone()));
            }
            change.style_removal = Some(removal);
        }
        #[cfg(any(test, feature = "test-support"))]
        let deleting = change.deleting;
        // a views-only worksheet whose tree is its original entry's parse (not detached before
        // this op): the rebase and the style scan may take it as an edited, not a replaced, part
        #[cfg(any(test, feature = "test-support"))]
        let takes_detached = crate::mutant_hooks::on(crate::mutant_hooks::Hook::ViewsOnlyTakesDetached);
        #[cfg(not(any(test, feature = "test-support")))]
        let takes_detached = false;
        let original_views: Vec<String> = views_only.iter().filter(|p| takes_detached || !self.pkg.is_detached(p)).cloned().collect();
        let Change { filter_edit, docs, bytes, rewritten, allow_empty, keep, removed_shared_refs, style_removal, narrow, mut touched, .. } = change;
        touched.extend(docs.keys().filter(|k| !views_only.contains(*k)).chain(bytes.keys()).cloned());
        #[cfg(any(test, feature = "test-support"))]
        let deleted_refs = change.deleted_refs;
        for (part, doc) in docs {
            plan.stage_part(&self.pkg, &part, doc)?;
        }
        for (part, b) in bytes {
            plan.stage_part(&self.pkg, &part, b)?;
        }
        steps(&mut plan, &self.pkg)?;
        let out = self.finish(plan, Change { filter_edit, rewritten, allow_empty, removed_shared_refs, keep, style_removal, narrow, touched, #[cfg(any(test, feature = "test-support"))] deleting, #[cfg(any(test, feature = "test-support"))] deleted_refs, #[cfg(any(test, feature = "test-support"))] views: views_only.clone(), ..Change::default() })?;
        // the tree in the package after the apply, not the document handed to the plan (ADR-0032
        // §5, review m4: the apply may take it out by a clone)
        for part in original_views {
            if let Some(doc) = self.pkg.parsed_part(&part) {
                self.views_only.insert(part, doc.tree_id());
            }
        }
        Ok(out)
    }

    /// Stages the change's clones into `plan`, then applies and rebuilds
    /// under poisoning (ADR-0009 §2 "Poisoning"): the workbook is poisoned
    /// before apply and the poison is cleared only after the rebuild
    /// succeeded, so a failure or a panic in between leaves it refusing
    /// every edit and save.
    fn finish(&mut self, mut plan: RegistryPlan, change: Change) -> Result<Vec<RewrittenLocation>> {
        #[cfg(any(test, feature = "test-support"))]
        let change = Change { revs_before: Some(self.census_revs()), ..change };
        let keep = change.keep_effective(self.registries.styles.as_ref());
        let by = change.refs_to_lower();
        let change = change.stage(&self.pkg, &mut plan)?;
        self.poisoned = Some("a structural edit was interrupted".into());
        let r = (|| -> Result<()> {
            if change.filter_edit {
                self.fault_point(crate::workbook::ApplyStep::RangeFeature)?;
            }
            self.fault_point(crate::workbook::ApplyStep::StructuralApply)?;
            self.pkg.apply(plan)?;
            self.fault_point(crate::workbook::ApplyStep::StructuralRebuild)?;
            self.rebuild_keeping_narrow(change.allow_empty || self.sheets.is_empty(), keep, Some(&change))
        })();
        match r {
            Ok(()) => {
                self.poisoned = None;
                self.lower_kept_refs(by, keep);
                Ok(change.rewritten)
            }
            Err(e) => {
                let msg = match &e {
                    Error::Poisoned(m) => m.clone(),
                    e => e.to_string(),
                };
                self.poisoned = Some(msg.clone());
                Err(Error::Poisoned(msg))
            }
        }
    }

    /// `activeTab`/`firstSheet` of every `workbookView`, remapped; an active
    /// tab that is not visible moves to the next visible sheet.
    /// `firstSheet` (the first tab shown in the tab strip, not a sheet
    /// reference) is mapped with `first_map`, kept at most `activeTab`, and
    /// never written when absent (review of PR #53 m5).
    fn remap_views(doc: &mut XmlDocument, map: &dyn Fn(u32) -> u32, visible: &[bool]) -> Result<Option<u32>> {
        Self::remap_views_with(doc, map, map, visible)
    }

    fn remap_views_with(doc: &mut XmlDocument, map: &dyn Fn(u32) -> u32, first_map: &dyn Fn(u32) -> u32, visible: &[bool]) -> Result<Option<u32>> {
        let wb = doc.lens_mut::<sml::Workbook>()?;
        let Some(mut bv) = wb.into_child_by::<sml::BookViews>(|_| true) else { return Ok(None) };
        let n = bv.node().elements().filter(|e| e.is(sml::WorkbookViewElement::QNAME)).count();
        let mut first_active = None;
        for k in 0..n {
            let mut v = sml::WorkbookViewElementViewMut(bv.nth_child_mut::<sml::WorkbookViewElement>(k).expect("counted"));
            let view = v.as_view();
            let (active, first) = (view.active_tab().unwrap_or(0), view.first_sheet().unwrap_or(0));
            let has_first = view.0.raw().attr(ooxml_core::QName::new("", "firstSheet")).is_some();
            let mut na = map(active).min(visible.len().saturating_sub(1) as u32);
            if !visible.get(na as usize).copied().unwrap_or(false) {
                let fwd = (na as usize..visible.len()).find(|&i| visible[i]);
                let back = (0..na as usize).rev().find(|&i| visible[i]);
                na = fwd.or(back).unwrap_or(0) as u32;
            }
            let nf = first_map(first).min(na);
            if na != active {
                v.set_active_tab(na)?;
            }
            if has_first && nf != first {
                v.set_first_sheet(nf)?;
            }
            first_active.get_or_insert(na);
        }
        Ok(first_active)
    }

    /// Test-only (ADR-0032 §5, M6's check): a sheet-list op that stages `part` with
    /// `tabSelected` set straight into the plan, past `Change::doc`, and leaves it out of
    /// `touched` (PR #603 m1's class); with `views` the op passes it as a views-only sheet, as
    /// `select_tab` does.
    #[cfg(any(test, feature = "test-support"))]
    pub fn stage_out_of_touched(&mut self, part: &str, views: bool) -> Result<()> {
        let mut doc = self.pkg.xml_part(part)?.clone();
        let ws = doc.lens_mut::<sml::Worksheet>()?;
        let mut sheet_views = ws.into_child_by::<sml::SheetViews>(|_| true).expect("the sheet has sheetViews");
        sml::SheetViewElementViewMut(sheet_views.nth_child_mut::<sml::SheetViewElement>(0).expect("a sheetView")).set_tab_selected(true)?;
        let mut plan = RegistryPlan::new(&self.pkg);
        plan.stage_part(&self.pkg, part, doc)?;
        let narrow = Some((0..self.sheets.len()).map(Some).collect());
        let views = if views { HashSet::from([part.to_owned()]) } else { HashSet::new() };
        self.finish(plan, Change { keep: Keep::ALL, narrow, views, ..Change::default() }).map(drop)
    }

    /// `tabSelected` only on the active sheet (ADR-0009 review m11). Returns the worksheets it
    /// alone staged, for [`Workbook::commit_with_views`]: call it last, right before the commit.
    fn select_tab(&mut self, change: &mut Change, active: Option<usize>, skip: &[usize]) -> Result<HashSet<String>> {
        let mut views_only = HashSet::new();
        for i in 0..self.sheets.len() {
            let s = &self.sheets[i];
            if s.kind != SheetKind::Worksheet || skip.contains(&i) {
                continue;
            }
            let Some(part) = s.part.clone() else { continue };
            let part = &part;
            let want = Some(i) == active;
            let has = {
                // borrowed, not cloned: the root of a big sheet is the whole sheet
                let d = match change.docs.get(part) {
                    Some(d) => d,
                    None => self.pkg.xml_part(part)?,
                };
                d.root()
                    .elements()
                    .find(|e| e.is(sml::SheetViews::QNAME))
                    .is_some_and(|v| v.elements().any(|e| matches!(e.attr(ooxml_core::QName::new("", "tabSelected")).map(str::trim), Some("1" | "true"))))
            };
            if has == want {
                continue;
            }
            let fresh = !change.docs.contains_key(part);
            let doc = change.doc(&mut self.pkg, part)?;
            let ws = doc.lens_mut::<sml::Worksheet>()?;
            if let Some(mut views) = ws.into_child_by::<sml::SheetViews>(|_| true) {
                let n = views.node().elements().filter(|e| e.is(sml::SheetViewElement::QNAME)).count();
                for k in 0..n {
                    let mut v = sml::SheetViewElementViewMut(views.nth_child_mut::<sml::SheetViewElement>(k).expect("counted"));
                    if want && k == 0 {
                        v.set_tab_selected(true)?;
                    } else if !want {
                        v.remove_tab_selected()?;
                    }
                }
            }
            if fresh && !views_only_off() {
                views_only.insert(part.clone());
            }
        }
        Ok(views_only)
    }

    /// Formulas with a 3-D reference or a `SHEET`/`SHEETS` call (ADR-0009
    /// §4, §7 seeds; a superset of "whose span changes membership").
    fn three_d_and_sheet_callers(&self) -> Vec<usize> {
        self.formulas_where(&|t| {
            lex(t).is_ok_and(|toks| {
                toks.iter().any(|k| match &k.kind {
                    TokKind::Ref(r) => matches!(r.prefix, Prefix::Sheets(..)),
                    TokKind::Name { prefix: Prefix::Sheets(..), .. } => true,
                    TokKind::Func(f) => matches!(f.as_str(), "SHEET" | "SHEETS" | "_XLFN.SHEET" | "_XLFN.SHEETS"),
                    _ => false,
                })
            })
        })
    }

    /// The sheets as `docProps/app.xml` lists them (kind, `veryHidden`).
    fn listed(&mut self) -> Result<Vec<Listed>> {
        if self.sheets.is_empty() {
            return Ok(Vec::new());
        }
        let doc = self.pkg.xml_part(&self.workbook_part)?;
        let kids = sheet_children(doc)?;
        let sheets = doc.root().elements().find(|e| e.is(sml::Sheets::QNAME)).expect("checked");
        Ok(kids
            .iter()
            .zip(&self.sheets)
            .map(|(&k, s)| {
                let e = sheets.children()[k].as_element().expect("element");
                let vh = e.attr(ooxml_core::QName::new("", "state")).is_some_and(|v| v.trim() == "veryHidden");
                Listed { name: s.name.clone(), kind: s.kind, very_hidden: vh }
            })
            .collect())
    }

    /// Stages the `docProps/app.xml` update (ADR-0009 §11) when its shape is
    /// recognized and no structure would have to be invented; otherwise
    /// app.xml stays as it is.
    fn stage_app_xml(&mut self, change: &mut Change, before: &[Listed], after: &[Listed], edit: Option<&PrefixEdit<'_>>, deleted: Option<&str>) -> Result<()> {
        let rels = self.pkg.package_relationships().clone();
        let Some(part) = rels.by_type(app_xml::REL_EXTENDED).next().and_then(|r| rels.resolve(r)).filter(|p| self.pkg.contains(p)) else {
            return Ok(());
        };
        let Ok(doc) = self.pkg.xml_part(&part) else { return Ok(()) };
        if let Some(new) = app_xml::update(doc, before, after, edit, deleted)? {
            change.docs.insert(part, new);
        }
        Ok(())
    }

    // ------------------------------------------------------------ add

    /// Adds an empty worksheet named `name` at `position` (0-based in
    /// workbook order; `position` = sheet count appends). ADR-0009 §4:
    /// `sheetId` = 1 + the largest id in use (or removed in this session),
    /// part `max + 1`, `localSheetId`/`activeTab`/`firstSheet` renumbered,
    /// formulas with 3-D references, `SHEET`/`SHEETS` and every
    /// `Everything` formula lose their cached values.
    ///
    /// `docProps/app.xml` is kept consistent when its shape is recognized
    /// (ADR-0009 §11); otherwise it is left byte-identical.
    pub fn add_sheet(&mut self, name: &str, position: usize) -> Result<()> {
        self.add_sheet_with_id(name, position, None)
    }

    /// Adds a worksheet with a requested nonzero OOXML ID, if unreserved.
    /// With no requested ID, uses the usual allocator.
    pub fn add_sheet_with_id(&mut self, name: &str, position: usize, id: Option<u32>) -> Result<()> {
        self.add_sheet_part(name, position, id, None, None)
    }

    /// Adds a chart sheet at a zero-based position in workbook order.
    /// The series read their source data from existing worksheets.
    pub fn add_chart_sheet(&mut self, name: &str, chart: &Chart, position: usize) -> Result<()> {
        self.add_chart_sheet_with_inputs(name, chart, position, None)
    }

    pub fn add_chart_sheet_with_inputs(
        &mut self,
        name: &str,
        chart: &Chart,
        position: usize,
        inputs: Option<crate::charts::ChartCacheInputs<'_>>,
    ) -> Result<()> {
        self.add_sheet_part(name, position, None, Some(chart), inputs)
    }

    fn add_sheet_part(
        &mut self,
        name: &str,
        position: usize,
        id: Option<u32>,
        chart: Option<&Chart>,
        inputs: Option<crate::charts::ChartCacheInputs<'_>>,
    ) -> Result<()> {
        self.structural_calc = None;
        self.sheet_structure_guard("add_sheet")?;
        self.check_new_name(name, None)?;
        if position > self.sheets.len() {
            return Err(Error::NoSuchSheet(format!("#{position}")));
        }
        let wb_part = self.workbook_part.clone();
        let mut change = Change::default();
        let chart_debug = chart.map(|chart| format!("{chart:?}"));
        let chart = chart.map(|chart| ChartSheet::prepare(self, chart, inputs)).transpose()?;
        let seeds = self.three_d_and_sheet_callers();
        let inv = self.invalidate(&mut change, &seeds, Vec::new(), &[])?;
        // ids
        let reserved = self.reserved_sheet_ids()?;
        let sheet_id = match id {
            Some(id) if id != 0 && !reserved.contains(&id) => id,
            Some(id) => return Err(Error::invalid_argument(None, format!("sheetId {id} is reserved"))),
            None => reserved.iter().copied().max().unwrap_or(0).checked_add(1)
                .ok_or(Error::Malformed("sheetId exhausted".into()))?,
        };
        let (name_pattern, content_type, relationship, kind, content) = if chart.is_some() {
            ("xl/chartsheets/sheet{}.xml".into(), CT_CHARTSHEET, REL_CHARTSHEET,
                SheetKind::Chartsheet, CHARTSHEET_ROOT.to_owned())
        } else {
            let dir = self.worksheet_dir();
            let content = NEW_SHEET.replace("{h}", &self.default_row_height()?);
            (format!("{dir}/sheet{{}}.xml"), CT_WORKSHEET, REL_WORKSHEET, SheetKind::Worksheet, content)
        };
        // the plan: part, relationship, then the <sheet> with its r:id
        let doc = XmlDocument::parse(content.as_bytes())?;
        let mut plan = RegistryPlan::new(&self.pkg);
        let part = plan.add_part(&self.pkg, PartNameRequest::Numbered(name_pattern), content_type, doc)?;
        let rid = plan.add_relationship(&self.pkg, Some(&wb_part), relationship, Target::Part(part.clone()))?;
        if let Some(chart) = chart {
            chart.stage(self, &mut plan, &part)?;
        }
        self.stage_sheet_insertion(&mut change, name, position, sheet_id, kind, &rid)?;
        // the invalidation above may have stripped `t="s"` caches: `sst/@count` follows them
        // (as `commit` does for the other ops), so the file's count equals a fresh scan's
        self.stage_shared_string_count(&mut change)?;
        // A new empty worksheet or a chart sheet adds no cell, string or style, and the
        // registries are not position-keyed: they are what a fresh activation of the
        // new package gives (ADR-0024 C6f follow-ups). Two exceptions, both handled
        // by `unless_style_scan_text`: a name that has a `numFmtId`/`dxfId` text changes the
        // style scan. The invalidation may strip `t="s"` caches of 3D-reference formulas: the
        // string registry counts those cells, so it is lowered by them (`lower_kept_refs`).
        let chart_text = chart_debug.as_deref().unwrap_or_default();
        change.keep = Keep::ALL.unless_style_scan_text(&[name, chart_text]);
        // the old sheets keep their order and shift up past `position`
        change.narrow = Some((0..=self.sheets.len()).map(|i| match i.cmp(&position) {
            std::cmp::Ordering::Less => Some(i),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(i - 1),
        }).collect());
        if kind == SheetKind::Chartsheet {
            #[cfg(any(test, feature = "test-support"))]
            {
                change.revs_before = Some(self.census_revs());
            }
            let keep = change.keep_effective(self.registries.styles.as_ref());
            let by = change.refs_to_lower();
            let change = change.stage(&self.pkg, &mut plan)?;
            self.apply_registry_edit(plan, |wb| {
                wb.fault_point(crate::workbook::ApplyStep::StructuralRebuild)?;
                wb.rebuild_keeping_narrow(wb.sheets.is_empty(), keep, Some(&change))
            })?;
            self.lower_kept_refs(by, keep);
        } else {
            self.finish(plan, change)?;
        }
        self.record_structural(inv, false, 0);
        Ok(())
    }

    fn stage_sheet_insertion(
        &mut self,
        change: &mut Change,
        name: &str,
        position: usize,
        sheet_id: u32,
        kind: SheetKind,
        rid: &str,
    ) -> Result<()> {
        let wb_part = self.workbook_part.clone();
        let pos32 = position as u32;
        {
            let doc = change.doc(&mut self.pkg, &wb_part)?;
            remap_local_names(doc, &|i| Some(if i >= pos32 { i + 1 } else { i }))?;
            let mut visible: Vec<bool> = self.sheets.iter().map(|s| s.visible).collect();
            visible.insert(position, true);
            Self::remap_views(doc, &|i| if i >= pos32 { i + 1 } else { i }, &visible)?;
        }
        {
            let doc = change.doc(&mut self.pkg, &wb_part)?;
            if self.sheets.is_empty() && !doc.root().elements().any(|node| node.is(sml::Sheets::QNAME)) {
                doc.lens_mut::<sml::Workbook>()?.insert::<sml::Sheets>()?;
            }
            let mut sheets = sheets_lens(doc)?;
            let mut seen = 0usize;
            // `r:id` needs the relationships namespace in scope: declared on
            // the new element when the workbook does not bind it (PR #45)
            let decl = [ooxml_core::NsDecl { prefix: "r", uri: R_NS }];
            let mut s = sml::SheetViewMut(sheets.insert_by_with_ns::<sml::Sheet>(
                |_, n| {
                    let hit = n.is(sml::Sheet::QNAME) && seen == position;
                    if n.is(sml::Sheet::QNAME) {
                        seen += 1;
                    }
                    hit
                },
                &decl,
            )?);
            s.set_name(name)?;
            s.set_sheet_id(sheet_id)?;
            s.0.set_attr(ooxml_core::QName::new(R_NS, "id"), rid)?;
        }
        let before = self.listed()?;
        let mut after = before.clone();
        after.insert(position, Listed { name: name.to_owned(), kind, very_hidden: false });
        self.stage_app_xml(change, &before, &after, None, None)?;
        Ok(())
    }

    fn reserved_sheet_ids(&mut self) -> Result<HashSet<u32>> {
        let doc = self.pkg.xml_part(&self.workbook_part)?;
        let mut ids = HashSet::new();
        let wb = doc.root();
        if let Some(sheets) = wb.elements().find(|e| e.is(sml::Sheets::QNAME)) {
            for s in sheets.elements() {
                if let Some(v) = s.attr(ooxml_core::QName::new("", "sheetId")).and_then(|v| v.trim().parse::<u32>().ok()) {
                    ids.insert(v);
                }
            }
        }
        if let Some(cv) = wb.elements().find(|e| e.is(sml::CustomWorkbookViews::QNAME)) {
            for v in cv.elements() {
                if let Some(id) = v.attr(ooxml_core::QName::new("", "activeSheetId")).and_then(|v| v.trim().parse::<u32>().ok()) {
                    ids.insert(id);
                }
            }
        }
        if let Some(cc) = self.calc_chain.clone() {
            let bytes = self.pkg.read_part(&cc)?;
            if let Ok(d) = XmlDocument::parse(&bytes) {
                for c in d.root().elements() {
                    if let Some(i) = c.attr(ooxml_core::QName::new("", "i")).and_then(|v| v.trim().parse::<u32>().ok()) {
                        ids.insert(i);
                    }
                }
            }
        }
        ids.extend(self.removed_sheet_ids.iter().copied());
        Ok(ids)
    }

    /// The folder of the existing worksheets if they share one.
    fn worksheet_dir(&self) -> String {
        let dirs: HashSet<&str> = self
            .sheets
            .iter()
            .filter(|s| s.kind == SheetKind::Worksheet)
            .filter_map(|s| s.part.as_deref())
            .map(|p| p.rsplit_once('/').map_or("", |(d, _)| d))
            .collect();
        match dirs.into_iter().collect::<Vec<_>>()[..] {
            [d] if !d.is_empty() => d.to_owned(),
            _ => "xl/worksheets".to_owned(),
        }
    }

    fn default_row_height(&mut self) -> Result<String> {
        let part = self.worksheet_part().to_owned();
        if part.is_empty() {
            return Ok("15".into());
        }
        let doc = self.pkg.xml_part(&part)?;
        let h = doc
            .root()
            .elements()
            .find(|e| e.is(ooxml_core::QName::new(crate::SML_NS, "sheetFormatPr")))
            .and_then(|e| e.attr(ooxml_core::QName::new("", "defaultRowHeight")))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|h| h.is_finite() && *h > 0.0 && *h < 410.0)
            .unwrap_or(15.0);
        Ok(format!("{h}"))
    }


    // ------------------------------------------------------------ move

    /// Moves the sheet at `from` to position `to` (ADR-0009 §7). The
    /// `<sheet>` element keeps its bytes; positions in `localSheetId`,
    /// `activeTab` and `firstSheet` follow. A move that changes the order of
    /// a 3-D reference's endpoints is refused
    /// ([`Error::ReversesThreeDReference`]). `firstSheet` (the first tab
    /// shown in the tab strip) stays, clamped to the active tab.
    ///
    /// `docProps/app.xml` is kept consistent when its shape is recognized
    /// (ADR-0009 §11); otherwise it is left byte-identical.
    pub fn move_sheet(&mut self, from: usize, to: usize) -> Result<()> {
        self.structural_calc = None;
        self.sheet_structure_guard("move_sheet")?;
        let n = self.sheets.len();
        if from >= n || to >= n {
            return Err(Error::NoSuchSheet(format!("#{}", from.max(to))));
        }
        if from == to {
            return Ok(());
        }
        let mut perm: Vec<usize> = (0..n).collect();
        let s = perm.remove(from);
        perm.insert(to, s);
        // new position of each old position
        let mut newpos = vec![0u32; n];
        for (p, &old) in perm.iter().enumerate() {
            newpos[old] = p as u32;
        }
        self.check_three_d_order(&newpos)?;
        let mut change = Change::default();
        let seeds = self.three_d_and_sheet_callers();
        let inv = self.invalidate(&mut change, &seeds, Vec::new(), &[])?;
        let wb_part = self.workbook_part.clone();
        let visible: Vec<bool> = perm.iter().map(|&o| self.sheets[o].visible).collect();
        {
            let doc = change.doc(&mut self.pkg, &wb_part)?;
            let kids = sheet_children(doc)?;
            let sheets_ix = doc.root().indexed_elements().find(|(_, e)| e.is(sml::Sheets::QNAME)).map(|(i, _)| i).expect("checked");
            let src = ooxml_core::Lens::<sml::Sheet>::at(doc.root(), &[sheets_ix, kids[from]])?.move_source();
            {
                // core's checked same-part move (#44): slot and order checks,
                // the element keeps its bytes
                let mut sheets = sheets_lens(doc)?;
                sheets.move_in_by::<sml::Sheet>(&src, |k, _| k == to)?;
            }
            remap_local_names(doc, &|i| Some(newpos.get(i as usize).copied().unwrap_or(i)))?;
            // the tab strip's first tab is a position, not a sheet: kept
            // (clamped to the active tab), as POI's setSheetOrder does
            Self::remap_views_with(doc, &|i| newpos.get(i as usize).copied().unwrap_or(i), &|f| f, &visible)?;
        }
        let before = self.listed()?;
        let after: Vec<Listed> = perm.iter().map(|&o| before[o].clone()).collect();
        self.stage_app_xml(&mut change, &before, &after, None, None)?;
        // a reorder: no cell, string, style or text with a scan name is added or removed
        // (the strip of 3D-reference caches, if any, is `keep_effective`'s)
        change.keep = Keep::ALL;
        // the sheet now at `p` is the one that was at `perm[p]`
        change.narrow = Some(perm.iter().map(|&o| Some(o)).collect());
        self.commit(change, |_, _| Ok(()))?;
        self.record_structural(inv, false, 0);
        Ok(())
    }

    /// Refuses a permutation that reverses any 3-D reference.
    fn check_three_d_order(&self, newpos: &[u32]) -> Result<()> {
        let pos = |name: &str| {
            let f = fold(name);
            let mut it = self.sheets.iter().enumerate().filter(|(_, s)| fold(&s.name) == f);
            match (it.next(), it.next()) {
                (Some((i, _)), None) => Some(i),
                _ => None,
            }
        };
        let texts: Vec<String> = self.census.alive().map(|(_, c)| c.text.clone()).chain(self.env_texts()).collect();
        for t in &texts {
            let Ok(toks) = lex(t) else { continue };
            for k in toks {
                let p = match &k.kind {
                    TokKind::Ref(r) => &r.prefix,
                    TokKind::Name { prefix, .. } => prefix,
                    _ => continue,
                };
                if let Prefix::Sheets(a, z) = p
                    && let (Some(pa), Some(pz)) = (pos(a), pos(z))
                    && pa != pz
                    && (pa < pz) != (newpos[pa] < newpos[pz])
                {
                    return Err(Error::ReversesThreeDReference(t[k.start..k.end].to_owned()));
                }
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ hide, tab colour

    /// Returns sheet visibility flags in workbook order (0 visible, 1 hidden, 2 very hidden).
    pub fn sheet_visibility(&mut self) -> Result<Vec<u8>> {
        let doc = self.pkg.xml_part(&self.workbook_part)?;
        let root = doc.lens::<sml::Workbook>()?;
        let Some(sheets) = root.child::<sml::Sheets>() else { return Ok(Vec::new()) };
        sheets.children::<sml::Sheet>().map(|sheet| {
            Ok(match sheet.attr(ooxml_core::QName::new("", "state")) {
                None | Some("visible") => 0,
                Some("hidden") => 1,
                Some("veryHidden") => 2,
                Some(state) => return Err(malformed(&format!("invalid sheet state {state}"))),
            })
        }).collect()
    }

    /// Reads the declared visibility of a sheet.
    pub fn sheet_state(&mut self, sheet: &str) -> Result<SheetState> {
        let index = self.sheet_pos(sheet)?;
        let doc = self.pkg.xml_part(&self.workbook_part)?;
        let kids = sheet_children(doc)?;
        let sheets = doc.root().elements().find(|node| node.is(sml::Sheets::QNAME)).expect("checked");
        let node = sheets.children()[kids[index]].as_element().expect("element");
        Ok(match node.attr(ooxml_core::QName::new("", "state")) {
            None | Some("visible") => SheetState::Visible,
            Some("hidden") => SheetState::Hidden,
            Some("veryHidden") => SheetState::VeryHidden,
            Some(state) => return Err(malformed(&format!("invalid sheet state {state}"))),
        })
    }

    /// Sets a sheet's visibility (ADR-0009 §8). Hiding the last visible
    /// sheet is [`Error::LastVisibleSheet`]; hiding the active sheet moves
    /// the active tab to the next visible sheet; a hidden sheet is never
    /// `tabSelected`.
    ///
    /// `docProps/app.xml` is kept consistent when its shape is recognized
    /// (ADR-0009 §11); otherwise it is left byte-identical.
    pub fn set_sheet_state(&mut self, sheet: &str, state: SheetState) -> Result<()> {
        self.structural_guard()?;
        let i = self.sheet_pos(sheet)?;
        let mut visible: Vec<bool> = self.sheets.iter().map(|s| s.visible).collect();
        visible[i] = state == SheetState::Visible;
        if !visible.iter().zip(&self.sheets).any(|(v, s)| *v && s.kind == SheetKind::Worksheet) {
            return Err(Error::LastVisibleSheet);
        }
        let wb_part = self.workbook_part.clone();
        let mut change = Change::default();
        let active = {
            let doc = change.doc(&mut self.pkg, &wb_part)?;
            let kids = sheet_children(doc)?;
            {
                let mut sheets = sheets_lens(doc)?;
                let mut s = sml::SheetViewMut(sheets.nth_child_mut_at::<sml::Sheet>(kids[i]).ok_or_else(|| malformed("sheet"))?);
                match state {
                    SheetState::Visible => {
                        s.remove_state()?;
                    }
                    SheetState::Hidden => s.set_state(SheetStateValues::Hidden)?,
                    SheetState::VeryHidden => s.set_state(SheetStateValues::VeryHidden)?,
                }
            }
            Self::remap_views(doc, &|x| x, &visible)?
        };
        let before = self.listed()?;
        let mut after = before.clone();
        after[i].very_hidden = state == SheetState::VeryHidden;
        self.stage_app_xml(&mut change, &before, &after, None, None)?;
        // only `workbook.xml` (the `state` attribute, the views) and `app.xml` change, and no
        // cell: kept, unless the workbook part has a text the style scan reads (the attribute
        // it rewrites might be that text)
        change.keep = Keep::ALL.unless_style_scan_text(&[String::from_utf8_lossy(&self.pkg.read_part(&wb_part)?).as_ref()]);
        // no sheet moves and no worksheet changes but `tabSelected`: the narrowed rebuild keeps every
        // sheet's census, index and context, and loads the new first visible sheet's (ADR-0024 C6f follow-up 7)
        change.narrow = Some((0..self.sheets.len()).map(Some).collect());
        let views_only = if state != SheetState::Visible { self.select_tab(&mut change, active.map(|a| a as usize), &[])? } else { HashSet::new() };
        self.commit_with_views(change, &views_only, |_, _| Ok(())).map(drop)
    }

    // ADR-0039 G-R6 / G-W7

    /// The 0-based `activeTab` of the first `workbookView` (0 when it has none or there is no
    /// view: openpyxl, Excel and `remap_views` read view 0 only). Not clamped: an index past the
    /// last sheet is returned as stored (openpyxl's `wb.active` is then `None`).
    pub fn active_sheet(&mut self) -> Result<usize> {
        match self.workbook_views()?.first().map(|v| v[5].trim().to_owned()).filter(|v| !v.is_empty()) {
            None => Ok(0),
            Some(v) => v.parse().map_err(|_| malformed("invalid activeTab")),
        }
    }

    /// Makes a visible sheet the active one: `activeTab` of the first `workbookView` (created with
    /// `bookViews` when absent) and `tabSelected` on that sheet only, as a hide does. A hidden
    /// sheet is [`Error::InvalidSetting`] (openpyxl: "Only visible sheets can be made active"); an
    /// `mc:AlternateContent` in `bookViews` is refused as `set_workbook_views` does.
    pub fn set_active_sheet(&mut self, sheet: &str) -> Result<()> {
        self.structural_guard()?;
        let i = self.sheet_pos(sheet)?;
        if !self.sheets[i].visible {
            return Err(Error::InvalidSetting { what: "active sheet".into(), reason: format!("{} is not visible", self.sheets[i].name) });
        }
        {
            let doc = self.pkg.xml_part(&self.workbook_part)?;
            let workbook = doc.lens::<sml::Workbook>()?;
            crate::worksheet::refuse_alternate_content(workbook.raw(), sml::BookViews::QNAME)?;
            if let Some(views) = workbook.child::<sml::BookViews>() {
                crate::worksheet::refuse_alternate_content(views.raw(), sml::WorkbookViewElement::QNAME)?;
            }
        }
        if self.active_sheet()? == i {
            return Ok(());
        }
        let wb_part = self.workbook_part.clone();
        let mut change = Change::default();
        {
            let doc = change.doc(&mut self.pkg, &wb_part)?;
            let mut wb = doc.lens_mut::<sml::Workbook>()?;
            let mut bv = wb.get_or_insert::<sml::BookViews>()?;
            if !bv.node().elements().any(|e| e.is(sml::WorkbookViewElement::QNAME)) {
                bv.insert::<sml::WorkbookViewElement>()?;
            }
            let mut v = sml::WorkbookViewElementViewMut(bv.nth_child_mut::<sml::WorkbookViewElement>(0).expect("one view"));
            v.set_active_tab(i as u32)?;
        }
        change.keep = Keep::ALL.unless_style_scan_text(&[String::from_utf8_lossy(&self.pkg.read_part(&wb_part)?).as_ref()]);
        change.narrow = Some((0..self.sheets.len()).map(Some).collect());
        let views_only = self.select_tab(&mut change, Some(i), &[])?;
        self.commit_with_views(change, &views_only, |_, _| Ok(())).map(drop)
    }

    /// Sets (`Some(0xRRGGBB)`) or removes (`None`) a worksheet's tab colour
    /// (`sheetPr/tabColor/@rgb`).
    pub fn set_tab_color(&mut self, sheet: &str, rgb: Option<u32>) -> Result<()> {
        self.set_tab_color_attributes(sheet, &tab_color_rgb(rgb))
    }

    /// Writes the color attributes of a worksheet tab, or clears the color
    /// if the attribute list is empty.
    pub fn set_tab_color_attributes(&mut self, sheet: &str, attributes: &[(&str, String)]) -> Result<()> {
        let (colors, part) = self.tab_color_call(sheet, attributes)?;
        let mut change = Change::default();
        let keep;
        {
            let doc = change.doc(&mut self.pkg, &part)?;
            // the attributes this call sets or removes, old and new: no scan name among them
            let mut texts: Vec<String> = colors.iter().map(|(_, value)| (*value).clone()).collect();
            for node in doc.root().elements().filter(|e| e.is(sml::SheetProperties::QNAME)) {
                for color in node.elements().filter(|e| e.is(sml::TabColor::QNAME)) {
                    texts.extend(TAB_COLOR_KEYS.iter().filter_map(|key| color.attr(ooxml_core::QName::new("", key)).map(str::to_owned)));
                }
            }
            keep = Keep::ALL.unless_style_scan_text(&texts.iter().map(String::as_str).collect::<Vec<_>>());
            let mut ws = doc.lens_mut::<sml::Worksheet>()?;
            match colors.as_slice() {
                [] => {
                    if let Some(pr) = ws.child_mut::<sml::SheetProperties>() {
                        sml::SheetPropertiesViewMut(pr).remove_tab_color();
                    }
                }
                _ => {
                    let pr = ws.get_or_insert::<sml::SheetProperties>()?;
                    let mut pr = sml::SheetPropertiesViewMut(pr);
                    let mut color = pr.get_or_insert_tab_color()?;
                    for key in TAB_COLOR_KEYS {
                        let attribute = ooxml_core::QName::new("", key);
                        if let Some((_, value)) = colors.iter().find(|(candidate, _)| *candidate == key) {
                            color.0.set_attr(attribute, value)?;
                        } else {
                            color.0.remove_attr(attribute)?;
                        }
                    }
                }
            }
        }
        // the call's own `keep`: a value with a style scan name still drops the style registry
        change.keep = keep;
        // only `sheetPr/tabColor` changes, which no census entry, row index or context reads (as
        // `tabSelected` for `select_tab`, #603): the sheet is not touched, the narrowed rebuild keeps
        // every sheet's state, and a sheet not detached before is views-only (ADR-0031 §4)
        change.narrow = Some((0..self.sheets.len()).map(Some).collect());
        let views_only = if tab_color_touched() { HashSet::new() } else { HashSet::from([part]) };
        self.commit_with_views(change, &views_only, |_, _| Ok(())).map(drop)
    }

    /// The checks of [`Self::set_tab_color_attributes`], in its order (the keys, the guard, the
    /// sheet): the attributes by key and the sheet's part.
    fn tab_color_call<'a>(&mut self, sheet: &str, attributes: &'a [(&str, String)]) -> Result<(Vec<(&'static str, &'a String)>, String)> {
        let colors: Vec<_> = attributes.iter().map(|(key, value)| {
            TAB_COLOR_KEYS.iter().copied().find(|candidate| candidate == key).map(|key| (key, value))
                .ok_or_else(|| malformed("invalid tab color attribute"))
        }).collect::<Result<_>>()?;
        self.structural_guard()?;
        let i = self.sheet_pos(sheet)?;
        if self.sheets[i].kind != SheetKind::Worksheet {
            return Err(Error::NotAWorksheet(self.sheets[i].name.clone()));
        }
        Ok((colors, self.sheets[i].part.clone().expect("worksheet")))
    }

    /// Whether [`Self::set_tab_color_attributes`] would set exactly the attributes the sheet's tab
    /// colour holds now (the same keys and values, the first given of a key as the call takes it;
    /// for the empty list, no `tabColor`), after the call's own checks; changes nothing. The call
    /// has no such branch (it always stages): the Journal's no-op rule (ADR-0031 §4).
    pub(crate) fn tab_color_is(&mut self, sheet: &str, attributes: &[(&str, String)]) -> Result<bool> {
        let (colors, part) = self.tab_color_call(sheet, attributes)?;
        let doc = self.pkg.xml_part(&part)?;
        let current = doc
            .root()
            .elements()
            .find(|e| e.is(sml::SheetProperties::QNAME))
            .and_then(|pr| pr.elements().find(|e| e.is(sml::TabColor::QNAME)));
        Ok(match (colors.is_empty(), current) {
            (true, current) => current.is_none(),
            (false, None) => false,
            (false, Some(color)) => TAB_COLOR_KEYS.iter().all(|key| {
                color.attr(ooxml_core::QName::new("", key)) == colors.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
            }),
        })
    }

    // ------------------------------------------------------------ rename

    /// Renames a sheet and rewrites every reference to it that this version
    /// knows (ADR-0009 §6): cell formulas on every worksheet, defined names,
    /// chart `c:f`/`c15:f`, `hyperlink/@location`, `#Sheet!…` relationship
    /// targets and a pivot cache's `worksheetSource/@sheet`. Any other
    /// mention of the old name in sheet-prefix form (data validation,
    /// conditional formatting, x14 `xm:f`, table formulas, form controls,
    /// `[0]Sheet!` self-references, parts that do not parse, …) refuses the
    /// rename ([`Error::UnrewritableReference`]) instead of leaving a broken
    /// reference, as does a consolidation `rangeSet`/`dataRef` naming the
    /// sheet. Returns what was rewritten.
    ///
    /// `docProps/app.xml` is kept consistent when its shape is recognized
    /// (ADR-0009 §11); otherwise it is left byte-identical.
    pub fn rename_sheet(&mut self, sheet: &str, new_name: &str) -> Result<Vec<RewrittenLocation>> {
        self.structural_calc = None;
        self.sheet_structure_guard("rename_sheet")?;
        let i = self.sheet_pos(sheet)?;
        let old = self.sheets[i].name.clone();
        if old == new_name {
            return Ok(Vec::new());
        }
        self.check_new_name(new_name, Some(i))?;
        if self.pkg.part_names().any(|p| self.pkg.content_type(p).is_some_and(|ct| ct.starts_with(CT_ACTIVEX))) {
            return Err(Error::BinaryReferencesPossible);
        }
        let edit = PrefixEdit::Rename { old: fold(&old), new: new_name };
        use crate::workbook::{prof, tick};
        let t = tick();
        let quiet = self.closed_world_scan(&old, &[], &edit)?;
        prof("rename: closed_world_scan", t);
        let mut change = Change::default();
        let mentions = |t: &str| names::mentions_prefix(t, &old);
        let needle = scan::Needle::new(&old);
        let skipping = Skipping { needle: Some(&needle), quiet: Some(&quiet) };
        let t = tick();
        self.rewrite_everywhere(&mut change, &edit, &mentions, &[], &[], &skipping)?;
        prof("rename: rewrite_everywhere", t);
        let t = tick();
        self.rewrite_registered_formulas(&mut change, &edit, &mentions, &[], &skipping)?;
        prof("rename: rewrite_registered_formulas", t);
        let t = tick();
        self.rewrite_raw_sheet_names(&mut change, &old, new_name, &quiet)?;
        prof("rename: rewrite_raw_sheet_names", t);
        let t = tick();
        // Phase1: CELL/INFO callers and Everything (ADR-0009 §6)
        let seeds = self.formulas_where(&|t| {
            lex(t).is_ok_and(|toks| toks.iter().any(|k| matches!(&k.kind, TokKind::Func(f) if f == "CELL" || f == "INFO")))
        });
        prof("rename: CELL/INFO seeds", t);
        let t = tick();
        let inv = self.invalidate(&mut change, &seeds, Vec::new(), &[])?;
        prof("rename: invalidate", t);
        let t = tick();
        let wb_part = self.workbook_part.clone();
        {
            let doc = change.doc(&mut self.pkg, &wb_part)?;
            let kids = sheet_children(doc)?;
            let mut sheets = sheets_lens(doc)?;
            let mut s = sml::SheetViewMut(sheets.nth_child_mut_at::<sml::Sheet>(kids[i]).ok_or_else(|| malformed("sheet"))?);
            s.set_name(&crate::escape::encode(new_name))?;
        }
        let targets = self.hyperlink_targets(&edit);
        // a name with a control character cannot be written into a
        // relationship Target (ADR-0009 §6, review R3-m4)
        if let Some((src, id, _, _)) = targets.first()
            && new_name.chars().any(char::is_control)
        {
            return Err(Error::UnrewritableReference {
                part: ooxml_core::opc::rels_part_name(src.as_deref()),
                location: format!("relationship {id} (a control character cannot be written into a Target)"),
            });
        }
        let listed_before = self.listed()?;
        let mut listed_after = listed_before.clone();
        listed_after[i].name = new_name.to_owned();
        if locations::sheet_rewrites(73, false).next().is_some() {
            self.stage_app_xml(&mut change, &listed_before, &listed_after, Some(&edit), None)?;
        }
        for (src, id, before, after) in &targets {
            change.rewritten.push(RewrittenLocation {
                part: ooxml_core::opc::rels_part_name(src.as_deref()),
                location: format!("relationship {id}"),
                before: before.clone(),
                after: after.clone(),
            });
        }
        // a rename rewrites formula text, names and targets, no cell, string or style; the style
        // scan reads text, so a name (old or new) with a scan name drops the style registry
        // (the rewritten formulas, names and targets are text too: `numFmtId='9'!A1` is a formula
        // naming a sheet `'9'`, and renaming that sheet changes what the scan reads)
        let mut texts = vec![old.as_str(), new_name];
        texts.extend(change.rewritten.iter().flat_map(|r| [r.before.as_str(), r.after.as_str()]));
        change.keep = Keep::ALL.unless_style_scan_text(&texts);
        change.narrow = Some((0..self.sheets.len()).map(Some).collect());
        prof("rename: sheet list, targets, app.xml", t);
        let t = tick();
        let out = self.commit(change, |plan, pkg| {
            for (src, id, _, after) in &targets {
                plan.set_relationship_target(pkg, src.as_deref(), id, after)?;
            }
            Ok(())
        })?;
        prof("rename: commit (+ narrowed rebuild)", t);
        self.record_structural(inv, false, 0);
        Ok(out)
    }

    /// `(source, Id, old target, new target)` of every internal `#Sheet!…`
    /// relationship target to rewrite.
    fn hyperlink_targets(&self, edit: &PrefixEdit<'_>) -> Vec<(Option<String>, String, String, String)> {
        let mut out = Vec::new();
        if locations::sheet_rewrites(71, matches!(edit, PrefixEdit::Delete { .. })).next().is_none() {
            return out;
        }
        let mut sources: Vec<Option<String>> = vec![None];
        sources.extend(self.pkg.part_names().filter(|p| !p.ends_with(".rels")).map(|p| Some(p.to_owned())));
        for src in sources {
            let rels = match &src {
                None => self.pkg.package_relationships().clone(),
                Some(s) => match self.pkg.relationships(s) {
                    Ok(r) => r,
                    Err(_) => continue,
                },
            };
            for r in rels.iter().filter(|r| r.target_mode == TargetMode::Internal) {
                let t = r.target.trim_matches(['\t', '\n', '\r', ' ']);
                if let Some(loc) = t.strip_prefix('#')
                    && let Some(new) = rewrite_location(loc, edit)
                {
                    out.push((src.clone(), r.id.clone(), t.to_owned(), format!("#{new}")));
                }
            }
        }
        out
    }

    /// Rewrites cell formulas (worksheets except `skip`), defined names and
    /// (renames only) `hyperlink/@location`s into the change.
    fn rewrite_everywhere(&mut self, change: &mut Change, edit: &PrefixEdit<'_>, mentions: &dyn Fn(&str) -> bool, skip: &[usize], skip_parts: &[String], skipping: &Skipping<'_>) -> Result<()> {
        fn refuse(part: &str, location: String) -> impl FnOnce(Unrewritable) -> Error + use<> {
            let part = part.to_owned();
            move |Unrewritable(why)| Error::UnrewritableReference { part, location: format!("{location} ({why})") }
        }
        let mut done = Vec::new();
        let deleting = matches!(edit, PrefixEdit::Delete { .. });
        let rewrites = |id| locations::sheet_rewrites(id, deleting).next().is_some();
        // defined names
        let wb_part = self.workbook_part.clone();
        let dn = if rewrites(32) { raw_defined_names(self.pkg.xml_part(&wb_part)?) } else { Vec::new() };
        let mut name_edits = Vec::new();
        for (ci, raw) in &dn {
            let (name, local, text) = (&raw.name, raw.local_id(), &raw.text);
            // a name local to a deleted sheet goes with it: not a rewrite
            // (review of PR #53, m2)
            if local.is_some_and(|l| skip.contains(&(l as usize))) {
                continue;
            }
            if skipping.text_cannot_mention(text) {
                continue;
            }
            if let Some(new) = rewrite_formula(text, edit, mentions).map_err(refuse(&wb_part, format!("definedName {name}")))? {
                name_edits.push((*ci, name.clone(), text.clone(), new));
            }
        }
        if !name_edits.is_empty() {
            let doc = change.doc(&mut self.pkg, &wb_part)?;
            let mut l = names_lens(doc)?.ok_or_else(|| malformed("definedNames"))?;
            for (ci, name, before, after) in name_edits {
                let n = l.nth_child_mut_at::<sml::DefinedName>(ci).ok_or_else(|| malformed("definedName"))?;
                sml::DefinedNameViewMut(n).set_text(&after)?;
                done.push(RewrittenLocation { part: wb_part.clone(), location: format!("definedName {name}"), before, after });
            }
        }
        // cell formulas and hyperlink locations
        for (si, s) in self.sheets.clone().iter().enumerate() {
            if s.kind != SheetKind::Worksheet || skip.contains(&si) {
                continue;
            }
            let Some(part) = &s.part else { continue };
            if skipping.is_quiet(part) {
                continue;
            }
            let (cells, links) = {
                let doc = self.pkg.xml_part(part)?;
                let root = doc.root();
                let mut cells = Vec::new();
                if rewrites(4) && let Some(sd) = root.elements().find(|e| e.is(sml::SheetData::QNAME)) {
                    for (ri, row) in sd.indexed_elements().filter(|(_, e)| e.is(sml::Row::QNAME)) {
                        for (ci, c) in row.indexed_elements().filter(|(_, e)| e.is(sml::Cell::QNAME)) {
                            if let Some(f) = c.elements().find(|e| e.is(sml::CellFormula::QNAME)) {
                                let text = crate::escape::decode(&f.text()).into_owned();
                                if skipping.text_cannot_mention(&text) {
                                    continue;
                                }
                                let r = c.attr(sml::Cell::ATTR_R).unwrap_or("?").to_owned();
                                if let Some(new) = rewrite_formula(&text, edit, mentions).map_err(refuse(part, format!("{r} formula")))? {
                                    cells.push((ri, ci, r, text, new));
                                }
                            }
                        }
                    }
                }
                let mut links = Vec::new();
                if rewrites(14) && let Some(hl) = root.elements().find(|e| e.is(sml::Hyperlinks::QNAME)) {
                    for (hi, h) in hl.indexed_elements().filter(|(_, e)| e.is(sml::Hyperlink::QNAME)) {
                        if let Some(loc) = h.attr(ooxml_core::QName::new("", "location"))
                            && !skipping.text_cannot_mention(loc)
                            && let Some(new) = rewrite_location(loc, edit)
                        {
                            links.push((hi, h.attr(ooxml_core::QName::new("", "ref")).unwrap_or("?").to_owned(), loc.to_owned(), new));
                        }
                    }
                }
                (cells, links)
            };
            if cells.is_empty() && links.is_empty() {
                continue;
            }
            let doc = change.doc(&mut self.pkg, part)?;
            for (ri, ci, r, before, after) in cells {
                let ws = doc.lens_mut::<sml::Worksheet>()?;
                let sd = ws.into_child_by::<sml::SheetData>(|_| true).ok_or_else(|| malformed("sheetData"))?;
                let row = sd.into_child_at::<sml::Row>(ri).ok_or_else(|| malformed("row"))?;
                let cell = row.into_child_at::<sml::Cell>(ci).ok_or_else(|| malformed("cell"))?;
                let mut c = sml::CellViewMut(cell);
                c.cell_formula_mut().ok_or_else(|| malformed("f"))?.set_text(&crate::escape::encode(&after))?;
                done.push(RewrittenLocation { part: part.clone(), location: format!("{r} formula"), before, after });
            }
            for (hi, r, before, after) in links {
                let ws = doc.lens_mut::<sml::Worksheet>()?;
                let hl = ws.into_child_by::<sml::Hyperlinks>(|_| true).ok_or_else(|| malformed("hyperlinks"))?;
                let h = hl.into_child_at::<sml::Hyperlink>(hi).ok_or_else(|| malformed("hyperlink"))?;
                sml::HyperlinkViewMut(h).set_location(&after)?;
                done.push(RewrittenLocation { part: part.clone(), location: format!("hyperlink {r}"), before, after });
            }
        }
        // chart series formulas (`c:f`): spliced into the original bytes
        let charts: Vec<String> = self
            .pkg
            .part_names()
            .filter(|p| !skip_parts.iter().any(|s| s == p))
            .filter(|p| self.pkg.content_type(p).is_some_and(|ct| ct.split(';').next().unwrap_or_default().trim().eq_ignore_ascii_case(CT_CHART)))
            .map(str::to_owned)
            .collect();
        for part in charts {
            if skipping.is_quiet(&part) {
                continue;
            }
            let bytes = self.pkg.read_part(&part)?;
            let Ok(doc) = XmlDocument::parse(&bytes) else {
                // quick-xml may read what the tree parser refuses (DTD, depth):
                // a mention there cannot be rewritten
                if mentions(&String::from_utf8_lossy(&bytes)) {
                    return Err(Error::UnrewritableReference { part, location: "a chart this version cannot parse".into() });
                }
                continue;
            };
            let src = doc.source();
            let mut edits: Vec<(std::ops::Range<usize>, String, String)> = Vec::new();
            let mut stack = vec![doc.root()];
            while let Some(n) = stack.pop() {
                stack.extend(n.elements());
                if !locations::sheet_rewrites(47, deleting).any(|row| row.matches_chart_element(n.name())) {
                    continue;
                }
                let text = n.text().into_owned();
                if skipping.text_cannot_mention(&text) {
                    continue;
                }
                let Some(new) = rewrite_formula(&text, edit, mentions).map_err(refuse(&part, "c:f".into()))? else { continue };
                let span = n.span().ok_or_else(|| malformed("c:f span"))?;
                let Some((close, _)) = span.close else { return Err(malformed("c:f without text")) };
                if n.elements().next().is_some() {
                    return Err(Error::UnrewritableReference { part: part.clone(), location: "c:f with child elements".into() });
                }
                edits.push((span.open_end..close, text, new));
            }
            if edits.is_empty() {
                continue;
            }
            edits.sort_by_key(|e| e.0.start);
            let mut out = String::with_capacity(src.len());
            let mut last = 0;
            for (r, before, after) in edits {
                out.push_str(&src[last..r.start]);
                for c in after.chars() {
                    match c {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        c => out.push(c),
                    }
                }
                last = r.end;
                done.push(RewrittenLocation { part: part.clone(), location: "c:f".into(), before, after });
            }
            out.push_str(&src[last..]);
            change.bytes.insert(part, out.into_bytes());
        }
        change.rewritten.extend(done);
        Ok(())
    }

    /// Raw-name locations (no `!`, so the scan cannot see them; ADR-0009 §6
    /// table, review of PR #53 B2): a pivot cache's `worksheetSource/@sheet`
    /// is rewritten; a consolidation `rangeSet/@sheet` or `dataRef/@sheet`
    /// naming the sheet refuses. A source with `r:id` is another workbook.
    fn rewrite_raw_sheet_names(&mut self, change: &mut Change, old: &str, new: &str, quiet: &HashSet<String>) -> Result<()> {
        let of = fold(old);
        let parts: Vec<String> = self
            .pkg
            .part_names()
            .filter(|p| self.pkg.content_type(p).is_some_and(|ct| ct.to_ascii_lowercase().ends_with("xml")))
            .map(str::to_owned)
            .collect();
        for p in parts {
            let pivot = self.pkg.content_type(&p).is_some_and(|ct| ct.ends_with("pivotCacheDefinition+xml"));
            // a part whose text cannot name the sheet has no `sheet` attribute that equals it; a
            // pivot cache that does not parse refuses whatever it says, so those are read
            if !pivot && quiet.contains(&p) {
                continue;
            }
            let bytes = self.pkg.read_part(&p)?;
            // pre-filter on the element names, which XML cannot escape: the
            // name itself may be written with entities (`R&amp;D`, `D&#97;ta`)
            // or `_xHHHH_` (PR #53 review R2-B1)
            if !["worksheetSource", "rangeSet", "dataRef"].iter().any(|e| bytes.windows(e.len()).any(|w| w == e.as_bytes())) {
                continue;
            }
            let Ok(d) = XmlDocument::parse(&bytes) else {
                if pivot {
                    return Err(Error::UnrewritableReference { part: p, location: "a pivot cache this version cannot parse".into() });
                }
                continue;
            };
            let mut rewrite = None;
            let mut stack = vec![(d.root(), Vec::<(String, String)>::new())];
            while let Some((n, mut path)) = stack.pop() {
                path.push((n.name().ns().to_owned(), n.name().local().to_owned()));
                stack.extend(n.elements().map(|child| (child, path.clone())));
                let local = n.name().local();
                if !matches!(local, "worksheetSource" | "rangeSet" | "dataRef") || n.name().ns() != crate::SML_NS {
                    continue;
                }
                let Some(sheet) = n.attr(ooxml_core::QName::new("", "sheet")) else { continue };
                if fold(&crate::escape::decode(sheet)) != of || n.attrs().iter().any(|a| a.name().local() == "id" && a.name().ns() == R_NS) {
                    continue;
                }
                let at_source = pivot && locations::find(PartKind::PivotCache, &path, Some("sheet"), None)
                    .is_some_and(|row| row.id == 72 && row.rename == Rule::Rewrite);
                if !at_source {
                    return Err(Error::UnrewritableReference { part: p, location: format!("<{local}> attribute sheet") });
                }
                rewrite = Some(crate::escape::decode(sheet).into_owned());
            }
            if let Some(before) = rewrite {
                let doc = change.doc(&mut self.pkg, &p)?;
                let def = doc.lens_mut::<sml::PivotCacheDefinition>()?;
                let src = def.into_child_by::<sml::CacheSource>(|_| true).ok_or_else(|| malformed("cacheSource"))?;
                let ws = src.into_child_by::<sml::WorksheetSource>(|_| true).ok_or_else(|| malformed("worksheetSource"))?;
                // ST_Xstring, as `sheet/@name` (review R2 nit)
                sml::WorksheetSourceViewMut(ws).set_sheet(&crate::escape::encode(new))?;
                change.rewritten.push(RewrittenLocation { part: p, location: "worksheetSource sheet".into(), before, after: new.to_owned() });
            }
        }
        Ok(())
    }

    /// Stages formulas in the additional ADR-0018 locations. Legacy writers
    /// retain their existing report labels and serialization order.
    fn rewrite_registered_formulas(
        &self, change: &mut Change, edit: &PrefixEdit<'_>, mentions: &dyn Fn(&str) -> bool, skip: &[String], skipping: &Skipping<'_>,
    ) -> Result<()> {
        for part in self.pkg.part_names().filter(|part| !skip.iter().any(|p| p == part)) {
            // untouched by this change and unable to name the sheet: nothing in it is a mention
            if skipping.is_quiet(part) && !change.docs.contains_key(part) && !change.bytes.contains_key(part) {
                continue;
            }
            let ct = self.pkg.content_type(part).unwrap_or_default();
            let ct = ct.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
            let kind = if ct == CT_WORKSHEET && self.sheets.iter().any(|sheet| sheet.part.as_deref() == Some(part)) {
                PartKind::Worksheet
            } else if ct == CT_CHART {
                PartKind::Chart
            } else {
                locations::additional_part(&ct)
            };
            if matches!(kind, PartKind::Other | PartKind::ChartEx) {
                continue;
            }
            let bytes = if let Some(doc) = change.docs.get(part) {
                doc.serialize().into_bytes()
            } else if let Some(bytes) = change.bytes.get(part) {
                bytes.clone()
            } else {
                self.pkg.read_part(part)?
            };
            if kind == PartKind::Chart && !bytes.windows(b"pivotSource".len()).any(|window| window == b"pivotSource") {
                continue;
            }
            if kind == PartKind::Worksheet && ![b"conditionalFormatting".as_slice(), b"dataValidations", b"controls", b"extLst"].iter().any(|tag| bytes.windows(tag.len()).any(|window| window == *tag)) {
                continue;
            }
            let doc = match XmlDocument::parse(&bytes) {
                Ok(doc) => doc,
                Err(_) if mentions(&String::from_utf8_lossy(&bytes)) => {
                    return Err(Error::UnrewritableReference { part: part.to_owned(), location: "a part this version cannot parse".into() });
                }
                Err(_) => continue,
            };
            let mut ranges = Vec::new();
            collect_registered_formulas(doc.source(), doc.root(), &mut Vec::new(), None, kind, part, edit, mentions, &mut ranges)?;
            if ranges.is_empty() {
                continue;
            }
            let source = doc.source();
            let mut xml = String::with_capacity(source.len());
            let mut cursor = 0;
            ranges.sort_by_key(|(range, _, _)| range.start);
            for (range, rewrite, attribute) in ranges {
                xml.push_str(&source[cursor..range.start]);
                let escaped = quick_xml::escape::partial_escape(rewrite.after.as_str());
                match attribute.then(|| source.as_bytes()[range.start - 1]) {
                    Some(b'\'') => xml.push_str(&escaped.replace('\'', "&apos;")),
                    Some(b'"') => xml.push_str(&escaped.replace('"', "&quot;")),
                    _ => xml.push_str(&escaped),
                }
                cursor = range.end;
                change.rewritten.push(rewrite);
            }
            xml.push_str(&source[cursor..]);
            if kind == PartKind::Chart {
                change.bytes.insert(part.to_owned(), xml.into_bytes());
            } else {
                change.docs.insert(part.to_owned(), XmlDocument::parse(xml.as_bytes())?);
            }
        }
        Ok(())
    }

    /// The closed-world scan over every XML part except `skip` (ADR-0009
    /// §6): a mention of `name` in sheet-prefix form outside the places
    /// this version rewrites (or leaves on purpose) refuses.
    ///
    /// Returns the parts it did not need to scan because their raw text cannot
    /// name the sheet (`scan::Needle::part_cannot_mention`): no later pass over
    /// the package's own bytes of such a part can find a mention either.
    fn closed_world_scan(&self, name: &str, skip: &[String], edit: &PrefixEdit<'_>) -> Result<HashSet<String>> {
        let needle = scan::Needle::new(name);
        let mut quiet = HashSet::new();
        let worksheets: HashSet<&str> = self.sheets.iter().filter(|s| s.kind == SheetKind::Worksheet).filter_map(|s| s.part.as_deref()).collect();
        for p in self.pkg.part_names() {
            if skip.iter().any(|s| s == p) || Some(p) == self.calc_chain.as_deref() {
                continue;
            }
            let ct = self.pkg.content_type(p).unwrap_or_default();
            let essence = ct.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
            let xmlish = essence.ends_with("/xml") || essence.ends_with("+xml") || essence.contains("vmldrawing") || p.ends_with(".rels");
            if !xmlish {
                continue;
            }
            let lower = p.to_ascii_lowercase();
            let kind = if worksheets.contains(p) {
                PartKind::Worksheet
            } else if p == self.workbook_part {
                PartKind::Workbook
            } else if essence == CT_CHART {
                PartKind::Chart
            } else if lower.ends_with(".rels") {
                PartKind::Relationships
            } else if lower.starts_with("docprops/")
                || essence.ends_with("sharedstrings+xml")
                || essence.contains("comments")
                || essence.contains("threadedcomments")
                || essence.ends_with("person+xml")
                // another workbook's names and sheets (review R2 nit)
                || essence.ends_with("externallink+xml")
            {
                PartKind::NonReference
            } else {
                locations::additional_part(&essence)
            };
            #[cfg(any(test, feature = "test-support"))]
            crate::read_counts::note(crate::read_counts::Read::FormulaScan);
            let bytes = self.pkg.read_part(p)?;
            if needle.part_cannot_mention(&bytes) {
                quiet.insert(p.to_owned());
                continue;
            }
            scan_part(p, &bytes, kind, name, Some(edit))?;
        }
        Ok(quiet)
    }

    // ------------------------------------------------------------ delete

    pub(crate) fn package_without_initial_sheet(&mut self) -> Result<Package> {
        self.check_editable()?;
        let [sheet] = self.sheets.as_slice() else {
            return Err(malformed("empty output requires the initial workbook template"));
        };
        if sheet.name != "Sheet1" || sheet.kind != SheetKind::Worksheet {
            return Err(malformed("empty output requires the initial workbook template"));
        }
        let part = sheet.part.clone().expect("worksheet");
        let mut change = Change::default();
        let workbook = change.doc(&mut self.pkg, &self.workbook_part)?;
        let children = sheet_children(workbook)?;
        sheets_lens(workbook)?.remove_at(children[0]);
        Self::remap_views(workbook, &|_| 0, &[])?;
        let before = self.listed()?;
        self.stage_app_xml(&mut change, &before, &[], None, Some("Sheet1"))?;

        let mut package = self.pkg.fork();
        let mut plan = RegistryPlan::new(&package);
        for (name, doc) in change.docs {
            plan.stage_part(&package, &name, doc)?;
        }
        plan.remove_parts(&package, &[part.as_str()], &[REL_WORKSHEET])?;
        package.apply(plan)?;
        Ok(package)
    }

    /// Deletes a worksheet or chart sheet with the parts it owns (ADR-0009 §5): drawings,
    /// charts, comments, VML, tables, printer settings, images, unless
    /// another part also uses them. References to it become a bare `#REF!`;
    /// 3-D endpoints move inward; names local to it are removed;
    /// `calcChain.xml` is removed. Refused for the last visible sheet,
    /// pivot sources, tables used elsewhere, sheets with parts outside the
    /// cascade table, and references this version cannot rewrite. Names
    /// local to the sheet go with it and are not reported as rewritten.
    ///
    /// `docProps/app.xml` is kept consistent when its shape is recognized
    /// (ADR-0009 §11); otherwise it is left byte-identical.
    pub fn delete_sheet(&mut self, sheet: &str) -> Result<Vec<RewrittenLocation>> {
        self.delete(sheet, false, false)
    }

    /// [`Self::delete_sheet`], but refused ([`Error::SheetInUse`]) when
    /// anything outside the sheet still refers to it: a reference the
    /// lenient delete would rewrite, a 3-D span through it, a
    /// `hyperlink/@location` or a `#Sheet!` target. Its own local names
    /// (e.g. a print area) do not count.
    pub fn delete_sheet_strict(&mut self, sheet: &str) -> Result<Vec<RewrittenLocation>> {
        self.delete(sheet, true, false)
    }

    /// Deletes a worksheet or chart sheet, allowing zero sheets afterward.
    /// A nonempty workbook still needs a visible worksheet.
    pub fn delete_sheet_allow_empty(&mut self, sheet: &str) -> Result<Vec<RewrittenLocation>> {
        self.delete(sheet, false, true)
    }

    fn delete(&mut self, sheet: &str, strict: bool, allow_empty: bool) -> Result<Vec<RewrittenLocation>> {
        self.structural_calc = None;
        self.sheet_structure_guard("delete_sheet")?;
        let d = self.sheet_pos(sheet)?;
        let entry = self.sheets[d].clone();
        let sheet_relationship = match entry.kind {
            SheetKind::Worksheet => REL_WORKSHEET,
            SheetKind::Chartsheet => REL_CHARTSHEET,
            SheetKind::MacroSheet | SheetKind::DialogSheet | SheetKind::Other => {
                return Err(Error::NotAWorksheet(entry.name.clone()));
            }
        };
        let part = entry.part.clone().ok_or_else(|| malformed("missing sheet part"))?;
        let mut visible: Vec<bool> = self.sheets.iter().map(|s| s.visible).collect();
        visible.remove(d);
        let kinds: Vec<SheetKind> = self.sheets.iter().enumerate().filter(|(i, _)| *i != d).map(|(_, s)| s.kind).collect();
        if !(allow_empty && visible.is_empty()) && !visible.iter().zip(&kinds).any(|(v, k)| *v && *k == SheetKind::Worksheet) {
            return Err(Error::LastVisibleSheet);
        }
        let sheet_id = self.sheet_id_of(d)?;
        // views keyed by sheetId
        {
            let doc = self.pkg.xml_part(&self.workbook_part)?;
            if let Some(cv) = doc.root().elements().find(|e| e.is(sml::CustomWorkbookViews::QNAME))
                && cv.elements().any(|v| v.attr(ooxml_core::QName::new("", "activeSheetId")).and_then(|x| x.trim().parse::<u32>().ok()) == Some(sheet_id))
            {
                return Err(Error::CustomViewReferencesSheet);
            }
        }
        use crate::workbook::{prof, tick};
        let set = self.closed_set(&part)?;
        let t = tick();
        self.check_tables_and_pivots(&entry.name, &set)?;
        prof("delete: check_tables_and_pivots", t);
        let mut skip = set.clone();
        skip.extend(self.calc_chain.clone());
        // rewrites
        let order: Vec<String> = self.sheets.iter().map(|s| fold(&s.name)).collect();
        let names: Vec<String> = self.sheets.iter().map(|s| s.name.clone()).collect();
        let worksheet: Vec<bool> = self.sheets.iter().map(|s| s.kind == SheetKind::Worksheet).collect();
        let edit = PrefixEdit::Delete { deleted: d, order, names, worksheet };
        let t = tick();
        let _ = self.closed_world_scan(&entry.name, &skip, &edit)?;
        prof("delete: closed_world_scan", t);
        let mut change = Change { allow_empty: allow_empty && visible.is_empty(), ..Change::default() };
        // the sheets after `d` move down one; `d` has no new index (its state is dropped)
        change.narrow = Some((0..self.sheets.len()).filter(|&i| i != d).map(Some).collect());
        let mut removal = crate::registry::styles::StyleUses::default();
        if entry.kind == SheetKind::Worksheet && set.iter().any(|p| same_name(p, &part)) {
            let scan = crate::registry::scan_sheet(&self.pkg.read_part(&part)?)?;
            change.removed_shared_refs = scan.shared as i64;
            removal.add_sheet_scan(&scan);
        }
        // The string registry is kept, its `t="s"` count lowered by the sheet's cells (the scan
        // above, of the part that goes with it) and by the strips of `invalidate`: no other
        // census sheet loses cells (the sheet's part is `set`'s first member; another sheet's
        // part is kept by the fixpoint of `closed_set`, its workbook relationship being a use
        // from outside the set). The styles are kept when nothing that leaves reaches a maximum the
        // style registry holds (`Styles::survives_removal`): the sheet's largest `s` (above), the
        // text of its parts and of their relationships, of the workbook's relationships (the
        // sheet's entry goes) and of every part the op stages (added by `commit`).
        for p in &set {
            removal.add_part(self, p);
            removal.add_part(self, &ooxml_core::opc::rels_part_name(Some(p)));
        }
        removal.add_part(self, &ooxml_core::opc::rels_part_name(Some(&self.workbook_part)));
        // the calcChain the commit removes below (not under Deferred) (#574 m1)
        if self.policy != CalcPolicy::Deferred && let Some(cc) = &self.calc_chain {
            removal.add_part(self, cc);
        }
        change.style_removal = Some(removal);
        change.scan_staged_for_styles = true;
        change.keep = Keep::ALL;
        #[cfg(any(test, feature = "test-support"))]
        {
            change.deleted_refs = change.removed_shared_refs;
            change.deleting = true;
            if DELETING_OPS_KEEP.with(std::cell::Cell::get) {
                change.keep = Keep::ALL;
            }
        }
        // the `t="s"` cells the delete takes with the sheet (the strips of
        // `invalidate` add to the field under the strip policy only)
        let sst_removed = change.removed_shared_refs;
        let ename = entry.name.clone();
        let mentions = move |t: &str| names::mentions_prefix(t, &ename);
        self.rewrite_everywhere(&mut change, &edit, &mentions, &[d], &skip, &Skipping::NOTHING)?;
        self.rewrite_registered_formulas(&mut change, &edit, &mentions, &skip, &Skipping::NOTHING)?;
        if strict {
            // everything that refers to the sheet counts, including what
            // the lenient delete leaves alone: 3-D spans through it,
            // hyperlink locations and `#Sheet!` targets (review of PR #53, m2)
            let count = change.rewritten.len() + self.other_references(d, &entry.name)?;
            if count > 0 {
                return Err(Error::SheetInUse { sheet: entry.name.clone(), count });
            }
        }
        // Phase1: everything that read the sheet, 3-D/SHEET callers, Everything
        let whole = Rect { sheet: d, r1: 0, c1: 0, r2: MAX_ROWS - 1, c2: MAX_COLS - 1 };
        let mut seeds = self.three_d_and_sheet_callers();
        seeds.retain(|f| self.census.get(*f).is_some_and(|c| c.sheet != d));
        let inv = self.invalidate(&mut change, &seeds, vec![whole], &[d])?;
        // workbook.xml
        let wb_part = self.workbook_part.clone();
        let d32 = d as u32;
        let active = {
            let doc = change.doc(&mut self.pkg, &wb_part)?;
            let kids = sheet_children(doc)?;
            sheets_lens(doc)?.remove_at(kids[d]);
            remap_local_names(doc, &|i| match i.cmp(&d32) {
                std::cmp::Ordering::Less => Some(i),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(i - 1),
            })?;
            Self::remap_views(doc, &|i| if i > d32 { i - 1 } else { i }, &visible)?
        };
        // the active sheet after the delete, as an old position
        let active_old = active.map(|a| if a as usize >= d { a as usize + 1 } else { a as usize });
        let before = self.listed()?;
        let mut after = before.clone();
        after.remove(d);
        if locations::sheet_rewrites(73, true).next().is_some() {
            self.stage_app_xml(&mut change, &before, &after, None, Some(&entry.name))?;
        }
        let calc_chain = self.calc_chain.clone();
        // C3: Deferred changes nothing about calcChain at write.
        let keep_chain = self.policy == CalcPolicy::Deferred;
        let set_refs: Vec<String> = set.clone();
        let removed_table_max = self.removed_table_max(&set);
        let t = tick();
        let views_only = self.select_tab(&mut change, active_old, &[d])?;
        prof("delete: select_tab", t);
        let out = self.commit_with_views(change, &views_only, move |plan, pkg| {
            let names: Vec<&str> = set_refs.iter().map(String::as_str).collect();
            plan.remove_parts(pkg, &names, &[sheet_relationship])?;
            if !keep_chain && let Some(cc) = &calc_chain {
                plan.remove_parts(pkg, &[cc.as_str()], &[REL_CALC_CHAIN])?;
            }
            Ok(())
        })?;
        self.removed_sheet_ids.push(sheet_id);
        self.forget_removed_tables(&set, removed_table_max);
        self.record_structural(inv, true, sst_removed);
        Ok(out)
    }

    /// References to sheet `d` that a delete does not rewrite: formulas and
    /// names with a 3-D span strictly through it, hyperlink locations and
    /// `#Sheet!` relationship targets.
    fn other_references(&mut self, d: usize, name: &str) -> Result<usize> {
        let f = fold(name);
        let pos_of = |s: &str| self.sheets.iter().position(|x| fold(&x.name) == fold(s));
        let mut n = 0;
        let texts: Vec<String> = self.census.alive().filter(|(_, c)| c.sheet != d).map(|(_, c)| c.text.clone()).chain(self.env_texts()).collect();
        for t in &texts {
            let Ok(toks) = lex(t) else { continue };
            for k in toks {
                let p = match &k.kind {
                    TokKind::Ref(r) => &r.prefix,
                    TokKind::Name { prefix, .. } => prefix,
                    _ => continue,
                };
                if let Prefix::Sheets(a, z) = p
                    && let (Some(pa), Some(pz)) = (pos_of(a), pos_of(z))
                    && pa.min(pz) < d
                    && d < pa.max(pz)
                {
                    n += 1;
                }
            }
        }
        for (i, s) in self.sheets.clone().iter().enumerate() {
            if i == d || s.kind != SheetKind::Worksheet {
                continue;
            }
            let Some(part) = &s.part else { continue };
            let doc = self.pkg.xml_part(part)?;
            if let Some(hl) = doc.root().elements().find(|e| e.is(sml::Hyperlinks::QNAME)) {
                n += hl.elements().filter_map(|h| h.attr(ooxml_core::QName::new("", "location"))).filter(|l| names::mentions_prefix(l, name)).count();
            }
        }
        n += self.hyperlink_targets(&PrefixEdit::Rename { old: f, new: "x" }).len();
        Ok(n)
    }

    fn sheet_id_of(&mut self, pos: usize) -> Result<u32> {
        let doc = self.pkg.xml_part(&self.workbook_part)?;
        let kids = sheet_children(doc)?;
        let sheets = doc.root().elements().find(|e| e.is(sml::Sheets::QNAME)).expect("checked");
        let s = sheets.children()[kids[pos]].as_element().expect("element");
        s.attr(ooxml_core::QName::new("", "sheetId")).and_then(|v| v.trim().parse().ok()).ok_or_else(|| malformed("sheet without sheetId"))
    }

    /// The sheet and every part reachable from it through the cascade
    /// relationship types that no part outside the set reaches.
    fn closed_set(&self, sheet_part: &str) -> Result<Vec<String>> {
        let mut set = vec![sheet_part.to_owned()];
        let mut unsupported = Vec::new();
        let mut i = 0;
        while i < set.len() {
            let p = set[i].clone();
            i += 1;
            let rels = self.pkg.relationships(&p)?;
            for r in rels.iter() {
                if r.target_mode == TargetMode::External {
                    continue;
                }
                if r.target.trim().starts_with('#') {
                    continue;
                }
                let ty = last_segment(&r.rel_type);
                if ty == "hyperlink" {
                    continue;
                }
                if !CASCADE.contains(&ty) {
                    unsupported.push(r.rel_type.clone());
                    continue;
                }
                let Some(t) = rels.resolve(r) else { continue };
                let Some(canon) = self.pkg.part_names().find(|n| same_name(n, &t)).map(str::to_owned) else { continue };
                if !set.contains(&canon) {
                    set.push(canon);
                }
            }
        }
        if !unsupported.is_empty() {
            unsupported.sort();
            unsupported.dedup();
            return Err(Error::SheetHasUnsupportedParts { rel_types: unsupported });
        }
        // keep parts that something outside the set uses (fixpoint)
        loop {
            let mut keep = None;
            for p in set.iter().skip(1) {
                let inc = self.pkg.incoming_relationships(p)?;
                if inc.iter().any(|r| r.source.as_ref().is_none_or(|s| !set.iter().any(|x| same_name(x, s)))) {
                    keep = Some(p.clone());
                    break;
                }
            }
            match keep {
                Some(k) => set.retain(|x| *x != k),
                None => break,
            }
        }
        Ok(set)
    }

    /// `TableInUse` / `SheetIsPivotSource` (ADR-0009 §5).
    ///
    /// A table of the closed set is in use when a part outside the set
    /// names it in a structured reference (`Name[`, any text or attribute:
    /// cell formulas, names, other tables' formulas, data validation, …) or
    /// an x15 table slicer cache points at its id; uses on the deleted sheet
    /// itself go with it (review of PR #53, m3). A pivot cache that takes its
    /// data from the sheet — `worksheetSource/@sheet`, or `@name` naming one
    /// of its tables or a defined name that refers to it (M2) — refuses; so
    /// does a consolidation `rangeSet`/`dataRef` naming it.
    fn check_tables_and_pivots(&self, sheet_name: &str, set: &[String]) -> Result<()> {
        let mut tables: Vec<(String, Option<String>)> = Vec::new();
        for p in set {
            if self.pkg.content_type(p).is_some_and(|ct| ct.ends_with("table+xml"))
                && let Ok(d) = XmlDocument::parse(&self.pkg.read_part(p)?)
            {
                let id = d.root().attr(ooxml_core::QName::new("", "id")).map(str::to_owned);
                for a in ["name", "displayName"] {
                    if let Some(n) = d.root().attr(ooxml_core::QName::new("", a)) {
                        tables.push((n.to_owned(), id.clone()));
                    }
                }
            }
        }
        let sf = fold(sheet_name);
        let wb_names = self.pkg.parsed_part(&self.workbook_part).map(raw_defined_names).unwrap_or_default();
        // names that refer to the sheet, directly or through other names
        // (`Src2 = Src`, `Src = Data!A1`; review R2-m2). The set only grows,
        // so a cycle of names ends the loop.
        let mut names_on_sheet: Vec<String> = wb_names.iter().filter(|(_, raw)| names::mentions_prefix(&raw.text, sheet_name)).map(|(_, raw)| fold(&raw.name)).collect();
        loop {
            let more: Vec<String> = wb_names
                .iter()
                .filter(|(_, raw)| !names_on_sheet.contains(&fold(&raw.name)))
                .filter(|(_, raw)| {
                    lex(&raw.text).is_ok_and(|toks| toks.iter().any(|k| matches!(&k.kind, TokKind::Name { name, .. } if names_on_sheet.contains(&fold(name)))))
                })
                .map(|(_, raw)| fold(&raw.name))
                .collect();
            if more.is_empty() {
                break;
            }
            names_on_sheet.extend(more);
        }
        // what a refusal below needs in a part: a structured reference or slicer to a table of the
        // set, a pivot or consolidation source (an unparsable pivot cache is always read)
        let mut markers = vec!["worksheetSource", "rangeSet", "dataRef"];
        if !tables.is_empty() {
            markers.extend(["[", "tableSlicerCache"]);
        }
        let parts: Vec<String> = self.pkg.part_names().filter(|p| !set.iter().any(|x| x == p)).map(str::to_owned).collect();
        for p in parts {
            let ct = self.pkg.content_type(&p).unwrap_or_default().to_ascii_lowercase();
            let xmlish = ct.ends_with("xml") || p.ends_with(".rels");
            if !xmlish || p.to_ascii_lowercase().starts_with("docprops/") || ct.contains("sharedstrings") || ct.contains("comments") {
                continue;
            }
            let bytes = self.pkg.read_part(&p)?;
            if !ct.ends_with("pivotcachedefinition+xml") && scan::part_lacks_markers(&bytes, &markers) {
                continue;
            }
            let Ok(d) = XmlDocument::parse(&bytes) else {
                let text = fold(&String::from_utf8_lossy(&bytes));
                if let Some((t, _)) = tables.iter().find(|(t, _)| text.contains(&format!("{}[", fold(t)))) {
                    return Err(Error::TableInUse(t.clone()));
                }
                if ct.ends_with("pivotcachedefinition+xml") && text.contains(&sf) {
                    return Err(Error::SheetIsPivotSource(sheet_name.to_owned()));
                }
                continue;
            };
            let mut stack = vec![d.root()];
            while let Some(n) = stack.pop() {
                stack.extend(n.elements());
                let attr = |a: &'static str| n.attr(ooxml_core::QName::new("", a));
                let texts = std::iter::once(n.text().into_owned()).chain(n.attrs().iter().map(|a| a.value().to_owned()));
                for t in texts {
                    let ft = fold(&t);
                    if let Some((name, _)) = tables.iter().find(|(name, _)| ft.contains(&format!("{}[", fold(name)))) {
                        return Err(Error::TableInUse(name.clone()));
                    }
                }
                match n.name().local() {
                    "tableSlicerCache" => {
                        if let Some((name, _)) = tables.iter().find(|(_, id)| id.is_some() && attr("tableId") == id.as_deref()) {
                            return Err(Error::TableInUse(name.clone()));
                        }
                    }
                    "worksheetSource" if !n.attrs().iter().any(|a| a.name().local() == "id" && a.name().ns() == R_NS) => {
                        let s = attr("sheet").map(|v| fold(&crate::escape::decode(v)));
                        let nm = attr("name").map(fold);
                        let by_table = nm.as_ref().is_some_and(|nm| tables.iter().any(|(t, _)| fold(t) == *nm));
                        let by_name = nm.as_ref().is_some_and(|nm| names_on_sheet.contains(nm));
                        if s.as_deref() == Some(sf.as_str()) || by_table || by_name {
                            return Err(Error::SheetIsPivotSource(sheet_name.to_owned()));
                        }
                    }
                    "rangeSet" | "dataRef" if attr("sheet").map(|v| fold(&crate::escape::decode(v))).as_deref() == Some(sf.as_str()) => {
                        return Err(Error::UnrewritableReference { part: p.clone(), location: format!("<{}> attribute sheet", n.name().local()) });
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

type FormulaRewrite = (std::ops::Range<usize>, RewrittenLocation, bool);

/// What a rename may leave unread (the prefilter of `scan::Needle`, ADR-0009 §6 note): `quiet`
/// are the parts the closed-world scan found unable to name the sheet, `needle` is for a text
/// or a part read here. A delete passes [`Skipping::NOTHING`].
struct Skipping<'a> {
    needle: Option<&'a scan::Needle>,
    quiet: Option<&'a HashSet<String>>,
}

impl Skipping<'_> {
    const NOTHING: Skipping<'static> = Skipping { needle: None, quiet: None };

    fn text_cannot_mention(&self, text: &str) -> bool {
        self.needle.is_some_and(|n| n.text_cannot_mention(text))
    }

    fn is_quiet(&self, part: &str) -> bool {
        self.quiet.is_some_and(|q| q.contains(part))
    }
}

#[expect(clippy::too_many_arguments, reason = "the traversal carries the same dispatch context at each node")]
fn collect_registered_formulas(
    source: &str, node: &ooxml_core::RawNode, path: &mut Vec<(String, String)>, extension: Option<&str>, kind: PartKind,
    part: &str, edit: &PrefixEdit<'_>, mentions: &dyn Fn(&str) -> bool, ranges: &mut Vec<FormulaRewrite>,
) -> Result<()> {
    path.push((node.name().ns().to_owned(), node.name().local().to_owned()));
    let extension = if node.is(ooxml_core::QName::new(crate::SML_NS, "ext")) {
        Some(node.attr(ooxml_core::QName::new("", "uri")).unwrap_or_default())
    } else {
        extension
    };
    let mut rewrite = |attr: Option<&str>, before: &str| -> Result<()> {
        let Some(row) = locations::find(kind, path, attr, extension) else { return Ok(()) };
        if !mentions(before) {
            return Ok(());
        }
        if matches!(row.id, 4 | 32 | 47) || row.syntax != Syntax::PivotSource
            && row.sheet_rule(matches!(edit, PrefixEdit::Delete { .. })) != Rule::Rewrite
        {
            return Ok(());
        }
        if attr == Some("val") && node.attr(ooxml_core::QName::new("", "type")) != Some("formula") {
            return Err(Error::UnrewritableReference { part: part.to_owned(), location: "<cfvo> attribute val".into() });
        }
        let mut location = path.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join("/");
        if let Some(attr) = attr {
            location.push('@');
            location.push_str(attr);
        }
        let refuse = || Error::UnrewritableReference { part: part.to_owned(), location: location.clone() };
        let after = match row.syntax {
            Syntax::PivotSource => {
                let PrefixEdit::Rename { new, .. } = edit else { return Err(refuse()) };
                let (book, source) = before.rsplit_once(']').ok_or_else(refuse)?;
                let (sheet, pivot) = source.rsplit_once('!').ok_or_else(refuse)?;
                if !mentions(&format!("{sheet}!")) || names::needs_quotes(new) {
                    return Err(refuse());
                }
                format!("{book}]{new}!{pivot}")
            }
            _ => {
                let Some(after) = rewrite_formula(before, edit, mentions).map_err(|_| refuse())? else { return Ok(()) };
                after
            }
        };
        let span = node.span().ok_or_else(refuse)?;
        let range = if let Some(attr) = attr {
            let mut reader = quick_xml::Reader::from_str(&source[span.start..span.open_end]);
            let start = match reader.read_event().map_err(|_| refuse())? {
                quick_xml::events::Event::Start(e) | quick_xml::events::Event::Empty(e) => e,
                _ => return Err(refuse()),
            };
            start.attributes().flatten().find(|a| a.key.0 == attr)
                .and_then(|a| match a.value {
                    std::borrow::Cow::Borrowed(s) => source.substr_range(s).map(Into::into),
                    std::borrow::Cow::Owned(_) => None,
                }).ok_or_else(refuse)?
        } else {
            let (close, _) = span.close.ok_or_else(refuse)?;
            if node.children().iter().any(|item| !matches!(item, ooxml_core::xml::RawItem::Text(_))) {
                return Err(refuse());
            }
            span.open_end..close
        };
        ranges.push((range, RewrittenLocation { part: part.to_owned(), location, before: before.to_owned(), after }, attr.is_some()));
        Ok(())
    };
    for attr in node.attrs().iter().filter(|attr| attr.name().ns().is_empty()) {
        rewrite(Some(attr.name().local()), attr.value())?;
    }
    if locations::find(kind, path, None, extension).is_some_and(|row| !matches!(row.id, 4 | 32 | 47)) {
        rewrite(None, &node.text())?;
    }
    for child in node.elements() {
        if path.len() == 1 && kind == PartKind::Worksheet && child.is(sml::SheetData::QNAME) {
            continue;
        }
        collect_registered_formulas(source, child, path, extension, kind, part, edit, mentions, ranges)?;
    }
    path.pop();
    Ok(())
}

/// The `tabColor` attributes `set_tab_color_attributes` takes, in the order it writes them.
const TAB_COLOR_KEYS: [&str; 5] = ["rgb", "theme", "tint", "indexed", "auto"];

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Mutant (ADR-0031 T): the worksheet `set_tab_color_attributes` stages counts as touched (its
    /// census slice is scanned, its row index and context are read again).
    pub static TAB_COLOR_TOUCHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn tab_color_touched() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    return TAB_COLOR_TOUCHED.with(std::cell::Cell::get);
    #[cfg(not(any(test, feature = "test-support")))]
    false
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Mutant: a worksheet `select_tab` alone staged counts as touched (its census slice is
    /// scanned and its row index and context are read again).
    pub static VIEWS_ONLY_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn views_only_off() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    return VIEWS_ONLY_OFF.with(std::cell::Cell::get);
    #[cfg(not(any(test, feature = "test-support")))]
    false
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Mutant: every structural op drops the registries, as `rebuild` does.
    pub static STRUCTURAL_DROPS_REGISTRIES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Mutant: a structural op restores the string registry even after a strip of `t="s"` cells.
    pub static STRUCTURAL_KEEPS_STRIPPED_STRINGS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Mutant: a deleting op (`delete_sheet`, `delete_rows`, `delete_cols`) restores both
    /// registries unconditionally, as the adding ops do (the registries count what it deletes).
    pub static DELETING_OPS_KEEP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Mutant: a delete lowers the kept string registry by the deleted cells only, not by the
    /// `t="s"` caches its strip clears.
    pub static DELETE_FORGETS_STRIPPED_USES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Mutant: a delete lowers the kept string registry twice.
    pub static DELETE_SUBTRACTS_TWICE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Mutant: a delete keeps the string registry even when a cell is both deleted and stripped
    /// (the guard of `deleted_cell_is_stripped` removed).
    pub static DELETE_IGNORES_OVERLAP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Mutant: a name the style scan reads (`dxfId`, ...) does not drop the style registry.
    pub static STYLE_SCAN_TEXT_IGNORED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl StructuralCalc {
    #[doc(hidden)]
    pub fn ts_copy_strips(&self) -> &Vec<CellIndex> {
        &self.copy_strips
    }
    #[doc(hidden)]
    pub fn ts_copy_strips_mut(&mut self) -> &mut Vec<CellIndex> {
        &mut self.copy_strips
    }

    #[doc(hidden)]
    pub fn ts_needs_full_calc(&self) -> bool {
        self.needs_full_calc
    }
    #[doc(hidden)]
    pub fn ts_needs_full_calc_mut(&mut self) -> &mut bool {
        &mut self.needs_full_calc
    }

    #[doc(hidden)]
    pub fn ts_removes_calc_chain(&self) -> bool {
        self.removes_calc_chain
    }
    #[doc(hidden)]
    pub fn ts_removes_calc_chain_mut(&mut self) -> &mut bool {
        &mut self.removes_calc_chain
    }

    #[doc(hidden)]
    pub fn ts_strips(&self) -> &Vec<(usize, CellIndex)> {
        &self.strips
    }
    #[doc(hidden)]
    pub fn ts_strips_mut(&mut self) -> &mut Vec<(usize, CellIndex)> {
        &mut self.strips
    }
}
