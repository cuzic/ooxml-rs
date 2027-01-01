//! The xlsx Edit Journal, delivery J0a (ADR-0024 §3, §4, §7.1 R1/R2):
//! keyed ops on cells (content and style) planned on a shadow workbook and
//! logged by id, with R1's no-op test after validation (§4.5) on C1's plan
//! report and the snapshot-and-write-back rule R2 on C2's snapshots. No
//! structural ops (J2). J1a adds the Commit under Q7 (A′) (`commit.rs`).
//!
//! Stand-ins, until their core APIs land (decisions A2, A16 of the task):
//! C8's typed cell-state reads are `state.rs`'s raw reads; C3's deferred
//! caches are the shadow's `Deferred` policy and the save's `finish_calc` (J1a).
//!
//! Nothing here is public API.

#![cfg_attr(not(test), expect(dead_code))]
#![cfg_attr(test, allow(dead_code))]

pub(crate) mod commit;
mod extent;
pub(crate) mod copy;
mod names;
mod tables;
mod tab_color;
pub(crate) mod ids;
pub(crate) mod op;
pub(crate) mod normalized;
pub(crate) mod public;
pub(crate) mod range_writes;
mod read_range;
pub(crate) mod rebase;
pub(crate) mod replay;
pub(crate) mod truncate;
pub(crate) mod state;
pub(crate) mod sheets;
pub(crate) mod splice;
pub(crate) mod structural;
mod move_range;
pub(crate) mod view;

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod project;

/// A hand mutant of the barrier ops, switched on a `Journal` (`barrier_mutant`).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarrierMutant {
    /// No cell is a target of a barrier op.
    NoTargets,
    /// The first hidden cell of a `merge_clearing` is not a target.
    DropFirstHidden,
    /// A hyperlink's text target is the range's last cell, not its anchor.
    LinkTargetLast,
    /// A barrier op pushes no key.
    NoKey,
    /// Replay writes ranges from their ids, not from the text as given.
    ReplayCanonical,
    /// `add_table` has no target (J1c2).
    TableNoTargets,
    /// Constructing the ordinary input prefix for add_table fails.
    TableProjectionFails,
    /// A salted-by-the-OS password protection is accepted (J1c2).
    AllowUnsalted,
}

#[cfg(any(test, feature = "test-support"))]
crate::mutant_env::named_mutant!(BarrierMutant, "mod.rs", [
    NoTargets,
    DropFirstHidden,
    LinkTargetLast,
    NoKey,
    ReplayCanonical,
    TableNoTargets,
    TableProjectionFails,
    AllowUnsalted,
]);

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use ids::{Axis, AxisVec, ColId, Epoch, HandleId, IdCounter, RowId, Run, SheetId};
use op::{
    Api, BarrierCall, CellCall, Field, IdRange, Key, LoggedOp, Op, OpInput, OpKind, Origin,
    RangeSpec, WriteValue, apply_seq, cell_write, col_prop, fields, parse_ranges, plan_call,
    row_prop, writes_content,
};
use replay::Mark;
use state::{CellState, PContent, StyleComparison, p_content, state_of};

use crate::dynamic::MetaAction;
use crate::edit::{CellOp, CellWritePlan, Extra};
use crate::error::{Error, Result};
use crate::reference::{CellIndex, MAX_COLS, MAX_ROWS};
use crate::registry::strings::BaseSstCounts;
use crate::registry::styles::BaseStyleCounts;
use crate::snapshot::{CellSnapshot, RestoreStyle};
use crate::tables::StagedTables;
use crate::workbook::Workbook;

#[derive(Debug)]
pub enum JournalError {
    /// The sequential call refused the op (nothing changed).
    Op(Error),
    /// A call the Journal does not take (J1c2, [`op::UNSUPPORTED`]): nothing
    /// was touched, nothing logged, no `seq` consumed.
    Unsupported {
        op: &'static str,
        reason: &'static str,
    },
    /// The shadow was poisoned or a restore failed: the call was undone by
    /// replay (the op is not logged and `seq` is not consumed). If the replay
    /// failed too, the Journal is broken.
    Internal { seq: u64, source: Error },
    /// An op named an id that is no longer on its axis (§5.5): a row or
    /// column a structural delete killed, or a sheet. Nothing changed.
    StaleHandle { id: HandleId },
    /// After a replay failed (§9.3): every call but `truncate(seq)` with
    /// `seq <= at` is refused. `at` is the commit mark in J3 (a failed flush,
    /// §11, will set the flush's start `seq`).
    Broken { at: u64 },
    /// `truncate(seq)` below the commit mark (§10.3): committed ops are in
    /// the Base. Nothing changed.
    TruncateBeforeCommit { seq: u64, committed: u64 },
    /// `truncate(seq)` at a `seq` inside a call of several ops (§10.3):
    /// `call_end` is where that call ends. Nothing changed.
    TruncateInsideCall { seq: u64, call_end: u64 },
    /// `truncate(seq)` past the last op (owner decision 2026-12-02): `last`
    /// is the last `seq` there is. Nothing changed.
    TruncatePastEnd { seq: u64, last: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellKey {
    pub(crate) sheet: SheetId,
    pub(crate) row: RowId,
    pub(crate) col: ColId,
}

/// A cell the Journal has opened a snapshot for (§4.4): the first touch of
/// the session, kept until a commit (J1).
pub struct Tracked {
    /// The seq of the op that took the snapshot (`truncate_fast` re-applies
    /// the cell's ops from this one, §10.3).
    since: u64,
    snap: CellSnapshot,
    state: CellState,
    /// The cell differs from its snapshot state now (§4.4 "changed").
    differs: bool,
    /// The snapshot's content as P compares it, read when it was taken
    /// (a shared member's text expanded from the master of that time).
    base_p: PContent,
    /// R3's content seed: the seq of the last content write while the
    /// cell's content differs from the snapshot's as P compares it.
    content_seq: Option<u64>,
    /// R3's style seeds: the seqs of the style writes made while the
    /// workbook was style-sensitive at append time (§7.1 R3 (c)); empty
    /// when the cell is back in its snapshot state.
    style_seqs: Vec<u64>,
}

/// A carried mark (§4.4): the cell was changed when a structural op closed its
/// snapshot. Sticky until the cell's id dies or a save clears every mark; a
/// restore (R2) in a later epoch does not touch it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carry {
    /// The seq of the last content write while the content differed from the
    /// snapshot's as P compares it: the carried *content* mark (R3's seed).
    pub(crate) content_seq: Option<u64>,
    /// Whether the cell was a formula in the Base (for R3's calcChain test,
    /// inherited by the next snapshot of the cell).
    pub(crate) base_formula: bool,
    /// The seq of the last sensitive-at-append style write while the cell
    /// differed (R3's style seed, §7.1 (c)); it counts only while the cell's
    /// style is not the Base's (net rule, J1g).
    pub(crate) style_seq: Option<u64>,
    /// The cell's `s` at the Base, or `None` for a missing Base cell.
    pub(crate) base_s: Option<u32>,
}

/// The id maps as of the commit mark: what a replay starts from (§3.2).
#[derive(Clone, Debug)]
pub struct MapMark {
    sheets: Vec<SheetId>,
    rows: HashMap<SheetId, AxisVec<RowId>>,
    cols: HashMap<SheetId, AxisVec<ColId>>,
    dead: Vec<(SheetId, Axis, Run)>,
    dead_sheets: Vec<SheetId>,
}

pub struct Journal {
    /// The Base's bytes and the `ArchiveId` every shadow of it is opened under (ADR-0032 §3):
    /// one value, so the id never names other bytes; replaced only by `publish`.
    base: (Arc<[u8]>, ooxml_core::ArchiveId),
    shadow: Workbook,
    /// The style table sizes of the Base, read once at open (T5b): `Base(i)`
    /// components of a logged `xf` are checked against them.
    base_counts: BaseStyleCounts,
    /// The Base's `sst` counts for R4 (`None`: no shared-string part).
    base_sst: Option<BaseSstCounts>,
    /// The last seq the Base includes: 0 at open, `next_seq - 1` after a save.
    commit_mark: u64,
    /// The calls that logged more than one op, first seq to last (ADR-0024 §10.3):
    /// `truncate` may cut only at a call's end. A call of one op has no entry.
    calls: std::collections::BTreeMap<u64, u64>,
    /// Where the open multi-op call began (between `begin_call` and `end_call`/`cancel_call`):
    /// a panic in it is undone back to here, not just the op that panicked.
    open_call: Option<Mark>,
    /// Shadow sheet index to id.
    sheets: Vec<SheetId>,
    rows: HashMap<SheetId, AxisVec<RowId>>,
    cols: HashMap<SheetId, AxisVec<ColId>>,
    ids: IdCounter,
    /// The ids killed by structural deletes (and pushed off the end by
    /// inserts) since the first open: the tombstone set of §5.5. Cleared by
    /// nothing in J2 (compaction is J3).
    dead: Vec<(SheetId, Axis, Run)>,
    /// The ids of the sheets a sheet op deleted (§5.5, §5.6): never reissued,
    /// and a logged op that names one is a `StaleHandle`.
    dead_sheets: Vec<SheetId>,
    /// The `StructuralCalc` of each sheet op in the log, by `seq`, its strips
    /// named by id (`sheets.rs`); J2b applies them at the save.
    pub(crate) calcs: BTreeMap<u64, sheets::LoggedCalc>,
    /// The id maps at the commit mark; replay rebuilds from them.
    mark_maps: MapMark,
    /// The structural epoch (§4.4): one counter for the workbook, the number
    /// of structural ops since the commit mark.
    epoch: Epoch,
    /// Carried marks of cells whose snapshot a structural op closed.
    carried: BTreeMap<CellKey, Carry>,
    /// The anchors a sheet copy inherited from an array this session wrote, chained through copies
    /// (#944): C5 extends the copy's `dimension` to their corner.
    copy_arrays: std::collections::BTreeSet<CellKey>,
    /// The Base open tag of each cell that was edited when a table rename
    /// re-parsed the sheets (`None`: the session made the cell), the first
    /// rename's: C7 reads it in place of the re-parsed text (#665). Cleared
    /// with the carried marks.
    rename_tags: BTreeMap<CellKey, Option<Box<str>>>,
    /// The same for the rows and cols whose own tag was edited, by id: the
    /// row/col attribute order reads them (#669).
    rename_row_tags: BTreeMap<(SheetId, RowId), Option<Box<str>>>,
    rename_col_tags: BTreeMap<(SheetId, ColId), Option<Box<str>>>,
    /// A cell whose id died had a formula-ness different from the Base's
    /// (R3's calcChain test; the cell itself is gone).
    dead_fx_changed: bool,
    /// A splice is running: its structural steps leave the rewritten-formula
    /// check to the splice (net text after the whole call, §6.1).
    in_splice: bool,
    log: Vec<LoggedOp>,
    /// The seq of the next op; the first is 1.
    next_seq: u64,
    keys: HashMap<Key, Vec<u64>>,
    /// `(key, ended op's seq)` to the seq that ended that echo (§4.3, §6.3);
    /// derived like `keys`, view.rs.
    echo_ends: HashMap<(Key, u64), u64>,
    /// The echo records of the commit mark (§10.1): each live echo at the
    /// last save, by key, with a `seq` at or below the mark. The key index
    /// starts from them (`seed_keys`), so a later write or an end finds the
    /// record's `seq` there. Changed only by a save.
    records: HashMap<Key, view::EchoRecord>,
    /// The caller's input of each live op since the commit mark, for echo
    /// reads (§6.1), view.rs.
    raw_input: BTreeMap<u64, OpInput>,
    tracked: BTreeMap<CellKey, Tracked>,
    broken: bool,
    /// `calc_inputs()` for the current log (normalized reads, J1f).
    calc_cache: Option<normalized::CalcCache>,
    style_comparison: StyleComparison,
    /// The DEFLATE level of the parts a save writes fresh (ADR-0030 D4); the
    /// save sets it on the shadow's package, so a replayed shadow keeps it.
    pub(super) deflate_level: u8,
    /// Bumped on every append, recovery, replay and save (and, in J3, every
    /// truncate): the calc-inputs cache is valid for one generation.
    generation: u64,
    /// Set while a call runs; a call that panicked leaves it (§3.3).
    stale: Option<Mark>,
    /// `truncate_fast` is applying kept ops again: their keys are in the
    /// index already (view.rs `push_key`). Cleared by every replay.
    quiet_keys: bool,
    /// The GUIDs of the copy op being replayed (ADR-0031 §6.3), set by the replay for that
    /// op and taken by `accept_sheet`; `None` live.
    replay_guids: Option<Vec<String>>,
    #[cfg(any(test, feature = "test-support"))]
    stats: RestoreStats,
    /// Test hooks (`replay.rs`).
    #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
    replay_fault: Option<(crate::workbook::ApplyStep, bool)>,
    #[cfg(any(test, feature = "test-support"))]
    /// `Some(panic)`: the next restore fails (or panics).
    fail_restore_once: Option<bool>,
    #[cfg(any(test, feature = "test-support"))]
    drop_fresh_once: bool,
    /// Hand mutants of the barrier ops (`tests/barrier.rs`).
    #[cfg(any(test, feature = "test-support"))]
    barrier_mutant: Option<BarrierMutant>,
    /// Test hooks (`commit.rs`).
    #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
    save_fault: Option<(commit::SaveStep, bool)>,
    #[cfg(any(test, feature = "test-support"))]
    mutant: Option<commit::SaveMutant>,
    /// Cells R1 skipped (read only by the `SkipGrowsDimension` mutant).
    #[cfg(any(test, feature = "test-support"))]
    skipped: Vec<(usize, CellIndex)>,
    /// View mutants (view.rs tests).
    #[cfg(any(test, feature = "test-support"))]
    mutant_echo_per_cell: bool,
    #[cfg(any(test, feature = "test-support"))]
    mutant_expose_session_xf: bool,
    #[cfg(any(test, feature = "test-support"))]
    mutant_dimension_by_tracked: bool,
    /// How many times `refresh_inputs` rebuilt the calc inputs (#745).
    #[cfg(any(test, feature = "test-support"))]
    calc_inputs_built: u64,
    /// A View read that skips `enter_read` (no broken check, no settle).
    #[cfg(any(test, feature = "test-support"))]
    mutant_view_no_settle: bool,
    /// A barrier op that ends no echo of the cells it changed.
    #[cfg(any(test, feature = "test-support"))]
    mutant_barrier_keeps_echo: bool,
    #[cfg(any(test, feature = "test-support"))]
    norm_mutant: Option<normalized::NormMutant>,
    /// Hand mutants of the structural ops (`tests/structural.rs`).
    #[cfg(any(test, feature = "test-support"))]
    structural_mutant: Option<structural::StructuralMutant>,
    /// Hand mutants of the sheet ops (`tests/sheets.rs`).
    #[cfg(any(test, feature = "test-support"))]
    sheet_mutant: Option<sheets::SheetMutant>,
    /// Hand mutants of splice and echo ends (`tests/splice.rs`).
    #[cfg(any(test, feature = "test-support"))]
    splice_mutant: Option<splice::SpliceMutant>,
    /// Test hook: arm this fault on the shadow right after a splice's first
    /// structural step succeeded (so it fires in the second step).
    #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
    splice_fault_after_first: Option<(crate::workbook::ApplyStep, bool)>,
    /// A fast truncate put the shadow back by cell restores, which is not a
    /// fresh open (a restore rewrites `sst/@count`, the string cache keeps the
    /// cut ops' items). Cleared by a replay and by a save that re-renders; an
    /// empty-log save (the Base bytes) replays first when it is set (PR #535
    /// round 1 M2).
    shadow_restored: bool,
    /// Hand mutants of `truncate` (`tests/truncate.rs`).
    #[cfg(any(test, feature = "test-support"))]
    trunc_mutant: Option<truncate::TruncMutant>,
    /// `truncate` always replays (the reference side of oracle 14).
    #[cfg(any(test, feature = "test-support"))]
    fast_off: bool,
    #[cfg(any(test, feature = "test-support"))]
    fast_stats: truncate::FastStats,
    /// Test hook: fail (or panic in) a step of `truncate_fast`.
    #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
    fast_fault: Option<(truncate::FastStep, bool)>,
}

/// R2's restores by kind of the snapshot's content (test coverage only).
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Default, Clone)]
pub struct RestoreStats {
    pub(crate) full: HashMap<&'static str, u32>,
    pub(crate) content: u32,
}

/// A cell the op touches: where, and whether the op names it (a hand-off's
/// new master is a target without being named).
struct Target {
    at: CellIndex,
    named: bool,
}

/// What an apply installs besides the cell plan: staged header renames,
/// or the metadata work of a dynamic write.
enum Staged {
    Headers(StagedTables),
    Dynamic(MetaAction),
}

impl Staged {
    /// Whether the staged work is empty: only then may R1 skip (a staged
    /// header rename is a real change even when the cell report is
    /// all-same, e.g. an identity write to a diverged header cell). A
    /// dynamic write always stages metadata work.
    fn is_empty(&self) -> bool {
        match self {
            Staged::Headers(staged) => staged.is_empty(),
            Staged::Dynamic(_) => false,
        }
    }
}

/// The mutants in force: the one a test set on this journal, else `OOXML_MUTANT`'s (`mutant_env`).
#[cfg(any(test, feature = "test-support"))]
impl Journal {
    fn barrier_mutant(&self) -> Option<BarrierMutant> {
        self.barrier_mutant.or_else(crate::mutant_env::default)
    }
    fn mutant(&self) -> Option<commit::SaveMutant> {
        self.mutant.or_else(crate::mutant_env::default)
    }
    fn norm_mutant(&self) -> Option<normalized::NormMutant> {
        self.norm_mutant.or_else(crate::mutant_env::default)
    }
    fn structural_mutant(&self) -> Option<structural::StructuralMutant> {
        self.structural_mutant.or_else(crate::mutant_env::default)
    }
    pub fn sheet_mutant(&self) -> Option<sheets::SheetMutant> {
        self.sheet_mutant.or_else(crate::mutant_env::default)
    }
    fn splice_mutant(&self) -> Option<splice::SpliceMutant> {
        self.splice_mutant.or_else(crate::mutant_env::default)
    }
    fn trunc_mutant(&self) -> Option<truncate::TruncMutant> {
        self.trunc_mutant.or_else(crate::mutant_env::default)
    }
}

impl Journal {
    pub fn open(base: impl Into<Arc<[u8]>>) -> Result<Journal> {
        let base: (Arc<[u8]>, ooxml_core::ArchiveId) = (base.into(), ooxml_core::ArchiveId::fresh());
        let t0 = crate::workbook::tick();
        let mut shadow = Journal::open_shadow(&base.0, base.1)?;
        crate::workbook::prof("open: open_shadow", t0);
        let t0 = crate::workbook::tick();
        // the activation fills the shadow's text memo with the Base's texts: the first save's
        // style refresh and `sst` activation take it
        let (base_counts, base_sst) = shadow.base_counts()?;
        crate::workbook::prof("open: base_counts", t0);
        let t0 = crate::workbook::tick();
        let sheets = sheet_ids(&mut shadow)?;
        crate::workbook::prof("open: sheet_ids", t0);
        // identity vectors for every sheet, so a refused op creates nothing
        let rows: HashMap<SheetId, AxisVec<RowId>> = sheets
            .iter()
            .map(|s| (*s, AxisVec::base(MAX_ROWS)))
            .collect();
        let cols: HashMap<SheetId, AxisVec<ColId>> = sheets
            .iter()
            .map(|s| (*s, AxisVec::base(MAX_COLS)))
            .collect();
        let mark_maps = MapMark {
            sheets: sheets.clone(),
            rows: rows.clone(),
            cols: cols.clone(),
            dead: Vec::new(),
            dead_sheets: Vec::new(),
        };
        Ok(Journal {
            base,
            shadow,
            base_counts,
            base_sst,
            commit_mark: 0,
            calls: std::collections::BTreeMap::new(),
            open_call: None,
            sheets,
            rows,
            cols,
            ids: IdCounter::new(),
            dead: Vec::new(),
            dead_sheets: Vec::new(),
            calcs: BTreeMap::new(),
            mark_maps,
            epoch: Epoch(0),
            carried: BTreeMap::new(),
            copy_arrays: std::collections::BTreeSet::new(),
            rename_tags: BTreeMap::new(),
            rename_row_tags: BTreeMap::new(),
            rename_col_tags: BTreeMap::new(),
            dead_fx_changed: false,
            in_splice: false,
            log: Vec::new(),
            next_seq: 1,
            keys: HashMap::new(),
            echo_ends: HashMap::new(),
            records: HashMap::new(),
            raw_input: BTreeMap::new(),
            tracked: BTreeMap::new(),
            broken: false,
            calc_cache: None,
            style_comparison: StyleComparison::default(),
            deflate_level: 6,
            generation: 0,
            stale: None,
            quiet_keys: false,
            replay_guids: None,
            #[cfg(any(test, feature = "test-support"))]
            stats: RestoreStats::default(),
            #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
            replay_fault: None,
            #[cfg(any(test, feature = "test-support"))]
            fail_restore_once: None,
            #[cfg(any(test, feature = "test-support"))]
            drop_fresh_once: false,
            #[cfg(any(test, feature = "test-support"))]
            barrier_mutant: None,
            #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
            save_fault: None,
            #[cfg(any(test, feature = "test-support"))]
            mutant: None,
            #[cfg(any(test, feature = "test-support"))]
            skipped: Vec::new(),
            #[cfg(any(test, feature = "test-support"))]
            mutant_echo_per_cell: false,
            #[cfg(any(test, feature = "test-support"))]
            mutant_expose_session_xf: false,
            #[cfg(any(test, feature = "test-support"))]
            mutant_dimension_by_tracked: false,
            #[cfg(any(test, feature = "test-support"))]
            calc_inputs_built: 0,
            #[cfg(any(test, feature = "test-support"))]
            mutant_view_no_settle: false,
            #[cfg(any(test, feature = "test-support"))]
            mutant_barrier_keeps_echo: false,
            #[cfg(any(test, feature = "test-support"))]
            norm_mutant: None,
            #[cfg(any(test, feature = "test-support"))]
            structural_mutant: None,
            #[cfg(any(test, feature = "test-support"))]
            sheet_mutant: None,
            #[cfg(any(test, feature = "test-support"))]
            splice_mutant: None,
            #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
            splice_fault_after_first: None,
            shadow_restored: false,
            #[cfg(any(test, feature = "test-support"))]
            trunc_mutant: None,
            #[cfg(any(test, feature = "test-support"))]
            fast_off: false,
            #[cfg(any(test, feature = "test-support"))]
            fast_stats: truncate::FastStats::default(),
            #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
            fast_fault: None,
        })
    }

    pub fn shadow(&self) -> &Workbook {
        &self.shadow
    }

    pub fn base(&self) -> &Arc<[u8]> {
        &self.base.0
    }

    pub fn log(&self) -> &[LoggedOp] {
        &self.log
    }

    /// The seqs that wrote `key`, newest last.
    pub fn key_seqs(&self, key: &Key) -> &[u64] {
        self.keys.get(key).map_or(&[], Vec::as_slice)
    }

    /// The shadow sheet index of an id.
    pub fn sheet_index_of(&self, id: SheetId) -> Option<usize> {
        self.sheets.iter().position(|s| *s == id)
    }

    pub fn sheet_id(&self, sheet: usize) -> SheetId {
        self.sheets[sheet]
    }

    /// The cell's key, through the id vectors.
    pub fn cell_key(&self, sheet: usize, at: CellIndex) -> CellKey {
        let sid = self.sheets[sheet];
        let row = self.rows[&sid].id_at(at.row);
        let col = self.cols[&sid].id_at(at.col);
        CellKey {
            sheet: sid,
            row,
            col,
        }
    }

    /// Appends one op: validates it on the shadow by applying it, then logs
    /// it and runs R2 on every cell it touched. `Err(Op)` leaves everything as
    /// it was (P2's `set_style_index(i)` for a session `xf` that `xf_content`
    /// refuses, a dangling Base reference or extended content, is `Err(Op(..))`
    /// though the sequential API may accept it: part B is outside oracle 1 (i),
    /// F8); `Err(Internal)` has undone the call by
    /// replay (§3.2, §9.3), so the Journal is as it was unless it is `broken`.
    ///
    /// A sheet call the sequential API takes as a no-op (`move_sheet(i, i)`, a
    /// rename to the same name) is validated and leaves no trace: it is not
    /// logged and `Ok` carries the **previous** op's seq (0 if none).
    pub fn append(
        &mut self,
        api: Api,
        input: OpInput,
    ) -> std::result::Result<u64, JournalError> {
        if self.broken {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        self.settle()?;
        self.generation += 1;
        let mark = Mark {
            log_len: self.log.len(),
            next_seq: self.next_seq,
        };
        self.stale = Some(mark);
        let r = self.append_inner(api, &input);
        // a panic skips this line: the next call finds the mark
        self.stale = None;
        match r {
            Err(JournalError::Internal { seq, source }) => Err(self.recover(mark, seq, source)),
            r => r,
        }
    }

    /// Undoes a call that panicked, or left the shadow poisoned, by replay.
    /// `Err` if the replay failed (the Journal is then broken).
    pub fn settle(&mut self) -> std::result::Result<(), JournalError> {
        if self.stale.is_some() || self.shadow.check_poisoned().is_err() {
            // an open multi-op call is undone whole, from where it began
            let open = self.open_call.take();
            let mark = open.or(self.stale.take()).unwrap_or(Mark {
                log_len: self.log.len(),
                next_seq: self.next_seq,
            });
            self.stale = None;
            let source = self
                .shadow
                .check_poisoned()
                .err()
                .unwrap_or_else(|| Error::Malformed("a call was interrupted".into()));
            // the interrupted call's seq: it was not logged, `mark` has it
            let e = self.recover(mark, mark.next_seq, source);
            if self.broken {
                return Err(e);
            }
        }
        Ok(())
    }

    fn append_inner(
        &mut self,
        api: Api,
        input: &OpInput,
    ) -> std::result::Result<u64, JournalError> {
        let raw = input.clone();
        // P2 (F12): a session `xf` is logged and applied by content, live and
        // in replay alike; an index past the table stays an index, refused by
        // the sequential call as usual
        if let OpKind::Cell { call: CellCall::StyleXf(_, c), .. } = &input.kind {
            // never given by a caller: only the conversion below makes it
            debug_assert!(*c == self.base_counts, "a caller-made StyleXf");
        }
        let by_content;
        let input = match &input.kind {
            OpKind::Cell {
                at,
                call: CellCall::StyleIndex(i),
            } if *i >= self.base_counts.cell_xfs
                && self.shadow.worksheet_by_index(input.sheet).is_ok() =>
            {
                let now = self.shadow.cell_format_count().map_err(JournalError::Op)?;
                if *i < now {
                    let x = self
                        .shadow
                        .xf_content(*i, &self.base_counts)
                        .map_err(JournalError::Op)?;
                    by_content = OpInput {
                        sheet: input.sheet,
                        kind: OpKind::Cell {
                            at: *at,
                            call: CellCall::StyleXf(Box::new(x), self.base_counts),
                        },
                    };
                    &by_content
                } else {
                    input
                }
            }
            _ => input,
        };
        // a no-op sheet call: validated by the sequential call, no trace
        if self.is_sheet_noop(input) {
            return match op::apply_seq(&mut self.shadow, input) {
                Ok(()) => {
                    self.shadow.take_structural_calc();
                    Ok(self.next_seq - 1)
                }
                Err(e) if self.shadow.check_poisoned().is_err() => {
                    Err(JournalError::Internal { seq: self.next_seq, source: e })
                }
                Err(e) => Err(JournalError::Op(e)),
            };
        }
        // a tab colour already as asked: the call's checks ran, no trace (ADR-0031 §4)
        if self.tab_color_noop(input)? {
            return Ok(self.next_seq - 1);
        }
        let seq = self.next_seq;
        // the epoch whose coordinates the payload is written in: a structural
        // op's own step is in the epoch before it
        let born = self.epoch;
        let acc = if let OpKind::Names(_) | OpKind::Table(_) | OpKind::MoveRange { .. } = &input.kind {
            // a name, table or move call the sequential API takes as a no-op leaves no trace
            // (ADR-0031 §2.5)
            let acc = match &input.kind {
                OpKind::Names(_) => self.accept_names(input, seq)?,
                OpKind::MoveRange { .. } => self.accept_move(input, seq)?,
                _ => self.accept_table(input, seq)?,
            };
            match acc {
                Some(acc) => acc,
                None => return Ok(self.next_seq - 1),
            }
        } else {
            self.accept(input, seq, None)?
        };
        self.next_seq += 1;
        self.raw_input.insert(seq, raw);
        self.log.push(LoggedOp {
            seq,
            origin: Origin::Session { seq, api },
            born,
            applied: acc.applied,
            fast: acc.fast,
            op: acc.op,
        });
        self.r2(input, &acc.targets, acc.snapshot_failed, seq, acc.style_sensitive)?;
        Ok(seq)
    }

    /// Everything up to and including the keys, shared by `append` and
    /// replay: the plan, R1's test, skip or apply, the key index. Nothing
    /// is logged here. `Err(Op)` changed nothing.
    ///
    /// `fresh` is the `New` ids a replayed structural op drew when it first
    /// ran (§3.2); `None` live, when the op draws from the counter.
    fn accept(
        &mut self,
        input: &OpInput,
        seq: u64,
        fresh: Option<&[Run]>,
    ) -> std::result::Result<Accepted, JournalError> {
        // R3 (c): whether a style write is a seed is decided by the workbook
        // as the call finds it, not at the save (the sequential plan asks
        // `style_sensitive()` before it applies, too)
        let sensitive = if matches!(&input.kind, OpKind::Cell { .. } | OpKind::WriteCells { .. })
            && op::writes_style(&input.kind)
            && self.shadow.worksheet_by_index(input.sheet).is_ok()
        {
            self.shadow.style_sensitive().map_err(JournalError::Op)?
        } else {
            false
        };
        // The parked string registry (see `forget_activation`) is a scan of the document at
        // the generation it was parked at: a call that changes the package leaves it behind
        // (ADR-0032 §5, M10).
        let r = self.accept_inner(input, seq, fresh);
        let mut acc = r?;
        acc.style_sensitive = sensitive;
        acc.fast.style_sensitive = sensitive;
        // a barrier op's or a splice's targets are cells a cut op may touch
        // again: `truncate_fast` must see that it would have to apply them
        if acc.fast.cells.is_empty() {
            acc.fast.cells = acc.targets.iter().map(|t| self.cell_key(input.sheet, t.at)).collect();
        }
        Ok(acc)
    }

    fn accept_inner(
        &mut self,
        input: &OpInput,
        seq: u64,
        fresh: Option<&[Run]>,
    ) -> std::result::Result<Accepted, JournalError> {
        #[cfg(any(test, feature = "test-support"))]
        let allow_unsalted = self.barrier_mutant() == Some(BarrierMutant::AllowUnsalted);
        #[cfg(not(any(test, feature = "test-support")))]
        let allow_unsalted = false;
        if let OpKind::Barrier { call, .. } = &input.kind
            && let Some(op) = call.unsupported()
            && !(allow_unsalted && op.ends_with("_salted_by_os"))
        {
            return Err(JournalError::Unsupported {
                op,
                reason: op::unsupported_reason(op),
            });
        }
        let workbook_scoped = matches!(&input.kind, OpKind::Sheet(_) | OpKind::Names(op::NameCall::Set { .. }) | OpKind::Table(_))
            || matches!(&input.kind, OpKind::Barrier { call, .. } if call.workbook_scoped());
        if !workbook_scoped
            && let Err(e) = self.shadow.worksheet_by_index(input.sheet).map(drop)
        {
            return Err(JournalError::Op(e));
        }
        match &input.kind {
            OpKind::Barrier { range, call } => self.accept_barrier(input, range.as_deref(), call, seq),
            OpKind::Structural { .. } => self.accept_structural(input, seq, fresh),
            OpKind::Splice { .. } => self.accept_splice(input, seq, fresh),
            OpKind::Sheet(_) => self.accept_sheet(input, seq, fresh),
            // a logged name op changed the shadow when it ran: on the same prefix it does again
            OpKind::Names(_) => self.accept_names(input, seq)?.ok_or_else(|| JournalError::Internal {
                seq,
                source: Error::Malformed("a logged name op staged nothing on replay".into()),
            }),
            OpKind::MoveRange { .. } => self.accept_move(input, seq)?.ok_or_else(|| JournalError::Internal {
                seq,
                source: Error::Malformed("a logged move was a no-op on replay".into()),
            }),
            OpKind::Table(_) => self.accept_table(input, seq)?.ok_or_else(|| JournalError::Internal {
                seq,
                source: Error::Malformed("a logged table rename recorded nothing on replay".into()),
            }),
            // row/column properties target no cell (§4.4) and R1 never
            // skips them: no plan, the sequential call directly, as before C1
            OpKind::Row { .. } | OpKind::Cols { .. } => {
                if let Err(e) = apply_seq(&mut self.shadow, input) {
                    if self.shadow.check_poisoned().is_err() {
                        return Err(JournalError::Internal { seq, source: e });
                    }
                    return Err(JournalError::Op(e));
                }
                let op = self.op_of(input).map_err(|source| JournalError::Internal { seq, source })?;
                for key in self.keys_of(&op) {
                    self.push_key(key, seq);
                }
                Ok(Accepted {
                    fast: Fast::default(),
                    op,
                    targets: Vec::new(),
                    snapshot_failed: false,
                    applied: true,
                    style_sensitive: false,
                })
            }
            OpKind::Cell {
                at,
                call: CellCall::DynamicFormula(text),
            } => self.accept_dynamic(input, *at, text, seq),
            // ADR-0039 A-write: planned by the shared array fn (it needs the sheet)
            OpKind::Cell {
                at,
                call: CellCall::ArrayFormula { text, rows, cols },
            } => {
                let was_active = self.shadow.registries.strings.is_some();
                if let Err(e) = CellIndex::new(at.row, at.col) {
                    return Err(JournalError::Op(e));
                }
                let range = op::array_range(*at, *rows, *cols);
                let (op, extra) = match self.shadow.plan_array_formula(input.sheet, *at, text, range, None) {
                    Ok(p) => p,
                    Err(e) => return Err(self.plan_err(was_active, e)),
                };
                self.accept_headers(input, vec![(input.sheet, *at, op, extra)], &[], was_active, seq)
            }
            OpKind::Cell { at, call } => {
                let was_active = self.shadow.registries.strings.is_some();
                let (op, extra) = match plan_call(&mut self.shadow, *at, call) {
                    Ok(p) => p,
                    Err(e) => return Err(self.plan_err(was_active, e)),
                };
                self.accept_headers(input, vec![(input.sheet, *at, op, extra)], &[], was_active, seq)
            }
            OpKind::WriteCells { cells, groups } => {
                // `check_editable` before prep, as `write_cells` does
                if let Err(e) = self.shadow.check_editable() {
                    return Err(JournalError::Op(e));
                }
                let was_active = self.shadow.registries.strings.is_some();
                let mut prepared = Vec::with_capacity(cells.len());
                for (at, v) in cells {
                    match self.shadow.plan_write_value(*at, cell_write(v)) {
                        Ok((op, extra)) => prepared.push((input.sheet, *at, op, extra)),
                        Err(e) => return Err(self.plan_err(was_active, e)),
                    }
                }
                // `groups`: the shared groups the batch covers whole are
                // cleared as a whole, judged on this (post-drop) batch, as
                // `apply_seq` does (ADR-0023 U4b-2)
                let clearing = if *groups {
                    let targets: std::collections::HashSet<CellIndex> = cells.iter().map(|(at, _)| *at).collect();
                    match self.shadow.worksheet_by_index(input.sheet) {
                        Ok(ws) => ws.covered_shared_groups(&targets),
                        Err(e) => return Err(self.plan_err(was_active, e)),
                    }
                } else {
                    Vec::new()
                };
                self.accept_headers(input, prepared, &clearing, was_active, seq)
            }
        }
    }

    /// Forgets a fresh string activation (a skipped or refused op leaves none).
    #[cfg(any(test, feature = "test-support"))]
    fn forget_fresh_activation(&mut self, was_active: bool) {
        self.forget_activation(was_active);
    }

    /// A prep or plan refusal: forget a fresh string activation, as the
    /// sequential setters do, and return the refusal. Nothing else changed.
    fn plan_err(&mut self, was_active: bool, e: Error) -> JournalError {
        self.forget_activation(was_active);
        JournalError::Op(e)
    }

    /// Forgets a fresh string activation (a skipped or refused op leaves
    /// none: an active registry also keeps `sst/@count` exact, so the output
    /// would depend on history). The registry is parked, not dropped, so the
    /// next activation does not scan every sheet again: nothing has changed
    /// the document since, which `append` checks.
    fn forget_activation(&mut self, was_active: bool) {
        if !was_active && self.shadow.check_poisoned().is_ok() && self.shadow.registries.strings.is_some() {
            let generation = self.shadow.pkg.generation();
            self.shadow.parked_strings = self.shadow.registries.strings.take().map(|reg| (generation, reg));
        }
    }

    /// Plans prepared writes with header staging, then R1 decides.
    fn accept_headers(
        &mut self,
        input: &OpInput,
        prepared: Vec<(usize, CellIndex, CellOp, Extra)>,
        clearing: &[crate::edit::ClearingFormulaGroup],
        was_active: bool,
        seq: u64,
    ) -> std::result::Result<Accepted, JournalError> {
        let (staged, plan) = match self.shadow.plan_with_headers_clearing(prepared, clearing) {
            Ok(p) => p,
            Err(e) => {
                #[cfg(any(test, feature = "test-support"))]
                if self.is_mutant(commit::SaveMutant::R1BeforeValidation)
                    && matches!(e, Error::MergedCell { .. } | Error::ArrayResultCell { .. })
                {
                    // the mutant judges R1 before validation: the write is
                    // "the same value", so it is skipped, not refused (F13)
                    self.forget_fresh_activation(was_active);
                    let op = self.op_of(input).map_err(|source| JournalError::Internal { seq, source })?;
                    for key in self.keys_of(&op) {
                        self.push_key(key, seq);
                    }
                    return Ok(Accepted {
                        fast: Fast::default(),
                        op,
                        targets: Vec::new(),
                        snapshot_failed: false,
                        applied: false,
                        style_sensitive: false,
                    });
                }
                return Err(self.plan_err(was_active, e));
            }
        };
        self.accept_decided(input, Staged::Headers(staged), plan, was_active, seq)
    }

    /// Plans a dynamic write (metadata work plus cells), then R1 decides
    /// (a dynamic write never reports same, so it always applies).
    fn accept_dynamic(
        &mut self,
        input: &OpInput,
        at: CellIndex,
        text: &str,
        seq: u64,
    ) -> std::result::Result<Accepted, JournalError> {
        // `cell_mut`'s range check first, as sequentially
        if let Err(e) = CellIndex::new(at.row, at.col) {
            return Err(JournalError::Op(e));
        }
        let was_active = self.shadow.registries.strings.is_some();
        let (action, plan) = match self.shadow.plan_dynamic_formula(input.sheet, at, text) {
            Ok(p) => p,
            Err(e) => return Err(JournalError::Op(e)),
        };
        self.accept_decided(input, Staged::Dynamic(action), plan, was_active, seq)
    }

    /// R1's test over a plan's report, then skip or apply. Between the R1
    /// test and the apply nothing mutates — only snapshot reads — so the
    /// plan's positions stay valid. Apply failures keep today's meaning
    /// (bug → poison → `Internal`); apply never re-plans and never
    /// re-validates.
    fn accept_decided(
        &mut self,
        input: &OpInput,
        staged: Staged,
        plan: CellWritePlan,
        was_active: bool,
        seq: u64,
    ) -> std::result::Result<Accepted, JournalError> {
        let report = plan
            .report(&mut self.shadow)
            .map_err(|source| JournalError::Internal { seq, source })?;
        // the hand mutants of R1's conjuncts (J1g, oracle 9)
        #[cfg(any(test, feature = "test-support"))]
        let (m_missing, m_group, m_any, m_no_r1) = {
            use commit::SaveMutant as M;
            (
                self.is_mutant(M::R1MissingAsNoop),
                self.is_mutant(M::R1SkipGroup),
                self.is_mutant(M::R1AnyCell),
                self.is_mutant(M::NoR1),
            )
        };
        #[cfg(not(any(test, feature = "test-support")))]
        let (m_missing, m_group, m_any, m_no_r1) = (false, false, false, false);
        let skippable = |t: &crate::edit::TargetReport| {
            (t.exists || m_missing)
                && (!t.group_or_array || m_group)
                && t.state_same
                && t.node_same
                && t.validation_same
        };
        let skip = if m_any { report.iter().any(skippable) } else { report.iter().all(skippable) };
        if !m_no_r1 && !report.is_empty() && staged.is_empty() && skip {
            // R1 skip (a call is skipped only whole, §7.1): no snapshots,
            // no apply, no R2. Keys are pushed (echo needs them); a fresh
            // string activation is forgotten, so the skipped op is invisible
            // even white-box. This is `forget_activation_on_error`'s Err
            // branch inlined: the plan and the report only read, so the
            // shadow cannot have poisoned here and its guard is vacuous.
            self.forget_activation(was_active);
            #[cfg(any(test, feature = "test-support"))]
            self.skipped.extend(report.iter().map(|t| (t.sheet, t.at)));
            let op = self.op_of(input).map_err(|source| JournalError::Internal { seq, source })?;
            for key in self.keys_of(&op) {
                self.push_key(key, seq);
            }
            return Ok(Accepted {
                // a skipped call changed nothing: a cut one has nothing to undo
                fast: Fast { eligible: true, ..Fast::default() },
                op,
                targets: Vec::new(),
                snapshot_failed: false,
                applied: false,
                style_sensitive: false,
            });
        }
        #[cfg(any(test, feature = "test-support"))]
        let own_only = self.is_mutant(commit::SaveMutant::OwnCellSnapshots);
        #[cfg(not(any(test, feature = "test-support")))]
        let own_only = false;
        // (the `OwnCellSnapshots` mutant keeps only the cells the op names, not a hand-off's new master)
        let targets: Vec<Target> = report
            .iter()
            .filter(|t| !own_only || t.named)
            .map(|t| Target { at: t.at, named: t.named })
            .collect();
        // snapshots of the targets not yet tracked (kept local until the op is accepted)
        let mut fresh: Vec<(CellKey, Tracked)> = Vec::new();
        // the keys in `fresh` (a lookup per target, not a scan of `fresh`)
        let mut fresh_keys: HashSet<CellKey> = HashSet::new();
        let mut snapshot_error = None;
        for t in &targets {
            let key = self.cell_key(input.sheet, t.at);
            if self.tracked.contains_key(&key) || fresh_keys.contains(&key) {
                continue;
            }
            let snap = match self.shadow.snapshot_cell(input.sheet, t.at) {
                Ok(s) => s,
                Err(e) => {
                    snapshot_error = Some(e);
                    fresh.clear();
                    break;
                }
            };
            match state_of(&mut self.shadow, input.sheet, t.at, snap.node()) {
                Ok(state) => {
                    let base_p = p_content(&self.shadow, input.sheet, t.at, &state);
                    fresh_keys.insert(key);
                    fresh.push((
                        key,
                        Tracked {
                            since: seq,
                            snap,
                            state,
                            differs: false,
                            base_p,
                            content_seq: None,
                            style_seqs: Vec::new(),
                        },
                    ));
                }
                Err(e) => {
                    snapshot_error = Some(e);
                    fresh.clear();
                    break;
                }
            }
        }
        // `truncate_fast` (§10.3), judged now: one cell of a plain call, no
        // staged header rename or metadata work, no shared-group or array cell
        // (a hand-off would make a second target)
        let one_cell_call = match &input.kind {
            // ADR-0039 A-write: an array write never takes the fast cut (the range's result cells
            // are not targets), truncation replays it
            OpKind::Cell { call: CellCall::ArrayFormula { .. }, .. } => false,
            OpKind::Cell { .. } => true,
            OpKind::WriteCells { cells, groups: false } => cells.len() == 1,
            _ => false,
        };
        let eligible = one_cell_call
            && matches!(&staged, Staged::Headers(s) if s.is_empty())
            && targets.len() == 1
            && report.iter().all(|t| !t.group_or_array)
            && snapshot_error.is_none();
        let fast_cells: Vec<CellKey> = targets.iter().map(|t| self.cell_key(input.sheet, t.at)).collect();
        // A sheet the journal cannot index can still take an op that changes
        // nothing (a no-op `remove_formula` never reads the row index). The
        // part's serialization before the op tells, afterwards, whether it
        // did change anything; the dirty flags would not (a write that
        // restores a value, or a no-op that marks, leaves them set).
        let part_before = snapshot_error
            .as_ref()
            .map(|_| self.sheet_part_text(input.sheet));
        let has_style_plan = plan.has_style_plan();
        let observe_style_tables = has_style_plan || cfg!(test);
        let styles_before = observe_style_tables
            .then(|| self.shadow.cached_style_growth_mark())
            .flatten();
        let applied = match staged {
            Staged::Headers(staged) => self.shadow.apply_with_headers(staged, plan),
            Staged::Dynamic(action) => {
                let registry = match action.into_registry(&self.shadow.pkg, &self.shadow.workbook_part) {
                    Ok(registry) => registry,
                    Err(e) => {
                        drop(fresh);
                        return Err(JournalError::Op(e));
                    }
                };
                self.shadow.apply_writes_with(plan, registry)
            }
        };
        if let Err(e) = applied {
            drop(fresh);
            if self.shadow.check_poisoned().is_err() {
                return Err(JournalError::Internal { seq, source: e });
            }
            return Err(JournalError::Op(e));
        }
        let snapshot_failed = snapshot_error.is_some();
        if let (Some(source), Some(before)) = (snapshot_error, part_before) {
            // The op was accepted although the snapshot could not be taken.
            // If it changed the part, the edit located a cell the snapshot
            // could not: an inconsistency. If not, it was a no-op: log it as
            // usual and track nothing (R2 skips untracked cells).
            if !part_unchanged(&before, &self.sheet_part_text(input.sheet)) {
                return Err(JournalError::Internal { seq, source });
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        if std::mem::take(&mut self.drop_fresh_once) {
            fresh.clear();
        }
        // Only the style plan can change these tables. A style write
        // normally activated the registry during planning; if we cannot
        // compare its marks, fall back to replay on a cut.
        let styles_after = observe_style_tables
            .then(|| self.shadow.cached_style_growth_mark())
            .flatten();
        let grew_styles = has_style_plan && (styles_before.is_none() || styles_after != styles_before);
        #[cfg(any(test, feature = "test-support"))]
        if let (Some(before), Some(after)) = (styles_before, styles_after) {
            assert_eq!(grew_styles, before != after);
        }
        #[cfg(any(test, feature = "test-support"))]
        let grew_styles = (grew_styles && self.trunc_mutant() != Some(truncate::TruncMutant::FastNoGrowthMark))
            || (self.quiet_keys && self.trunc_mutant() == Some(truncate::TruncMutant::ForceKeptStyleGrowth));
        self.tracked.extend(fresh);
        let op = self.op_of(input).map_err(|source| JournalError::Internal { seq, source })?;
        for key in self.keys_of(&op) {
            self.push_key(key, seq);
        }
        Ok(Accepted {
            fast: Fast { eligible, style_sensitive: false, cells: fast_cells, grew_styles },
            op,
            targets,
            snapshot_failed,
            applied: true,
            style_sensitive: false,
        })
    }

    /// R2 on every cell the op touched.
    fn r2(
        &mut self,
        input: &OpInput,
        targets: &[Target],
        snapshot_failed: bool,
        seq: u64,
        style_sensitive: bool,
    ) -> std::result::Result<(), JournalError> {
        let style_written = style_sensitive && op::writes_style(&input.kind);
        let content_written = match &input.kind {
            OpKind::Cell { call, .. } => writes_content(call),
            _ => true,
        };
        for t in targets {
            let key = self.cell_key(input.sheet, t.at);
            if !self.tracked.contains_key(&key) {
                debug_assert!(
                    snapshot_failed,
                    "an untracked target without a snapshot error"
                );
                // a no-op on a sheet that cannot be indexed: nothing changed
                continue;
            }
            self.write_back(input.sheet, t.at, key, seq, (content_written, style_written, t.named))?;
        }
        Ok(())
    }

    /// The keys an accepted op writes (§4.2, §4.3), in the order of its
    /// targets: one per named cell and field, one per row property, one per
    /// column of a range and property. `append` and replay both use it.
    pub fn keys_of(&self, op: &Op) -> Vec<Key> {
        let mut out = Vec::new();
        match op {
            Op::Cell {
                sheet,
                row,
                col,
                call,
            } => {
                for &field in fields(call) {
                    out.push(Key::Cell {
                        sheet: *sheet,
                        row: *row,
                        col: *col,
                        field,
                    });
                }
            }
            Op::WriteCells { sheet, cells, .. } => {
                // each cell's last item (later items overwrite earlier ones)
                let mut last_of = HashMap::with_capacity(cells.len());
                for (row, col, w) in cells {
                    last_of.insert((*row, *col), w);
                }
                let mut seen: HashSet<(RowId, ColId)> = HashSet::with_capacity(last_of.len());
                for (row, col, _) in cells {
                    if !seen.insert((*row, *col)) {
                        continue;
                    }
                    // the fields of the cell's last item, as its `CellCall`
                    let last = last_of.get(&(*row, *col)).copied();
                    for &field in last.map_or(&[Field::Content][..], op::write_fields) {
                        out.push(Key::Cell {
                            sheet: *sheet,
                            row: *row,
                            col: *col,
                            field,
                        });
                    }
                }
            }
            // a barrier op's key is its seq, pushed by `accept_barrier`; a
            // structural op's, by `accept_structural`
            Op::Barrier { .. } | Op::Structural { .. } | Op::Splice { .. } | Op::Sheet { .. } | Op::Names(_) | Op::Table(_) | Op::MoveRange { .. } => {}
            Op::Row { sheet, id, call } => out.push(Key::Row {
                sheet: *sheet,
                id: *id,
                prop: row_prop(call),
            }),
            Op::Cols {
                sheet,
                first,
                last,
                call,
            } => {
                let cols = &self.cols[sheet];
                let ends = (cols.index_of(*first), cols.index_of(*last));
                debug_assert!(
                    ends.0.is_some() && ends.1.is_some(),
                    "a column range whose ends are not in the id list"
                );
                if let (Some(a), Some(b)) = ends {
                    for i in a..=b {
                        out.push(Key::Col {
                            sheet: *sheet,
                            id: cols.id_at(i),
                            prop: col_prop(call),
                        });
                    }
                }
            }
        }
        out
    }

    /// The ranges of `text` anchored by corner ids (§5.4); the text only
    /// when it does not parse as ranges.
    fn range_spec(&self, sheet: SheetId, text: &str) -> RangeSpec {
        let (rows, cols) = (&self.rows[&sheet], &self.cols[&sheet]);
        let ranges = parse_ranges(text).map(|v| {
            v.iter()
                .map(|r| IdRange {
                    first: (rows.id_at(r.first.row), cols.id_at(r.first.col)),
                    last: (rows.id_at(r.last.row), cols.id_at(r.last.col)),
                })
                .collect()
        });
        RangeSpec {
            text: text.to_owned(),
            ranges,
        }
    }

    /// A logged range back in today's coordinates (§3.2, §5.4): the text as
    /// given while its corners still read as parsed, else the ranges as they
    /// stand now.
    pub(super) fn range_text(
        &self,
        sheet: SheetId,
        spec: &RangeSpec,
    ) -> std::result::Result<String, JournalError> {
        let Some(ranges) = &spec.ranges else {
            return Ok(spec.text.clone());
        };
        let sheet_err = || JournalError::StaleHandle { id: HandleId::Sheet(sheet) };
        let (rows, cols) = (
            self.rows.get(&sheet).ok_or_else(sheet_err)?,
            self.cols.get(&sheet).ok_or_else(sheet_err)?,
        );
        let corner = |(r, c): (RowId, ColId)| -> std::result::Result<CellIndex, JournalError> {
            Ok(CellIndex {
                row: rows
                    .index_of(r)
                    .ok_or(JournalError::StaleHandle { id: HandleId::Row(r) })?,
                col: cols
                    .index_of(c)
                    .ok_or(JournalError::StaleHandle { id: HandleId::Col(c) })?,
            })
        };
        let mut now = Vec::with_capacity(ranges.len());
        for r in ranges {
            now.push(crate::CellRange {
                first: corner(r.first)?,
                last: corner(r.last)?,
            });
        }
        #[cfg(any(test, feature = "test-support"))]
        let keep_text = self.barrier_mutant() != Some(BarrierMutant::ReplayCanonical);
        #[cfg(not(any(test, feature = "test-support")))]
        let keep_text = true;
        if keep_text && parse_ranges(&spec.text).as_deref() == Some(now.as_slice()) {
            return Ok(spec.text.clone());
        }
        Ok(now.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "))
    }

    /// The cells a barrier call writes through the cell plan, read before it
    /// runs (§4.4 "targets"): a hyperlink's anchor when it has `text`, and the
    /// hidden cells `merge_clearing` clears. `Err` if they cannot be read.
    fn barrier_targets(
        &mut self,
        sheet: usize,
        range: Option<&str>,
        call: &BarrierCall,
    ) -> Result<Vec<CellIndex>> {
        let parsed = || range.and_then(|t| crate::CellRange::parse(t).ok());
        let listed: Result<Vec<CellIndex>> = match call {
            BarrierCall::SetHyperlink(_, opts) if opts.text.is_some() => {
                #[cfg(any(test, feature = "test-support"))]
                if self.barrier_mutant() == Some(BarrierMutant::LinkTargetLast) {
                    return Ok(parsed().map(|r| r.last).into_iter().collect());
                }
                Ok(parsed().map(|r| r.first).into_iter().collect())
            }
            BarrierCall::MergeClearing => match parsed() {
                Some(r) => Ok(self
                    .shadow
                    .filled_cells(sheet, &r)?
                    .into_iter()
                    .filter(|&c| c != r.first)
                    .collect()),
                None => Ok(Vec::new()),
            },
            // the cells `add_table` writes (§4.4 "targets"); a superset, see
            // `Table::write_candidates`
            BarrierCall::AddTable(t) => {
                #[cfg(any(test, feature = "test-support"))]
                if self.barrier_mutant() == Some(BarrierMutant::TableNoTargets) {
                    return Ok(Vec::new());
                }
                Ok(t.write_candidates())
            }
            _ => Ok(Vec::new()),
        };
        // A write to a shared group's master hands the group off to its next
        // member, a node the op never names (C1's report lists it as a target
        // for a keyed op). The barrier ops have no plan to report from, so
        // every member of a targeted master's group is a target too: a
        // superset, the unchanged ones restore to themselves. Unlike a keyed
        // hand-off (the new master is `named: false` and keeps its own seq),
        // every member is `named: true`; the seq of a member whose P differs
        // from the Base's is only read for cached cells, none in J1 (J2 must
        // revisit this before a call that supplies a cache lands) (J1g, found by
        // oracle 11's 20,000-case run: a hyperlink's text over a hand-off
        // master rewrote a node outside the changed set).
        let mut cells = listed?;
        #[cfg(any(test, feature = "test-support"))]
        if self.is_mutant(commit::SaveMutant::NoHandOffTargets) {
            return Ok(cells);
        }
        let masters: Vec<u32> = cells
            .iter()
            .filter_map(|&at| self.shadow.census.at(sheet, at).and_then(|f| self.shadow.census.get(f)))
            .filter_map(|c| match c.kind {
                crate::census::FKind::Shared { si, master: true } => Some(si),
                _ => None,
            })
            .collect();
        if !masters.is_empty() {
            let members: Vec<CellIndex> = self
                .shadow
                .census
                .alive()
                .filter(|(_, c)| {
                    c.sheet == sheet
                        && matches!(c.kind, crate::census::FKind::Shared { si, .. } if masters.contains(&si))
                })
                .map(|(_, c)| c.at)
                .collect();
            for at in members {
                if !cells.contains(&at) {
                    cells.push(at);
                }
            }
        }
        Ok(cells)
    }

    /// The ordinary workbook at the table call's input boundary. Use the
    /// raw inputs in their historical coordinates, including R1 skips.
    pub fn table_validation_prefix(
        base: &Arc<[u8]>,
        raw_input: &BTreeMap<u64, OpInput>,
        before: u64,
    ) -> Result<Workbook> {
        let mut refused_splices = std::collections::BTreeSet::new();
        'rebuild: loop {
            let mut workbook = Workbook::from_bytes(base.clone())?;
            for (&seq, raw) in raw_input.range(..before) {
                if refused_splices.contains(&seq) {
                    continue;
                }
                if let Err(error) = apply_seq(&mut workbook, raw) {
                    if workbook.check_poisoned().is_err() {
                        return Err(error);
                    }
                    // Ordinary single calls leave the workbook unchanged on
                    // refusal. A splice can refuse after a grid edit. Rebuild
                    // without it to preserve the atomic reference (§4.5).
                    if matches!(raw.kind, OpKind::Splice { .. }) {
                        refused_splices.insert(seq);
                        continue 'rebuild;
                    }
                }
            }
            return Ok(workbook);
        }
    }

    /// A barrier op: its targets take snapshots first (so R2 sees them), then
    /// its one sequential call runs; nothing is skipped (R1 never judges a
    /// barrier op) and nothing but the cells it writes is restored (§4.1). A
    /// refusal leaves the Journal as it was.
    pub fn accept_barrier(
        &mut self,
        input: &OpInput,
        range: Option<&str>,
        call: &BarrierCall,
        seq: u64,
    ) -> std::result::Result<Accepted, JournalError> {
        let cells = self.barrier_targets(input.sheet, range, call);
        let targets_read = cells.is_ok();
        #[allow(unused_mut)]
        let mut cells = cells.unwrap_or_default();
        #[cfg(any(test, feature = "test-support"))]
        match self.barrier_mutant() {
            // no target at all: nothing is snapshotted, tracked or restored
            Some(BarrierMutant::NoTargets) => cells.clear(),
            // a merge_clearing that forgets the first hidden cell
            Some(BarrierMutant::DropFirstHidden) if !cells.is_empty() => {
                cells.remove(0);
            }
            _ => {}
        }
        // A barrier op is not echoed: it has no Session raw input for a cell
        // key (its only key is `Key::Barrier(seq)`), so a cell it writes
        // reads normalized. It does end the `Content` echo of every target
        // whose state it changed (§6.1, "its key is written again"); an
        // `add_table` candidate it left as it was (a header already holding
        // its text) keeps its echo. Only targets with a live echo are read.
        // A state that cannot be read counts as changed.
        let echoed = self.echoed_states(input.sheet, &cells);
        let (fresh, snapshot_ok) = match self.target_snapshots(input.sheet, &cells, seq) {
            Some(fresh) => (fresh, targets_read),
            None => (Vec::new(), false),
        };
        let projection_failed = std::cell::Cell::new(false);
        let mut filter_staged = false;
        let applied = match call {
            BarrierCall::AddTable(table)
                if self.raw_input.first_key_value().is_some_and(|(&first, _)| first < seq) =>
            {
                // Replay the caller's prefix even when R1 skipped a write or
                // the history restored its Base value. Those writes still strip
                // caches in the sequential API.
                let mut prefix = None;
                let mut cache_mask = |at| {
                    let result = (|| {
                        if prefix.is_none() {
                            #[cfg(any(test, feature = "test-support"))]
                            if self.barrier_mutant.or_else(crate::mutant_env::default) == Some(BarrierMutant::TableProjectionFails) {
                                return Err(Error::Malformed("injected table projection failure".into()));
                            }
                            prefix = Some(Self::table_validation_prefix(
                                &self.base.0,
                                &self.raw_input,
                                seq,
                            )?);
                        }
                        prefix
                            .as_mut()
                            .expect("prefix built")
                            .worksheet_by_index(input.sheet)?
                            .table_cell_is_empty(at)
                    })();
                    projection_failed.set(result.is_err());
                    result
                };
                self.shadow
                    .worksheet_by_index(input.sheet)
                    .and_then(|mut sheet| {
                        sheet.add_table_with_cache_mask(table.clone(), Some(&mut cache_mask))
                    })
                    .map(drop)
            }
            BarrierCall::SetAutofilter => self
                .shadow
                .worksheet_by_index(input.sheet)
                .and_then(|mut ws| ws.set_autofilter_staged(range.expect("set_autofilter carries its range")))
                .map(|staged| filter_staged = staged),
            _ => apply_seq(&mut self.shadow, input),
        };
        if let Err(e) = applied {
            if projection_failed.get() || self.shadow.check_poisoned().is_err() {
                return Err(JournalError::Internal { seq, source: e });
            }
            return Err(JournalError::Op(e));
        }
        if !snapshot_ok {
            // the sequential call needed the index its targets were read
            // through, so it cannot have been accepted
            return Err(JournalError::Internal {
                seq,
                source: Error::Malformed("a barrier op was accepted, its targets unread".into()),
            });
        }
        // a name edit (`set_autofilter`) records its strips and flag like a sheet op (#602)
        if let Some(c) = self.shadow.take_structural_calc() {
            let c = self.calc_by_id(c);
            self.calcs.insert(seq, c);
        }
        // it redefines `_xlnm._FilterDatabase`, which a formula can read: epoch-closing like a
        // name op (ADR-0031 §3 "Interactions", Q5); it has no targets for R2 to restore. A call
        // that staged nothing changed no value: it keeps the epoch, as a name no-op (§2.5)
        #[cfg(any(test, feature = "test-support"))]
        let filter_epoch = self.sheet_mutant() != Some(sheets::SheetMutant::AutofilterNoEpoch);
        #[cfg(not(any(test, feature = "test-support")))]
        let filter_epoch = true;
        if filter_epoch && filter_staged {
            debug_assert!(cells.is_empty() && fresh.is_empty(), "set_autofilter targets no cell");
            self.close_epoch(self.sheets[input.sheet]);
            self.epoch = Epoch(self.epoch.0 + 1);
        }
        self.tracked.extend(fresh);
        #[cfg(any(test, feature = "test-support"))]
        let echoed = if self.mutant_barrier_keeps_echo { Vec::new() } else { echoed };
        self.end_changed_echoes(input.sheet, echoed, seq);
        let op = self.op_of(input).map_err(|source| JournalError::Internal { seq, source })?;
        #[cfg(any(test, feature = "test-support"))]
        let op = self.tab_color_mutant(input, op);
        #[cfg(any(test, feature = "test-support"))]
        let keyed = self.barrier_mutant() != Some(BarrierMutant::NoKey);
        #[cfg(not(any(test, feature = "test-support")))]
        let keyed = true;
        if keyed {
            self.keys.entry(Key::Barrier(seq)).or_default().push(seq);
        }
        Ok(Accepted {
            fast: Fast::default(),
            op,
            targets: cells
                .into_iter()
                .map(|at| Target { at, named: true })
                .collect(),
            snapshot_failed: false,
            applied: true,
            // R3 (c) concerns style writes of the keyed cell calls only; a
            // barrier's targets are content seeds (`r2`: content written,
            // named), never style seeds
            style_sensitive: false,
        })
    }

    /// The targets among `cells` whose `Content` key has a live echo, each with its state now
    /// (`None`: it cannot be read), for [`Self::end_changed_echoes`] after the call (§6.1).
    fn echoed_states(&mut self, sheet: usize, cells: &[CellIndex]) -> Vec<(Key, CellIndex, Option<CellState>)> {
        let mut echoed: Vec<(Key, CellIndex, Option<CellState>)> = Vec::new();
        let mut echoed_keys: HashSet<Key> = HashSet::new();
        for &at in cells {
            let key = self.field_key(sheet, at, Field::Content);
            if self.live_echo_seq(&key).is_none() || echoed_keys.contains(&key) {
                continue;
            }
            echoed_keys.insert(key);
            let before = self
                .shadow
                .snapshot_cell(sheet, at)
                .and_then(|snap| state_of(&mut self.shadow, sheet, at, snap.node()))
                .ok();
            echoed.push((key, at, before));
        }
        echoed
    }

    /// Ends the echo of every target of [`Self::echoed_states`] whose state the op changed (or
    /// that could not be read, before or after) at `seq`; an unchanged one keeps its echo.
    fn end_changed_echoes(&mut self, sheet: usize, echoed: Vec<(Key, CellIndex, Option<CellState>)>, seq: u64) {
        for (key, at, before) in echoed {
            let after = self
                .shadow
                .snapshot_cell(sheet, at)
                .and_then(|snap| state_of(&mut self.shadow, sheet, at, snap.node()))
                .ok();
            if before.is_none() || after != before {
                self.end_echo(&key, seq);
            }
        }
    }

    /// Snapshots of the targets among `cells` not tracked yet (C2), taken by op `seq`, to be
    /// tracked once the call succeeded. `None`: one could not be taken.
    fn target_snapshots(&mut self, sheet: usize, cells: &[CellIndex], seq: u64) -> Option<Vec<(CellKey, Tracked)>> {
        let mut fresh: Vec<(CellKey, Tracked)> = Vec::new();
        let mut fresh_keys: HashSet<CellKey> = HashSet::new();
        for &at in cells {
            let key = self.cell_key(sheet, at);
            if self.tracked.contains_key(&key) || fresh_keys.contains(&key) {
                continue;
            }
            let snap = self.shadow.snapshot_cell(sheet, at).ok()?;
            let state = state_of(&mut self.shadow, sheet, at, snap.node()).ok()?;
            let base_p = p_content(&self.shadow, sheet, at, &state);
            fresh_keys.insert(key);
            fresh.push((
                key,
                Tracked {
                    since: seq,
                    snap,
                    state,
                    differs: false,
                    base_p,
                    content_seq: None,
                    style_seqs: Vec::new(),
                },
            ));
        }
        Some(fresh)
    }

    /// The serialized sheet part (`None` if it cannot be read), to tell
    /// whether an op changed it.
    pub fn sheet_part_text(&mut self, sheet: usize) -> Option<String> {
        let part = self.shadow.sheets.get(sheet)?.part.clone()?;
        self.shadow.pkg.xml_part(&part).ok().map(|d| d.serialize())
    }

    /// R2 for one cell: back in its snapshot state gets the snapshot (and
    /// is no longer changed); only `s` differing gets a content restore.
    fn write_back(
        &mut self,
        sheet: usize,
        at: CellIndex,
        key: CellKey,
        seq: u64,
        (content_written, style_written, named): (bool, bool, bool),
    ) -> std::result::Result<(), JournalError> {
        let internal = |source| JournalError::Internal { seq, source };
        // a hand-off's new master is written without being named: the call
        // rewrites its `f` and never its style, so it is no style seed
        // (#464; R3 (c): only a style *write* seeds)
        let cur = self
            .shadow
            .snapshot_cell(sheet, at)
            .map_err(internal)
            .and_then(|s| state_of(&mut self.shadow, sheet, at, s.node()).map_err(internal));
        let cur = cur?;
        // R3's content seed (§7.1): content compared as P compares it
        let cur_p = content_written.then(|| p_content(&self.shadow, sheet, at, &cur));
        #[cfg(any(test, feature = "test-support"))]
        let no_r2 = self.is_mutant(commit::SaveMutant::NoR2);
        #[cfg(not(any(test, feature = "test-support")))]
        let no_r2 = false;
        let t = self.tracked.get_mut(&key).expect("a target is tracked");
        let r = if no_r2 {
            // the `NoR2` mutant: a write-back keeps the applied node and
            // the cell stays changed, with its seeds
            t.differs = true;
            if content_written {
                t.content_seq = Some(seq);
            }
            if style_written && named {
                t.style_seqs.push(seq);
            }
            Ok(())
        } else if cur == t.state {
            // a restore ends the current difference only: a carried mark
            // stays (§4.4, review round 8 M3)
            #[cfg(any(test, feature = "test-support"))]
            if self.structural_mutant.or_else(crate::mutant_env::default) == Some(structural::StructuralMutant::RestoreClearsCarried) {
                self.carried.remove(&key);
            }
            t.differs = false;
            t.content_seq = None;
            // under a carried mark the snapshot is a later epoch's, whose style
            // need not be the Base's: a sensitive style write stays a style seed
            // (R3's net rule compares the Base's `s` at the save; #582)
            if self.carried.contains_key(&key) {
                if style_written && named {
                    t.style_seqs.push(seq);
                }
            } else {
                t.style_seqs.clear();
            }
            if cur.present || t.state.present {
                #[cfg(any(test, feature = "test-support"))]
                {
                    *self
                        .stats
                        .full
                        .entry(content_kind(&t.state.content))
                        .or_default() += 1;
                }
                restore(
                    &mut self.shadow,
                    #[cfg(any(test, feature = "test-support"))]
                    &mut self.fail_restore_once,
                    sheet,
                    at,
                    &t.snap,
                    RestoreStyle::Snapshot,
                )
            } else {
                Ok(())
            }
        } else if cur.present && t.state.present && cur.content == t.state.content {
            t.differs = true;
            t.content_seq = None;
            if style_written && named {
                t.style_seqs.push(seq);
            }
            if content_written {
                #[cfg(any(test, feature = "test-support"))]
                {
                    self.stats.content += 1;
                }
                restore(
                    &mut self.shadow,
                    #[cfg(any(test, feature = "test-support"))]
                    &mut self.fail_restore_once,
                    sheet,
                    at,
                    &t.snap,
                    RestoreStyle::Current,
                )
            } else {
                // a style-only op leaves the content as the previous R2 (or
                // the first touch) left it, which is the snapshot's: nothing
                // to restore (review of PR 159, OQ1 (b))
                Ok(())
            }
        } else {
            t.differs = true;
            #[cfg(any(test, feature = "test-support"))]
            if self.mutant.or_else(crate::mutant_env::default) == Some(commit::SaveMutant::R3MissingIsContent)
                && !content_written
                && !t.state.present
                && cur.present
            {
                // a cell a style patch created counts as a content change
                t.content_seq = Some(seq);
            }
            if let Some(p) = &cur_p {
                // a hand-off's new master is written without being named:
                // it keeps the seq of its own last content write
                #[cfg(any(test, feature = "test-support"))]
                let seeded_by_mutant = {
                    use commit::SaveMutant as M;
                    *p == t.base_p
                        && ((self.mutant.or_else(crate::mutant_env::default) == Some(M::R3HandoffSeeded) && !named) || (self.mutant.or_else(crate::mutant_env::default) == Some(M::R3SeedRaw) && named))
                };
                #[cfg(not(any(test, feature = "test-support")))]
                let seeded_by_mutant = false;
                t.content_seq = if seeded_by_mutant {
                    Some(seq)
                } else if *p == t.base_p {
                    None
                } else if named || t.content_seq.is_none() {
                    Some(seq)
                } else {
                    t.content_seq
                };
            }
            if style_written && named {
                t.style_seqs.push(seq);
            }
            Ok(())
        };
        r.map_err(internal)
    }

    /// The logged form of an op the shadow accepted (ids from the vectors).
    /// Row and column indices are read only now, after the plan accepted
    /// the op (or, for row/column ops, after the sequential call returned
    /// `Ok`): a refused out-of-range op never reaches the id vectors, and
    /// an R1 skip reads them with no apply at all.
    fn op_of(&mut self, input: &OpInput) -> Result<Op> {
        // a workbook-scoped barrier call (`add_differential_format`) ignores
        // the sheet index, as the sequential call does: it may be out of range
        if let OpKind::Barrier { call, .. } = &input.kind
            && call.workbook_scoped()
        {
            return Ok(Op::Barrier {
                sheet: None,
                range: None,
                call: call.clone(),
            });
        }
        let sheet = self.sheets[input.sheet];
        Ok(match &input.kind {
            OpKind::Structural { .. } | OpKind::Splice { .. } | OpKind::Sheet(_) | OpKind::Names(_) | OpKind::Table(_) | OpKind::MoveRange { .. } => {
                unreachable!("a structural op or splice is logged by its own accept")
            }
            OpKind::Barrier { range, call } => Op::Barrier {
                sheet: Some(sheet),
                range: range.as_deref().map(|t| self.range_spec(sheet, t)),
                call: call.clone(),
            },
            OpKind::Cell { at, call } => {
                let k = self.cell_key(input.sheet, *at);
                Op::Cell {
                    sheet,
                    row: k.row,
                    col: k.col,
                    call: call.clone(),
                }
            }
            OpKind::WriteCells { cells, groups } => {
                let cells = cells
                    .iter()
                    .map(|(at, v): &(CellIndex, WriteValue)| {
                        let k = self.cell_key(input.sheet, *at);
                        (k.row, k.col, v.clone())
                    })
                    .collect();
                Op::WriteCells { sheet, cells, groups: *groups }
            }
            OpKind::Row { row, call } => {
                let rows = &self.rows[&sheet];
                if *row >= rows.len() {
                    return Err(Error::Malformed("an accepted row beyond the sheet".into()));
                }
                Op::Row {
                    sheet,
                    id: rows.id_at(*row),
                    call: call.clone(),
                }
            }
            OpKind::Cols { first, last, call } => {
                let cols = &self.cols[&sheet];
                if *first > *last || *last >= cols.len() {
                    return Err(Error::Malformed("an accepted column range out of order".into()));
                }
                Op::Cols {
                    sheet,
                    first: cols.id_at(*first),
                    last: cols.id_at(*last),
                    call: call.clone(),
                }
            }
        })
    }
}

/// `before` and `after` are the same, readable text. `None` on either side
/// (a part that cannot be read) counts as changed (PR 159 round 3, m1).
pub fn part_unchanged(before: &Option<String>, after: &Option<String>) -> bool {
    matches!((before, after), (Some(a), Some(b)) if a == b)
}

fn restore(
    wb: &mut Workbook,
    #[cfg(any(test, feature = "test-support"))] fail_once: &mut Option<bool>,
    sheet: usize,
    at: CellIndex,
    snap: &CellSnapshot,
    style: RestoreStyle,
) -> Result<()> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(panic) = fail_once.take() {
        assert!(!panic, "injected panic in a restore");
        return Err(Error::Malformed("injected restore failure".into()));
    }
    wb.restore_cell(sheet, at, snap, style)
}

/// What `truncate_fast` needs to know about a call (§10.3), judged when the
/// call was appended and kept with its logged op.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fast {
    /// A cut or re-applied call of this kind is undone by its cell restore:
    /// one cell of a plain keyed call (not a shared-group or array cell, no
    /// staged header rename, no metadata work, a snapshot taken), or a call R1
    /// skipped. Everything else (structural, sheet, splice, barrier, row and
    /// column properties, `write_cells` of several cells, a hand-off) makes
    /// `truncate` replay.
    pub(crate) eligible: bool,
    /// The workbook was style-sensitive at append (R3 (c)): re-applying the
    /// call must seed the cell as it did then, not as the workbook is now.
    pub(crate) style_sensitive: bool,
    /// The cells the call targeted (the keys of its restore).
    pub(crate) cells: Vec<CellKey>,
    /// The call appended to a style table (owner decision 2026-12-03): a cut of
    /// it replays, because a restore leaves the item, and a raw `StyleIndex`
    /// naming it would be taken. Judged at append from the registry's sizes
    /// before and after a style plan. Replay does not replace the stored mark.
    pub(crate) grew_styles: bool,
}

/// What `accept` hands on: the logged form, the targets, whether a
/// snapshot failed (R2 then skips the untracked cells), and R1's verdict.
pub struct Accepted {
    fast: Fast,
    op: Op,
    targets: Vec<Target>,
    snapshot_failed: bool,
    applied: bool,
    /// The workbook was style-sensitive when a call with a style half
    /// was appended (R3 (c)).
    style_sensitive: bool,
}

/// `sheet/@sheetId` of every sheet, in workbook order.
fn sheet_ids(wb: &mut Workbook) -> Result<Vec<SheetId>> {
    let part = wb.workbook_part.clone();
    let doc = wb.pkg.xml_part(&part)?;
    let sheets = doc
        .root()
        .elements()
        .find(|e| e.name().local() == "sheets")
        .ok_or_else(|| Error::Malformed(format!("{part} has no <sheets>")))?;
    let ids = sheets
        .elements()
        .filter(|e| e.name().local() == "sheet")
        .map(|e| {
            let id = e
                .attr(ooxml_core::QName::new("", "sheetId"))
                .and_then(|v| v.trim().parse().ok());
            id.map(SheetId::Base).ok_or_else(|| {
                Error::Malformed(format!("{part}: <sheet> without a numeric sheetId"))
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if ids.len() != wb.sheets.len() {
        return Err(Error::Malformed(format!(
            "{part}: sheet list disagrees with the workbook"
        )));
    }
    Ok(ids)
}

#[cfg(any(test, feature = "test-support"))]
fn content_kind(c: &state::Content) -> &'static str {
    use state::Content;
    match c {
        Content::Empty => "empty",
        Content::Value { .. } => "value",
        Content::Str { inline: false, .. } => "shared",
        Content::Str { inline: true, .. } => "inline",
        Content::Formula { .. } => "formula",
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Journal {
    pub fn stats(&self) -> &RestoreStats {
        &self.stats
    }

    pub fn changed_cells(&self) -> Vec<CellKey> {
        // the changed set (§4.4): a current difference or a carried mark
        let mut out: Vec<CellKey> = self
            .tracked
            .iter()
            .filter(|(_, t)| t.differs)
            .map(|(k, _)| *k)
            .collect();
        for k in self.carried.keys() {
            if !out.contains(k) {
                out.push(*k);
            }
        }
        out
    }

    pub fn open_snapshots(&self) -> usize {
        self.tracked.len()
    }

    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    pub fn records(&self) -> &HashMap<Key, view::EchoRecord> {
        &self.records
    }

    pub fn keys(&self) -> &HashMap<Key, Vec<u64>> {
        &self.keys
    }

    pub fn tracked_differs(&self) -> Vec<(CellKey, bool)> {
        self.tracked.iter().map(|(k, t)| (*k, t.differs)).collect()
    }

    pub fn snapshot_node(&self, k: &CellKey) -> Option<Option<&ooxml_core::RawNode>> {
        self.tracked.get(k).map(|t| t.snap.node())
    }

    pub fn shadow_mut(&mut self) -> &mut Workbook {
        &mut self.shadow
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Journal {
    /// The shadow and the calc cache at once (two `&mut` borrows of disjoint fields).
    #[doc(hidden)]
    pub fn ts_shadow_and_calc_cache_mut(&mut self) -> (&mut Workbook, &mut Option<normalized::CalcCache>) {
        (&mut self.shadow, &mut self.calc_cache)
    }

    #[doc(hidden)]
    pub fn ts_barrier_mutant(&self) -> Option<BarrierMutant> {
        self.barrier_mutant
    }
    #[doc(hidden)]
    pub fn ts_barrier_mutant_mut(&mut self) -> &mut Option<BarrierMutant> {
        &mut self.barrier_mutant
    }

    #[doc(hidden)]
    pub fn ts_base(&self) -> &(Arc<[u8]>, ooxml_core::ArchiveId) {
        &self.base
    }
    #[doc(hidden)]
    pub fn ts_base_mut(&mut self) -> &mut (Arc<[u8]>, ooxml_core::ArchiveId) {
        &mut self.base
    }

    #[doc(hidden)]
    pub fn ts_base_counts(&self) -> BaseStyleCounts {
        self.base_counts
    }
    #[doc(hidden)]
    pub fn ts_base_counts_mut(&mut self) -> &mut BaseStyleCounts {
        &mut self.base_counts
    }

    #[doc(hidden)]
    pub fn ts_base_sst(&self) -> Option<BaseSstCounts> {
        self.base_sst
    }
    #[doc(hidden)]
    pub fn ts_base_sst_mut(&mut self) -> &mut Option<BaseSstCounts> {
        &mut self.base_sst
    }

    #[doc(hidden)]
    pub fn ts_broken(&self) -> bool {
        self.broken
    }
    #[doc(hidden)]
    pub fn ts_broken_mut(&mut self) -> &mut bool {
        &mut self.broken
    }

    #[doc(hidden)]
    pub fn ts_calc_cache(&self) -> &Option<normalized::CalcCache> {
        &self.calc_cache
    }
    #[doc(hidden)]
    pub fn ts_calc_cache_mut(&mut self) -> &mut Option<normalized::CalcCache> {
        &mut self.calc_cache
    }

    #[doc(hidden)]
    pub fn ts_calc_inputs_built(&self) -> u64 {
        self.calc_inputs_built
    }
    #[doc(hidden)]
    pub fn ts_calc_inputs_built_mut(&mut self) -> &mut u64 {
        &mut self.calc_inputs_built
    }

    #[doc(hidden)]
    pub fn ts_calcs(&self) -> &BTreeMap<u64, sheets::LoggedCalc> {
        &self.calcs
    }
    #[doc(hidden)]
    pub fn ts_calcs_mut(&mut self) -> &mut BTreeMap<u64, sheets::LoggedCalc> {
        &mut self.calcs
    }

    #[doc(hidden)]
    pub fn ts_carried(&self) -> &BTreeMap<CellKey, Carry> {
        &self.carried
    }
    #[doc(hidden)]
    pub fn ts_carried_mut(&mut self) -> &mut BTreeMap<CellKey, Carry> {
        &mut self.carried
    }

    #[doc(hidden)]
    pub fn ts_cols(&self) -> &HashMap<SheetId, AxisVec<ColId>> {
        &self.cols
    }
    #[doc(hidden)]
    pub fn ts_cols_mut(&mut self) -> &mut HashMap<SheetId, AxisVec<ColId>> {
        &mut self.cols
    }

    #[doc(hidden)]
    pub fn ts_commit_mark(&self) -> u64 {
        self.commit_mark
    }
    #[doc(hidden)]
    pub fn ts_commit_mark_mut(&mut self) -> &mut u64 {
        &mut self.commit_mark
    }

    #[doc(hidden)]
    pub fn ts_dead(&self) -> &Vec<(SheetId, Axis, Run)> {
        &self.dead
    }
    #[doc(hidden)]
    pub fn ts_dead_mut(&mut self) -> &mut Vec<(SheetId, Axis, Run)> {
        &mut self.dead
    }

    #[doc(hidden)]
    pub fn ts_dead_fx_changed(&self) -> bool {
        self.dead_fx_changed
    }
    #[doc(hidden)]
    pub fn ts_dead_fx_changed_mut(&mut self) -> &mut bool {
        &mut self.dead_fx_changed
    }

    #[doc(hidden)]
    pub fn ts_dead_sheets(&self) -> &Vec<SheetId> {
        &self.dead_sheets
    }
    #[doc(hidden)]
    pub fn ts_dead_sheets_mut(&mut self) -> &mut Vec<SheetId> {
        &mut self.dead_sheets
    }

    #[doc(hidden)]
    pub fn ts_deflate_level(&self) -> u8 {
        self.deflate_level
    }
    #[doc(hidden)]
    pub fn ts_deflate_level_mut(&mut self) -> &mut u8 {
        &mut self.deflate_level
    }

    #[doc(hidden)]
    pub fn ts_drop_fresh_once(&self) -> bool {
        self.drop_fresh_once
    }
    #[doc(hidden)]
    pub fn ts_drop_fresh_once_mut(&mut self) -> &mut bool {
        &mut self.drop_fresh_once
    }

    #[doc(hidden)]
    pub fn ts_echo_ends(&self) -> &HashMap<(Key, u64), u64> {
        &self.echo_ends
    }
    #[doc(hidden)]
    pub fn ts_echo_ends_mut(&mut self) -> &mut HashMap<(Key, u64), u64> {
        &mut self.echo_ends
    }

    #[doc(hidden)]
    pub fn ts_epoch(&self) -> Epoch {
        self.epoch
    }
    #[doc(hidden)]
    pub fn ts_epoch_mut(&mut self) -> &mut Epoch {
        &mut self.epoch
    }

    #[doc(hidden)]
    pub fn ts_fail_restore_once(&self) -> Option<bool> {
        self.fail_restore_once
    }
    #[doc(hidden)]
    pub fn ts_fail_restore_once_mut(&mut self) -> &mut Option<bool> {
        &mut self.fail_restore_once
    }

    #[doc(hidden)]
    pub fn ts_fast_off(&self) -> bool {
        self.fast_off
    }
    #[doc(hidden)]
    pub fn ts_fast_off_mut(&mut self) -> &mut bool {
        &mut self.fast_off
    }

    #[doc(hidden)]
    pub fn ts_fast_stats(&self) -> &truncate::FastStats {
        &self.fast_stats
    }
    #[doc(hidden)]
    pub fn ts_fast_stats_mut(&mut self) -> &mut truncate::FastStats {
        &mut self.fast_stats
    }

    #[doc(hidden)]
    pub fn ts_generation(&self) -> u64 {
        self.generation
    }
    #[doc(hidden)]
    pub fn ts_generation_mut(&mut self) -> &mut u64 {
        &mut self.generation
    }

    #[doc(hidden)]
    pub fn ts_ids(&self) -> &IdCounter {
        &self.ids
    }
    #[doc(hidden)]
    pub fn ts_ids_mut(&mut self) -> &mut IdCounter {
        &mut self.ids
    }

    #[doc(hidden)]
    pub fn ts_keys(&self) -> &HashMap<Key, Vec<u64>> {
        &self.keys
    }
    #[doc(hidden)]
    pub fn ts_keys_mut(&mut self) -> &mut HashMap<Key, Vec<u64>> {
        &mut self.keys
    }

    #[doc(hidden)]
    pub fn ts_log(&self) -> &Vec<LoggedOp> {
        &self.log
    }
    #[doc(hidden)]
    pub fn ts_log_mut(&mut self) -> &mut Vec<LoggedOp> {
        &mut self.log
    }

    #[doc(hidden)]
    pub fn ts_mark_maps(&self) -> &MapMark {
        &self.mark_maps
    }
    #[doc(hidden)]
    pub fn ts_mark_maps_mut(&mut self) -> &mut MapMark {
        &mut self.mark_maps
    }

    #[doc(hidden)]
    pub fn ts_mutant(&self) -> &Option<commit::SaveMutant> {
        &self.mutant
    }
    #[doc(hidden)]
    pub fn ts_mutant_mut(&mut self) -> &mut Option<commit::SaveMutant> {
        &mut self.mutant
    }

    #[doc(hidden)]
    pub fn ts_mutant_barrier_keeps_echo(&self) -> bool {
        self.mutant_barrier_keeps_echo
    }
    #[doc(hidden)]
    pub fn ts_mutant_barrier_keeps_echo_mut(&mut self) -> &mut bool {
        &mut self.mutant_barrier_keeps_echo
    }

    #[doc(hidden)]
    pub fn ts_mutant_dimension_by_tracked(&self) -> bool {
        self.mutant_dimension_by_tracked
    }
    #[doc(hidden)]
    pub fn ts_mutant_dimension_by_tracked_mut(&mut self) -> &mut bool {
        &mut self.mutant_dimension_by_tracked
    }

    #[doc(hidden)]
    pub fn ts_mutant_echo_per_cell(&self) -> bool {
        self.mutant_echo_per_cell
    }
    #[doc(hidden)]
    pub fn ts_mutant_echo_per_cell_mut(&mut self) -> &mut bool {
        &mut self.mutant_echo_per_cell
    }

    #[doc(hidden)]
    pub fn ts_mutant_expose_session_xf(&self) -> bool {
        self.mutant_expose_session_xf
    }
    #[doc(hidden)]
    pub fn ts_mutant_expose_session_xf_mut(&mut self) -> &mut bool {
        &mut self.mutant_expose_session_xf
    }

    #[doc(hidden)]
    pub fn ts_next_seq(&self) -> u64 {
        self.next_seq
    }
    #[doc(hidden)]
    pub fn ts_next_seq_mut(&mut self) -> &mut u64 {
        &mut self.next_seq
    }

    #[doc(hidden)]
    pub fn ts_norm_mutant(&self) -> &Option<normalized::NormMutant> {
        &self.norm_mutant
    }
    #[doc(hidden)]
    pub fn ts_norm_mutant_mut(&mut self) -> &mut Option<normalized::NormMutant> {
        &mut self.norm_mutant
    }

    #[doc(hidden)]
    pub fn ts_raw_input(&self) -> &BTreeMap<u64, OpInput> {
        &self.raw_input
    }
    #[doc(hidden)]
    pub fn ts_raw_input_mut(&mut self) -> &mut BTreeMap<u64, OpInput> {
        &mut self.raw_input
    }

    #[doc(hidden)]
    pub fn ts_records(&self) -> &HashMap<Key, view::EchoRecord> {
        &self.records
    }
    #[doc(hidden)]
    pub fn ts_records_mut(&mut self) -> &mut HashMap<Key, view::EchoRecord> {
        &mut self.records
    }

    #[doc(hidden)]
    pub fn ts_replay_guids(&self) -> &Option<Vec<String>> {
        &self.replay_guids
    }
    #[doc(hidden)]
    pub fn ts_replay_guids_mut(&mut self) -> &mut Option<Vec<String>> {
        &mut self.replay_guids
    }

    #[doc(hidden)]
    pub fn ts_rows(&self) -> &HashMap<SheetId, AxisVec<RowId>> {
        &self.rows
    }
    #[doc(hidden)]
    pub fn ts_rows_mut(&mut self) -> &mut HashMap<SheetId, AxisVec<RowId>> {
        &mut self.rows
    }

    #[doc(hidden)]
    pub fn ts_shadow(&self) -> &Workbook {
        &self.shadow
    }
    #[doc(hidden)]
    pub fn ts_shadow_mut(&mut self) -> &mut Workbook {
        &mut self.shadow
    }

    #[doc(hidden)]
    pub fn ts_sheet_mutant(&self) -> &Option<sheets::SheetMutant> {
        &self.sheet_mutant
    }
    #[doc(hidden)]
    pub fn ts_sheet_mutant_mut(&mut self) -> &mut Option<sheets::SheetMutant> {
        &mut self.sheet_mutant
    }

    #[doc(hidden)]
    pub fn ts_sheets(&self) -> &Vec<SheetId> {
        &self.sheets
    }
    #[doc(hidden)]
    pub fn ts_sheets_mut(&mut self) -> &mut Vec<SheetId> {
        &mut self.sheets
    }

    #[doc(hidden)]
    pub fn ts_skipped(&self) -> &Vec<(usize, CellIndex)> {
        &self.skipped
    }
    #[doc(hidden)]
    pub fn ts_skipped_mut(&mut self) -> &mut Vec<(usize, CellIndex)> {
        &mut self.skipped
    }

    #[doc(hidden)]
    pub fn ts_splice_mutant(&self) -> &Option<splice::SpliceMutant> {
        &self.splice_mutant
    }
    #[doc(hidden)]
    pub fn ts_splice_mutant_mut(&mut self) -> &mut Option<splice::SpliceMutant> {
        &mut self.splice_mutant
    }

    #[doc(hidden)]
    pub fn ts_stale(&self) -> Option<Mark> {
        self.stale
    }
    #[doc(hidden)]
    pub fn ts_stale_mut(&mut self) -> &mut Option<Mark> {
        &mut self.stale
    }

    #[doc(hidden)]
    pub fn ts_structural_mutant(&self) -> &Option<structural::StructuralMutant> {
        &self.structural_mutant
    }
    #[doc(hidden)]
    pub fn ts_structural_mutant_mut(&mut self) -> &mut Option<structural::StructuralMutant> {
        &mut self.structural_mutant
    }

    #[doc(hidden)]
    pub fn ts_style_comparison(&self) -> &StyleComparison {
        &self.style_comparison
    }
    #[doc(hidden)]
    pub fn ts_style_comparison_mut(&mut self) -> &mut StyleComparison {
        &mut self.style_comparison
    }

    #[doc(hidden)]
    pub fn ts_tracked(&self) -> &BTreeMap<CellKey, Tracked> {
        &self.tracked
    }
    #[doc(hidden)]
    pub fn ts_tracked_mut(&mut self) -> &mut BTreeMap<CellKey, Tracked> {
        &mut self.tracked
    }

    #[doc(hidden)]
    pub fn ts_trunc_mutant(&self) -> &Option<truncate::TruncMutant> {
        &self.trunc_mutant
    }
    #[doc(hidden)]
    pub fn ts_trunc_mutant_mut(&mut self) -> &mut Option<truncate::TruncMutant> {
        &mut self.trunc_mutant
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl CellKey {
    #[doc(hidden)]
    pub fn ts_col(&self) -> ColId {
        self.col
    }
    #[doc(hidden)]
    pub fn ts_col_mut(&mut self) -> &mut ColId {
        &mut self.col
    }

    #[doc(hidden)]
    pub fn ts_row(&self) -> RowId {
        self.row
    }
    #[doc(hidden)]
    pub fn ts_row_mut(&mut self) -> &mut RowId {
        &mut self.row
    }

    #[doc(hidden)]
    pub fn ts_sheet(&self) -> SheetId {
        self.sheet
    }
    #[doc(hidden)]
    pub fn ts_sheet_mut(&mut self) -> &mut SheetId {
        &mut self.sheet
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl RestoreStats {
    #[doc(hidden)]
    pub fn ts_content(&self) -> u32 {
        self.content
    }
    #[doc(hidden)]
    pub fn ts_content_mut(&mut self) -> &mut u32 {
        &mut self.content
    }

    #[doc(hidden)]
    pub fn ts_full(&self) -> &HashMap<&'static str, u32> {
        &self.full
    }
    #[doc(hidden)]
    pub fn ts_full_mut(&mut self) -> &mut HashMap<&'static str, u32> {
        &mut self.full
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Carry {
    #[doc(hidden)]
    pub fn ts_base_formula(&self) -> bool {
        self.base_formula
    }
    #[doc(hidden)]
    pub fn ts_base_formula_mut(&mut self) -> &mut bool {
        &mut self.base_formula
    }

    #[doc(hidden)]
    pub fn ts_base_s(&self) -> Option<u32> {
        self.base_s
    }
    #[doc(hidden)]
    pub fn ts_base_s_mut(&mut self) -> &mut Option<u32> {
        &mut self.base_s
    }

    #[doc(hidden)]
    pub fn ts_content_seq(&self) -> Option<u64> {
        self.content_seq
    }
    #[doc(hidden)]
    pub fn ts_content_seq_mut(&mut self) -> &mut Option<u64> {
        &mut self.content_seq
    }

    #[doc(hidden)]
    pub fn ts_style_seq(&self) -> Option<u64> {
        self.style_seq
    }
    #[doc(hidden)]
    pub fn ts_style_seq_mut(&mut self) -> &mut Option<u64> {
        &mut self.style_seq
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Fast {
    #[doc(hidden)]
    pub fn ts_grew_styles(&self) -> bool {
        self.grew_styles
    }
    #[doc(hidden)]
    pub fn ts_grew_styles_mut(&mut self) -> &mut bool {
        &mut self.grew_styles
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Tracked {
    #[doc(hidden)]
    pub fn ts_differs(&self) -> bool {
        self.differs
    }
    #[doc(hidden)]
    pub fn ts_differs_mut(&mut self) -> &mut bool {
        &mut self.differs
    }

    #[doc(hidden)]
    pub fn ts_snap(&self) -> &CellSnapshot {
        &self.snap
    }
    #[doc(hidden)]
    pub fn ts_snap_mut(&mut self) -> &mut CellSnapshot {
        &mut self.snap
    }

    #[doc(hidden)]
    pub fn ts_state(&self) -> &CellState {
        &self.state
    }
    #[doc(hidden)]
    pub fn ts_state_mut(&mut self) -> &mut CellState {
        &mut self.state
    }

    #[doc(hidden)]
    pub fn ts_style_seqs(&self) -> &Vec<u64> {
        &self.style_seqs
    }
    #[doc(hidden)]
    pub fn ts_style_seqs_mut(&mut self) -> &mut Vec<u64> {
        &mut self.style_seqs
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl MapMark {
    #[doc(hidden)]
    pub fn ts_dead_sheets(&self) -> &Vec<SheetId> {
        &self.dead_sheets
    }
    #[doc(hidden)]
    pub fn ts_dead_sheets_mut(&mut self) -> &mut Vec<SheetId> {
        &mut self.dead_sheets
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Tracked {
    #[doc(hidden)]
    pub fn ts_content_seq(&self) -> Option<u64> {
        self.content_seq
    }
    #[doc(hidden)]
    pub fn ts_content_seq_mut(&mut self) -> &mut Option<u64> {
        &mut self.content_seq
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Tracked {
    #[doc(hidden)]
    pub fn ts_base_p(&self) -> &PContent {
        &self.base_p
    }
    #[doc(hidden)]
    pub fn ts_base_p_mut(&mut self) -> &mut PContent {
        &mut self.base_p
    }

    #[doc(hidden)]
    pub fn ts_since(&self) -> &u64 {
        &self.since
    }
    #[doc(hidden)]
    pub fn ts_since_mut(&mut self) -> &mut u64 {
        &mut self.since
    }
}

// ADR-0040 D3.3: constructor for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl CellKey {
    #[doc(hidden)]
    pub fn ts_new(sheet: SheetId, row: RowId, col: ColId) -> Self {
        Self { sheet, row, col }
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Journal {
    #[doc(hidden)]
    pub fn ts_fast_fault(&self) -> &Option<(truncate::FastStep, bool)> {
        &self.fast_fault
    }
    #[doc(hidden)]
    pub fn ts_fast_fault_mut(&mut self) -> &mut Option<(truncate::FastStep, bool)> {
        &mut self.fast_fault
    }

    #[doc(hidden)]
    pub fn ts_mutant_view_no_settle(&self) -> &bool {
        &self.mutant_view_no_settle
    }
    #[doc(hidden)]
    pub fn ts_mutant_view_no_settle_mut(&mut self) -> &mut bool {
        &mut self.mutant_view_no_settle
    }

    #[doc(hidden)]
    pub fn ts_replay_fault(&self) -> &Option<(crate::workbook::ApplyStep, bool)> {
        &self.replay_fault
    }
    #[doc(hidden)]
    pub fn ts_replay_fault_mut(&mut self) -> &mut Option<(crate::workbook::ApplyStep, bool)> {
        &mut self.replay_fault
    }

    #[doc(hidden)]
    pub fn ts_save_fault(&self) -> &Option<(commit::SaveStep, bool)> {
        &self.save_fault
    }
    #[doc(hidden)]
    pub fn ts_save_fault_mut(&mut self) -> &mut Option<(commit::SaveStep, bool)> {
        &mut self.save_fault
    }

    #[doc(hidden)]
    pub fn ts_splice_fault_after_first(&self) -> &Option<(crate::workbook::ApplyStep, bool)> {
        &self.splice_fault_after_first
    }
    #[doc(hidden)]
    pub fn ts_splice_fault_after_first_mut(&mut self) -> &mut Option<(crate::workbook::ApplyStep, bool)> {
        &mut self.splice_fault_after_first
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Journal {
    #[doc(hidden)]
    pub fn ts_calls(&self) -> &std::collections::BTreeMap<u64, u64> {
        &self.calls
    }
    #[doc(hidden)]
    pub fn ts_calls_mut(&mut self) -> &mut std::collections::BTreeMap<u64, u64> {
        &mut self.calls
    }

    #[doc(hidden)]
    pub fn ts_open_call(&self) -> &Option<Mark> {
        &self.open_call
    }
    #[doc(hidden)]
    pub fn ts_open_call_mut(&mut self) -> &mut Option<Mark> {
        &mut self.open_call
    }
}
