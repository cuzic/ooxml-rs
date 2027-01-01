//! [`Workbook`]: open/new/save, the sheet list, the per-sheet contexts that
//! guards need (merges, table headers), the formula census and the
//! calculation state (ADR-0001 Phase0, ADR-0003 Phase1).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use ooxml_core::opc::Relationships;
use ooxml_core::{EnumValue, Package, XmlDocument};
use ooxml_schema::sml::{self, CalculateModeValues, SheetStateValues};

use crate::census::{self, Census, EditBlock, SheetEntry, SheetKind};
use crate::error::{Error, Result};
use crate::formula::precedents::{Env, NameDef, Scope, fold};
use crate::graph::Graph;
use crate::index::SheetIndex;
use crate::rebase::CensusReuse;
use crate::reference::{CellIndex, CellRange, SheetRef};
use crate::worksheet::{CellWrite, UsedRange, Worksheet, text_of};
use crate::core_props;

pub(crate) const REL_WORKSHEET: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";
pub(crate) const REL_CHARTSHEET: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet";
pub(crate) const CT_XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
pub(crate) const CT_XLSM: &str = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";
pub(crate) const CT_XLAM: &str = "application/vnd.ms-excel.addin.macroEnabled.main+xml";
pub(crate) const CT_XLTM: &str = "application/vnd.ms-excel.template.macroEnabled.main+xml";
pub(crate) const CT_XLTX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml";
const XML_WORKBOOK_TYPES: &[(&str, &str)] = &[
    ("xlsx", CT_XLSX),
    ("xlsm", CT_XLSM),
    ("xlam", CT_XLAM),
];

pub const REL_SHARED_STRINGS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings";
pub const REL_CALC_CHAIN: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain";
pub(crate) const REL_TABLE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/table";
const REL_PIVOT_TABLE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotTable";
const REL_QUERY_TABLE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/queryTable";
pub const REL_METADATA: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata";
const CT_WORKSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const CT_MACROSHEETS: &[&str] = &["application/vnd.ms-excel.macrosheet+xml", "application/vnd.ms-excel.intlmacrosheet+xml"];
const CT_DIALOGSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.dialogsheet+xml";
const REL_MACROSHEETS: &[&str] = &[
    "http://schemas.microsoft.com/office/2006/relationships/xlMacrosheet",
    "http://schemas.microsoft.com/office/2006/relationships/xlIntlMacrosheet",
];
const REL_DIALOGSHEET: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/dialogsheet";
const STRICT_NS_PREFIX: &str = "http://purl.oclc.org/ooxml/";

/// The embedded from-scratch template (ADR-0001 "From-scratch path"); its
/// sources are `template/blank/`, built by `template/build.py`.
pub(crate) const TEMPLATE: &[u8] = include_bytes!("../template/blank.xlsx");

/// A table on a sheet: its header rows (empty if `headerRowCount="0"`).
#[derive(Clone, Debug)]
pub(crate) struct TableHeader {
    pub(crate) part: String,
    pub(crate) rel: String,
    pub(crate) name: String,
    pub(crate) rows: Option<CellRange>,
    /// The whole table (`table/@ref`), for Phase4's overlap refusals.
    pub(crate) range: CellRange,
}

/// What a worksheet's guards need besides its tree, loaded when the sheet is
/// first opened for editing.
#[derive(Clone, Debug)]
pub struct SheetContext {
    /// The sheet's merged ranges; Phase4's `merge`/`unmerge` keep it up to
    /// date in the same apply step as the sheet edit (ADR-0014 §3).
    pub(crate) merges: Vec<CellRange>,
    pub(crate) tables: Vec<TableHeader>,
    /// The sheet's PivotTable parts; their `location/@ref` is read only
    /// when a merge needs it (ADR-0014 §3), so a damaged pivot part never
    /// stops a workbook from opening.
    pub(crate) pivots: Vec<String>,
    /// The target of a sheet-level query-table relationship, if any (its
    /// output range is not located, so overlapping features are refused).
    pub(crate) query_table: Option<String>,
}

/// What happens to the cached values of dependents (ADR-0003 §3.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CalcPolicy {
    /// Remove `v`/`t` from every dependent (the default): no reader ever
    /// sees a stale cell-formula value.
    #[default]
    StripDependentCaches,
    /// Keep the dependents' stale cached values and only set
    /// `fullCalcOnLoad`. **Excel only**: LibreOffice, calamine and pandas
    /// show the stale values.
    KeepStaleCaches,
    /// Strip nothing, set no flag and change nothing about calcChain at
    /// write (keyed, barrier or structural ops); the Journal's Commit
    /// finishes the calculation (ADR-0024 C3, J1). Journal-internal until
    /// then: without a finish step the caches stay stale with no flag.
    #[doc(hidden)]
    Deferred,
}

/// `calcPr` as opened (and as changed by edits).
#[derive(Clone, Copy, Debug, Default)]
pub struct CalcState {
    pub(crate) manual: bool,
    pub(crate) iterate: bool,
    pub(crate) full_calc_on_load: bool,
}

/// A step of an edit's apply phase, for fault injection (ADR-0003 §7.3;
/// used only with the `fault-injection` feature).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ApplyStep {
    /// Before removing `calcChain.xml`.
    RemoveCalcChain,
    /// Before installing the edited `workbook.xml`.
    CalcPr,
    /// Before removing dependents' cached values.
    Strip,
    /// Before the shared-formula hand-off.
    HandOff,
    /// Before installing registry additions (`styles.xml`, `sharedStrings.xml`).
    Registries,
    /// Before writing the (first) target cell.
    Target,
    /// Before writing the second cell of a multi-cell plan (the first one
    /// is already written: a partly applied plan).
    LaterTarget,
    /// Before `Package::apply` of a registry transaction (ADR-0003 addendum
    /// P5-pre).
    Registry,
    /// Not a failure point: changes the package between planning and
    /// `Package::apply`, so the registry transaction is stale (the plan's
    /// ordering bug ADR-0017 §2.1 describes). Used with
    /// `inject_apply_failure` only.
    StaleRegistryPlan,
    /// Before updating the formula index.
    Index,
    /// A structural operation (ADR-0009): before the registry plan is
    /// applied.
    StructuralApply,
    /// A structural operation: after apply, before the indexes are rebuilt.
    StructuralRebuild,
    /// A structural operation: inside the rebuild, after the package was
    /// re-read.
    StructuralReindex,
    /// Before a Phase4 range-feature edit (merge, autofilter, protection).
    RangeFeature,
    /// Before inserting the worksheet drawing reference.
    ImageDrawing,
    /// Before inserting the worksheet legacy drawing reference.
    NoteDrawing,
    /// Before recording object identifiers allocated or retired by a comment edit.
    CommentIndex,
    /// Before inserting the worksheet table reference.
    TableParts,
    /// Before inserting the worksheet sparkline group.
    Sparklines,
    /// Before inserting the worksheet drawing reference for a chart.
    ChartDrawing,
}

pub(crate) type ApplyStepHook = ApplyStep;

#[cfg(any(test, feature = "test-support"))]
pub mod state_diff;

/// An `.xlsx`/`.xlsm` workbook opened for lossless editing.
///
/// Phase0's "sheet1" is the **first visible worksheet in workbook order**
/// ([`Self::worksheet`]); Phase1 opens any worksheet by name or index.
/// Every part that is not edited is copied through unchanged on save.
///
/// # Examples
///
/// ```no_run
/// use ooxml_xlsx::{CellValue, Error, Workbook};
///
/// let mut wb = Workbook::open("book.xlsx")?;
/// if let Some(why) = wb.edit_refusal() {
///     return Err(why); // e.g. Error::Poisoned: nothing was changed
/// }
/// let mut ws = wb.worksheet()?;
/// if let Some(CellValue::Number(n)) = ws.cell_a1("B2")?.map(|c| c.value()).transpose()? {
///     ws.cell_mut(1, 1)?.set_number(n + 1.0)?;
/// }
/// ws.cell_mut(0, 0)?.set_string("total")?;
/// wb.save("book.xlsx")?; // temp file + rename: same path is safe
/// # Ok::<(), Error>(())
/// ```
///
/// A complete, runnable version is `examples/edit_cells.rs`.
///
/// Sheet operations that strip dependent formula caches can return the
/// [wrapped-grid error described on `Worksheet`](Worksheet#wrapped-worksheet-grids).
#[derive(Debug)]
pub struct Workbook {
    pub(crate) pkg: Package,
    pub(crate) workbook_part: String,
    pub(crate) comment_guids: HashSet<String>,
    pub(crate) comment_guids_scanned: bool,
    pub(crate) vml_block_high: Option<u32>,
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) comment_random: Option<fn() -> [u8; 16]>,
    /// Where `threads::guid` takes a GUID from (ADR-0031 §6.3): `Draw` outside a Journal
    /// copy op. Never copied by `fork`; `copy_sheet` moves it into its fork and back.
    pub(crate) guid_source: GuidSource,
    pub(crate) sheets: Vec<SheetEntry>,
    pub(crate) first_visible: Option<usize>,
    pub(crate) shared_strings: Option<Vec<String>>,
    /// Positions of the shared-string items in the table part, for reading
    /// an item's tree by index in O(1). Keyed by [`Package::generation`], so
    /// any package change (a registry append included) rebuilds it on the
    /// next read. See [`Self::shared_string_items`].
    shared_string_index: std::sync::Mutex<Option<SharedStringIndex>>,
    pub(crate) contexts: HashMap<usize, SheetContext>,
    /// Row/cell position index per worksheet (built once, kept valid by
    /// every structural write; see `index.rs`).
    pub(crate) indexes: HashMap<usize, SheetIndex>,
    pub(crate) census: Census,
    pub(crate) scalar_guard_cache: crate::scalar::ScalarGuardCache,
    pub(crate) env: Env,
    pub(crate) graph: Option<Graph>,
    pub(crate) calc: CalcState,
    pub(crate) calc_chain: Option<String>,
    pub(crate) policy: CalcPolicy,
    /// Under `KeepStaleCaches`, still run the strip plan (and drop it), so
    /// the refusals the strip can raise match `StripDependentCaches`. Only
    /// the Journal's shadow sets it; the public policy is unchanged.
    pub(crate) validate_strips: bool,
    /// The record of the last successful structural op (ADR-0024 C3c),
    /// taken by [`Workbook::take_structural_calc`].
    pub(crate) structural_calc: Option<crate::sheet_ops::StructuralCalc>,
    /// Cell writes leave `dimension` alone (ADR-0024 C5): the Journal grows it
    /// once at save ([`Workbook::grow_dimension`]). A malformed `dimension/@ref`
    /// is still refused, so the shadow refuses when the sequential workbook
    /// does. Structural ops rewrite it regardless.
    pub(crate) freeze_dimension: bool,
    /// How many times the string registry was activated (a full scan of every
    /// sheet): pins the Journal's per-append cost without a clock.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) string_activations: u32,
    /// A string registry the Journal forgot after a skipped or refused write,
    /// as scanned from the document as it was at the [`Package::generation`]
    /// stored with it: the next activation takes it instead of scanning every
    /// sheet again while the generation is still that one (ADR-0032 §5, M10).
    /// The Journal alone sets it; never cloned.
    pub(crate) parked_strings: Option<(u64, crate::registry::strings::SharedStrings)>,
    /// What the registries' activations read of each text, keyed by its source id (ADR-0032 §5):
    /// the style scan, the save's output scans and the `t="s"` counts in one memo, which needs no
    /// invalidation (a text never changes). Filled by the Journal's activations; cloned by `fork`.
    pub(crate) text_memo: crate::registry::text_memo::TextMemo,
    pub(crate) poisoned: Option<String>,
    /// Phase2 registries (ADR-0006), activated by the first write that
    /// needs them.
    pub(crate) registries: crate::registry::Registries,
    /// Counts rebuilds that discard the active styles registry. The Journal
    /// uses this with the active registry's growth mark.
    pub(crate) style_registry_revision: u64,
    /// `style_sensitive()`'s answer, computed once and dropped whenever a
    /// formula is written or removed (PR #50 review M5).
    pub(crate) style_sensitive: Option<bool>,
    /// Set only by VBA removal, including on forks of that session.
    pub(crate) required_extension: Option<&'static str>,
    from_template: bool,
    template_sheet_taken: bool,
    /// `sheetId`s of sheets deleted in this session (never reused).
    pub(crate) removed_sheet_ids: Vec<u32>,
    /// Worksheets that `select_tab` alone staged (ADR-0024 C6f follow-up 6 (b)) from a tree that
    /// was not detached, each with the identity of the tree it staged, read from the package after
    /// the apply (ADR-0032 §5, M5): detached, but that tree is the original entry's parse (shared
    /// source) with `tabSelected` changed and lens edits since, and the census describes it. Read
    /// by [`Workbook::views_only_original`]; an entry holds while the part's tree is that tree (a
    /// restage replaces the tree, a fork clones it), so nothing clears it.
    pub(crate) views_only: HashMap<String, ooxml_core::TreeId>,
    pub(crate) table_high_water: u32,
    /// The table names by table part, with the [`Package::generation`] they were read at
    /// (ADR-0032 §5, M12): [`Workbook::load_table_names`] reads them again when it differs.
    pub(crate) table_names: Option<(u64, HashMap<String, Vec<String>>)>,
    pub(crate) objects: crate::images::ObjectState,
    #[cfg(feature = "fault-injection")]
    /// The step to fail at, and whether to panic instead of returning `Err`.
    pub(crate) fault: Option<(ApplyStep, bool)>,
}

/// The source of the GUIDs `threads::guid` returns (ADR-0031 §6.3, round 1 M1).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum GuidSource {
    /// Draw from the OS (the default; a plain `Workbook` is always here).
    #[default]
    Draw,
    /// Draw, and push every GUID returned (a Journal copy op, live).
    Record(Vec<String>),
    /// Take the GUIDs a logged copy op recorded, in order (its replay, oracle 1's sequential side).
    Replay(std::collections::VecDeque<String>),
}

impl Workbook {
    /// Copies the current editing state without reopening the ZIP archive.
    pub fn fork(&self) -> Self {
        Self {
            pkg: self.pkg.fork(),
            workbook_part: self.workbook_part.clone(),
            comment_guids: self.comment_guids.clone(),
            comment_guids_scanned: self.comment_guids_scanned,
            vml_block_high: self.vml_block_high,
            #[cfg(any(test, feature = "test-support"))]
            comment_random: self.comment_random,
            guid_source: GuidSource::Draw,
            sheets: self.sheets.clone(),
            first_visible: self.first_visible,
            shared_strings: self.shared_strings.clone(),
            shared_string_index: Default::default(),
            scalar_guard_cache: Default::default(),
            contexts: self.contexts.clone(),
            indexes: self.indexes.clone(),
            census: self.census.clone(),
            env: self.env.clone(),
            graph: self.graph.clone(),
            calc: self.calc,
            calc_chain: self.calc_chain.clone(),
            policy: self.policy,
            validate_strips: self.validate_strips,
            structural_calc: self.structural_calc.clone(),
            freeze_dimension: self.freeze_dimension,
            #[cfg(any(test, feature = "test-support"))]
            string_activations: self.string_activations,
            parked_strings: None,
            // the fork shares the package's original archive, so its texts' entries hold
            text_memo: self.text_memo.clone(),
            poisoned: self.poisoned.clone(),
            registries: self.registries.clone(),
            style_registry_revision: self.style_registry_revision,
            style_sensitive: self.style_sensitive,
            required_extension: self.required_extension,
            from_template: self.from_template,
            template_sheet_taken: self.template_sheet_taken,
            removed_sheet_ids: self.removed_sheet_ids.clone(),
            views_only: self.views_only.clone(),
            table_high_water: self.table_high_water,
            table_names: self.table_names.clone(),
            objects: self.objects.clone(),
            #[cfg(feature = "fault-injection")]
            fault: self.fault,
        }
    }


    /// Opens a file. The whole file is read into memory first, so saving to
    /// the same path is safe.
    ///
    /// Errors: [`ooxml_core::Error::EncryptedPackage`],
    /// [`ooxml_core::Error::StrictNotSupported`] (wrapped in [`Error::Core`]),
    /// [`Error::NoWorkbook`], [`Error::NoVisibleWorksheet`], XML errors of
    /// the parts that are parsed.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::from_package(Package::open(path)?)
    }

    /// Opens a workbook from bytes.
    pub fn from_bytes(bytes: impl Into<std::sync::Arc<[u8]>>) -> Result<Self> {
        #[cfg(any(test, feature = "test-support"))]
        if crate::mutant_hooks::on(crate::mutant_hooks::Hook::ChunkRegisterOnlyFromBytes) {
            let mut pkg = Package::from_bytes(bytes)?;
            pkg.set_chunk_boundaries(CT_WORKSHEET, crate::sheet_chunks::boundaries);
            return Self::from_package(pkg);
        }
        Self::from_package(Package::from_bytes(bytes)?)
    }

    /// A new workbook from the embedded template: one empty worksheet named
    /// `Sheet1`, default styles, and `docProps/core.xml` regenerated with the
    /// current time (installed with `Package::set_part`). Use
    /// [`Self::add_worksheet`] to get the sheet.
    pub fn new() -> Result<Self> {
        Self::new_at(std::time::SystemTime::now())
    }

    /// Creates a template workbook with a caller-supplied creation time.
    pub fn new_at(time: std::time::SystemTime) -> Result<Self> {
        let mut wb = Self::from_bytes(TEMPLATE)?;
        wb.pkg.set_part("docProps/core.xml", core_props::generate(time))?;
        wb.from_template = true;
        Ok(wb)
    }

    /// Creates an editable, zero-sheet template workbook for adapters that allow empty XLSX files.
    pub fn new_empty_at(time: std::time::SystemTime) -> Result<Self> {
        let package = Self::new_at(time)?.package_without_initial_sheet()?;
        let mut workbook = Self::load_package(package, true)?;
        workbook.from_template = true;
        Ok(workbook)
    }

    /// Removes the empty shared string table from a template-based workbook.
    /// Returns false if the template's table has already been removed or used.
    pub fn prune_empty_template_shared_strings(&mut self) -> Result<bool> {
        self.check_editable()?;
        if !self.from_template || !self.shared_strings_active()? {
            return Ok(false);
        }
        let registry = self.registries.strings.as_ref().expect("activated");
        if !registry.is_empty() {
            return Ok(false);
        }
        let part = registry.part.clone();
        let mut plan = ooxml_core::RegistryPlan::new(&self.pkg);
        plan.remove_parts(&self.pkg, &[part.as_str()], &[REL_SHARED_STRINGS])?;
        self.apply_registry_edit(plan, |wb| {
            wb.registries.strings = None;
            wb.shared_strings = None;
            Ok(())
        })?;
        Ok(true)
    }

    /// Returns the XML-based workbook format declared by the package.
    pub fn xml_workbook_type(&self) -> Option<&'static str> {
        let content_type = self.pkg.content_type(&self.workbook_part)?;
        XML_WORKBOOK_TYPES.iter().find(|(_, mime)| *mime == content_type).map(|(name, _)| *name)
    }

    /// Selects an XML-based workbook type for a new template-based workbook.
    pub fn set_template_workbook_type(&mut self, format: &str) -> Result<()> {
        self.check_editable()?;
        if !self.from_template {
            return Err(Error::invalid_argument(None, "workbook format change requires a new workbook".into()));
        }
        let (_, content_type) = XML_WORKBOOK_TYPES.iter().find(|(name, _)| *name == format)
            .ok_or_else(|| Error::invalid_argument(None, format!("unknown XML workbook type {format:?}")))?;
        if self.pkg.content_type(&self.workbook_part) != Some(content_type) {
            self.pkg.set_content_type(&self.workbook_part, content_type)?;
        }
        Ok(())
    }

    /// Wraps an opened package.
    pub fn from_package(pkg: Package) -> Result<Self> {
        Self::load_package(pkg, false)
    }

    /// Opens an XLSX that may have no sheets. A nonempty workbook still needs a visible worksheet.
    pub fn from_bytes_allow_empty(bytes: impl Into<std::sync::Arc<[u8]>>) -> Result<Self> {
        Self::load_package(Package::from_bytes(bytes)?, true)
    }

    /// Every `Workbook` is built here, so every xlsx `Package` gets the
    /// worksheet chunk boundaries (ADR-0030 §2, round 2 m6).
    fn load_package(mut pkg: Package, allow_empty: bool) -> Result<Self> {
        #[cfg(any(test, feature = "test-support"))]
        let register = !crate::mutant_hooks::on(crate::mutant_hooks::Hook::ChunkRegisterOnlyFromBytes);
        #[cfg(not(any(test, feature = "test-support")))]
        let register = true;
        if register {
            pkg.set_chunk_boundaries(CT_WORKSHEET, crate::sheet_chunks::boundaries);
        }
        let l = Loaded::load(&mut pkg, allow_empty, None)?;
        let mut wb = Self {
            pkg,
            workbook_part: l.workbook_part,
            comment_guids: HashSet::new(),
            comment_guids_scanned: false,
            vml_block_high: None,
            #[cfg(any(test, feature = "test-support"))]
            comment_random: None,
            guid_source: GuidSource::Draw,
            sheets: l.sheets,
            first_visible: l.first_visible,
            shared_strings: l.shared_strings,
            shared_string_index: Default::default(),
            scalar_guard_cache: Default::default(),
            contexts: HashMap::new(),
            indexes: HashMap::new(),
            census: l.census,
            env: l.env,
            graph: None,
            calc: l.calc,
            calc_chain: l.calc_chain,
            policy: CalcPolicy::default(),
            validate_strips: false,
            structural_calc: None,
            freeze_dimension: false,
            #[cfg(any(test, feature = "test-support"))]
            string_activations: 0,
            parked_strings: None,
            text_memo: Default::default(),
            poisoned: None,
            registries: Default::default(),
            style_registry_revision: 0,
            style_sensitive: None,
            required_extension: None,
            from_template: false,
            template_sheet_taken: false,
            removed_sheet_ids: Vec::new(),
            views_only: HashMap::new(),
            table_high_water: 0,
            table_names: None,
            objects: Default::default(),
            #[cfg(feature = "fault-injection")]
            fault: None,
        };
        let t0 = tick();
        if let Some(index) = wb.first_visible {
            wb.load_context(index)?;
        }
        prof("load_context(first_visible)", t0);
        Ok(wb)
    }

    /// Re-reads every index (sheet list, census, names, calculation state,
    /// shared strings) from the package, as `open` does (ADR-0009 §2, review
    /// R2-M2: rebuilt, never hand re-indexed). Used after a structural
    /// operation's plan is applied. A failure poisons the workbook: the
    /// package and the indexes may then disagree, so nothing more may be
    /// edited or saved (ADR-0003 §3.1).
    pub fn rebuild(&mut self) -> Result<()> {
        self.rebuild_with_empty(self.sheets.is_empty())
    }

    pub(crate) fn rebuild_with_empty(&mut self, allow_empty: bool) -> Result<()> {
        self.rebuild_narrow(allow_empty, None)
    }

    /// [`Self::rebuild_with_empty`], or with `narrow` the update an op that changed only
    /// the sheet list (and the parts `narrow.touched` names) needs: the census slices,
    /// contexts and row indexes of the sheets it left alone are moved to their new
    /// positions instead of scanned and built again (ADR-0024 C6f follow-up 5). What
    /// comes out equals a fresh open of the package: a sheet the op touched, or one
    /// whose census slice is not in document order, is read again as at open, and
    /// whenever the old state cannot be vouched for (an edit block, a `bx` formula, a
    /// sheet list that is not the old one under the map) the whole rebuild is done.
    pub(crate) fn rebuild_narrow(&mut self, allow_empty: bool, narrow: Option<Narrow<'_>>) -> Result<()> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(n) = &narrow
            && VERIFY_NARROW.with(std::cell::Cell::get)
        {
            self.check_touched(n);
        }
        #[cfg(any(test, feature = "test-support"))]
        let narrow = narrow.filter(|_| !NARROW_OFF.with(std::cell::Cell::get));
        let narrow = narrow.filter(|_| !self.sheets.is_empty() && self.census.block.is_none() && !self.census.bx_any);
        let keep_sst = narrow.as_ref().is_some_and(|n| self.shared_strings_part_untouched(n.touched));
        let reuse = narrow.as_ref().map(|n| CensusReuse {
            old: &self.census,
            old_sheets: &self.sheets,
            replaced: n.touched,
            keep_results_stripped: false,
            ignore_disturbed: false,
            keep_shared_strings: keep_sst,
            skip: None,
            stale_dynamic_cms: None,
            old_of: Some(n.old_of),
            moved: n.rows,
        });
        let loaded = Loaded::load(&mut self.pkg, allow_empty, reuse.as_ref());
        let r = loaded.and_then(|l| {
            self.fault_point(ApplyStep::StructuralReindex)?;
            let reused = l.census_reused && narrow.is_some();
            #[cfg(any(test, feature = "test-support"))]
            if narrow.is_some() {
                NARROWED.with(|c| c.set((c.get().0 + u32::from(reused), c.get().1 + u32::from(!reused))));
            }
            self.workbook_part = l.workbook_part;
            self.sheets = l.sheets;
            self.first_visible = l.first_visible;
            // `load` read no items when `reuse` said the cache is kept, whether or not the census
            // slices were reused
            if !keep_sst {
                self.shared_strings = l.shared_strings;
            }
            self.census = l.census;
            self.env = l.env;
            self.calc = l.calc;
            self.calc_chain = l.calc_chain;
            let (old_contexts, mut old_indexes) = (std::mem::take(&mut self.contexts), std::mem::take(&mut self.indexes));
            if let (true, Some(n)) = (reused, narrow.as_ref()) {
                // ADR-0033 R1: the edited sheet's row index, moved (its context is read again)
                let moved = n.rows.and_then(|m| {
                    let mut x = old_indexes.remove(&m.sheet)?;
                    m.move_index(&mut x);
                    Some((m.sheet, x))
                });
                self.carry_sheet_state(n, old_contexts, old_indexes);
                if let Some((sheet, index)) = moved {
                    self.indexes.insert(sheet, index);
                }
            }
            self.graph = None;
            self.registries = Default::default();
            self.style_registry_revision = self.style_registry_revision.wrapping_add(1);
            self.style_sensitive = None;
            let t0 = tick();
            #[cfg(any(test, feature = "test-support"))]
            let skip_load = reused && NARROW_MUTANT.with(std::cell::Cell::get) == NarrowMutant::NoFirstVisibleLoad;
            #[cfg(not(any(test, feature = "test-support")))]
            let skip_load = false;
            let r = self.first_visible.filter(|_| !skip_load).map_or(Ok(()), |index| self.load_context(index));
            prof("load_context(first_visible)", t0);
            r?;
            #[cfg(any(test, feature = "test-support"))]
            let rows = narrow.as_ref().and_then(|n| n.rows).map(|m| m.sheet);
            #[cfg(any(test, feature = "test-support"))]
            if reused && VERIFY_NARROW.with(std::cell::Cell::get) && (rows.is_none() || VERIFY_ROW_SHIFT.with(std::cell::Cell::get)) {
                self.verify_narrow(allow_empty, keep_sst, rows)?;
            }
            Ok(())
        });
        if let Err(e) = &r {
            self.poisoned = Some(format!("re-indexing after a structural edit failed: {e}"));
            return Err(Error::Poisoned(self.poisoned.clone().unwrap_or_default()));
        }
        Ok(())
    }

    /// Whether the shared-strings part (whose items the cache holds) is one the op left alone.
    fn shared_strings_part_untouched(&self, touched: &HashSet<String>) -> bool {
        let Ok(rels) = self.pkg.relationships(&self.workbook_part) else { return false };
        match rels.by_type(REL_SHARED_STRINGS).next().and_then(|r| rels.resolve(r)) {
            None => self.shared_strings.is_none(),
            Some(p) => !touched.iter().any(|t| t.eq_ignore_ascii_case(&p)),
        }
    }

    /// Moves the contexts and row indexes of the sheets the op left alone to their new
    /// positions. A sheet whose part the op staged is read again (its tree changed); a
    /// context also reads the sheet's relationships and tables, which none of the ops that
    /// narrow touch (a staged table part or relationships part drops it as well).
    fn carry_sheet_state(&mut self, narrow: &Narrow<'_>, mut contexts: HashMap<usize, SheetContext>, mut indexes: HashMap<usize, SheetIndex>) {
        #[cfg(any(test, feature = "test-support"))]
        let mutant = NARROW_MUTANT.with(std::cell::Cell::get);
        #[cfg(any(test, feature = "test-support"))]
        if mutant == NarrowMutant::StaleIndexKeys {
            // the old keys are kept: after a move they name other sheets
            self.contexts = contexts;
            self.indexes = indexes;
            return;
        }
        let side_touched = |touched: &HashSet<String>| touched.iter().any(|t| t.ends_with(".rels") || t.contains("/tables/"));
        for (new, old) in narrow.old_of.iter().enumerate() {
            let Some(old) = *old else { continue };
            let Some(part) = self.sheets.get(new).and_then(|s| s.part.as_deref()) else { continue };
            let touched = narrow.touched.iter().any(|t| t.eq_ignore_ascii_case(part));
            if touched {
                continue;
            }
            if let Some(index) = indexes.remove(&old) {
                self.indexes.insert(new, index);
            }
            if !side_touched(narrow.touched)
                && let Some(context) = contexts.remove(&old)
            {
                self.contexts.insert(new, context);
            }
        }
    }

    /// Test-only: the revision of every census sheet, before an op (ADR-0032 §5, M6's check).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn census_revs(&self) -> CensusRevs {
        self.sheets.iter().filter(|s| s.kind == SheetKind::Worksheet).filter_map(|s| s.part.clone()).map(|p| (p.clone(), self.pkg.part_rev(&p))).collect()
    }

    /// Test-only (ADR-0032 §5, M6's check, review m3): every census sheet whose revision changed
    /// during the op is in `touched` or among the op's views-only sheets. A panic names the sheet
    /// the op changed and did not note (PR #603 m1's class).
    #[cfg(any(test, feature = "test-support"))]
    fn check_touched(&self, n: &Narrow<'_>) {
        let Some((before, views)) = n.before else {
            panic!("a narrowed rebuild without the census revisions before the op (M6's check cannot run)")
        };
        for (part, was) in before {
            // a part the op removed has no census any more
            let now = self.pkg.part_rev(part);
            assert!(
                now.is_none() || now == *was || n.touched.contains(part) || views.contains(part),
                "a census sheet changed by the op is not in `touched`: {part} ({was:?} -> {now:?})"
            );
        }
    }

    /// Test-only: the narrowed rebuild's state against a whole rebuild's, field by field.
    #[cfg(any(test, feature = "test-support"))]
    /// With `rows` (ADR-0033 R1, `VERIFY_ROW_SHIFT`), the moved row index's kept column span is
    /// also compared with a full pass of the fresh one (`dump` leaves it out).
    fn verify_narrow(&mut self, allow_empty: bool, kept_sst: bool, rows: Option<usize>) -> Result<()> {
        let full = Loaded::load(&mut self.pkg, allow_empty, None)?;
        let same = |what: &str, a: String, b: String| {
            assert!(a == b, "a narrowed rebuild differs from a whole one in {what}:\n narrowed: {a}\n whole:    {b}");
        };
        same("the sheet list", format!("{:?}", self.sheets), format!("{:?}", full.sheets));
        same("first visible", format!("{:?}", self.first_visible), format!("{:?}", full.first_visible));
        same("the names", format!("{:?}", self.env), format!("{:?}", full.env));
        same("calcPr", format!("{:?}", self.calc), format!("{:?}", full.calc));
        same("calcChain", format!("{:?}", self.calc_chain), format!("{:?}", full.calc_chain));
        if kept_sst {
            same("the shared-string cache", format!("{:?}", self.shared_strings), format!("{:?}", full.shared_strings));
        }
        same("census cells", format!("{:?}", self.census.cells), format!("{:?}", full.census.cells));
        same("the census index", census_dump(&self.census), census_dump(&full.census));
        // the kept contexts and indexes against ones read from the package
        let (contexts, indexes) = (std::mem::take(&mut self.contexts), std::mem::take(&mut self.indexes));
        for (&k, c) in &contexts {
            self.load_context(k)?;
            same(&format!("sheet {k}'s context"), format!("{:?}", Some(c)), format!("{:?}", self.contexts.get(&k)));
        }
        for (&k, x) in &indexes {
            self.indexes.remove(&k);
            self.ensure_index(k)?;
            same(&format!("sheet {k}'s row index"), x.dump(), self.indexes.get(&k).map(|x| x.dump()).unwrap_or_default());
            if rows == Some(k)
                && let Some(kept) = x.kept_columns()
            {
                let part = self.sheets[k].part.clone().unwrap_or_default();
                let fresh = self.indexes.get(&k).and_then(|x| x.stored_columns(&part).ok());
                same(&format!("sheet {k}'s column span"), format!("{:?}", Some(kept)), format!("{fresh:?}"));
            }
        }
        // what was kept stays kept (the fresh ones are equal)
        self.contexts.extend(contexts);
        self.indexes.extend(indexes);
        Ok(())
    }

    /// Parses a worksheet (once) and loads its merges and table headers.
    pub fn load_context(&mut self, sheet: usize) -> Result<()> {
        if self.contexts.contains_key(&sheet) {
            return Ok(());
        }
        #[cfg(any(test, feature = "test-support"))]
        crate::read_counts::note(crate::read_counts::Read::Context);
        let part = self.sheets[sheet].part.clone().expect("worksheet part");
        let sheet_rels = self.pkg.relationships(&part)?;
        let doc = self.pkg.xml_part(&part)?;
        let ws = sml::WorksheetView(doc.lens::<sml::Worksheet>().map_err(|e| strict_or(e, &part))?);
        let merges = ws
            .merge_cells()
            .into_iter()
            .flat_map(|m| m.merge_cell_iter().collect::<Vec<_>>())
            .filter_map(|m| m.reference().map(CellRange::parse))
            .collect::<Result<Vec<_>>>()?;
        let table_parts: Vec<String> = ws
            .table_parts()
            .into_iter()
            .flat_map(|t| t.table_part_iter().collect::<Vec<_>>())
            .filter_map(|t| t.id().map(str::to_owned))
            .collect();
        let tables = load_tables(&mut self.pkg, &part, &sheet_rels, &table_parts)?;
        let pivots = sheet_rels.by_type(REL_PIVOT_TABLE).filter_map(|rel| sheet_rels.resolve(rel)).filter(|p| self.pkg.contains(p)).collect();
        let query_table = sheet_rels.by_type(REL_QUERY_TABLE).next().map(|r| r.target.clone());
        self.contexts.insert(sheet, SheetContext { merges, tables, pivots, query_table });
        self.ensure_index(sheet)?;
        Ok(())
    }

    /// Parses a worksheet (once) and builds its row/cell index (once).
    pub fn ensure_index(&mut self, sheet: usize) -> Result<()> {
        if !self.indexes.contains_key(&sheet) {
            let part = self.sheets[sheet].part.clone().expect("worksheet part");
            let index = SheetIndex::build(self.pkg.xml_part(&part)?);
            self.indexes.insert(sheet, index);
        }
        Ok(())
    }

    /// "sheet1": the first visible worksheet in workbook order.
    pub fn worksheet(&mut self) -> Result<Worksheet<'_>> {
        let i = self.first_visible.ok_or(Error::NoVisibleWorksheet)?;
        self.worksheet_at(i)
    }

    /// A worksheet by name (case-insensitive, as Excel compares sheet names).
    /// Hidden sheets are included. Errors: [`Error::NoSuchSheet`];
    /// [`Error::NotAWorksheet`] for a chartsheet, macro or dialog sheet.
    ///
    /// An exact match wins; otherwise the name must match exactly one sheet
    /// case-insensitively (two sheets whose names fold alike, which Excel
    /// itself never writes, make the folded lookup ambiguous: `NoSuchSheet`).
    pub fn worksheet_by_name(&mut self, name: &str) -> Result<Worksheet<'_>> {
        let i = self.sheet_index(name)?;
        self.worksheet_at(i)
    }

    /// Resolves a worksheet by name or workbook position, including hidden sheets.
    ///
    /// An exact name wins over a unique case-insensitive match. A missing or
    /// ambiguous reference returns [`Error::NoSuchSheet`]. A sheet of another
    /// kind returns [`Error::NotAWorksheet`].
    pub fn worksheet_ref(&mut self, sheet: SheetRef<'_>) -> Result<Worksheet<'_>> {
        match sheet {
            SheetRef::Name(name) => self.worksheet_by_name(name),
            SheetRef::Index(index) => self.worksheet_by_index(index),
        }
    }

    /// Returns the used range of the specified worksheet.
    ///
    /// See [`Self::worksheet_ref`] for sheet resolution and
    /// [`Worksheet::used_range`] for the extent modes.
    pub fn used_range(&mut self, sheet: SheetRef<'_>, mode: UsedRange) -> Result<Option<CellRange>> {
        self.worksheet_ref(sheet)?.used_range(mode)
    }

    /// Returns the zero-based row for appending to the specified worksheet.
    ///
    /// See [`Self::worksheet_ref`] for sheet resolution and
    /// [`Worksheet::first_free_row`] for column selection and full-sheet behavior.
    pub fn first_free_row(
        &mut self, sheet: SheetRef<'_>, column: Option<u32>, mode: UsedRange,
    ) -> Result<Option<u32>> {
        self.worksheet_ref(sheet)?.first_free_row(column, mode)
    }

    /// Writes an atomic batch to the specified worksheet.
    /// See [`Worksheet::write_cells`] for the edit guards.
    pub fn write_cells(&mut self, sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)]) -> Result<()> {
        self.worksheet_ref(sheet)?.write_cells(writes)
    }

    /// Writes an atomic batch to the specified worksheet with optional explicit styles.
    /// See [`Worksheet::write_cells_with_styles`].
    pub fn write_cells_with_styles(
        &mut self, sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)], styles: &[Option<u32>],
    ) -> Result<()> {
        self.worksheet_ref(sheet)?.write_cells_with_styles(writes, styles)
    }

    /// Writes only the cells whose value differs from what the sheet reads
    /// now, as one atomic call, and returns how many it wrote (ADR-0023 §6.2).
    ///
    /// Every write is validated first (an invalid value is an `Err` even if
    /// the cell would be dropped). A write is then dropped when the target
    /// already reads equal: the shared §4.4 state equality (same content and
    /// style), a constant equal to a formula cell's cached value, or a
    /// [`CellWrite::Formula`] equal to the cell's effective formula (a shared
    /// member's translated master text). [`CellWrite::FormulaWithResult`] is
    /// never dropped. The rest is applied as `write_cells` applies a batch,
    /// except that a shared group whose master and members are all among the
    /// remaining writes is replaced as a whole (no hand-off). When every
    /// write is dropped nothing changes and the result is `Ok(0)`.
    ///
    /// Errors: those of [`Self::write_cells`].
    pub fn write_changed_cells(&mut self, sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)]) -> Result<usize> {
        self.worksheet_ref(sheet)?.write_changed_cells(writes)
    }

    /// Clears the content of every stored cell with content (as
    /// [`Worksheet::used_range`] with [`UsedRange::Values`] counts it) in
    /// `range`, in one atomic call, and returns how many it cleared. Styles
    /// are kept and no cell is created. Shared groups wholly inside `range`
    /// are cleared as a whole; a partly covered group refuses with
    /// [`Error::SharedFormulaMaster`]. The other guards of
    /// [`Self::write_cells`] apply: a merge member with content is
    /// [`Error::MergedCell`], an array member or anchor, a table header
    /// and a `vm` cell refuse the whole call. `range` is empty when inverted, as in
    /// [`Self::read_range`].
    pub fn clear_range(&mut self, sheet: SheetRef<'_>, range: CellRange) -> Result<usize> {
        self.worksheet_ref(sheet)?.clear_range(range)
    }

    pub fn sheet_index(&self, name: &str) -> Result<usize> {
        if let Some(i) = self.sheets.iter().position(|s| s.name == name) {
            return Ok(i);
        }
        let f = fold(name);
        let mut it = self.sheets.iter().enumerate().filter(|(_, s)| fold(&s.name) == f).map(|(i, _)| i);
        match (it.next(), it.next()) {
            (Some(i), None) => Ok(i),
            (Some(_), Some(_)) => Err(Error::NoSuchSheet(format!("{name} (ambiguous: several sheet names fold alike)"))),
            _ => Err(Error::NoSuchSheet(name.to_owned())),
        }
    }

    /// A worksheet by 0-based position in `<sheets>` (workbook order, hidden
    /// sheets, chartsheets, macro and dialog sheets included in the count).
    /// Errors: [`Error::NoSuchSheet`], [`Error::NotAWorksheet`].
    pub fn worksheet_by_index(&mut self, index: usize) -> Result<Worksheet<'_>> {
        if index >= self.sheets.len() {
            return Err(Error::NoSuchSheet(format!("#{index}")));
        }
        self.worksheet_at(index)
    }

    fn worksheet_at(&mut self, i: usize) -> Result<Worksheet<'_>> {
        if self.sheets[i].kind != SheetKind::Worksheet {
            return Err(Error::NotAWorksheet(self.sheets[i].name.clone()));
        }
        self.load_context(i)?;
        Ok(Worksheet::new(self, i))
    }

    /// Sheet names in workbook order (every kind of sheet).
    pub fn sheet_names(&self) -> impl Iterator<Item = &str> {
        self.sheets.iter().map(|s| s.name.as_str())
    }

    /// From-scratch path only: the **first** call on a [`Self::new`]
    /// workbook returns the template's one worksheet. Any other call, and
    /// any call on an opened file, is [`Error::SheetAdditionUnsupported`]
    /// (ADR-0001 R2-B1: Phase0 never adds parts).
    pub fn add_worksheet(&mut self) -> Result<Worksheet<'_>> {
        if !self.from_template || self.template_sheet_taken {
            return Err(Error::SheetAdditionUnsupported);
        }
        self.template_sheet_taken = true;
        self.worksheet()
    }

    /// Always [`Error::SheetNamingUnsupported`] (naming a sheet touches
    /// `workbook.xml` and `docProps/app.xml` together).
    pub fn add_worksheet_with_name(&mut self, _name: &str) -> Result<Worksheet<'_>> {
        Err(Error::SheetNamingUnsupported)
    }

    /// Name of the first visible worksheet, or an empty string for a zero-sheet workbook.
    pub fn sheet_name(&self) -> &str {
        self.first_visible.map_or("", |index| &self.sheets[index].name)
    }

    /// Part name of the first visible worksheet, or an empty string for a zero-sheet workbook.
    pub fn worksheet_part(&self) -> &str {
        self.first_visible.and_then(|index| self.sheets[index].part.as_deref()).unwrap_or("")
    }

    /// Part name of the workbook (e.g. `xl/workbook.xml`).
    pub fn workbook_part(&self) -> &str {
        &self.workbook_part
    }

    /// `Some(error)` if every edit of this workbook is refused: a sheet part
    /// could not be scanned for formulas, a sheet with formulas lacks `r`
    /// attributes, a cell's `r` names another row than its `row/@r`
    /// ([`Error::InvalidReference`]), the workbook has cell metadata Phase1
    /// does not model, or an earlier edit failed while applying
    /// ([`Error::Poisoned`]).
    pub fn edit_refusal(&self) -> Option<Error> {
        if let Some(p) = &self.poisoned {
            return Some(Error::Poisoned(p.clone()));
        }
        self.census.block.as_ref().map(EditBlock::to_error)
    }

    /// What happens to dependents' cached values on edits.
    pub fn calc_policy(&self) -> CalcPolicy {
        self.policy
    }

    /// Sets [`CalcPolicy`] for later edits.
    pub fn set_calc_policy(&mut self, policy: CalcPolicy) {
        self.policy = policy;
    }

    /// The cells whose cached values an edit of `sheet!cell` would remove
    /// (ADR-0003 §3.2): dependent formula cells and the result cells of
    /// dependent array, data-table and spill anchors, as (sheet name, cell),
    /// sorted. The cell itself is not included.
    pub fn dependents(&mut self, sheet: &str, cell: CellIndex) -> Result<Vec<(String, CellIndex)>> {
        let s = self.sheet_index(sheet)?;
        let d = self.compute_dependents(s, cell);
        let mut out: Vec<(String, CellIndex)> = d
            .cells
            .into_iter()
            .filter(|&(sh, at)| (sh, at) != (s, cell))
            .map(|(sh, at)| (self.sheets[sh].name.clone(), at))
            .collect();
        out.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        out.dedup();
        Ok(out)
    }

    /// The underlying package (part states, content types, relationships),
    /// for inspection.
    ///
    /// **Do not save through it** when [`Self::edit_refusal`] reports
    /// [`Error::Poisoned`]: the package may then hold a partial edit, and
    /// `Package::save`/`to_bytes` do not know about poisoning. Use
    /// [`Self::save`]/[`Self::to_bytes`], which refuse.
    pub fn package(&self) -> &Package {
        &self.pkg
    }

    /// The stored XML inside each requested shared-string item (`si`), with
    /// outer whitespace removed, as SheetJS reports it in a cell's `r`.
    /// An entry is `None` when the index is out of range, the item is empty,
    /// or the table was edited since it was read (its source no longer
    /// matches the tree). Uses the cached item positions of
    /// the crate-internal `shared_string_items` (no scan when they are current).
    pub fn shared_string_items_xml(&self, indices: &[u32]) -> Result<Vec<Option<String>>> {
        let items = self.shared_string_items()?.filter(|items| !items.document.is_dirty());
        let Some(items) = items else { return Ok(vec![None; indices.len()]) };
        let source = items.document.source();
        Ok(indices.iter().map(|&index| {
            let span = items.get(index)?.span()?;
            let (close, _) = span.close?;
            Some(source.get(span.open_end..close)?.trim()).filter(|xml| !xml.is_empty()).map(str::to_owned)
        }).collect())
    }

    /// The parsed shared-string table and O(1) access to its items by index,
    /// or `None` when the workbook has no parsed table part.
    ///
    /// The item positions are collected once per pair of revisions of the
    /// workbook's relationships part and the table part (ADR-0032 §5, M8)
    /// and reused by every later read, so a sheet read resolves the
    /// relationship and scans the table once instead of once per cell
    /// (the per-cell scan made shared-string reads quadratic). Every change of
    /// either part changes its [`ooxml_core::PartRev`] (registry appends go
    /// through [`Package::xml_part_mut`]), which drops the positions; a write
    /// to another part keeps them. A missing table is not cached, so a part
    /// parsed later is still found.
    pub(crate) fn shared_string_items(&self) -> Result<Option<SharedStringItems<'_>>> {
        use ooxml_core::ElementSpec as _;
        let rels = ooxml_core::opc::rels_part_name(Some(&self.workbook_part));
        // under OPC name equivalence, as `relationships` finds it
        let rels_rev = self.pkg.part_rev(&rels).or_else(|| self.pkg.part_name(&rels).and_then(|n| self.pkg.part_rev(n)));
        let mut cache = self.shared_string_index.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(any(test, feature = "test-support"))]
        let ignores_sst = crate::mutant_hooks::on(crate::mutant_hooks::Hook::SstIndexIgnoresSstRev);
        #[cfg(not(any(test, feature = "test-support")))]
        let ignores_sst = false;
        if let Some(index) = cache.as_ref().filter(|index| index.key == (rels_rev, if ignores_sst { index.key.1 } else { self.pkg.part_rev(&index.part) }))
            && let Some(document) = self.pkg.parsed_part(&index.part)
        {
            return Ok(Some(SharedStringItems { document, positions: index.positions.clone() }));
        }
        *cache = None;
        let relationships = self.pkg.relationships(&self.workbook_part)?;
        let Some(part) = relationships
            .by_type(REL_SHARED_STRINGS)
            .next()
            .and_then(|relationship| relationships.resolve(relationship))
        else {
            return Ok(None);
        };
        let Some(document) = self.pkg.parsed_part(&part) else { return Ok(None) };
        let positions: std::sync::Arc<[u32]> = document.root().indexed_elements()
            .filter(|(_, item)| item.is(sml::SharedStringItem::QNAME))
            .map(|(position, _)| position as u32)
            .collect();
        *cache = Some(SharedStringIndex { key: (rels_rev, self.pkg.part_rev(&part)), part, positions: positions.clone() });
        Ok(Some(SharedStringItems { document, positions }))
    }

    /// Writes the workbook to `path` atomically (temporary file + rename).
    /// After [`Self::remove_vba_project`] changes the workbook type, a mismatched
    /// or missing extension returns [`Error::ExtensionMismatch`] before writing.
    /// [`Error::Poisoned`] after a failed apply.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        self.check_poisoned()?;
        let path = path.as_ref();
        if let Some(expected) = self.required_extension
            && !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(expected))
        {
            return Err(Error::ExtensionMismatch);
        }
        Ok(self.pkg.save(path)?)
    }

    /// Serializes the workbook. [`Error::Poisoned`] after a failed apply.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        self.check_poisoned()?;
        Ok(self.pkg.to_bytes()?)
    }

    /// Serializes with an explicit ZIP compression policy, refusing poisoned workbooks.
    pub fn to_bytes_with_compression(&self, compressed: bool) -> Result<Vec<u8>> {
        self.check_poisoned()?;
        Ok(self.pkg.to_bytes_with_compression(compressed)?)
    }

    /// Recompresses the workbook using the specified DEFLATE level.
    pub fn to_bytes_with_deflate_level(&self, level: u8) -> Result<Vec<u8>> {
        self.check_poisoned()?;
        Ok(self.pkg.to_bytes_with_deflate_level(level)?)
    }

    /// Changes the string storage for this export without changing the open workbook.
    pub fn to_bytes_with_string_storage(
        &self, shared: bool, plain_as_value: bool, compression: Option<bool>, level: Option<u8>,
    ) -> Result<Vec<u8>> {
        self.check_poisoned()?;
        self.export_string_storage(&self.pkg, shared, plain_as_value, compression, level)
    }

    fn export_string_storage(
        &self, package: &Package, shared: bool, plain_as_value: bool, compression: Option<bool>, level: Option<u8>,
    ) -> Result<Vec<u8>> {
        let rewritten = if shared {
            crate::registry::strings::share(self, package)?
        } else {
            crate::registry::strings::unshare(self, package, plain_as_value)?
        };
        Self::serialize_export(rewritten.as_ref().unwrap_or(package), compression, level)
    }

    /// Exports cells without ordinary display styles, retaining date formats.
    pub fn to_bytes_without_cell_styles(
        &self, use_shared_strings: Option<bool>, compression: Option<bool>, level: Option<u8>,
    ) -> Result<Vec<u8>> {
        self.check_poisoned()?;
        let rewritten = crate::registry::styles::without_cell_styles(self)?;
        if let Some(shared) = use_shared_strings {
            return self.export_string_storage(
                rewritten.as_ref().unwrap_or(&self.pkg), shared, true, compression, level,
            );
        }
        Self::serialize_export(rewritten.as_ref().unwrap_or(&self.pkg), compression, level)
    }

    fn serialize_export(package: &Package, compression: Option<bool>, level: Option<u8>) -> Result<Vec<u8>> {
        Ok(match (compression, level) {
            (Some(false), _) => package.to_bytes_with_compression(false)?,
            (_, Some(level)) => package.to_bytes_with_deflate_level(level)?,
            (Some(true), _) => package.to_bytes_with_compression(true)?,
            // the export paths are written as before ADR-0030 (§2)
            (None, _) => package.to_bytes_unchunked()?,
        })
    }

    pub fn check_editable(&self) -> Result<()> {
        self.edit_refusal().map_or(Ok(()), Err)
    }

    pub fn check_poisoned(&self) -> Result<()> {
        match &self.poisoned {
            Some(p) => Err(Error::Poisoned(p.clone())),
            None => Ok(()),
        }
    }

    /// Test hook (not API): arms a fault before an apply `step` (`panic`
    /// panics instead of failing). Only with the `fault-injection` feature;
    /// the binding's fault-injection test build drives it. Returns whether a
    /// fault was already armed.
    #[doc(hidden)]
    #[cfg(feature = "fault-injection")]
    pub fn __inject_fault(&mut self, step: ApplyStep, panic: bool) -> bool {
        let was = self.fault.is_some();
        self.fault = Some((step, panic));
        was
    }

    /// Test hook (not API): a fingerprint of every index the workbook keeps
    /// (sheet list, formula census, defined names, calculation state), for
    /// the ADR-0009 oracle "rebuilt state == state of the reopened output".
    #[doc(hidden)]
    pub fn __index_fingerprint(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        let _ = writeln!(out, "workbook {} first_visible {} calc_chain {:?}", self.workbook_part, self.first_visible.map_or_else(|| "none".to_owned(), |index| index.to_string()), self.calc_chain);
        let _ = writeln!(out, "calc manual={} iterate={} full={}", self.calc.manual, self.calc.iterate, self.calc.full_calc_on_load);
        for s in &self.sheets {
            let _ = writeln!(out, "sheet {:?} {:?} {:?} visible={}", s.name, s.part, s.kind, s.visible);
        }
        let mut cells: Vec<String> = self
            .census
            .alive()
            .map(|(_, c)| format!("{} {} {:?} {:?} {:?} cache={} {:?}", c.sheet, c.at, c.kind, c.range, c.dynamic, c.has_cache, c.text))
            .collect();
        cells.sort();
        for c in cells {
            let _ = writeln!(out, "f {c}");
        }
        let mut names: Vec<String> = self.env.names.iter().map(|n| format!("{} {:?} {:?}", n.name_lc, n.scope, n.expr.is_some())).collect();
        names.sort();
        for n in names {
            let _ = writeln!(out, "name {n}");
        }
        let _ = writeln!(out, "block {:?} shared_strings {:?}", self.census.block.is_some(), self.shared_strings.as_ref().map(Vec::len));
        out
    }

    /// Test hook: make the next edit fail just before `step` of its apply
    /// phase (ADR-0003 §7.3). Only with the `fault-injection` feature.
    #[cfg(feature = "fault-injection")]
    #[doc(hidden)]
    pub fn inject_apply_failure(&mut self, step: ApplyStep) {
        self.fault = Some((step, false));
    }

    /// Test hook: make the next edit **panic** just before `step` of its
    /// apply phase (ADR-0003 §7.3, review R4-m6: a panic must leave the
    /// workbook poisoned). Only with the `fault-injection` feature.
    #[cfg(feature = "fault-injection")]
    #[doc(hidden)]
    pub fn inject_apply_panic(&mut self, step: ApplyStep) {
        self.fault = Some((step, true));
    }
}

/// Everything [`Workbook`] derives from its package.
pub(crate) struct Loaded {
    pub(crate) workbook_part: String,
    pub(crate) sheets: Vec<SheetEntry>,
    pub(crate) first_visible: Option<usize>,
    pub(crate) shared_strings: Option<Vec<String>>,
    pub(crate) census: Census,
    pub(crate) env: Env,
    pub(crate) calc: CalcState,
    pub(crate) calc_chain: Option<String>,
    /// The census copied the old slices of the sheets the op left alone (`reuse` was applied).
    pub(crate) census_reused: bool,
}

/// The census sheets' revisions by part (ADR-0032 §5, M6's check).
#[cfg(any(test, feature = "test-support"))]
pub(crate) type CensusRevs = HashMap<String, Option<ooxml_core::PartRev>>;

/// What a structural op that changed the sheet list tells [`Workbook::rebuild_narrow`]
/// (ADR-0024 C6f follow-up 5).
pub(crate) struct Narrow<'a> {
    /// For each new sheet index, the old index of the same sheet (`None`: added by the op).
    pub(crate) old_of: &'a [Option<usize>],
    /// The parts the op staged (rewritten trees and bytes): their sheets are read again.
    pub(crate) touched: &'a HashSet<String>,
    /// ADR-0032 §5, M6's check: the census sheets' revisions before the op, and the sheets
    /// `select_tab` alone staged (left out of `touched`).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) before: Option<(&'a CensusRevs, &'a HashSet<String>)>,
    /// ADR-0033 R1 (`Narrow::Rows`): a row op's edited sheet, whose census slice and row index
    /// are moved by the band and updated from the plan instead of read again. The sheet is in
    /// `touched` (its context is read again).
    pub(crate) rows: Option<&'a crate::sheet_ops::grid::RowMove>,
}

/// Test switches of the narrowed rebuild.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NarrowMutant {
    #[default]
    None,
    /// The census slices are copied under their old sheet index.
    CensusKeepsOldIndex,
    /// The copied census slices keep `spill_error` after a strip lowered `has_cache`.
    CensusKeepsSpill,
    /// The row indexes and contexts keep their old keys (after a move they name other sheets).
    StaleIndexKeys,
    /// The first visible sheet's context is not loaded, as a fresh open does.
    NoFirstVisibleLoad,
    /// The census slices of the touched sheets are copied, not scanned.
    CopyTouchedCensus,
    /// `commit_table_rename` leaves its staged trees out of `touched` (PR #644 M1).
    RenameDocsUntouched,
}

#[cfg(any(test, feature = "test-support"))]
crate::mutant_env::named_mutant!(NarrowMutant, "workbook.rs", [
    CensusKeepsOldIndex,
    CensusKeepsSpill,
    StaleIndexKeys,
    NoFirstVisibleLoad,
    CopyTouchedCensus,
    RenameDocsUntouched,
]);

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Every structural op does the whole rebuild (the "before" of the measurements).
    pub static NARROW_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// After a narrowed rebuild, compare it with a whole one and panic on a difference.
    pub static VERIFY_NARROW: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// ADR-0033 R1: a row op's narrowed rebuild (the moved census slice and row index) is
    /// compared with a whole one too (with `VERIFY_NARROW`; the measurements turn it off).
    pub static VERIFY_ROW_SHIFT: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// ADR-0033 R1: census slices a row op moved instead of scanning, on this thread.
    pub static ROW_MOVED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Narrowed rebuilds taken, and ones that fell back to the whole rebuild (the census slices
    /// were not reused), on this thread.
    pub static NARROWED: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
    pub static NARROW_MUTANT: std::cell::Cell<NarrowMutant> = std::cell::Cell::new(crate::mutant_env::default().unwrap_or_default());
}

/// A census's index, sorted, for the tests' comparisons with a whole scan.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn census_dump(c: &Census) -> String {
    let mut pos: Vec<_> = c.by_pos.iter().map(|(&(s, at), &fid)| format!("{s}!{at}->{fid}")).collect();
    pos.sort();
    let mut vm: Vec<_> = c.vm_cells.iter().map(|(s, at)| format!("{s}!{at}")).collect();
    vm.sort();
    let mut imp: Vec<_> = c.implicit_references.iter().copied().collect();
    imp.sort();
    let mut cms: Vec<_> = c.dynamic_cms.iter().copied().collect();
    cms.sort_unstable();
    let mut dist: Vec<_> = c.disturbed.iter().copied().collect();
    dist.sort_unstable();
    format!("{pos:?} {vm:?} {imp:?} {:?} {} {cms:?} {dist:?}", c.block, c.bx_any)
}

#[cfg(any(test, feature = "test-support"))]
thread_local! { pub static PROF: std::cell::RefCell<Vec<(&'static str, f64)>> = Default::default(); }
/// A phase timer's start: `Instant` in tests, nothing otherwise (`Instant::now` panics on wasm32).
#[cfg(any(test, feature = "test-support"))]
pub(crate) type Tick = std::time::Instant;
#[cfg(not(any(test, feature = "test-support")))]
#[derive(Clone, Copy)]
pub(crate) struct Tick;
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn tick() -> Tick {
    std::time::Instant::now()
}
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn tick() -> Tick {
    Tick
}

/// Test-only phase timer of `Loaded::load` and the rebuild (the profile of ADR-0024 C6f follow-up 5).
#[allow(unused_variables)]
pub(crate) fn prof(name: &'static str, t0: Tick) {
    #[cfg(any(test, feature = "test-support"))]
    PROF.with(|p| p.borrow_mut().push((name, t0.elapsed().as_secs_f64() * 1e3)));
}
impl Loaded {
    /// With `reuse` (a rebase after a save, `rebase.rs`) the census of the
    /// sheets the save did not re-render is copied, not scanned, and the shared
    /// strings are not read when the part is clean.
    pub(crate) fn load(pkg: &mut Package, allow_empty: bool, reuse: Option<&CensusReuse<'_>>) -> Result<Loaded> {
        #[cfg(any(test, feature = "test-support"))]
        if reuse.is_none() {
            crate::read_counts::note(crate::read_counts::Read::WholeLoad);
        }
        let workbook_part = pkg.main_document_part().ok_or(Error::NoWorkbook)?;
        let wb_rels = pkg.relationships(&workbook_part)?;
        let t0 = tick();
        let (sheets, names, calc) = read_workbook(pkg, &workbook_part, &wb_rels, allow_empty)?;
        prof("read_workbook", t0);
        let first_visible = sheets
            .iter()
            .position(|s| s.visible && s.kind == SheetKind::Worksheet);
        if first_visible.is_none() && !(allow_empty && sheets.is_empty()) {
            return Err(Error::NoVisibleWorksheet);
        }
        let calc_chain = wb_rels
            .by_type(REL_CALC_CHAIN)
            .next()
            .and_then(|r| wb_rels.resolve(r))
            .filter(|p| pkg.contains(p));
        if let Some(r) = reuse
            && r.old_of.is_none()
            && !r.same_sheets(&sheets)
        {
            return Err(Error::Malformed("rebase: the sheet list changed".into()));
        }
        // Whenever `reuse` is none (an open, a full rebuild, the test-only `verify_narrow`): the first
        // visible sheet (not `sheets[0]`) is parsed by `load_context` right after this, so parse it
        // now and the census walks its tree (`census_tree`) instead of scanning its text a second
        // time. A parse error is left for the text scan (it records the block) and for `load_context`.
        if reuse.is_none()
            && let Some(part) = first_visible.and_then(|i| sheets[i].part.as_deref())
        {
            let _ = pkg.xml_part(part);
        }
        let t0 = tick();
        let (census, census_reused) = formula_census(pkg, &wb_rels, &sheets, reuse)?;
        prof("formula_census", t0);
        let t0 = tick();
        let shared_strings = if reuse.is_some_and(|r| r.keep_shared_strings) { None } else { load_shared_strings(pkg, &wb_rels)? };
        prof("load_shared_strings", t0);
        let env = Env {
            sheets_lc: sheets.iter().map(|s| fold(&s.name)).collect(),
            names: names
                .into_iter()
                .map(|(name, local, text)| {
                    let scope = match local {
                        None => Scope::Global,
                        Some(i) if (i as usize) < sheets.len() => Scope::Local(i as usize),
                        Some(_) => Scope::Invalid,
                    };
                    NameDef::new(&name, scope, &text)
                })
                .collect(),
            bx_any: census.bx_any,
        };
        Ok(Loaded { workbook_part, sheets, first_visible, shared_strings, census, env, calc, calc_chain, census_reused })
    }
}

/// Maps a wrong-root error to `StrictNotSupported` when the root is in a
/// Strict namespace.
pub(crate) fn strict_or(e: ooxml_core::Error, part: &str) -> Error {
    match e {
        ooxml_core::Error::WrongElement { ref found_ns, .. } if found_ns.starts_with(STRICT_NS_PREFIX) => {
            Error::Core(ooxml_core::Error::StrictNotSupported(found_ns.clone()))
        }
        ooxml_core::Error::WrongElement { found_ns, found_local, .. } => {
            Error::Malformed(format!("{part}: root element is {{{found_ns}}}{found_local}"))
        }
        e => e.into(),
    }
}

pub(crate) fn is_sheet_relationship(kind: &str) -> bool {
    matches!(kind, REL_WORKSHEET | REL_CHARTSHEET | REL_DIALOGSHEET) || REL_MACROSHEETS.contains(&kind)
}

type Names = Vec<(String, Option<u32>, String)>;

/// `<sheets>` (with each sheet's kind, ADR-0002 §6 + owner decision of
/// 2026-11-16 for "first visible"), defined names and `calcPr`.
fn read_workbook(pkg: &mut Package, workbook_part: &str, rels: &Relationships, allow_empty: bool) -> Result<(Vec<SheetEntry>, Names, CalcState)> {
    let mut raw = Vec::new();
    let mut names = Vec::new();
    let mut calc = CalcState::default();
    {
        let doc = pkg.xml_part(workbook_part)?;
        let wb = sml::WorkbookView(doc.lens::<sml::Workbook>().map_err(|e| strict_or(e, workbook_part))?);
        let sheets = wb.sheets();
        if sheets.is_none() && !allow_empty {
            return Err(Error::Malformed(format!("{workbook_part} has no <sheets>")));
        }
        let mut listed = sheets.iter().flat_map(|sheets| sheets.sheet_iter()).peekable();
        if allow_empty && listed.peek().is_none() && rels.iter().any(|rel| is_sheet_relationship(&rel.rel_type)) {
            return Err(Error::Malformed(format!("{workbook_part} has sheet relationships but no listed sheets")));
        }
        for s in listed {
            let (Some(name), Some(id)) = (s.name(), s.id()) else {
                return Err(Error::Malformed(format!("{workbook_part}: <sheet> without name or r:id")));
            };
            let visible = matches!(s.state(), EnumValue::Known(SheetStateValues::Visible));
            // ST_Xstring: the name as Excel shows it (PR #53 review R2-m4)
            let sheet_id = s.sheet_id().ok().flatten();
            raw.push((crate::escape::decode(name).into_owned(), id.to_owned(), sheet_id, visible));
        }
        if let Some(dn) = wb.defined_names() {
            for d in dn.defined_name_iter() {
                let Some(name) = d.name() else { continue };
                let local = d.local_sheet_id().map_err(ooxml_core::Error::from)?;
                names.push((name.to_owned(), local, d.0.text().into_owned()));
            }
        }
        if let Some(c) = wb.calculation_properties() {
            calc.manual = matches!(c.calculation_mode(), EnumValue::Known(CalculateModeValues::Manual));
            calc.iterate = c.iterate().unwrap_or(true); // unreadable: assume the cautious value
            calc.full_calc_on_load = c.full_calculation_on_load().unwrap_or(false);
        }
    }
    let mut resolved = Vec::with_capacity(raw.len());
    let mut claims = HashMap::new();
    for (name, id, sheet_id, visible) in raw {
        let rel = rels.by_id(&id).ok_or_else(|| Error::Malformed(format!("sheet {name:?}: relationship {id} not found")))?;
        let (stored, exact) = match rels.resolve(rel) {
            Some(target) if pkg.contains(&target) => (Some(target), true),
            Some(target) => (pkg.part_name(&target).map(str::to_owned), false),
            None => (None, false),
        };
        if let Some(stored) = &stored {
            *claims.entry(stored.clone()).or_insert(0usize) += 1;
        }
        resolved.push((name, sheet_id, visible, rel.rel_type.as_str(), stored, exact));
    }

    let mut sheets = Vec::with_capacity(resolved.len());
    for (name, sheet_id, visible, rel_type, stored, exact) in resolved {
        // Preserve all existing exact matches. Only recover aliases that
        // do not expose the same worksheet through another registration.
        let part = stored.filter(|stored| exact || (rel_type == REL_WORKSHEET && claims[stored] == 1));
        let ct = part.as_deref().and_then(|p| pkg.content_type(p));
        let kind = match (rel_type, ct) {
            _ if part.is_none() => SheetKind::Other,
            (REL_WORKSHEET, Some(CT_WORKSHEET)) => SheetKind::Worksheet,
            (REL_CHARTSHEET, _) => SheetKind::Chartsheet,
            (t, _) if REL_MACROSHEETS.contains(&t) => SheetKind::MacroSheet,
            (_, Some(c)) if CT_MACROSHEETS.contains(&c) => SheetKind::MacroSheet,
            (REL_DIALOGSHEET, _) | (_, Some(CT_DIALOGSHEET)) => SheetKind::DialogSheet,
            _ => SheetKind::Other,
        };
        sheets.push(SheetEntry { name, sheet_id, part, kind, visible });
    }
    Ok((sheets, names, calc))
}

/// ADR-0003 §1: scan every sheet part by element name. Sheet parts not
/// listed in `<sheets>` that contain formulas block edits (their formulas
/// could not be placed in the dependency graph).
fn formula_census(pkg: &Package, wb_rels: &Relationships, sheets: &[SheetEntry], reuse: Option<&CensusReuse<'_>>) -> Result<(Census, bool)> {
    let mut census = Census::default();
    let dynamic = match reuse.and_then(|r| r.stale_dynamic_cms.as_ref()) {
        Some(stale) => stale.clone(),
        None => match wb_rels.by_type(REL_METADATA).next().and_then(|r| wb_rels.resolve(r)).filter(|p| pkg.contains(p)) {
            Some(p) => match census::dynamic_array_cms(&pkg.read_part(&p)?) {
                Ok(set) => set,
                Err(reason) => {
                    census.block = Some(EditBlock::ScanFailed { part: p, reason });
                    HashSet::new()
                }
            },
            None => HashSet::new(),
        },
    };
    census.dynamic_cms.clone_from(&dynamic);
    // A structural op that changed the sheet list copies the old slices only when the new
    // list is the old one under the op's map and every `cm` block they were read against is
    // still a dynamic-array block; otherwise the census is scanned as at open.
    let reuse = reuse.filter(|r| r.old_of.is_none() || (r.maps_sheets(sheets) && r.old.dynamic_cms.is_subset(&dynamic)));
    let reused = reuse.is_some();
    let mut listed = HashSet::new();
    for (i, s) in sheets.iter().enumerate() {
        let Some(part) = &s.part else { continue };
        if !matches!(s.kind, SheetKind::Worksheet | SheetKind::MacroSheet | SheetKind::DialogSheet) {
            continue;
        }
        listed.insert(part.clone());
        if let Some(r) = reuse
            && r.skipped(i)
        {
            continue;
        }
        // ADR-0033 R1: the edited sheet of a row op, moved (a slice the plan cannot give is scanned)
        if let Some(r) = reuse
            && let Some(m) = r.moved.filter(|m| m.sheet == i)
            && let Some(slice) = m.census_slice(r.old)
        {
            crate::sheet_ops::grid::push_slice(&mut census, slice);
            #[cfg(any(test, feature = "test-support"))]
            ROW_MOVED.set(ROW_MOVED.get() + 1);
            continue;
        }
        if let Some(r) = reuse
            && r.is_clean(i, part)
        {
            r.copy_sheet(i, &mut census);
            continue;
        }
        let scanned = match census_tree(pkg, part) {
            Some(doc) => {
                // #673 m1: counted here, not in `census_tree`, which the sst activation also calls
                #[cfg(any(test, feature = "test-support"))]
                if !CENSUS_TREE_OFF.get() {
                    if matches!(pkg.part_rev(part), Some(ooxml_core::PartRev::Original(_))) {
                        CENSUS_FROM_ORIGINAL.set(CENSUS_FROM_ORIGINAL.get() + 1);
                    }
                    CENSUS_FROM_TREE.set(CENSUS_FROM_TREE.get() + 1);
                }
                #[cfg(any(test, feature = "test-support"))]
                verify_census_tree(pkg, doc, part, i, &dynamic);
                census::scan_parsed_sheet(doc.root(), part, i, &dynamic, &mut census)
            }
            None => census::scan_sheet(&pkg.read_part(part)?, part, i, &dynamic, &mut census),
        };
        if let Err(reason) = scanned {
            census.block.get_or_insert(EditBlock::ScanFailed { part: part.clone(), reason });
        }
    }
    // A rebase keeps the part list, and the census it rebases had no block, so
    // the orphans are what they were.
    if reuse.is_some() {
        return Ok((census, reused));
    }
    // Orphan sheet parts (by content type, or by workbook relationship type),
    // as Phase0 scanned them.
    let all_cts: Vec<&str> = [CT_WORKSHEET, CT_DIALOGSHEET].into_iter().chain(CT_MACROSHEETS.iter().copied()).collect();
    let all_rels: Vec<&str> = [REL_WORKSHEET, REL_DIALOGSHEET].into_iter().chain(REL_MACROSHEETS.iter().copied()).collect();
    let mut orphans: Vec<String> = pkg
        .part_names()
        .filter(|n| !listed.contains(*n) && pkg.content_type(n).is_some_and(|ct| all_cts.contains(&ct)))
        .map(str::to_owned)
        .collect();
    for rel in wb_rels.iter().filter(|r| all_rels.contains(&r.rel_type.as_str())) {
        if let Some(p) = wb_rels.resolve(rel)
            && pkg.contains(&p)
            && !listed.contains(&p)
            && !orphans.contains(&p)
        {
            orphans.push(p);
        }
    }
    for part in orphans {
        let mut scratch = Census::default();
        match census::scan_sheet(&pkg.read_part(&part)?, &part, usize::MAX, &dynamic, &mut scratch) {
            Ok(()) if scratch.cells.is_empty() => {}
            Ok(()) => {
                census.block.get_or_insert(EditBlock::ScanFailed {
                    part,
                    reason: "a sheet part with formulas that <sheets> does not list".into(),
                });
            }
            Err(reason) => {
                census.block.get_or_insert(EditBlock::ScanFailed { part, reason });
            }
        }
    }
    Ok((census, reused))
}

/// The parsed tree whose walk is the census scan of `part`'s current text (#655): a dirty or
/// detached tree (`read_part` serializes it), or a clean one parsed from this archive's entry
/// (`part_rev == Original(doc.source_id())`, ADR-0032 G1: `read_part` is `doc.source()`). A raw
/// part, or a clean tree with another source id, is scanned from its text.
pub(crate) fn census_tree<'a>(pkg: &'a Package, part: &str) -> Option<&'a XmlDocument> {
    #[cfg(any(test, feature = "test-support"))]
    if CENSUS_TREE_OFF.get() {
        return pkg.parsed_part(part).filter(|doc| doc.is_dirty());
    }
    let doc = pkg.parsed_part(part)?;
    match pkg.part_rev(part)? {
        ooxml_core::PartRev::Original(id) if id != doc.source_id() => None,
        _ => Some(doc),
    }
}

/// `VERIFY_CENSUS_TREE`: the walk of `doc` and the scan of `part`'s current text give the same
/// census slice (or the same refusal); a difference panics.
#[cfg(any(test, feature = "test-support"))]
fn verify_census_tree(pkg: &Package, doc: &XmlDocument, part: &str, sheet: usize, dynamic: &HashSet<u32>) {
    if !VERIFY_CENSUS_TREE.get() {
        return;
    }
    let (mut tree, mut text) = (Census::default(), Census::default());
    let a = census::scan_parsed_sheet(doc.root(), part, sheet, dynamic, &mut tree);
    let b = census::scan_sheet(&pkg.read_part(part).expect("a parsed part reads"), part, sheet, dynamic, &mut text);
    let dump = |c: &Census, r: &std::result::Result<(), String>| format!("{r:?} {:?} {}", c.cells, census_dump(c));
    assert_eq!(dump(&tree, &a), dump(&text, &b), "#655: the census walk of {part}'s tree is its text scan ({:?}, dirty {})", pkg.part_rev(part), doc.is_dirty());
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// #655: only a dirty tree is walked; a clean one is scanned from its text (`OOXML_CENSUS_TREE_OFF=1`).
    pub static CENSUS_TREE_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// #655: compare every census walk of a tree with the scan of the text (on in tests).
    pub static VERIFY_CENSUS_TREE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// #655: census sheets walked from a tree on this thread.
    pub(crate) static CENSUS_FROM_TREE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// #655: of those, clean trees parsed from this archive's entry (`PartRev::Original`).
    pub(crate) static CENSUS_FROM_ORIGINAL: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The cached item positions behind [`Workbook::shared_string_items`].
#[derive(Debug)]
struct SharedStringIndex {
    /// The revisions of the workbook's relationships part and of `part`.
    key: (Option<ooxml_core::PartRev>, Option<ooxml_core::PartRev>),
    part: String,
    /// Child position (in the root's `children()`) of each `si`, in order.
    positions: std::sync::Arc<[u32]>,
}

/// The shared-string table of one package generation (see
/// [`Workbook::shared_string_items`]).
pub(crate) struct SharedStringItems<'a> {
    pub(crate) document: &'a XmlDocument,
    positions: std::sync::Arc<[u32]>,
}

impl<'a> SharedStringItems<'a> {
    pub(crate) fn len(&self) -> usize {
        self.positions.len()
    }

    /// The `index`-th `si` element, `None` when out of range.
    pub(crate) fn get(&self, index: u32) -> Option<&'a ooxml_core::RawNode> {
        let position = *self.positions.get(index as usize)?;
        self.document.root().children().get(position as usize)?.as_element()
    }
}

fn load_shared_strings(pkg: &mut Package, wb_rels: &Relationships) -> Result<Option<Vec<String>>> {
    let Some(part) = wb_rels.by_type(REL_SHARED_STRINGS).next().and_then(|r| wb_rels.resolve(r)) else {
        return Ok(None);
    };
    if !pkg.contains(&part) {
        return Ok(None);
    }
    let doc: &XmlDocument = pkg.xml_part(&part)?;
    let sst = sml::SharedStringTableView(doc.lens::<sml::SharedStringTable>().map_err(|e| strict_or(e, &part))?);
    Ok(Some(
        sst.shared_string_item_iter()
            .map(|si| text_of(si.text(), si.run_iter().map(|r| r.text())))
            .collect(),
    ))
}

fn load_tables(pkg: &mut Package, sheet_part: &str, rels: &Relationships, ids: &[String]) -> Result<Vec<TableHeader>> {
    let mut out = Vec::new();
    for id in ids {
        let Some(rel) = rels.by_id(id).filter(|r| r.rel_type == REL_TABLE) else {
            return Err(Error::Malformed(format!("{sheet_part}: tablePart {id} has no table relationship")));
        };
        let part = rels.resolve(rel).ok_or_else(|| Error::Malformed(format!("table {id} is external")))?;
        let doc = pkg.xml_part(&part)?;
        let t = sml::TableView(doc.lens::<sml::Table>().map_err(|e| strict_or(e, &part))?);
        let name = t.display_name().or(t.name()).unwrap_or(&part).to_owned();
        let range = CellRange::parse(t.reference().ok_or_else(|| Error::Malformed(format!("{part}: table without ref")))?)?;
        let n = t.header_row_count().map_err(ooxml_core::Error::from)?;
        let rows = (n > 0).then(|| {
            let mut r = range;
            r.last.row = range.first.row.saturating_add(n - 1).min(range.last.row);
            r
        });
        out.push(TableHeader { part, rel: id.clone(), name, rows, range });
    }
    Ok(out)
}


impl Workbook {
    /// Names of grid worksheets in workbook order, including hidden worksheets.
    pub fn worksheet_names(&self) -> impl Iterator<Item = &str> {
        self.worksheet_identities().map(|(name, _)| name)
    }

    /// Grid worksheet names and their declared OOXML IDs in workbook order.
    pub fn worksheet_identities(&self) -> impl Iterator<Item = (&str, Option<u32>)> {
        self.sheets
            .iter()
            .filter(|sheet| sheet.kind == SheetKind::Worksheet)
            .map(|sheet| (sheet.name.as_str(), sheet.sheet_id))
    }
}

#[cfg(test)]
mod open_performance {
    use super::*;
    use std::{sync::Arc, time::Instant};

    #[test]
    #[ignore = "timing (set OOXML_PERF_WORKBOOK to an XLSX fixture)"]
    fn formula_census_and_sheet_index() {
        let path = std::env::var_os("OOXML_PERF_WORKBOOK").expect("set OOXML_PERF_WORKBOOK");
        let bytes: Arc<[u8]> = std::fs::read(path).unwrap().into();
        let mut census_times = Vec::new();
        let mut index_times = Vec::new();
        for trial in 0..7 {
            let mut pkg = Package::from_bytes(bytes.clone()).unwrap();
            let workbook = pkg.main_document_part().unwrap();
            let relationships = pkg.relationships(&workbook).unwrap();
            let (sheets, _, _) = read_workbook(&mut pkg, &workbook, &relationships, false).unwrap();
            let start = Instant::now();
            let census = formula_census(&pkg, &relationships, &sheets, None).unwrap();
            let census_elapsed = start.elapsed();
            std::hint::black_box(census);

            let visible = sheets.iter().find(|sheet| sheet.visible && sheet.kind == SheetKind::Worksheet).unwrap();
            let doc = pkg.xml_part(visible.part.as_deref().unwrap()).unwrap();
            let start = Instant::now();
            let index = SheetIndex::build(doc);
            let index_elapsed = start.elapsed();
            std::hint::black_box(index);
            if trial >= 2 {
                census_times.push(census_elapsed);
                index_times.push(index_elapsed);
            }
        }
        for (label, times) in [("formula census", &mut census_times), ("first visible worksheet index", &mut index_times)] {
            times.sort_unstable();
            println!("{label}: {:?}", times[times.len() / 2]);
        }
    }
}

#[cfg(test)]
mod shared_string_markup {
    use super::*;

    #[test]
    fn items_keep_stored_markup_and_cells_report_their_index() {
        let template = Workbook::new().unwrap();
        let sheet_part = template.worksheet_part().to_owned();
        let mut pkg = Package::from_bytes(template.to_bytes().unwrap()).unwrap();
        let ns = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
        let items = concat!(
            "<si><t>a &amp; b</t></si>",
            "<si>\n <t>p</t><rPh sb=\"0\" eb=\"1\"><t>ピ</t></rPh><phoneticPr fontId=\"1\"/>\n</si>",
            "<si></si>",
            "<si><r><rPr><b/></rPr><t>R</t></r></si>",
        );
        pkg.set_part("xl/sharedStrings.xml", format!("<sst {ns}>{items}</sst>").into_bytes()).unwrap();
        let cells = r#"<row r="1"><c r="A1" t="s"><v>1</v></c><c r="B1" t="inlineStr"><is><t>i</t></is></c><c r="C1"><v>2</v></c></row>"#;
        pkg.set_part(&sheet_part, format!("<worksheet {ns}><sheetData>{cells}</sheetData></worksheet>").into_bytes()).unwrap();
        let mut wb = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();
        assert_eq!(wb.shared_string_items_xml(&[0, 1, 2, 3, 9]).unwrap(), vec![
            Some("<t>a &amp; b</t>".to_owned()),
            Some("<t>p</t><rPh sb=\"0\" eb=\"1\"><t>ピ</t></rPh><phoneticPr fontId=\"1\"/>".to_owned()),
            None,
            Some("<r><rPr><b/></rPr><t>R</t></r>".to_owned()),
            None,
        ]);
        let sheet = wb.worksheet().unwrap();
        let index = |column| sheet.cell(0, column).unwrap().unwrap().shared_string_index();
        assert_eq!((index(0), index(1), index(2)), (Some(1), None, None));
    }

    /// A workbook whose `sst` has a plain item, text, and a rich item; `A1` and `B1` refer to them.
    fn two_item_book() -> Workbook {
        let template = Workbook::new().unwrap();
        let sheet_part = template.worksheet_part().to_owned();
        let mut pkg = Package::from_bytes(template.to_bytes().unwrap()).unwrap();
        let ns = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
        let items = "<si><t>a</t></si>\n<si><r><rPr><b/></rPr><t>R</t></r></si>";
        pkg.set_part("xl/sharedStrings.xml", format!("<sst {ns}>{items}</sst>").into_bytes()).unwrap();
        let cells = r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>"#;
        pkg.set_part(&sheet_part, format!("<worksheet {ns}><sheetData>{cells}</sheetData></worksheet>").into_bytes()).unwrap();
        Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap()
    }

    /// ADR-0032 §5, M8: the item positions are keyed by the revisions of the workbook's
    /// relationships part and the `sst` part, so a write to another part keeps them (the package
    /// generation changes, the key does not).
    #[test]
    fn item_index_survives_a_write_to_another_part() {
        use std::sync::Arc;
        let mut wb = two_item_book();
        let first = wb.shared_string_items().unwrap().unwrap().positions;
        let generation = wb.pkg.generation();
        wb.worksheet().unwrap().cell_mut(2, 0).unwrap().set_number(1.5).unwrap();
        assert_ne!(wb.pkg.generation(), generation, "the write changed no part");
        assert!(Arc::ptr_eq(&first, &wb.shared_string_items().unwrap().unwrap().positions), "the index was built again");
        assert_eq!(wb.shared_string_items_xml(&[1]).unwrap()[0].as_deref(), Some("<r><rPr><b/></rPr><t>R</t></r>"));
    }

    /// ADR-0032 §5, M8, the relationships half of the key (PR #644 m2): a workbook whose `sst`
    /// relationship is taken out (its type renamed) reads no table, though the `sst` part is still parsed (an
    /// index keyed by the `sst` part alone would keep serving it).
    #[test]
    fn item_index_follows_the_workbook_relationships() {
        let mut wb = two_item_book();
        assert!(wb.shared_string_items().unwrap().is_some());
        let rels = ooxml_core::opc::rels_part_name(Some(&wb.workbook_part));
        let text = String::from_utf8(wb.pkg.read_part(&rels).unwrap()).unwrap();
        // the relationship's type no longer names a shared-string table
        let renamed = text.replace("/sharedStrings\"", "/notSharedStrings\"");
        assert_ne!(renamed, text, "the sst relationship was not taken out");
        wb.pkg.set_part(&rels, renamed).unwrap();
        assert!(wb.pkg.parsed_part("xl/sharedStrings.xml").is_some());
        assert!(wb.shared_string_items().unwrap().is_none(), "the index of the old relationship was served");
    }

    /// Mutant (ADR-0032 §5, M8): the index taken whatever the `sst` part's revision misses the
    /// items a string write appends.
    #[test]
    fn mutant_sst_index_ignoring_the_sst_revision_is_killed() {
        let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::SstIndexIgnoresSstRev);
        assert!(std::panic::catch_unwind(item_index_is_reused_and_rebuilt_after_shared_string_edits).is_err());
    }

    /// The item positions are built once per revision of the `sst` part, reused by
    /// later reads, and rebuilt after an edit appends shared-string items
    /// (a stale index would miss the new items or misreport their runs).
    #[test]
    fn item_index_is_reused_and_rebuilt_after_shared_string_edits() {
        use std::sync::Arc;
        let mut wb = two_item_book();

        let first = wb.shared_string_items().unwrap().unwrap().positions;
        // Text between items is not an item: positions are child positions.
        assert_eq!(&*first, &[0, 2]);
        assert!(Arc::ptr_eq(&first, &wb.shared_string_items().unwrap().unwrap().positions));
        {
            let sheet = wb.worksheet().unwrap();
            let complex = |column| sheet.cell(0, column).unwrap().unwrap().has_non_scalar_content().unwrap();
            assert_eq!((complex(0), complex(1)), (false, true));
        }
        assert!(Arc::ptr_eq(&first, &wb.shared_string_items().unwrap().unwrap().positions));

        let bold = crate::Font { bold: true, ..crate::Font::default() };
        {
            let mut sheet = wb.worksheet().unwrap();
            sheet.cell_mut(1, 0).unwrap().set_rich_text(&[(Some(&bold), "X"), (None, "y")]).unwrap();
            sheet.cell_mut(1, 1).unwrap().set_string("new").unwrap();
            sheet.cell_mut(0, 1).unwrap().set_string("a").unwrap();
        }
        let rebuilt = wb.shared_string_items().unwrap().unwrap().positions;
        assert!(!Arc::ptr_eq(&first, &rebuilt));
        assert_eq!(rebuilt.len(), wb.shared_strings.as_ref().unwrap().len());
        let check = |wb: &mut Workbook| {
            let sheet = wb.worksheet().unwrap();
            let cell = |row, column| sheet.cell(row, column).unwrap().unwrap();
            assert_eq!(cell(1, 0).shared_string_index(), Some(2));
            assert!(cell(1, 0).has_non_scalar_content().unwrap());
            assert_eq!(cell(1, 0).rich_text().unwrap().iter().map(|run| run.0.as_str()).collect::<String>(), "Xy");
            assert_eq!(cell(1, 1).shared_string_index(), Some(3));
            assert!(!cell(1, 1).has_non_scalar_content().unwrap());
            assert_eq!(cell(1, 1).value().unwrap(), crate::CellValue::String("new".into()));
            // B1 now reuses the plain item 0 instead of the rich item 1.
            assert_eq!(cell(0, 1).shared_string_index(), Some(0));
            assert!(!cell(0, 1).has_non_scalar_content().unwrap());
        };
        check(&mut wb);
        // An edited table no longer matches its source: no stored markup.
        assert_eq!(wb.shared_string_items_xml(&[1, 2]).unwrap(), vec![None, None]);
        let mut reloaded = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
        check(&mut reloaded);
        assert_eq!(reloaded.shared_string_items_xml(&[1, 3]).unwrap(), vec![
            Some("<r><rPr><b/></rPr><t>R</t></r>".to_owned()),
            Some("<t>new</t>".to_owned()),
        ]);
    }
    /// Phonetic guide data (`rPh`, `phoneticPr`) on a string without rich
    /// runs does not make the value complex (ExcelJS 4.4.0 reads the base
    /// text); rich runs still do, and the SheetJS view still sees the markup.
    /// Editing a neighbour, or overwriting the cell, keeps the phonetic item.
    #[test]
    fn phonetic_strings_read_as_their_base_text() {
        let template = Workbook::new().unwrap();
        let sheet_part = template.worksheet_part().to_owned();
        let mut pkg = Package::from_bytes(template.to_bytes().unwrap()).unwrap();
        let ns = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
        let plain = r#"<si><t>漢字</t><rPh sb="0" eb="2"><t>カンジ</t></rPh><phoneticPr fontId="1"/></si>"#;
        let items = format!(
            "{plain}<si><t>abc</t><phoneticPr fontId=\"1\"/></si><si><r><t>太</t></r><rPh sb=\"0\" eb=\"1\"><t>フト</t></rPh></si><si><t>p</t></si>"
        );
        pkg.set_part("xl/sharedStrings.xml", format!("<sst {ns}>{items}</sst>").into_bytes()).unwrap();
        let cells = concat!(
            r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c><c r="D1" t="s"><v>3</v></c>"#,
            r#"<c r="E1" t="inlineStr"><is><t>漢字</t><rPh sb="0" eb="2"><t>カンジ</t></rPh></is></c>"#,
            r#"<c r="F1" t="inlineStr"><is><r><t>x</t></r><phoneticPr fontId="1"/></is></c><c r="G1" t="s"><f>A1</f><v>0</v></c></row>"#,
        );
        pkg.set_part(&sheet_part, format!("<worksheet {ns}><sheetData>{cells}</sheetData></worksheet>").into_bytes()).unwrap();
        let mut wb = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();
        {
            let sheet = wb.worksheet().unwrap();
            let cell = |column| sheet.cell(0, column).unwrap().unwrap();
            assert_eq!((0..7).map(|column| cell(column).has_complex_value(false).unwrap()).collect::<Vec<_>>(),
                [false, false, true, false, false, true, true]);
            // The SheetJS and structural classification is unchanged.
            assert_eq!((0..7).map(|column| cell(column).has_non_scalar_content().unwrap()).collect::<Vec<_>>(),
                [true, true, true, false, true, true, true]);
            assert_eq!(cell(0).value().unwrap(), crate::CellValue::String("漢字".into()));
            assert_eq!(cell(4).value().unwrap(), crate::CellValue::String("漢字".into()));
            assert_eq!(cell(2).rich_text().unwrap().len(), 1);
        }
        {
            let mut sheet = wb.worksheet().unwrap();
            sheet.cell_mut(1, 0).unwrap().set_number(1.0).unwrap();
            sheet.cell_mut(0, 1).unwrap().set_string("y").unwrap();
        }
        let bytes = wb.to_bytes().unwrap();
        let sst = String::from_utf8(Package::from_bytes(bytes.clone()).unwrap().read_part("xl/sharedStrings.xml").unwrap()).unwrap();
        assert!(sst.contains(plain), "{sst}");
        let mut saved = Workbook::from_bytes(bytes).unwrap();
        let sheet = saved.worksheet().unwrap();
        assert_eq!(sheet.cell(0, 0).unwrap().unwrap().shared_string_index(), Some(0));
        assert_eq!(sheet.cell(0, 1).unwrap().unwrap().value().unwrap(), crate::CellValue::String("y".into()));
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Workbook {
    #[doc(hidden)]
    pub fn ts_calc(&self) -> CalcState {
        self.calc
    }
    #[doc(hidden)]
    pub fn ts_calc_mut(&mut self) -> &mut CalcState {
        &mut self.calc
    }

    #[doc(hidden)]
    pub fn ts_calc_chain(&self) -> &Option<String> {
        &self.calc_chain
    }
    #[doc(hidden)]
    pub fn ts_calc_chain_mut(&mut self) -> &mut Option<String> {
        &mut self.calc_chain
    }

    #[doc(hidden)]
    pub fn ts_census(&self) -> &Census {
        &self.census
    }
    #[doc(hidden)]
    pub fn ts_census_mut(&mut self) -> &mut Census {
        &mut self.census
    }

    #[doc(hidden)]
    pub fn ts_comment_random(&self) -> &Option<fn() -> [u8; 16]> {
        &self.comment_random
    }
    #[doc(hidden)]
    pub fn ts_comment_random_mut(&mut self) -> &mut Option<fn() -> [u8; 16]> {
        &mut self.comment_random
    }

    #[doc(hidden)]
    pub fn ts_contexts(&self) -> &HashMap<usize, SheetContext> {
        &self.contexts
    }
    #[doc(hidden)]
    pub fn ts_contexts_mut(&mut self) -> &mut HashMap<usize, SheetContext> {
        &mut self.contexts
    }

    #[doc(hidden)]
    pub fn ts_env(&self) -> &Env {
        &self.env
    }
    #[doc(hidden)]
    pub fn ts_env_mut(&mut self) -> &mut Env {
        &mut self.env
    }

    #[doc(hidden)]
    pub fn ts_first_visible(&self) -> Option<usize> {
        self.first_visible
    }
    #[doc(hidden)]
    pub fn ts_first_visible_mut(&mut self) -> &mut Option<usize> {
        &mut self.first_visible
    }

    #[doc(hidden)]
    pub fn ts_freeze_dimension(&self) -> bool {
        self.freeze_dimension
    }
    #[doc(hidden)]
    pub fn ts_freeze_dimension_mut(&mut self) -> &mut bool {
        &mut self.freeze_dimension
    }

    #[doc(hidden)]
    pub fn ts_graph(&self) -> &Option<Graph> {
        &self.graph
    }
    #[doc(hidden)]
    pub fn ts_graph_mut(&mut self) -> &mut Option<Graph> {
        &mut self.graph
    }

    #[doc(hidden)]
    pub fn ts_guid_source(&self) -> &GuidSource {
        &self.guid_source
    }
    #[doc(hidden)]
    pub fn ts_guid_source_mut(&mut self) -> &mut GuidSource {
        &mut self.guid_source
    }

    #[doc(hidden)]
    pub fn ts_indexes(&self) -> &HashMap<usize, SheetIndex> {
        &self.indexes
    }
    #[doc(hidden)]
    pub fn ts_indexes_mut(&mut self) -> &mut HashMap<usize, SheetIndex> {
        &mut self.indexes
    }

    #[doc(hidden)]
    pub fn ts_pkg(&self) -> &Package {
        &self.pkg
    }
    #[doc(hidden)]
    pub fn ts_pkg_mut(&mut self) -> &mut Package {
        &mut self.pkg
    }

    #[doc(hidden)]
    pub fn ts_poisoned(&self) -> &Option<String> {
        &self.poisoned
    }
    #[doc(hidden)]
    pub fn ts_poisoned_mut(&mut self) -> &mut Option<String> {
        &mut self.poisoned
    }

    #[doc(hidden)]
    pub fn ts_registries(&self) -> &crate::registry::Registries {
        &self.registries
    }
    #[doc(hidden)]
    pub fn ts_registries_mut(&mut self) -> &mut crate::registry::Registries {
        &mut self.registries
    }

    #[doc(hidden)]
    pub fn ts_removed_sheet_ids(&self) -> &Vec<u32> {
        &self.removed_sheet_ids
    }
    #[doc(hidden)]
    pub fn ts_removed_sheet_ids_mut(&mut self) -> &mut Vec<u32> {
        &mut self.removed_sheet_ids
    }

    #[doc(hidden)]
    pub fn ts_shared_strings(&self) -> &Option<Vec<String>> {
        &self.shared_strings
    }
    #[doc(hidden)]
    pub fn ts_shared_strings_mut(&mut self) -> &mut Option<Vec<String>> {
        &mut self.shared_strings
    }

    #[doc(hidden)]
    pub fn ts_sheets(&self) -> &Vec<SheetEntry> {
        &self.sheets
    }
    #[doc(hidden)]
    pub fn ts_sheets_mut(&mut self) -> &mut Vec<SheetEntry> {
        &mut self.sheets
    }

    #[doc(hidden)]
    pub fn ts_string_activations(&self) -> u32 {
        self.string_activations
    }
    #[doc(hidden)]
    pub fn ts_string_activations_mut(&mut self) -> &mut u32 {
        &mut self.string_activations
    }

    #[doc(hidden)]
    pub fn ts_style_registry_revision(&self) -> u64 {
        self.style_registry_revision
    }
    #[doc(hidden)]
    pub fn ts_style_registry_revision_mut(&mut self) -> &mut u64 {
        &mut self.style_registry_revision
    }

    #[doc(hidden)]
    pub fn ts_validate_strips(&self) -> bool {
        self.validate_strips
    }
    #[doc(hidden)]
    pub fn ts_validate_strips_mut(&mut self) -> &mut bool {
        &mut self.validate_strips
    }

    #[doc(hidden)]
    pub fn ts_workbook_part(&self) -> &String {
        &self.workbook_part
    }
    #[doc(hidden)]
    pub fn ts_workbook_part_mut(&mut self) -> &mut String {
        &mut self.workbook_part
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Workbook {
    #[doc(hidden)]
    pub fn ts_comment_guids(&self) -> &HashSet<String> {
        &self.comment_guids
    }
    #[doc(hidden)]
    pub fn ts_comment_guids_mut(&mut self) -> &mut HashSet<String> {
        &mut self.comment_guids
    }

    #[doc(hidden)]
    pub fn ts_text_memo(&self) -> &crate::registry::text_memo::TextMemo {
        &self.text_memo
    }
    #[doc(hidden)]
    pub fn ts_text_memo_mut(&mut self) -> &mut crate::registry::text_memo::TextMemo {
        &mut self.text_memo
    }

    #[doc(hidden)]
    pub fn ts_views_only(&self) -> &HashMap<String, ooxml_core::TreeId> {
        &self.views_only
    }
    #[doc(hidden)]
    pub fn ts_views_only_mut(&mut self) -> &mut HashMap<String, ooxml_core::TreeId> {
        &mut self.views_only
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Workbook {
    #[doc(hidden)]
    pub fn ts_fault(&self) -> &Option<(ApplyStep, bool)> {
        &self.fault
    }
    #[doc(hidden)]
    pub fn ts_fault_mut(&mut self) -> &mut Option<(ApplyStep, bool)> {
        &mut self.fault
    }
}
