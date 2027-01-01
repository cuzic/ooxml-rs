//! Commit (ADR-0024 §7.2, §9.3, §10.1): the shadow is serialized once and then
//! rebased onto the output (C6; `crate::rebase`), vouched or with the full
//! rebuild (ADR-0029 §1). R3 (`finish_calc`), R4 (`compact_sst`,
//! `compact_styles`), C5 (`grow_dimension`) and C7 (`canonicalize_cells`) run
//! on the shadow first. A save the core declines, or whose rebase fails, fails
//! (ADR-0029 §1, outcome 3): no save opens its own output again.
//!
//! A save that fails or panics in steps 2-7 leaves the Base, the log and
//! the id vectors as they were; the shadow is rebuilt by replay from the old
//! Base (the stale mark is set before step 2 changes anything).

use std::collections::BTreeMap;
use std::sync::Arc;

use super::replay::Mark;
use super::state::{StyleSeedCandidate, p_content, state_of, style_index};
use super::{CellKey, Journal, JournalError};
use crate::error::Result;
use crate::reference::CellIndex;
use crate::rebase::{RebaseHooks, WorkbookRebase};
use crate::registry::strings::BaseSstCounts;
use crate::registry::styles::BaseStyleCounts;
use crate::registry::text_memo::TextScan;
use crate::workbook::Workbook;

fn read_current_styles(shadow: &mut Workbook, candidates: &mut [StyleSeedCandidate]) -> Result<()> {
    for sheet in candidates.chunk_by_mut(|a, b| a.seed.0 == b.seed.0) {
        let mut cells = shadow.indexed_cells(sheet[0].seed.0)?;
        for candidate in sheet {
            candidate.current = cells.node(candidate.seed.1)?.map(style_index);
        }
    }
    Ok(())
}

/// The inputs of R3's `finish_calc` (§7.1), read off the tracked cells.
#[derive(Debug, Default)]
pub struct CalcInputs {
    /// The content-changed cells (as P compares content).
    pub(crate) seeds: Vec<(usize, CellIndex)>,
    /// Sensitive-at-append style writes of cells still style-changed.
    pub(crate) style_seeds: Vec<(usize, CellIndex, u64)>,
    /// `seeds` with the seq of each cell's last content write.
    pub(crate) written: Vec<(usize, CellIndex, u64)>,
    /// Always empty in J1: a call that supplies a cache is `Unsupported`.
    pub(crate) cached: Vec<(usize, CellIndex)>,
    /// A content-changed cell gained or lost a formula.
    pub(crate) formula_set_changed: bool,
    /// The live cells of the log's structural strip records, in today's
    /// coordinates, each with the seq of the op that recorded it (§7.1 R3).
    pub(crate) structural: Vec<(usize, CellIndex, u64)>,
    /// Some structural op met its ADR's `fullCalcOnLoad` condition (raw: manual
    /// mode and an already-set flag are applied at the save).
    pub(crate) structural_full_calc: bool,
    /// Some structural op met its ADR's calcChain condition.
    pub(crate) structural_chain: bool,
    /// Sum of the records' `sst_cells_removed` (R4's cross-check).
    pub(crate) sst_cells_removed: u64,
}

impl CalcInputs {
    /// The workbook layer's view of these inputs.
    pub fn as_edit(&self) -> crate::edit::CalcInputs<'_> {
        crate::edit::CalcInputs::new(&self.seeds, &self.style_seeds, &self.written, &self.cached)
            .with_structural(&self.structural, self.structural_full_calc, self.structural_chain)
    }

    /// A structural op of the log leaves a record `finish_calc` must apply.
    fn has_structural(&self) -> bool {
        !self.structural.is_empty() || self.structural_full_calc || self.structural_chain
    }
}

/// The deleted sheet ids before the rebase (the `StaleRemovedSheetIds` mutant).
#[cfg(any(test, feature = "test-support"))]
type StaleSheetIds = Vec<u32>;
#[cfg(not(any(test, feature = "test-support")))]
type StaleSheetIds = ();

/// Where a test makes a save fail or panic (after the step's work, before
/// the next).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveStep {
    FinishCalc,
    Compact,
    Dimension,
    Canonical,
    Serialize,
    /// After the rebase.
    Rebase,
    /// Just before the state is exchanged.
    Swap,
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Compare the text the deferred style refresh reads of each re-rendered part (its rebased
    /// source) with the part serialized when the output's memo was taken (panics on a difference).
    pub static VERIFY_SERIALIZE_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Off: the style refresh runs before the serialization under `Rebase` too (the order before
    /// "the save serializes an edited sheet once"), to compare with.
    pub static SERIALIZE_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Saves whose style refresh ran on the rebased shadow, on this thread.
    pub static DEFERRED_REFRESHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The output of the last declined save on this thread (ADR-0029 §6 R2, round 2 m1: for the
    /// cross-check of a declined save's error; set on a decline only, so an accepted save's
    /// output is not held, PR #629 n2).
    pub static SERIALIZED: std::cell::RefCell<Option<Arc<[u8]>>> = const { std::cell::RefCell::new(None) };
}

/// What the save takes of the output before it serializes (ADR-0032 §3; ADR-0024, "the save
/// serializes an edited sheet once"): the text memo's entries of the output's texts by part name
/// (`output_scans`), which the rebase keys by the parts' new source ids. Under `Rebase` the style
/// refresh then runs on the rebased shadow, whose re-rendered trees have the output's text as
/// their source, so an edited sheet is serialized once, by the save. Nothing changes the shadow
/// between the two.
struct DeferredRefresh {
    output: Vec<(String, TextScan)>,
    /// Each re-rendered tree, serialized when `output` was taken (`VERIFY_SERIALIZE_ONCE`).
    #[cfg(any(test, feature = "test-support"))]
    texts: Vec<(String, String)>,
}

impl DeferredRefresh {
    fn take(shadow: &Workbook) -> Self {
        DeferredRefresh {
            output: crate::registry::styles::output_scans(shadow),
            #[cfg(any(test, feature = "test-support"))]
            texts: if VERIFY_SERIALIZE_ONCE.get() {
                shadow
                    .rerendered_parts()
                    .into_iter()
                    .filter(|n| shadow.pkg.parsed_part(n).is_some())
                    .map(|n| {
                        let text = String::from_utf8(shadow.pkg.read_part(&n).expect("a tree serializes")).expect("UTF-8");
                        (n, text)
                    })
                    .collect()
            } else {
                Vec::new()
            },
        }
    }
}

/// A deliberately wrong save, one per piece of J1a's code (oracle 9).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveMutant {
    /// No `finish_calc` (R3 removed).
    NoR3,
    /// No registry compaction (R4 removed).
    NoR4,
    /// No canonical cell form (C7 off).
    NoC7,
    /// `dimension` grown by every tracked cell, restored ones included.
    DimensionByTracked,
    /// ADR-0039 A-write: `dimension` ignores an array write's result range.
    DimensionIgnoresArrayRange,
    /// The stale mark is set after step 2 instead of before it.
    StaleAfterStep2,
    /// An empty-log save keeps the shadow a fast truncate restored (PR #535 M2).
    EmptyLogKeepsRestoredShadow,
    /// ADR-0029 R2: a core decline returns `Ok` and keeps the old shadow.
    DeclineKeepsShadow,
    /// ADR-0029 R2: a decline's error skips the metadata open (every decline is `Malformed`).
    DeclineWithoutMetadataOpen,
    /// PR #623 n2: the full rebuild fails just before `from_package`.
    FullRebuildFails,
    /// PR #623 n1: the new `sst` counts cannot be derived from R4 (the plan becomes `full`).
    SstCountsFail,
    /// ADR-0029 R1, round 3 n3 removed: a save whose `sst` counts R4 cannot give (as
    /// `SstCountsFail`) keeps a vouched plan.
    NoSstFullUpgrade,
    /// The output's memo is taken before C5 and C7, which still change the trees it was taken
    /// from (caught by `VERIFY_SERIALIZE_ONCE`).
    OutputMemoBeforeC7,
    /// The saved shadow keeps the old session's deleted sheet ids (oracle 13).
    StaleRemovedSheetIds,
    /// The saved shadow's styles and shared-strings parts stay dirty (C6's
    /// missed part, oracle 13).
    DirtyNonSheetParts,
    /// A stale `by_pos` entry outside the grid survives the save (oracle 13: PR #280 m2).
    StaleCensusPosition,
    /// A stale dependency edge reading far outside the grid survives the save.
    StaleGraphEdge,
    /// A stale shared-string reverse lookup entry survives the save.
    StaleSstLookup,
    // ---- C6c: the rebase (`crate::rebase`; each is a switch inside it) ----
    /// A re-rendered sheet is left out of the rebuilt census.
    RebaseSkipsPart,
    /// The rebuild fails: the save must fail and change nothing.
    RebaseFails,
    /// ADR-0029 R1: a `full` plan is applied as a vouched one (`rebuild_derived` with the
    /// census reuse, no `from_package`).
    FullAsVouched,
    /// A census entry of the old shadow survives with a stale field.
    RebaseStaleCensusEntry,
    /// The session's `results_stripped` marks survive in the census.
    RebaseKeepsResultsStripped,
    /// A sheet with removed or added census entries is copied, not scanned.
    RebaseIgnoresDisturbed,
    /// The dependency graph is kept although the census ids changed.
    RebaseKeepsStaleGraph,
    /// A sheet's tree is left with a dirty node.
    RebaseKeepsDirty,
    /// The old package (original and spans) stays the shadow's.
    RebaseKeepsOldPackage,
    /// A stale shared-string lookup survives the rebase.
    RebaseKeepsRegistries,
    /// The shared-string reference count of the new Base counts is off by one.
    RebaseStaleSstCount,
    /// The census keeps the old shadow's `cm` blocks after a re-rendered metadata part.
    RebaseKeepsStaleCmSet,
    /// The metadata part is not read again: sheets scanned afresh read `cm` against the old blocks.
    RebaseSkipsMetadataRebuild,
    /// The deleted sheet ids (the sheet-id counter's memory) survive the rebase (C6f).
    RebaseKeepsRemovedSheetIds,
    /// The comment bookkeeping (GUIDs, VML block high-water, object shape ids) survives the rebase (C6h).
    RebaseKeepsCommentState,
    /// The table id high-water mark and the table-name registry survive the rebase (C6i).
    RebaseKeepsTableRegistry,
    /// The media (dedupe) index and the shape-id marks survive the rebase (C6j).
    RebaseKeepsObjectState,
    /// The Journal's `SheetId` vector is reversed after the save (oracle 13).
    ReversedSheetIds,
    /// The log is emptied before serialization has succeeded.
    PublishEarly,
    /// R2 removed: no write-back restores a cell (J1e, oracle 11).
    NoR2,
    // ---- J1g's ledger: one switch per §7.1 / oracle-9 mutant J1 can hold ----
    /// R1 removed: every op is applied (and then restored by R2).
    NoR1,
    /// R1 judged before validation: a plan refusal on a merge follower or an
    /// array result cell is absorbed as a skipped op (F13).
    R1BeforeValidation,
    /// R1 (b) dropped: a write on a shared or array cell may be skipped
    /// (`mutant_r1_skip_group` / `mutant_r1_group_cells`).
    R1SkipGroup,
    /// R1 skipping part of a `write_cells`: a batch is skipped when any of
    /// its cells is a no-op.
    R1AnyCell,
    /// R1 (a) dropped: an op on a missing cell is a no-op when its `xf`
    /// equals the row or column default.
    R1MissingAsNoop,
    /// `dimension` grown by a cell R1 skipped.
    SkipGrowsDimension,
    /// R3 subtracting the whole changed set (style-only cells too; B1).
    R3SubtractChanged,
    /// R3 subtracting a hand-off's new master (M2, round 9).
    R3HandoffSeeded,
    /// R3 seeded by §4.4's raw equality, not P's (`adr_r3_seed_raw`).
    R3SeedRaw,
    /// A cell created by a style patch counted as a content change
    /// (`adr_missing_is_content`).
    R3MissingIsContent,
    /// Snapshots for the op's own cell only, not every target (M2, round 7).
    OwnCellSnapshots,
    /// A barrier op's targets without the members of a targeted master's
    /// shared group (the hand-off's new master is then not snapshotted).
    NoHandOffTargets,
    /// A replay (recovery) that drops the last logged op.
    RecoveryDropsLastOp,
    /// A restore that leaves the part dirty (`restore_cell` keeps the flags).
    RestoreKeepsDirty,
    // ---- J2b: the structural save clauses ----
    /// calcChain kept after a moved or deleted formula (round 7, M3).
    ChainKept,
    /// The structural strip records dropped at the save (round 8, M6).
    StructuralStripsDropped,
    /// A dead id's formula change dropped (`adr_dead_mark_drops_fx`).
    DeadMarkDropsFx,
    /// C7 skips a cell restored to a later epoch's snapshot (round 7, m3).
    C7SkipsCarried,
    /// `nothing_written` ignores the structural records (a structural-only
    /// log skips R3).
    NothingWrittenIgnoresStructural,
    // ---- J3a: compaction (oracle 7) ----
    /// The save folds the origins away: no echo record is kept (§10.1).
    FoldOriginsAtCompaction,
    /// The save keeps the record of an echo that has ended.
    SaveKeepsEndedRecord,
    /// A replay does not restore the records' keys and ends.
    ReplayDropsRecords,
    /// A save drops the records of earlier saves it should carry over.
    DropRecordsAtCompaction,
}

#[cfg(any(test, feature = "test-support"))]
crate::mutant_env::named_mutant!(SaveMutant, "commit.rs", [
    NoR3,
    NoR4,
    NoC7,
    DimensionByTracked,
    DimensionIgnoresArrayRange,
    StaleAfterStep2,
    EmptyLogKeepsRestoredShadow,
    DeclineKeepsShadow,
    DeclineWithoutMetadataOpen,
    FullRebuildFails,
    SstCountsFail,
    NoSstFullUpgrade,
    OutputMemoBeforeC7,
    StaleRemovedSheetIds,
    DirtyNonSheetParts,
    StaleCensusPosition,
    StaleGraphEdge,
    StaleSstLookup,
    RebaseSkipsPart,
    RebaseFails,
    FullAsVouched,
    RebaseStaleCensusEntry,
    RebaseKeepsResultsStripped,
    RebaseIgnoresDisturbed,
    RebaseKeepsStaleGraph,
    RebaseKeepsDirty,
    RebaseKeepsOldPackage,
    RebaseKeepsRegistries,
    RebaseStaleSstCount,
    RebaseKeepsStaleCmSet,
    RebaseSkipsMetadataRebuild,
    RebaseKeepsRemovedSheetIds,
    RebaseKeepsCommentState,
    RebaseKeepsTableRegistry,
    RebaseKeepsObjectState,
    ReversedSheetIds,
    PublishEarly,
    NoR2,
    NoR1,
    R1BeforeValidation,
    R1SkipGroup,
    R1AnyCell,
    R1MissingAsNoop,
    SkipGrowsDimension,
    R3SubtractChanged,
    R3HandoffSeeded,
    R3SeedRaw,
    R3MissingIsContent,
    OwnCellSnapshots,
    NoHandOffTargets,
    RecoveryDropsLastOp,
    RestoreKeepsDirty,
    ChainKept,
    StructuralStripsDropped,
    DeadMarkDropsFx,
    C7SkipsCarried,
    NothingWrittenIgnoresStructural,
    FoldOriginsAtCompaction,
    SaveKeepsEndedRecord,
    ReplayDropsRecords,
    DropRecordsAtCompaction,
]);

impl Journal {
    /// The error of a save the core declined (ADR-0029 §4): the error a reopen of
    /// the output reports first. The output's package metadata is opened with the
    /// shadow's `ParseOptions` (the first half of a reopen); when that passes, the
    /// error is built from the reason.
    fn declined_error(&self, declined: &ooxml_core::RebaseDeclined, output: &Arc<[u8]>) -> crate::error::Error {
        use crate::error::Error;
        use ooxml_core::RebaseDeclineReason as Why;
        debug_assert!(declined.reason != Why::DeferredNodes, "the Journal never parses with `defer`: {declined}");
        let options = self.shadow.pkg.parse_options();
        #[cfg(any(test, feature = "test-support"))]
        let skip = self.is_mutant(SaveMutant::DeclineWithoutMetadataOpen);
        #[cfg(not(any(test, feature = "test-support")))]
        let skip = false;
        if !skip && let Err(e) = ooxml_core::Package::from_bytes_with(output.clone(), options) {
            return e.into();
        }
        match declined.reason {
            Why::PartTooLarge | Why::SpanLimit if !skip => {
                ooxml_core::Error::PartTooLarge { part: declined.part.clone(), limit: options.max_part_bytes }.into()
            }
            _ => Error::Malformed(declined.to_string()),
        }
    }

    /// C6: rebases the shadow on the output in place, vouched or with the full
    /// rebuild. An `Err` fails the save: the rebuild failed (the shadow is then
    /// poisoned or half-rebased, and `save`'s `recover` replaces it), or the Base
    /// counts cannot be read. The text memo takes `refresh`'s output entries under the
    /// parts' new source ids (ADR-0032 §3). A `full` plan (ADR-0029 §1, outcome 2) builds the
    /// shadow with `from_package` (the memo moves to it) and reads the counts as
    /// `Journal::open` does; `sst` is not used then. Otherwise, with `defer`, the style refresh
    /// runs on the rebased shadow.
    fn try_rebase(
        &mut self,
        plan: WorkbookRebase,
        sst: Option<Option<BaseSstCounts>>,
        refresh: DeferredRefresh,
        defer: bool,
    ) -> Result<(BaseStyleCounts, Option<BaseSstCounts>)> {
        let full = plan.full;
        #[cfg(any(test, feature = "test-support"))]
        let hooks = RebaseHooks {
            skip_first_rerendered: self.is_mutant(SaveMutant::RebaseSkipsPart),
            stale_census_entry: self.is_mutant(SaveMutant::RebaseStaleCensusEntry),
            keep_results_stripped: self.is_mutant(SaveMutant::RebaseKeepsResultsStripped),
            ignore_disturbed: self.is_mutant(SaveMutant::RebaseIgnoresDisturbed),
            keep_graph_always: self.is_mutant(SaveMutant::RebaseKeepsStaleGraph),
            fail: self.is_mutant(SaveMutant::RebaseFails),
            fail_full: self.is_mutant(SaveMutant::FullRebuildFails),
            keep_dirty: self.is_mutant(SaveMutant::RebaseKeepsDirty),
            keep_old_package: self.is_mutant(SaveMutant::RebaseKeepsOldPackage),
            keep_registries: self.is_mutant(SaveMutant::RebaseKeepsRegistries),
            keep_stale_cm_set: self.is_mutant(SaveMutant::RebaseKeepsStaleCmSet),
            skip_metadata_rebuild: self.is_mutant(SaveMutant::RebaseSkipsMetadataRebuild),
            keep_removed_sheet_ids: self.is_mutant(SaveMutant::RebaseKeepsRemovedSheetIds),
            keep_comment_state: self.is_mutant(SaveMutant::RebaseKeepsCommentState),
            keep_table_registry: self.is_mutant(SaveMutant::RebaseKeepsTableRegistry),
            keep_object_state: self.is_mutant(SaveMutant::RebaseKeepsObjectState),
            full_as_vouched: self.is_mutant(SaveMutant::FullAsVouched),
        };
        #[cfg(not(any(test, feature = "test-support")))]
        let hooks = RebaseHooks::default();
        let t0 = crate::workbook::tick();
        let rebased = self.shadow.rebase_after_save(plan, &hooks);
        crate::workbook::prof("rebase_after_save", t0);
        #[cfg(any(test, feature = "test-support"))]
        let rebased = rebased.inspect_err(|_| super::rebase::note_reason(super::rebase::Reason::RebaseErr));
        rebased?;
        Journal::configure_shadow(&mut self.shadow);
        // the output's entries under the new keys; the old archive's are pruned by `publish`
        self.shadow.text_memo.rekey(&self.shadow.pkg, refresh.output);
        if full {
            // ADR-0029 §1: the counts as `Journal::open` reads them, from the moved memo
            return self.shadow.base_counts().inspect_err(|_| {
                #[cfg(any(test, feature = "test-support"))]
                super::rebase::note_reason(super::rebase::Reason::StyleCounts);
            });
        }
        // `save_inner` makes a plan whose `sst` counts R4 cannot give `full` (ADR-0029 R1)
        let sst = sst.ok_or_else(|| {
            #[cfg(any(test, feature = "test-support"))]
            super::rebase::note_reason(super::rebase::Reason::SstCounts);
            crate::error::Error::Malformed("the new shared-string counts are unknown on a vouched rebase".into())
        })?;
        // the deferred style refresh, before the counts read the registry; an error fails the
        // save, as a reopen's activation of the same text would
        // (the mutant that skips the core rebase is killed by its own checks)
        #[cfg(any(test, feature = "test-support"))]
        for (name, text) in refresh.texts.iter().filter(|_| defer && !self.is_mutant(SaveMutant::RebaseKeepsOldPackage)) {
            let source = self.shadow.pkg.parsed_part(name).map(ooxml_core::XmlDocument::source);
            assert!(source == Some(text.as_str()), "{name}: the rebased source is not the serialized tree");
        }
        if defer {
            let t0 = crate::workbook::tick();
            self.shadow.refresh_styles_registry(true).inspect_err(|_| {
                #[cfg(any(test, feature = "test-support"))]
                super::rebase::note_reason(super::rebase::Reason::StyleCounts);
            })?;
            crate::workbook::prof("refresh_styles_registry", t0);
            #[cfg(any(test, feature = "test-support"))]
            DEFERRED_REFRESHES.set(DEFERRED_REFRESHES.get() + 1);
        }
        let counts = self.shadow.base_style_counts().inspect_err(|_| {
            #[cfg(any(test, feature = "test-support"))]
            super::rebase::note_reason(super::rebase::Reason::StyleCounts);
        })?;
        #[cfg(any(test, feature = "test-support"))]
        let sst = if self.is_mutant(SaveMutant::RebaseStaleSstCount) {
            sst.map(|mut c| {
                c.refs += 1;
                c
            })
        } else {
            sst
        };
        Ok((counts, sst))
    }

    /// The last `seq` the Base includes (0 before the first save).
    pub fn commit_mark(&self) -> u64 {
        self.commit_mark
    }

    /// A cell key in today's indices; `None` for a dead id (J2).
    pub fn cell_index(&self, k: &CellKey) -> Option<(usize, CellIndex)> {
        let sheet = self.sheet_index_of(k.sheet)?;
        let row = self.rows.get(&k.sheet)?.index_of(k.row)?;
        let col = self.cols.get(&k.sheet)?.index_of(k.col)?;
        Some((sheet, CellIndex { row, col }))
    }

    /// R3's inputs (§7.1). A cell restored to its snapshot has neither seed
    /// (`write_back` cleared them); a style seed needs the cell to still
    /// differ, except under a carried mark: there the restore keeps the
    /// sensitive style writes, and the seed is the resolved style compared
    /// with the Base's `s` here (#582).
    pub fn calc_inputs(&mut self) -> Result<CalcInputs> {
        self.calc_inputs_before(None)
    }

    /// The tracked and carried cells reflect the shadow's current prefix.
    /// Replay keeps the full structural log, so exclude its later entries.
    pub(super) fn calc_inputs_before(&mut self, before: Option<u64>) -> Result<CalcInputs> {
        let mut out = CalcInputs::default();
        let mut style_candidates = Vec::new();
        let tracked = self.tracked.iter().map(|(key, entry)| (key, Some(entry), self.carried.get(key).copied()));
        let carried = self.carried.iter().filter(|(key, _)| !self.tracked.contains_key(key))
            .map(|(key, entry)| (key, None, Some(*entry)));
        let mut last_sheet = None;
        let mut axes = None;
        for (key, tracked, carried) in tracked.chain(carried) {
            if last_sheet != Some(key.sheet) {
                last_sheet = Some(key.sheet);
                axes = self.sheet_index_of(key.sheet)
                    .zip(self.rows.get(&key.sheet).zip(self.cols.get(&key.sheet)));
            }
            let Some((sheet, (rows, cols))) = axes else { continue };
            let Some((row, col)) = rows.index_of(key.row).zip(cols.index_of(key.col)) else { continue };
            let at = CellIndex { row, col };
            let (content_seq, style_seq, differs, base_p_formula, base_s) = match tracked {
                Some(t) => (
                    t.content_seq,
                    t.style_seqs.last().copied(),
                    t.differs,
                    Some(t.base_p.is_formula()),
                    t.state.present.then_some(t.state.s),
                ),
                None => (None, None, false, None, None),
            };
            // §4.4: a carried content mark is a content change; R3 starts its
            // strip set at the content-changed cells
            let content_seq = content_seq.or(carried.and_then(|c| c.content_seq));
            let base_formula = carried.map(|c| c.base_formula).or(base_p_formula);
            if let (Some(q), Some(base_formula)) = (content_seq, base_formula) {
                out.seeds.push((sheet, at));
                out.written.push((sheet, at, q));
                let current = self.shadow.snapshot_cell(sheet, at)
                    .and_then(|snap| state_of(&mut self.shadow, sheet, at, snap.node()));
                let cur = match current {
                    Ok(current) => current,
                    Err(error) => {
                        // Earlier style cells also preceded this content read
                        // before the style lookups were batched.
                        read_current_styles(&mut self.shadow, &mut style_candidates)?;
                        return Err(error);
                    }
                };
                let cur_p = p_content(&self.shadow, sheet, at, &cur);
                if cur_p.is_formula() != base_formula {
                    out.formula_set_changed = true;
                }
            }
            let net_style_seq = style_seq.filter(|_| differs || carried.is_some()).or(carried.and_then(|c| c.style_seq));
            if let Some(q) = net_style_seq {
                // Style sensitivity is recorded at append time. At the save
                // or read, compare the resolved style and presence to Base.
                let base_s = carried.map_or(base_s, |c| c.base_s);
                style_candidates.push(StyleSeedCandidate {
                    seed: (sheet, at, q),
                    base: base_s,
                    current: None,
                });
            }
            #[cfg(any(test, feature = "test-support"))]
            if self.is_mutant(SaveMutant::R3SubtractChanged) && differs && content_seq.is_none() {
                // B1 (revision 8): the whole changed set is subtracted from the
                // strip set, a style-only changed cell too; it is excluded as a
                // written, cached cell whose last write is later than any input
                out.seeds.push((sheet, at));
                out.written.push((sheet, at, u64::MAX));
                out.cached.push((sheet, at));
            }
        }
        read_current_styles(&mut self.shadow, &mut style_candidates)?;
        self.style_comparison.append_changed_seeds(&self.shadow, style_candidates, &mut out.style_seeds);
        // a dead id's formula change is still a formula-set change
        // (`adr_dead_mark_drops_fx`)
        #[cfg(any(test, feature = "test-support"))]
        let drop_dead = self.is_mutant(SaveMutant::DeadMarkDropsFx);
        #[cfg(not(any(test, feature = "test-support")))]
        let drop_dead = false;
        if !drop_dead {
            out.formula_set_changed |= self.dead_fx_changed;
        }
        self.structural_inputs(&mut out, before);
        #[cfg(any(test, feature = "test-support"))]
        let mutated = self.is_mutant(SaveMutant::R3SubtractChanged);
        #[cfg(not(any(test, feature = "test-support")))]
        let mutated = false;
        debug_assert!(
            out.cached.is_empty() || mutated,
            "J1 has no call that supplies a cache (Unsupported), so no written cell is cached"
        );
        Ok(out)
    }

    /// The log's structural records (§4.2 `calc`) mapped to live ids: a strip
    /// whose id died is gone with it. Each entry carries its op's seq.
    pub(super) fn structural_inputs(&self, out: &mut CalcInputs, before: Option<u64>) {
        use super::op::{Op, SpliceStep};
        let mut add = |seq: u64, c: &super::op::IdCalc| {
            if before.is_some_and(|end| seq >= end) {
                return;
            }
            #[cfg(any(test, feature = "test-support"))]
            let skip_chain = self.is_mutant(SaveMutant::ChainKept);
            #[cfg(not(any(test, feature = "test-support")))]
            let skip_chain = false;
            #[cfg(any(test, feature = "test-support"))]
            let skip_strips = self.is_mutant(SaveMutant::StructuralStripsDropped);
            #[cfg(not(any(test, feature = "test-support")))]
            let skip_strips = false;
            out.structural_chain |= c.removes_calc_chain && !skip_chain;
            out.structural_full_calc |= c.needs_full_calc;
            out.sst_cells_removed += c.sst_cells_removed;
            if skip_strips {
                return;
            }
            for &(sheet, row, col) in &c.strips {
                if let Some((s, at)) = self.cell_index(&CellKey { sheet, row, col }) {
                    out.structural.push((s, at, seq));
                }
            }
        };
        // sheet ops keep their records beside the log, by seq (J2c)
        for (&seq, c) in &self.calcs {
            add(
                seq,
                &super::op::IdCalc {
                    strips: c.strips.iter().map(|k| (k.sheet, k.row, k.col)).collect(),
                    removes_calc_chain: c.removes_calc_chain,
                    needs_full_calc: c.needs_full_calc,
                    sst_cells_removed: c.sst_cells_removed,
                },
            );
        }
        for l in &self.log {
            match &l.op {
                Op::Structural { calc, .. } => add(l.seq, calc),
                Op::Splice { steps, .. } => {
                    for st in steps {
                        if let SpliceStep::Structural { calc, .. } = st {
                            add(l.seq, calc);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// R4's cross-check (§7.1): over a log that writes no cell, the `t="s"`
    /// cells of the shadow are the Base's minus what the structural records
    /// say they deleted. (C4a counts directly; this only tests the record.)
    #[cfg(any(test, feature = "test-support"))]
    fn check_sst_removed(&mut self, inputs: &CalcInputs) -> Result<()> {
        use super::op::{Op, SpliceStep};
        let writes = self.log.iter().any(|l| match &l.op {
            // a column rename may write its header cell (ADR-0031 §5)
            Op::Cell { .. } | Op::WriteCells { .. } | Op::Barrier { .. } | Op::Table(_) => true,
            // a copy adds the source's `t="s"` cells (ADR-0031 §6)
            Op::Sheet { call: super::op::SheetLogged::Copy { .. }, .. } => true,
            Op::Splice { steps, .. } => steps.iter().any(|s| matches!(s, SpliceStep::Write { .. })),
            Op::Row { .. } | Op::Cols { .. } | Op::Structural { .. } | Op::Sheet { .. } | Op::Names(_) | Op::MoveRange { .. } => false,
        });
        if writes {
            return Ok(());
        }
        let base = self.base_sst.map_or(0, |b| b.refs);
        let now = self.shadow.count_shared_cells()?;
        assert_eq!(
            now,
            base - i64::try_from(inputs.sst_cells_removed).unwrap_or(i64::MAX),
            "`sst_cells_removed` does not match the cells the structural ops deleted"
        );
        Ok(())
    }

    /// ADR-0039 A-write: C5's cells: the changed set plus the far corner of
    /// the `result_range()` of each anchor this session's array write changed
    /// (not a Base array anchor with a style-only change), as the sequential
    /// call extends `dimension` to `range.last`.
    pub(super) fn dimension_cells(&self, all_tracked: bool) -> BTreeMap<usize, Vec<CellIndex>> {
        use super::op::{CellCall, Op};
        let mut by = self.changed_by_sheet(all_tracked);
        for l in &self.log {
            let Op::Cell { sheet, row, col, call: CellCall::ArrayFormula { .. } } = &l.op else { continue };
            let key = CellKey { sheet: *sheet, row: *row, col: *col };
            // (an epoch's close moves a changed cell to `carried`)
            if !self.tracked.get(&key).is_some_and(|t| t.differs) && !self.carried.contains_key(&key) {
                continue;
            }
            #[cfg(any(test, feature = "test-support"))]
            if self.is_mutant(SaveMutant::DimensionIgnoresArrayRange) {
                continue;
            }
            if let Some((s, at)) = self.cell_index(&key)
                && let Some(last) = self.shadow.census.at(s, at).and_then(|f| self.shadow.census.get(f)).and_then(|c| c.result_range())
            {
                by.entry(s).or_default().push(last.last);
            }
        }
        // a sheet copy carries the source's pending array extension (ADR-0031 §6.2, #944): the
        // anchors it inherited from an array this session wrote, which no log entry names (a Base
        // array a move or an epoch close marked is not one, M1 of PR #967)
        #[cfg(any(test, feature = "test-support"))]
        let ignores = self.is_mutant(SaveMutant::DimensionIgnoresArrayRange);
        #[cfg(not(any(test, feature = "test-support")))]
        let ignores = false;
        if !ignores {
            for key in &self.copy_arrays {
                if !self.tracked.get(key).is_some_and(|t| t.differs) && !self.carried.contains_key(key) {
                    continue;
                }
                if let Some((s, at)) = self.cell_index(key)
                    && let Some(last) = self.shadow.census.at(s, at).and_then(|f| self.shadow.census.get(f)).and_then(|c| c.result_range())
                {
                    by.entry(s).or_default().push(last.last);
                }
            }
        }
        by
    }

    /// The changed cells (§4.4: `differs`) per sheet index.
    pub fn changed_by_sheet(&self, all_tracked: bool) -> BTreeMap<usize, Vec<CellIndex>> {
        let mut by: BTreeMap<usize, Vec<CellIndex>> = BTreeMap::new();
        for (k, t) in &self.tracked {
            if (t.differs || all_tracked)
                && let Some((sheet, at)) = self.cell_index(k)
            {
                by.entry(sheet).or_default().push(at);
            }
        }
        // a carried mark keeps the cell in the changed set, and its row in
        // `dimension` (§4.4, §7.2 step 4)
        for k in self.carried.keys() {
            // a tracked cell that differs is listed above; a restored one
            // (R2 in a later epoch) is in the set by its mark alone
            if !self.tracked.get(k).is_some_and(|t| t.differs || all_tracked)
                && let Some((sheet, at)) = self.cell_index(k)
            {
                by.entry(sheet).or_default().push(at);
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        if self.is_mutant(SaveMutant::SkipGrowsDimension) {
            for &(sheet, at) in &self.skipped {
                by.entry(sheet).or_default().push(at);
            }
        }
        by
    }

    fn is_mutant_ignoring_structural(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        return self.is_mutant(SaveMutant::NothingWrittenIgnoresStructural);
        #[cfg(not(any(test, feature = "test-support")))]
        false
    }

    /// C7's cells: the changed set. Under the `C7SkipsCarried` mutant a cell
    /// that is in it only by a carried mark (restored to a later epoch's
    /// snapshot) is left out (round 7, m3).
    fn c7_cells(&self) -> BTreeMap<usize, Vec<CellIndex>> {
        #[cfg_attr(not(test), allow(unused_mut))]
        let mut by = self.changed_by_sheet(false);
        #[cfg(any(test, feature = "test-support"))]
        if self.is_mutant(SaveMutant::C7SkipsCarried) {
            for k in self.carried.keys() {
                if !self.tracked.get(k).is_some_and(|t| t.differs)
                    && let Some((sheet, at)) = self.cell_index(k)
                    && let Some(v) = by.get_mut(&sheet)
                {
                    v.retain(|c| *c != at);
                }
            }
        }
        by
    }

    /// C7's Base open tags that the shadow's text no longer has, sorted per
    /// sheet. Carried with `base_s: None` has no Base cell (`None`): a copy's
    /// inherited cells are clean nodes parsed from the copy's own text, which
    /// C7 must not read as their Base (ADR-0031 §6.2, #660). A table rename
    /// re-parses the sheets' text, so a cell edited before it has the tag
    /// taken then (`rename_tags`, #665); one the session made has none (PR
    /// #664 round 1 m1). The no-Base rule wins over a tag.
    fn c7_bases(&self) -> BTreeMap<usize, crate::canonical::BaseTags> {
        let mut by: BTreeMap<usize, BTreeMap<CellIndex, Option<Box<str>>>> = BTreeMap::new();
        for (k, tag) in &self.rename_tags {
            if let Some((sheet, at)) = self.cell_index(k) {
                by.entry(sheet).or_default().insert(at, tag.clone());
            }
        }
        for (k, c) in &self.carried {
            if c.base_s.is_none()
                && let Some((sheet, at)) = self.cell_index(k)
            {
                by.entry(sheet).or_default().insert(at, None);
            }
        }
        by.into_iter().map(|(s, m)| (s, m.into_iter().collect())).collect()
    }

    /// The row/col counterpart of [`Self::c7_bases`] for
    /// `canonicalize_rows_cols`: the rename tags by current index (#669).
    fn axis_bases(&self) -> BTreeMap<usize, crate::canonical::AxisTags> {
        let mut by: BTreeMap<usize, crate::canonical::AxisTags> = BTreeMap::new();
        for ((sid, id), tag) in &self.rename_row_tags {
            if let (Some(sheet), Some(i)) = (self.sheet_index_of(*sid), self.rows.get(sid).and_then(|v| v.index_of(*id))) {
                by.entry(sheet).or_default().rows.push((i, tag.clone()));
            }
        }
        for ((sid, id), tag) in &self.rename_col_tags {
            if let (Some(sheet), Some(i)) = (self.sheet_index_of(*sid), self.cols.get(sid).and_then(|v| v.index_of(*id))) {
                by.entry(sheet).or_default().cols.push((i, tag.clone()));
            }
        }
        for t in by.values_mut() {
            t.rows.sort_unstable_by_key(|(i, _)| *i);
            t.cols.sort_unstable_by_key(|(i, _)| *i);
        }
        by
    }

    /// The Base open tags of every changed row and col of the shadow, read
    /// before a table rename re-parses the sheets (#669), by sheet.
    pub(super) fn edited_axis_tags(&mut self) -> Result<Vec<(super::ids::SheetId, crate::canonical::AxisTags)>> {
        let mut out = Vec::new();
        for sheet in 0..self.sheets.len() {
            out.push((self.sheets[sheet], self.shadow.edited_axis_tags(sheet)?));
        }
        Ok(out)
    }

    /// The Base open tag of every edited cell of the shadow, read before a
    /// table rename re-parses the sheets (#665), for `rename_tags`.
    pub(super) fn edited_cell_tags(&mut self) -> Result<Vec<(CellKey, Option<Box<str>>)>> {
        let mut out = Vec::new();
        for sheet in 0..self.sheets.len() {
            for (at, tag) in self.shadow.edited_cell_tags(sheet)? {
                out.push((self.cell_key(sheet, at), tag));
            }
        }
        Ok(out)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn is_mutant(&self, m: SaveMutant) -> bool {
        self.mutant() == Some(m)
    }

    #[cfg(any(test, feature = "test-support"))]
    fn save_fault_point(&mut self, step: SaveStep) -> Result<()> {
        #[cfg(feature = "fault-injection")]
        if let Some((at, panic)) = self.save_fault
            && at == step
        {
            self.save_fault = None;
            assert!(!panic, "injected panic after {step:?}");
            return Err(crate::error::Error::Malformed(format!(
                "injected save failure after {step:?}"
            )));
        }
        let _ = step;
        Ok(())
    }

    /// Commit (§7.2). `Ok` is the output, which is the new Base; `Err`
    /// leaves the Base and the log as they were (the shadow is rebuilt by
    /// replay). A panic leaves the stale mark, and the next call rebuilds.
    pub fn save(&mut self) -> std::result::Result<Vec<u8>, JournalError> {
        if self.broken {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        self.settle()?;
        self.generation += 1;
        // 1. empty log since the commit mark: the Base bytes (GetPut)
        if self.log.is_empty() {
            // the shadow is the Base's: after a fast truncate it is not, so
            // it is replayed (an empty log is a fresh open of the Base)
            #[cfg(any(test, feature = "test-support"))]
            let keep = self.is_mutant(SaveMutant::EmptyLogKeepsRestoredShadow);
            #[cfg(not(any(test, feature = "test-support")))]
            let keep = false;
            if self.shadow_restored && !keep {
                self.rebuild()?;
            }
            return Ok(self.base.0.to_vec());
        }
        let mark = Mark {
            log_len: self.log.len(),
            next_seq: self.next_seq,
        };
        // 2. mark the shadow stale before anything changes it
        #[cfg(any(test, feature = "test-support"))]
        let late_mark = self.is_mutant(SaveMutant::StaleAfterStep2);
        #[cfg(not(any(test, feature = "test-support")))]
        let late_mark = false;
        if !late_mark {
            self.stale = Some(mark);
        }
        // the text memo needs nothing here: a failed save leaves the Base's entries, which
        // describe the Base still (ADR-0032 §3)
        let r = self.save_inner(mark);
        let result = match r {
            Ok(bytes) => {
                self.stale = None;
                // the shadow is the output's (rebased)
                self.shadow_restored = false;
                Ok(bytes)
            }
            Err(source) => {
                let seq = self.log.last().map_or(0, |o| o.seq);
                Err(self.recover(mark, seq, source))
            }
        };
        // R3 populated the cache before R4 could renumber the styles.
        self.style_comparison.reset();
        result
    }

    fn save_inner(&mut self, mark: Mark) -> Result<Vec<u8>> {
        // R3 (step 2)
        let inputs = self.calc_inputs()?;
        // before the strips below lower the shadow's `t="s"` cells: the record counts deletes only
        #[cfg(any(test, feature = "test-support"))]
        self.check_sst_removed(&inputs)?;
        #[cfg(any(test, feature = "test-support"))]
        let skip_r3 = self.is_mutant(SaveMutant::NoR3);
        #[cfg(not(any(test, feature = "test-support")))]
        let skip_r3 = false;
        // No seed, no style seed and no formula-set change: nothing was
        // written, so nothing is stripped and no flag is set. (`finish_calc`
        // would still strip every `Everything` formula, volatile ones among
        // them, which no write justifies: a row-property op alone stripped
        // 195 caches of a POI workbook; J1b, oracle 1.) A structural op's
        // record (strips, calcChain, `fullCalcOnLoad`) is a reason to run it.
        let nothing_written = inputs.seeds.is_empty()
            && inputs.style_seeds.is_empty()
            && !inputs.formula_set_changed
            && (!inputs.has_structural() || self.is_mutant_ignoring_structural());
        if !skip_r3 && !nothing_written {
            self.shadow
                .finish_calc_with(&inputs.as_edit(), inputs.formula_set_changed)?;
        }
        #[cfg(any(test, feature = "test-support"))]
        self.save_fault_point(SaveStep::FinishCalc)?;
        #[cfg(any(test, feature = "test-support"))]
        if self.is_mutant(SaveMutant::StaleAfterStep2) {
            self.stale = Some(mark);
        }
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = mark;
        // R4 (step 3): `sst` first, then the style tables
        #[cfg(any(test, feature = "test-support"))]
        let skip_r4 = self.is_mutant(SaveMutant::NoR4);
        #[cfg(not(any(test, feature = "test-support")))]
        let skip_r4 = false;
        let t0 = crate::workbook::tick();
        if !skip_r4 {
            if let Some(counts) = self.base_sst {
                let t = crate::workbook::tick();
                self.shadow.compact_sst_with(&counts, true)?;
                crate::workbook::prof("R4: sst", t);
            }
            let t = crate::workbook::tick();
            self.shadow.compact_styles_deferred(&self.base_counts)?;
            crate::workbook::prof("R4: styles", t);
        }
        crate::workbook::prof("R4", t0);
        // the style refresh runs on the rebased shadow (`DeferredRefresh`)
        let refresh = !skip_r4 && self.shadow.registries.styles.is_some();
        let defer = refresh;
        #[cfg(any(test, feature = "test-support"))]
        let defer = defer && SERIALIZE_ONCE.get();
        #[cfg(any(test, feature = "test-support"))]
        let mut early = (defer && self.is_mutant(SaveMutant::OutputMemoBeforeC7)).then(|| DeferredRefresh::take(&self.shadow));
        // the new Base's `sst` counts, from what R4 just left (not re-read from
        // every sheet of the output, decision 1)
        let sst_after: Option<Option<BaseSstCounts>> = match self.base_sst {
            Some(before) => self.shadow.sst_counts_after_compaction(&before).ok().map(Some),
            None => Some(None),
        };
        #[cfg(any(test, feature = "test-support"))]
        let sst_after = if self.is_mutant(SaveMutant::SstCountsFail) || self.is_mutant(SaveMutant::NoSstFullUpgrade) { None } else { sst_after };
        #[cfg(any(test, feature = "test-support"))]
        self.save_fault_point(SaveStep::Compact)?;
        // C5 (step 4): `dimension` grows by the changed set only
        #[cfg(any(test, feature = "test-support"))]
        let all_tracked = self.is_mutant(SaveMutant::DimensionByTracked);
        #[cfg(not(any(test, feature = "test-support")))]
        let all_tracked = false;
        for (sheet, cells) in self.dimension_cells(all_tracked) {
            self.shadow.grow_dimension(sheet, cells)?;
        }
        #[cfg(any(test, feature = "test-support"))]
        self.save_fault_point(SaveStep::Dimension)?;
        // C7 (step 5)
        #[cfg(any(test, feature = "test-support"))]
        let skip_c7 = self.is_mutant(SaveMutant::NoC7);
        #[cfg(not(any(test, feature = "test-support")))]
        let skip_c7 = false;
        if !skip_c7 {
            let bases = self.c7_bases();
            for (sheet, cells) in self.c7_cells() {
                let b = bases.get(&sheet).map_or(&[][..], Vec::as_slice);
                self.shadow.canonicalize_cells(sheet, cells, b)?;
            }
        }
        // canonical attribute order of the rows and cols the session touched
        self.shadow.canonicalize_rows_cols(&self.axis_bases())?;
        // the style registry is refreshed last: C7 may take the final `s="0"`
        // away, and the kept registry must equal a scan of the output
        // with the text memo only the parts the session re-renders are read;
        // what it needs of the edits is taken here and it runs after the rebase,
        // on the output's text (nothing below changes the shadow before the serialization)
        let t0 = crate::workbook::tick();
        if refresh && !defer {
            self.shadow.refresh_styles_registry(true)?;
        }
        #[cfg(any(test, feature = "test-support"))]
        let deferred = early.take().unwrap_or_else(|| DeferredRefresh::take(&self.shadow));
        #[cfg(not(any(test, feature = "test-support")))]
        let deferred = DeferredRefresh::take(&self.shadow);
        crate::workbook::prof("refresh_styles_registry", t0);
        #[cfg(any(test, feature = "test-support"))]
        self.save_fault_point(SaveStep::Canonical)?;
        // step 6: serialize once
        #[cfg(any(test, feature = "test-support"))]
        if self.is_mutant(SaveMutant::PublishEarly) {
            self.log.clear();
        }
        // C6c: the serialization also prepares the rebase; the Base counts of the
        // output are R4's own (decision 1), read before anything else can change
        // the registries
        self.shadow.pkg.set_deflate_level(self.deflate_level)?;
        let t0 = crate::workbook::tick();
        let (new_base, plan) = self.shadow.to_bytes_rebasable_against(Some(&self.base.0))?;
        crate::workbook::prof("serialize", t0);
        #[cfg(any(test, feature = "test-support"))]
        self.save_fault_point(SaveStep::Serialize)?;
        // step 7: the shadow is rebased in place (C6), vouched or with the full
        // rebuild (ADR-0029 §1). A decline or an error while rebuilding fails the
        // save; `save` then replays the log from the old Base (the half-rebased
        // shadow is never kept).
        #[cfg(any(test, feature = "test-support"))]
        let stale = self.shadow.removed_sheet_ids.clone();
        #[cfg(not(any(test, feature = "test-support")))]
        let stale = ();
        let mut plan = match plan {
            Ok(plan) => plan,
            #[cfg(any(test, feature = "test-support"))]
            Err(_) if self.is_mutant(SaveMutant::DeclineKeepsShadow) => return self.publish(new_base, None, stale),
            Err(declined) => {
                #[cfg(any(test, feature = "test-support"))]
                {
                    super::rebase::note_reason(super::rebase::Reason::CoreDeclined);
                    SERIALIZED.set(Some(new_base.clone()));
                }
                return Err(self.declined_error(&declined, &new_base));
            }
        };
        // ADR-0029 R1 (round 2 m3, round 3 n3): new `sst` counts R4 cannot give make the
        // plan `full`, whose counts are read as `open` reads them; the serialization does
        // not depend on `full`, so marking the plan it returned is the upgrade "before" it
        #[cfg(any(test, feature = "test-support"))]
        let upgrade = !self.is_mutant(SaveMutant::NoSstFullUpgrade);
        #[cfg(not(any(test, feature = "test-support")))]
        let upgrade = true;
        if sst_after.is_none() && upgrade {
            plan.full = true;
        }
        #[cfg(any(test, feature = "test-support"))]
        let full = plan.full;
        let archive = plan.archive_id();
        let (counts, sst) = self.try_rebase(plan, sst_after, deferred, defer)?;
        #[cfg(any(test, feature = "test-support"))]
        {
            super::rebase::note_outcome();
            if full {
                super::rebase::note_full();
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        self.save_fault_point(SaveStep::Rebase)?;
        self.publish(new_base, Some((archive, counts, sst)), stale)
    }

    /// Step 8 (§10.1): the output becomes the Base, with the archive id the rebase gave it
    /// (ADR-0032 §3: the bytes and their id are one value, replaced together here and nowhere
    /// else). `rebased` is `None` only under the `DeclineKeepsShadow` mutant (the old shadow and
    /// counts are kept; the output gets a fresh id).
    fn publish(
        &mut self,
        new_base: Arc<[u8]>,
        rebased: Option<(ooxml_core::ArchiveId, BaseStyleCounts, Option<BaseSstCounts>)>,
        stale: StaleSheetIds,
    ) -> Result<Vec<u8>> {
        #[cfg(any(test, feature = "test-support"))]
        self.save_fault_point(SaveStep::Swap)?;
        // §10.1, the minimal part: nothing below can fail. The Base is the
        // output, the log is empty, the commit mark is the last seq, the
        // snapshots and their marks are dropped. The live echoes stay as records
        // and the key index is seeded from them (J3a).
        let records = self.compact_records();
        self.base = (new_base, rebased.as_ref().map_or_else(ooxml_core::ArchiveId::fresh, |r| r.0));
        // review m1: pruned here, not in `rekey`, so a save that fails after the rebase keeps the Base's entries
        self.shadow.text_memo.prune(self.shadow.pkg.archive_id());
        #[cfg(not(any(test, feature = "test-support")))]
        let () = stale;
        if let Some((_, counts, sst)) = rebased {
            #[cfg(any(test, feature = "test-support"))]
            {
                if self.is_mutant(SaveMutant::StaleRemovedSheetIds) {
                    self.shadow.removed_sheet_ids = stale;
                }
                let first_fid = self.shadow.census.alive().next().map(|(f, _)| f);
                if self.is_mutant(SaveMutant::StaleCensusPosition)
                    && let Some(fid) = first_fid
                {
                    self.shadow.census.by_pos.insert((0, crate::reference::CellIndex { row: 8, col: 4 }), fid);
                }
                if self.is_mutant(SaveMutant::StaleGraphEdge)
                    && let Some(fid) = first_fid
                {
                    let mut g = crate::graph::Graph::build(&self.shadow.env, &self.shadow.census);
                    g.add(fid, crate::formula::precedents::Prec::Cells(vec![crate::formula::precedents::Rect { sheet: 0, r1: 20, c1: 20, r2: 20, c2: 20 }]));
                    self.shadow.graph = Some(g);
                }
                if self.is_mutant(SaveMutant::StaleSstLookup) {
                    let mut reg = crate::registry::strings::SharedStrings::activate(&mut self.shadow).expect("activates");
                    if let Some(r) = reg.as_mut() {
                        r.poison_lookup();
                    }
                    self.shadow.registries.strings = reg;
                }
                if self.is_mutant(SaveMutant::DirtyNonSheetParts) {
                    let parts: Vec<String> = self
                        .shadow
                        .pkg
                        .part_names()
                        .filter(|n| n.ends_with("styles.xml") || n.ends_with("sharedStrings.xml"))
                        .map(str::to_owned)
                        .collect();
                    for p in parts {
                        self.shadow.pkg.xml_part_mut(&p).expect("parses").force_rerender();
                    }
                }
                if self.is_mutant(SaveMutant::ReversedSheetIds) {
                    self.sheets.reverse();
                }
            }
            self.base_counts = counts;
            self.base_sst = sst;
        }
        self.records = records;
        self.seed_keys(false);
        self.log.clear();
        self.raw_input.clear();
        self.tracked.clear();
        // a save clears every mark and starts epoch 0 (§10.1); ids keep their
        // names, so the vectors stay, and are the maps a replay starts from
        self.carried.clear();
        self.copy_arrays.clear();
        self.rename_tags.clear();
        self.rename_row_tags.clear();
        self.rename_col_tags.clear();
        self.calcs.clear();
        self.dead_fx_changed = false;
        self.epoch = super::ids::Epoch(0);
        // the tombstones are the ids killed this epoch: the vectors keep the
        // counter's names, so a dead id is never reissued (§5.5, §10.1)
        self.dead.clear();
        self.dead_sheets.clear();
        self.mark_maps = super::MapMark {
            sheets: self.sheets.clone(),
            rows: self.rows.clone(),
            cols: self.cols.clone(),
            dead: self.dead.clone(),
            dead_sheets: self.dead_sheets.clone(),
        };
        #[cfg(any(test, feature = "test-support"))]
        self.skipped.clear();
        self.commit_mark = self.next_seq - 1;
        self.calls.clear();
        Ok(self.base.0.to_vec())
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl CalcInputs {
    #[doc(hidden)]
    pub fn ts_cached(&self) -> &Vec<(usize, CellIndex)> {
        &self.cached
    }
    #[doc(hidden)]
    pub fn ts_cached_mut(&mut self) -> &mut Vec<(usize, CellIndex)> {
        &mut self.cached
    }

    #[doc(hidden)]
    pub fn ts_formula_set_changed(&self) -> bool {
        self.formula_set_changed
    }
    #[doc(hidden)]
    pub fn ts_formula_set_changed_mut(&mut self) -> &mut bool {
        &mut self.formula_set_changed
    }

    #[doc(hidden)]
    pub fn ts_seeds(&self) -> &Vec<(usize, CellIndex)> {
        &self.seeds
    }
    #[doc(hidden)]
    pub fn ts_seeds_mut(&mut self) -> &mut Vec<(usize, CellIndex)> {
        &mut self.seeds
    }

    #[doc(hidden)]
    pub fn ts_structural(&self) -> &Vec<(usize, CellIndex, u64)> {
        &self.structural
    }
    #[doc(hidden)]
    pub fn ts_structural_mut(&mut self) -> &mut Vec<(usize, CellIndex, u64)> {
        &mut self.structural
    }

    #[doc(hidden)]
    pub fn ts_style_seeds(&self) -> &Vec<(usize, CellIndex, u64)> {
        &self.style_seeds
    }
    #[doc(hidden)]
    pub fn ts_style_seeds_mut(&mut self) -> &mut Vec<(usize, CellIndex, u64)> {
        &mut self.style_seeds
    }

    #[doc(hidden)]
    pub fn ts_written(&self) -> &Vec<(usize, CellIndex, u64)> {
        &self.written
    }
    #[doc(hidden)]
    pub fn ts_written_mut(&mut self) -> &mut Vec<(usize, CellIndex, u64)> {
        &mut self.written
    }
}

// ADR-0040 D3.3: constructor for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl CalcInputs {
    #[doc(hidden)]
    #[expect(clippy::too_many_arguments)]
    pub fn ts_new(seeds: Vec<(usize, CellIndex)>, style_seeds: Vec<(usize, CellIndex, u64)>, written: Vec<(usize, CellIndex, u64)>, cached: Vec<(usize, CellIndex)>, formula_set_changed: bool, structural: Vec<(usize, CellIndex, u64)>, structural_full_calc: bool, structural_chain: bool, sst_cells_removed: u64) -> Self {
        Self { seeds, style_seeds, written, cached, formula_set_changed, structural, structural_full_calc, structural_chain, sst_cells_removed }
    }
}
