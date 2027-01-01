//! Journal tests: oracle 1 before save (J0a), the fixed cases, R2 and key
//! white-box tests, oracle 10's append cost.

// As in the library before the move (`cfg_attr(test, allow(dead_code))` on `journal`): the shared `p4`/`adr14_rows`
// helper files and some fixtures are only partly used by these tests.
#![allow(dead_code)]
// `JournalError` is 128+ bytes; the tests wrap `Journal::save` and friends in closures and helper fns.
#![allow(clippy::result_large_err)]

pub(crate) mod barrier;
mod barrier2;
mod chunked;
mod commit;
mod decline;
mod compaction;
mod ledger;
mod ledger_j2;
mod ledger_j3;
mod fixed;
pub(crate) mod fixtures;
mod keep;
mod keys;
pub(super) mod measure;
mod names;
mod tables;
mod move_range; // ADR-0041 D3
mod rename_bytes;
mod copy;
mod tab_color;
mod named_style; // ADR-0039 N
mod narrow;
mod row_move;
mod read_counts;
mod grid_walk;
mod seed_dedup;
mod open_counts;
mod sst_scan;
mod model;
mod normalized;
mod oracle1;
pub(crate) mod poi;
mod predicates;
mod r2;
mod linear;
mod range_writes;
mod saved;
mod second_session;
mod by_id;
mod bisim;
mod rebase;
pub(crate) mod structural;
mod view;
mod cell_styles;
pub(super) mod truncate;
mod fast;
pub(crate) mod allowed;
mod history;
pub(crate) mod splice;
mod structural_calc;
mod style_scan;
mod views_only;
mod sheets;
mod oracle_strength;
mod array_write; // ADR-0039 A-write
mod comment_cm; // ADR-0039 M3 CM
// Inline test modules of the library's journal files, moved here (ADR-0040 D2).
mod extent;
mod project;
mod public;
mod read_range;
mod replay;
mod state;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem::discriminant;

use crate::lib_journal::ids::{ColId, RowId};
use crate::lib_journal::op::{Api, CellCall, Key, Op, OpInput, OpKind, WriteValue, cell_write, plan_call};
use model::{Model, StructOp};
use predicates::{Cell, DimensionCarries, Doc, SideRecord, Who};
use crate::lib_journal::project::{first_diff, project};
use crate::lib_journal::state::tree;
use crate::lib_journal::{CellKey, Journal, JournalError};
use crate::error::Error;
use crate::reference::CellIndex;
use crate::workbook::Workbook;
use crate::{Border, Color, ExcelDateTime, Fill, Font, Format, Side};

/// Issue #739 step 7: a pull request's CI runs the decision tables (`oracle1/table.rs`,
/// `oracle1/dt79.rs`, the frozen mutant rows) and every fixed test, but the generators at a
/// quarter of their case counts, and it skips the tests that draw from proptest's deterministic
/// stream and assert a threshold on what the draws reached or killed (a count that a smaller
/// stream would break). A push to main sets `OOXML_FULL_ORACLES=1` and runs everything.
pub(crate) fn full_run() -> bool {
    std::env::var_os("OOXML_FULL_ORACLES").is_some_and(|v| !v.is_empty() && v != "0")
}

/// A generator's case count: the variable if set, else `full` on a full run and `full / 4` otherwise.
pub(crate) fn case_count(var: &str, full: u32) -> u32 {
    std::env::var(var).ok().and_then(|v| v.parse().ok()).unwrap_or(if full_run() { full } else { full / 4 })
}

/// `true` (after saying so) when a stream-dependent coverage or kill test must not run: not a full run.
/// The caller returns at once. Use it only for a test whose assertions are thresholds over the
/// deterministic draws; every fixed test and every decision-table row runs on a pull request.
pub(crate) fn skip_in_pr(test: &str) -> bool {
    let skip = !full_run();
    if skip {
        eprintln!("{test}: skipped (OOXML_FULL_ORACLES is not 1: a pull request runs the decision tables instead)");
    }
    skip
}

pub(crate) fn at(a1: &str) -> CellIndex {
    CellIndex::parse(a1).unwrap()
}

/// A single-cell op on sheet `sheet`.
pub(crate) fn cell(sheet: usize, a1: &str, call: CellCall) -> OpInput {
    OpInput::ts_new(sheet, OpKind::Cell { at: at(a1), call })
}

/// A single-cell op on `Sheet1`.
pub(crate) fn c1(a1: &str, call: CellCall) -> OpInput {
    cell(0, a1, call)
}

pub(crate) fn num(a1: &str, v: f64) -> OpInput {
    c1(a1, CellCall::Number(v))
}

pub(crate) fn formula(a1: &str, t: &str) -> OpInput {
    c1(a1, CellCall::Formula(t.into()))
}

pub(crate) fn remove_formula(a1: &str) -> OpInput {
    c1(a1, CellCall::RemoveFormula)
}

pub(crate) fn write_cells(cells: &[(&str, WriteValue)]) -> OpInput {
    OpInput::ts_new(0, OpKind::WriteCells {
            cells: cells.iter().map(|(a, w)| (at(a), w.clone())).collect(),
            groups: false,
        })
}

pub(crate) fn bold() -> Font {
    Font {
        bold: true,
        ..Font::default()
    }
}

/// ADR-0039 RT: run fonts that declare only some fields (a bold run with no name or size; an
/// italic run declaring `sz`; a run with no `rPr`).
pub(crate) fn declared_rich_runs(b: bool) -> Vec<(Option<crate::DeclaredFont>, String)> {
    let blank = Font { color: None, family: None, scheme: None, name: String::new(), ..Font::default() };
    let bold = crate::DeclaredFont { font: Font { bold: true, ..blank.clone() }, fields: 0 };
    if b {
        let italic = crate::DeclaredFont { font: Font { italic: true, ..blank }, fields: crate::DECLARED_FONT_SIZE };
        vec![(Some(bold), "a".into()), (Some(italic), "bc".into())]
    } else {
        vec![(Some(bold), "ab".into()), (None, "c".into())]
    }
}

pub(crate) fn italic() -> Font {
    Font {
        italic: true,
        ..Font::default()
    }
}

pub(crate) fn red() -> Fill {
    Fill::Pattern {
        pattern: "solid".into(),
        fg: Some(Color::rgb(0xFF0000)),
        bg: None,
    }
}

pub(crate) fn blue() -> Fill {
    Fill::Pattern {
        pattern: "solid".into(),
        fg: Some(Color::rgb(0x0000FF)),
        bg: None,
    }
}

pub(crate) fn thin() -> Border {
    let s = Some(Side {
        style: "thin".into(),
        color: None,
    });
    Border {
        left: s.clone(),
        right: s.clone(),
        top: s.clone(),
        bottom: s,
        ..Border::default()
    }
}

pub(crate) fn date() -> ExcelDateTime {
    ExcelDateTime::from_ymd(2024, 1, 2).unwrap()
}

pub(crate) fn full_format() -> Format {
    Format::new().set_bold().set_num_format("0.0%")
}

/// A sheet's cell back from its key, through the id vectors (a dead id panics).
pub(crate) fn index_of_key(j: &Journal, k: &CellKey) -> (usize, CellIndex) {
    j.cell_index(k).expect("a live cell")
}

/// What a refused op must leave alone (oracle 1, step 3).
#[derive(Debug, PartialEq)]
pub(crate) struct JournalState {
    log: usize,
    next_seq: u64,
    keys: HashMap<Key, Vec<u64>>,
    open: usize,
    tracked: Vec<(CellKey, bool)>,
    bytes: Vec<u8>,
}

pub(crate) fn state_of_journal(j: &Journal) -> JournalState {
    JournalState {
        log: j.log().len(),
        next_seq: j.next_seq(),
        keys: j.keys().clone(),
        open: j.open_snapshots(),
        tracked: j.tracked_differs(),
        bytes: j.shadow().to_bytes().unwrap(),
    }
}

/// The sequential reference and the Journal over the same Base, with
/// oracle 1's per-op assertions (no save).
pub(crate) struct Pair {
    pub(crate) seq: Workbook,
    pub(crate) j: Journal,
    pub(crate) applied: Vec<OpInput>,
    /// The Base's bytes, for the save-side predicates.
    pub(crate) base: Vec<u8>,
    /// What the sequential side did: the cells its calls' plans targeted.
    pub(crate) seq_rec: SideRecord,
    /// The Base, to compare styles against (net style seeds, J1g).
    base_wb: Workbook,
    /// Cells a sensitive style call targeted whose style is not back at the Base's.
    net_style: BTreeSet<Cell>,
    /// A move put a cell past the model's row window; a later op that opens the window (a row
    /// structural op, a copy) would then ask for that cell's id (#910), so `drive` skips it.
    pub(crate) past_window_cell: bool,
    /// A workbook-layer mutant switched on around the Journal's save only.
    pub(crate) journal_hook: Option<crate::mutant_hooks::Hook>,
    /// A `SaveMutant` for the Journal that `finish` saves (mutation checks).
    pub(crate) mutant: Option<crate::lib_journal::commit::SaveMutant>,
    /// A structural mutant for the Journal that `finish` saves.
    pub(crate) struct_mutant: Option<crate::lib_journal::structural::StructuralMutant>,
    /// The test-side vectors (J2h): position -> id after the structural ops
    /// the sequential side accepted; the records are keyed by id through it.
    pub(crate) model: Model,
    /// The structural ops both sides accepted, each with the number of
    /// `applied` ops before it (the Journal's log order).
    pub(crate) struct_log: Vec<(usize, StructOp)>,
    /// The sheets `struct_log` touched, recorded when each op was accepted, as
    /// `Model::sheet_id` maps the position the op named (PR #513 round 2 m1): the model
    /// follows moves, copies, deletes and adds anywhere in the book, so a Base sheet keeps
    /// its Base id and an added sheet or a copy has its own (PR #661 round 1 m1); the
    /// reader (`p_dimension`) uses the same map.
    pub(crate) struct_sheet_ids: BTreeSet<usize>,
    /// Indices into `applied` of the sheet ops the sequential side accepted.
    pub(crate) sheet_accepted: BTreeSet<usize>,
    /// The sheets accepted sheet ops affected (the Journal side's `loosened_sheets`).
    pub(crate) loosened_sheets: BTreeSet<usize>,
    /// Barrier writes independently observed in the Journal's shadow bytes.
    /// Retained across sheet epochs for the dimension predicate only.
    dimension_barrier_cells: BTreeSet<Cell>,
    /// Start-of-epoch shadow bytes and model. Before the first boundary,
    /// the Base is the start of the epoch.
    dimension_epoch_start: Option<(Vec<u8>, Model)>,
    dimension_epoch_targets: BTreeSet<Cell>,
    dimension_carries: DimensionCarries,
    /// Judge a chart sheet against `save(prefix)` at the step even with a sheet mutant set
    /// (the older mutant tests expect their own, later detection). Off by default: `step`
    /// skips the prefix comparison whenever `sheet_mutant` is set, and only a test of the
    /// stale-cache mutant itself (`the_prefix_comparison_at_the_step_sees_the_stale_cache_mutant`)
    /// turns it on (the generated mutant runs set it from their tally).
    pub(crate) prefix_check_under_mutant: bool,
    /// Where each chart point came from (PR #336 round 2 M1), by chart part.
    pub(crate) chart_origins: sheets::ChartOrigins,
    /// The GUIDs the Journal logged for each accepted copy, by its index in `applied`: a
    /// fresh Journal fed `applied` again takes them back (ADR-0031 §6.3 (4)).
    pub(crate) copy_guids: BTreeMap<usize, Vec<String>>,
    /// The targets a copy took from its source, by the copy's ids (ADR-0031 C1): the cells the
    /// log targeted on the source are the copy's too, as far as `dimension` and the probe go.
    pub(crate) copy_targets: BTreeSet<Cell>,
    /// The copies' array anchors (an array written on a source sheet before the copy, #939).
    copy_array_anchors: BTreeSet<Cell>,
    /// A copy's extent at the copy (the source's output `dimension`), by the copy's sheet id (#944).
    copy_extents: BTreeMap<usize, crate::CellRange>,
    /// The cells a copy took as written from its source (the Journal side's `content_written`, m2).
    copy_written: BTreeSet<Cell>,
}

/// Does the generator draw structural ops, and does [`Pair`] run them on the
/// Journal? On since J2b: the Journal logs them (J2a), records their calc
/// state (`IdCalc`) and its Commit applies it (R3 structural clauses).
pub(crate) const STRUCTURAL_OPS: bool = true;

// Probe clause skips: cases whose probe refused a structural op are counted
// (round 9, M1).
thread_local! {
    /// `(skipped, total)` of this thread's cases with a structural op: a
    /// proptest run is one thread, so a run's counts are not another test's.
    static PROBE_COUNTS: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
    /// This thread's cases `Pair::finish` held to P: a copy, and a probe that refused (#735).
    static HELD_TO_P: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The Journal's append of a structural op (`OpKind::Structural`, §4.1).
pub(super) fn journal_structural(j: &mut Journal, op: &StructOp) -> Result<(), JournalError> {
    use crate::lib_journal::ids::{Axis as JAxis, StepKind};
    let input = OpInput::ts_new(op.sheet, OpKind::Structural {
            axis: match op.axis {
                model::Axis::Row => JAxis::Row,
                model::Axis::Col => JAxis::Col,
            },
            kind: if op.insert { StepKind::Insert } else { StepKind::Delete },
            at: op.at,
            count: op.count,
        });
    j.append(Api::Native, input).map(drop)
}

/// Is the Journal side of oracle 1's save predicates wired (J1a landed)?
pub(crate) const JOURNAL_SAVE_ENABLED: bool = true;

/// The Journal's save output: an accepted Journal saves (oracle 3).
pub(crate) fn journal_save(j: &mut Journal) -> Vec<u8> {
    j.save().expect("accepted => saves")
}

/// The saved bytes of each side, for assertions a fixed case adds.
pub(crate) struct Outputs {
    pub(crate) seq: Vec<u8>,
    /// `Some` when [`JOURNAL_SAVE_ENABLED`].
    pub(crate) journal: Option<Vec<u8>>,
}

/// The cells the plan of `input` targets on `wb`, planned before applying
/// (the sequential side's record; a cell a conditional op skips is not
/// reported). Planning forgets a fresh string activation, as a refused
/// sequential setter does, so `wb` is as before.
/// `(cell, content write)` targets, and the targets the call leaves as they are.
type Planned = (Vec<(Cell, bool)>, BTreeSet<Cell>, BTreeSet<Cell>);

fn plan_targets(wb: &mut Workbook, input: &OpInput) -> Planned {
    let was_active = wb.ts_registries().ts_strings().is_some();
    let planned = (|| -> crate::error::Result<Planned> {
        // the sheet's table contexts, as `Journal::accept` does first
        wb.worksheet_by_index(input.ts_sheet()).map(drop)?;
        let report = match &input.ts_kind() {
            OpKind::Cell {
                at,
                call: CellCall::DynamicFormula(t),
            } => {
                CellIndex::new(at.row, at.col)?;
                wb.plan_dynamic_formula(input.ts_sheet(), *at, t)?.1.report(wb)?
            }
            // ADR-0039 A-write
            OpKind::Cell { at, call: CellCall::ArrayFormula { text, rows, cols } } => {
                CellIndex::new(at.row, at.col)?;
                let range = crate::lib_journal::op::array_range(*at, *rows, *cols);
                let (op, extra) = wb.plan_array_formula(input.ts_sheet(), *at, text, range, None)?;
                wb.plan_with_headers(vec![(input.ts_sheet(), *at, op, extra)])?.1.report(wb)?
            }
            OpKind::Cell { at, call } => {
                let (op, extra) = plan_call(wb, *at, call)?;
                wb.plan_with_headers(vec![(input.ts_sheet(), *at, op, extra)])?
                    .1
                    .report(wb)?
            }
            OpKind::WriteCells { cells, groups } => {
                wb.check_editable()?;
                let mut prepared = Vec::with_capacity(cells.len());
                for (at, v) in cells {
                    let (op, extra) = wb.plan_write_value(*at, cell_write(v))?;
                    prepared.push((input.ts_sheet(), *at, op, extra));
                }
                let clearing = if *groups {
                    let targets = cells.iter().map(|(at, _)| *at).collect();
                    wb.worksheet_by_index(input.ts_sheet())?.covered_shared_groups(&targets)
                } else {
                    Vec::new()
                };
                wb.plan_with_headers_clearing(prepared, &clearing)?.1.report(wb)?
            }
            OpKind::Row { .. } | OpKind::Cols { .. } | OpKind::Structural { .. } | OpKind::Splice { .. } | OpKind::Sheet(_) | OpKind::Names(_) | OpKind::Table(_) => Vec::new(),
            // ADR-0041 § 1.5: every position of `S ∪ D` that has a cell before or after counts as written
            OpKind::MoveRange { range, rows, cols, .. } => {
                let cells = move_positions(wb, input.ts_sheet(), *range, *rows, *cols)?;
                return Ok((cells.into_iter().map(|at| ((input.ts_sheet(), at), true)).collect(), BTreeSet::new(), BTreeSet::new()));
            }
            // a barrier op writes cells through the cell plan only for a
            // hyperlink with text and `merge_clearing` (§4.4 "targets")
            OpKind::Barrier { range, call } => {
                let cells = if call.workbook_scoped() {
                    Vec::new()
                } else {
                    barrier_cells(wb, input.ts_sheet(), range.as_deref(), call)?
                };
                return Ok((
                    cells.into_iter().map(|at| ((input.ts_sheet(), at), true)).collect(),
                    BTreeSet::new(),
                    BTreeSet::new(),
                ));
            }
        };
        // a content write (not a style-only one, not a hand-off's new master)
        let content = match &input.ts_kind() {
            OpKind::Cell { call, .. } => crate::lib_journal::op::writes_content(call),
            _ => true,
        };
        // targets whose state the call leaves as it is (the cell exists and
        // the plan's content and style equal its current ones): on the
        // sequential side too they change nothing
        let unchanged = report
            .iter()
            .filter(|t| t.ts_exists() && t.ts_state_same() && t.ts_node_same())
            .map(|t| (t.ts_sheet(), t.ts_at()))
            .collect();
        // a hand-off's new master is named by no op: the call rewrites its `f`
        // (same content) and never its style, so it is no style seed (#464)
        let handed_off = report.iter().filter(|t| !t.ts_named()).map(|t| (t.ts_sheet(), t.ts_at())).collect();
        Ok((
            report
                .iter()
                .map(|t| ((t.ts_sheet(), t.ts_at()), t.ts_named() && content))
                .collect(),
            unchanged,
            handed_off,
        ))
    })();
    if !was_active {
        *wb.ts_registries_mut().ts_strings_mut() = None;
    }
    planned.unwrap_or_default()
}

/// The positions of `S ∪ D` that hold a cell before a move or will after it (ADR-0041 § 1.5), read
/// from the public cell iterator, independently of the Journal. A block that leaves the sheet has
/// none (the call refuses it).
fn move_positions(wb: &mut Workbook, sheet: usize, range: crate::CellRange, rows: i32, cols: i32) -> crate::error::Result<Vec<CellIndex>> {
    let shift = |a: CellIndex| -> Option<CellIndex> {
        Some(CellIndex { row: u32::try_from(i64::from(a.row) + i64::from(rows)).ok()?, col: u32::try_from(i64::from(a.col) + i64::from(cols)).ok()? })
    };
    if rows == 0 && cols == 0 {
        return Ok(Vec::new());
    }
    let (Some(d_first), Some(d_last)) = (shift(range.first), shift(range.last)) else { return Ok(Vec::new()) };
    let d = crate::CellRange { first: d_first, last: d_last };
    let inside = |r: crate::CellRange, a: CellIndex| (r.first.row..=r.last.row).contains(&a.row) && (r.first.col..=r.last.col).contains(&a.col);
    let mut out = BTreeSet::new();
    for c in wb.worksheet_by_index(sheet)?.cells() {
        let a = c?.index();
        if inside(range, a) {
            out.extend(shift(a));
            out.insert(a);
        }
        if inside(d, a) {
            out.insert(a);
        }
    }
    Ok(out.into_iter().collect())
}

/// The formula text of every formula cell, by `(sheet, position)`: a move's rewritten cells are the
/// ones outside `S ∪ D` whose text differs after it.
fn formula_texts(wb: &mut Workbook) -> BTreeMap<(usize, CellIndex), String> {
    let mut out = BTreeMap::new();
    for s in 0..wb.sheet_names().count() {
        let Ok(ws) = wb.worksheet_by_index(s) else { continue };
        for c in ws.cells().flatten() {
            if let Some(f) = c.formula() {
                out.insert((s, c.index()), f);
            }
        }
    }
    out
}

/// Does the call that writes the content of `targets` have a dependent it
/// does not write (cached or not: `check_write_dependents`' `others`)? Per
/// call, as the sequential path decides `fullCalcOnLoad`: a cell written by
/// an earlier call is not written by this one.
fn unwritten_strip(wb: &mut Workbook, targets: &[(Cell, bool)]) -> bool {
    let written: BTreeSet<Cell> = targets.iter().filter(|t| t.1).map(|t| t.0).collect();
    let mut found = false;
    for &((sheet, at), _) in targets.iter().filter(|t| t.1) {
        let name = wb.ts_sheets()[sheet].ts_name().clone();
        for (dep_sheet, dep) in wb.dependents(&name, at).unwrap_or_default() {
            let Ok(ds) = wb.sheet_index(&dep_sheet) else { continue };
            found |= !written.contains(&(ds, dep));
        }
    }
    found
}

/// The cells a barrier call writes through the cell plan, read before it
/// runs: a hyperlink's anchor when it has `text`, and the value-holding cells
/// `merge_clearing` hides (`Journal::barrier_targets`, on the sequential side).
fn barrier_cells(
    wb: &mut Workbook,
    sheet: usize,
    range: Option<&str>,
    call: &crate::lib_journal::op::BarrierCall,
) -> crate::error::Result<Vec<CellIndex>> {
    use crate::lib_journal::op::BarrierCall;
    let parsed = || range.and_then(|t| crate::CellRange::parse(t).ok());
    Ok(match call {
        BarrierCall::SetHyperlink(_, opts) if opts.text.is_some() => {
            parsed().map(|r| r.first).into_iter().collect()
        }
        BarrierCall::MergeClearing => match parsed() {
            Some(r) => wb
                .filled_cells(sheet, &r)?
                .into_iter()
                .filter(|&c| c != r.first)
                .collect(),
            None => Vec::new(),
        },
        // the cells `add_table` writes: a superset (`Table::write_candidates`)
        BarrierCall::AddTable(t) => t.write_candidates(),
        _ => Vec::new(),
    })
}

/// The structural records of the log: the calcChain and `fullCalcOnLoad`
/// conditions, and the strips as test ids.
fn log_test_id(j: &Journal, model: &Model, sheet: crate::lib_journal::ids::SheetId, row: RowId, col: ColId) -> Cell {
    let line_row = match row {
        RowId::Base(r) => r - 1,
        RowId::New(n) => model::new_line_id(n),
    };
    let line_col = match col {
        ColId::Base(c) => c - 1,
        ColId::New(n) => model::new_line_id(n),
    };
    (
        model.sheet_id(j.sheet_index_of(sheet).expect("a sheet")),
        CellIndex { row: line_row, col: line_col },
    )
}

fn log_calc_flags(j: &Journal, model: &Model) -> (bool, bool, Vec<Cell>) {
    use crate::lib_journal::op::SpliceStep;
    let test_id = |sheet, row, col| log_test_id(j, model, sheet, row, col);
    let (mut chain, mut full, mut strips) = (false, false, Vec::new());
    let mut add = |rc: bool, nf: bool, s: Vec<Cell>| {
        chain |= rc;
        full |= nf;
        strips.extend(s);
    };
    for l in j.log() {
        match &l.ts_op() {
            Op::Structural { calc, .. } => add(calc.ts_removes_calc_chain(), calc.ts_needs_full_calc(), calc.ts_strips().iter().filter(|&&(s, _, _)| j.sheet_index_of(s).is_some()).map(|&(s, r, c)| test_id(s, r, c)).collect()),
            Op::Splice { steps, .. } => {
                for st in steps {
                    if let SpliceStep::Structural { calc, .. } = st {
                        add(calc.ts_removes_calc_chain(), calc.ts_needs_full_calc(), calc.ts_strips().iter().filter(|&&(s, _, _)| j.sheet_index_of(s).is_some()).map(|&(s, r, c)| test_id(s, r, c)).collect());
                    }
                }
            }
            Op::Sheet { .. } | Op::Barrier { .. } | Op::Names(_) | Op::Table(_) | Op::MoveRange { .. } => {
                // a sheet op's (and a name edit's, a table rename's) record is kept by seq (J2c, #602);
                // a no-op call logs nothing
                // (a strip on a sheet deleted since is dropped at the save, as a dead id is)
                if let Some(c) = j.ts_calcs().get(&l.ts_seq()) {
                    add(c.ts_removes_calc_chain(), c.ts_needs_full_calc(), c.ts_strips().iter().filter(|k| j.sheet_index_of(k.ts_sheet()).is_some()).map(|k| test_id(k.ts_sheet(), k.ts_row(), k.ts_col())).collect());
                }
            }
            _ => {}
        }
    }
    (chain, full, strips)
}

/// The Journal side's record, from its log and changed set. J0's vectors are
/// identity, so a cell's id is its Base position.
pub(crate) fn journal_record(j: &Journal) -> SideRecord {
    journal_record_in(j, &Model::identity())
}

fn journal_record_in(j: &Journal, model: &Model) -> SideRecord {
    let mut rec = SideRecord::new(Who::Journal);
    let key = |sheet, row, col| log_test_id(j, model, sheet, row, col);
    for l in j.log() {
        // a sheet deleted since takes its targets with it (a copy's source can be deleted
        // after the session wrote it, ADR-0031 §7)
        let dead = match &l.ts_op() {
            Op::Cell { sheet, .. } | Op::WriteCells { sheet, .. } | Op::Splice { sheet, .. } => j.sheet_index_of(*sheet).is_none(),
            _ => false,
        };
        if dead {
            continue;
        }
        match &l.ts_op() {
            Op::Cell { sheet, row, col, call } => {
                rec.targets.insert(key(*sheet, *row, *col));
                if l.ts_applied() && crate::lib_journal::op::writes_content(call) {
                    rec.content_written.insert(key(*sheet, *row, *col));
                }
                if l.ts_applied() && matches!(call, CellCall::ArrayFormula { .. }) {
                    rec.array_anchors.insert(key(*sheet, *row, *col));
                }
                let dynamic = l.ts_applied() && matches!(call, CellCall::DynamicFormula(_));
                rec.dynamic_formula |= dynamic;
            }
            Op::WriteCells { sheet, cells, .. } => {
                let ids = cells.iter().map(|(r, c, _)| key(*sheet, *r, *c));
                rec.targets.extend(ids.clone());
                if l.ts_applied() {
                    rec.content_written.extend(ids);
                }
            }
            Op::Splice { sheet, steps } => {
                for st in steps {
                    if let crate::lib_journal::op::SpliceStep::Write { cells, applied } = st {
                        let ids = cells.iter().map(|(r, c, _)| key(*sheet, *r, *c));
                        rec.targets.extend(ids.clone());
                        if *applied {
                            rec.content_written.extend(ids);
                        }
                    }
                }
            }
            Op::Row { .. } | Op::Cols { .. } | Op::Barrier { .. } | Op::Structural { .. } | Op::Sheet { .. } | Op::Names(_) | Op::Table(_) | Op::MoveRange { .. } => {}
        }
    }
    // the cells a barrier op wrote are tracked (snapshotted) when it is
    // appended: every tracked cell is a target of the log
    rec.targets
        .extend(j.tracked_differs().iter().map(|(k, _)| key(k.ts_sheet(), k.ts_row(), k.ts_col())));
    rec.changed = j
        .changed_cells()
        .iter()
        .map(|k| key(k.ts_sheet(), k.ts_row(), k.ts_col()))
        .collect::<BTreeSet<_>>();
    rec
}

impl Pair {
    pub(crate) fn new(base: &[u8]) -> Pair {
        Pair {
            seq: Workbook::from_bytes(base.to_vec()).unwrap(),
            j: Journal::open(base.to_vec()).unwrap(),
            applied: Vec::new(),
            base: base.to_vec(),
            seq_rec: SideRecord::new(Who::Sequential),
            base_wb: Workbook::from_bytes(base.to_vec()).unwrap(),
            net_style: BTreeSet::new(),
            past_window_cell: false,
            journal_hook: None,
            mutant: None,
            struct_mutant: None,
            model: Model::identity(),
            struct_log: Vec::new(),
            struct_sheet_ids: BTreeSet::new(),
            sheet_accepted: BTreeSet::new(),
            loosened_sheets: BTreeSet::new(),
            dimension_barrier_cells: BTreeSet::new(),
            dimension_epoch_start: None,
            dimension_epoch_targets: BTreeSet::new(),
            dimension_carries: DimensionCarries::default(),
            prefix_check_under_mutant: false,
            chart_origins: Default::default(),
            copy_guids: BTreeMap::new(),
            copy_targets: BTreeSet::new(),
            copy_array_anchors: BTreeSet::new(),
            copy_extents: BTreeMap::new(),
            copy_written: BTreeSet::new(),
        }
    }

    /// The sequential call, recording the cells its plan targets (kept when
    /// the call is accepted).
    pub(crate) fn apply_seq_recorded(&mut self, input: &OpInput) -> Result<(), Error> {
        self.apply_seq_with_targets(input).0
    }

    fn apply_seq_with_targets(&mut self, input: &OpInput) -> (Result<(), Error>, Vec<(Cell, bool)>) {
        let (targets, unchanged, handed_off) = plan_targets(&mut self.seq, input);
        // positions now; the record is keyed by id (J2h)
        let ids = |(c, content): &(Cell, bool)| (self.model.id_of(*c), *content);
        let id_targets: Vec<(Cell, bool)> = targets.iter().map(ids).collect();
        let id_unchanged: BTreeSet<Cell> = unchanged.iter().map(|c| self.model.id_of(*c)).collect();
        let id_handed_off: BTreeSet<Cell> = handed_off.iter().map(|c| self.model.id_of(*c)).collect();
        let holds = |wb: &Workbook| -> Vec<bool> {
            targets
                .iter()
                .map(|&((s, at), _)| wb.ts_census().at(s, at).is_some())
                .collect()
        };
        let before = holds(&self.seq);
        let formulas_before = matches!(input.ts_kind(), OpKind::MoveRange { .. }).then(|| formula_texts(&mut self.seq));
        let strips_unwritten = unwritten_strip(&mut self.seq, &targets);
        // R3 (c): a style write is a seed only if the workbook was
        // style-sensitive when the call found it
        let style_call = crate::lib_journal::op::writes_style(input.ts_kind());
        let sensitive = style_call && self.seq.style_sensitive().unwrap_or(true);
        let r = crate::lib_journal::op::apply_seq(&mut self.seq, input);
        // ADR-0041 § 3: a formula the move rewrote, outside `S ∪ D`, is a cell it wrote too
        let id_targets: Vec<(Cell, bool)> = match (&formulas_before, r.is_ok()) {
            (Some(was), true) => {
                let now = formula_texts(&mut self.seq);
                let block: BTreeSet<(usize, CellIndex)> = targets.iter().map(|t| t.0).collect();
                let rewritten = was.iter().filter(|(k, f)| !block.contains(*k) && now.get(*k).is_some_and(|g| g != *f)).map(|(&k, _)| (self.model.id_of(k), true));
                id_targets.iter().copied().chain(rewritten).collect()
            }
            _ => id_targets,
        };
        if r.is_ok() {
            // ADR-0003 §3.3 item 2 is per call, not net: a formula set and
            // then removed still set `fullCalcOnLoad`
            // (a dynamic write counts even over a formula: `plan_cell_writes`)
            self.seq_rec.formula_set_changed |= before != holds(&self.seq)
                || matches!(
                    &input.ts_kind(),
                    OpKind::Cell { call: CellCall::DynamicFormula(_) | CellCall::ArrayFormula { .. }, .. }
                );
            // a new table sets the flag by itself (`plan_cell_writes`: `new_table`)
            let new_table = matches!(
                &input.ts_kind(),
                OpKind::Barrier { call: crate::lib_journal::op::BarrierCall::AddTable(_), .. }
            );
            self.seq_rec.unwritten_strip |= strips_unwritten || new_table;
            if style_call && sensitive {
                // only a call that changed the cell's state is a seed: one
                // that leaves it as it is changes nothing (R1 skips it)
                self.seq_rec.style_targets.extend(
                    id_targets
                        .iter()
                        .map(|t| t.0)
                        .filter(|c| !id_unchanged.contains(c) && !id_handed_off.contains(c)),
                );
            }
            if style_call {
                // net: a cell whose style is back at the Base's after this call
                // is no seed (R2 restores it, §4.4)
                if sensitive {
                    self.net_style.extend(
                        id_targets.iter().map(|t| t.0).filter(|c| !id_unchanged.contains(c) && !id_handed_off.contains(c)),
                    );
                }
                for (sheet, at) in targets.iter().map(|t| t.0) {
                    let idx = |wb: &mut Workbook, sheet| {
                        wb.worksheet_by_index(sheet).ok().and_then(|w| w.effective_cell_style_index(at.row, at.col).ok()).flatten()
                    };
                    if idx(&mut self.seq, sheet) == idx(&mut self.base_wb, self.model.sheet_id(sheet)) {
                        self.net_style.remove(&self.model.id_of((sheet, at)));
                    }
                }
            }
            if self.struct_log.is_empty() {
                self.dimension_epoch_targets.extend(id_targets.iter().map(|&(cell, _)| cell));
            }
            for &(c, content) in &id_targets {
                self.seq_rec.targets.insert(c);
                if content {
                    self.seq_rec.content_written.insert(c);
                }
            }
            self.seq_rec.dynamic_formula |= matches!(
                &input.ts_kind(),
                OpKind::Cell { call: CellCall::DynamicFormula(_), .. }
            );
        }
        (r, id_targets)
    }

    /// One op on both sides, with (i), the refusal-leaves-nothing check and
    /// the write-back invariant. Returns the sequential result.
    /// The model keeps the rows of a sheet a structural op touched only up to its window: a move that
    /// reaches past it is not drawn there (the Move fixture has no structural ops).
    pub(crate) fn past_model_window(&self, input: &OpInput) -> bool {
        matches!(input.ts_kind(), OpKind::MoveRange { range, rows, .. }
            if self.model.past_row_window(input.ts_sheet(), i64::from(range.last.row) + i64::from(*rows).max(0)))
    }

    /// An op that would open the row window while a moved cell sits past it (#910).
    pub(crate) fn opens_window_over_cell(&self, input: Option<&OpInput>) -> bool {
        self.past_window_cell && input.is_none_or(|i| matches!(i.ts_kind(), OpKind::Sheet(crate::lib_journal::op::SheetCall::Copy { .. })))
    }

    pub(crate) fn step(&mut self, input: OpInput) -> Result<(), Error> {
        // `drive` skips such a move before it gets here; a test that steps one directly must know
        assert!(!self.past_model_window(&input), "{input:?}: past the model's row window (the caller must skip it)");
        let before = state_of_journal(&self.j);
        let sheet_op = matches!(input.ts_kind(), OpKind::Sheet(_));
        // an op that closes the epoch without being a sheet op: a name op, `set_autofilter`
        // (ADR-0031 §3), a table rename (§5); the dimension predicate observes its carried marks
        // like a sheet op's
        let closes_epoch = sheet_op
            || matches!(input.ts_kind(), OpKind::Names(_) | OpKind::Table(_) | OpKind::MoveRange { .. } | OpKind::Barrier { call: crate::lib_journal::op::BarrierCall::SetAutofilter, .. });
        let model_before = (closes_epoch && self.struct_log.is_empty()).then(|| self.model.clone());
        // the header a column rename writes is a target the op's own epoch closes, so its
        // carried mark is judged after the op, not before it (#650)
        let header = match &input.ts_kind() {
            OpKind::Table(crate::lib_journal::op::TableCall::RenameColumn { table, old, .. }) if model_before.is_some() => {
                self.seq.table_header_target(table, old).map(|c| self.model.id_of(c))
            }
            _ => None,
        };
        let source_extent = match input.ts_kind() {
            // from the sequential side, not the Journal's own claim (m2 of PR #967 round 2): a too-wide
            // Journal source would pass on both sheets
            OpKind::Sheet(crate::lib_journal::op::SheetCall::Copy { source, .. }) => {
                let bytes = self.seq.to_bytes().unwrap();
                Doc::of_model(&bytes, &self.model).dimension(*source).and_then(|t| crate::CellRange::parse(&t).ok())
            }
            _ => None,
        };
        let model_pre_copy = matches!(input.ts_kind(), OpKind::Sheet(crate::lib_journal::op::SheetCall::Copy { .. })).then(|| self.model.clone());
        let names_before: Vec<String> = if sheet_op { self.seq.sheet_names().map(str::to_owned).collect() } else { Vec::new() };
        let ids_before: Vec<usize> = (0..names_before.len())
            .map(|position| self.model.sheet_id(position))
            .collect();
        let log_len = self.j.log().len();
        let doc_before = sheet_op.then(|| Doc::of_model(&self.seq.to_bytes().unwrap(), &self.model));
        let _ = self.seq.take_structural_calc();
        // ADR-0031 §6.3 (4): a copy runs on the Journal first, and the sequential side takes the
        // GUIDs the Journal logged for it
        let copy = matches!(input.ts_kind(), OpKind::Sheet(crate::lib_journal::op::SheetCall::Copy { .. }));
        let rj_first = copy.then(|| {
            let r = self.j.append(Api::Native, input.clone());
            if self.j.log().len() > log_len
                && let Some(Op::Sheet { call: crate::lib_journal::op::SheetLogged::Copy { guids, .. }, .. }) = self.j.log().last().map(|l| l.ts_op())
            {
                *self.seq.ts_guid_source_mut() = crate::workbook::GuidSource::Replay(guids.iter().cloned().collect());
            }
            r
        });
        let (rs, candidates) = self.apply_seq_with_targets(&input);
        // a cell lands past the window only for an accepted move down that ends beyond it (m1)
        if let (Ok(()), OpKind::MoveRange { range, rows, .. }) = (&rs, input.ts_kind()) {
            self.past_window_cell |= *rows > 0 && i64::from(range.last.row) + i64::from(*rows) >= i64::from(model::ROW_WINDOW);
        }
        if copy {
            let left = std::mem::take(self.seq.ts_guid_source_mut());
            assert!(
                rs.is_err() || matches!(&left, crate::workbook::GuidSource::Draw) || matches!(&left, crate::workbook::GuidSource::Replay(q) if q.is_empty()),
                "{input:?}: the sequential copy left logged GUIDs unused: {left:?}"
            );
        }
        if sheet_op && rs.is_ok() {
            let calc = self.seq.take_structural_calc();
            // A sheet op lists strips in the coordinates before the op.
            let strips = calc
                .iter()
                .flat_map(|c| c.ts_strips())
                .map(|&c| self.model.id_of(c))
                .collect();
            self.model.apply_sheet(&input, &names_before);
            if let Some(calc) = calc {
                let after = Doc::of_model(&self.seq.to_bytes().unwrap(), &self.model);
                // PR #270 round 1 m3: a sheet op loosens no predicate for the whole case
                // (a rename's rewritten formula text is `Doc::unrenamed`'s, and an added or
                // deleted appended sheet is referenced by nothing): only its strips are noted
                let loosened = self.seq_rec.structural_ops;
                self.seq_rec.note_structural(
                    doc_before.as_ref().unwrap(),
                    &after,
                    strips,
                    calc.ts_removes_calc_chain(),
                    calc.ts_needs_full_calc(),
                );
                self.seq_rec.structural_ops = loosened;
            }
        }
        // a name edit (`set_autofilter`, a name op of ADR-0031 §3) moves no cell: its strips
        // are noted like a sheet op's, against the same document (#602)
        if matches!(input.ts_kind(), OpKind::Barrier { .. } | OpKind::Names(_) | OpKind::Table(_) | OpKind::MoveRange { .. }) && rs.is_ok() && let Some(calc) = self.seq.take_structural_calc() {
            let strips = calc.ts_strips().iter().map(|&c| self.model.id_of(c)).collect();
            let doc = Doc::of_model(&self.seq.to_bytes().unwrap(), &self.model);
            let loosened = self.seq_rec.structural_ops;
            self.seq_rec.note_structural(&doc, &doc, strips, calc.ts_removes_calc_chain(), calc.ts_needs_full_calc());
            self.seq_rec.structural_ops = loosened;
        }
        // n1: under `OOXML_MUTANT=SheetMutant::*` (env default) this chart-prefix comparison is off for every `Pair` test; intended, the sheet mutants are all killed elsewhere
        let charts_before = (is_add_chart(&input) && (self.j.sheet_mutant().is_none() || self.prefix_check_under_mutant)).then(|| sheets::chart_parts(&self.j.shadow().to_bytes().unwrap()));
        let rj = match rj_first {
            Some(r) => r,
            None => self.j.append(Api::Native, input.clone()),
        };
        let mut copied_from = None;
        if copy && rs.is_ok() && self.j.log().len() > log_len {
            if let Some(Op::Sheet { call: crate::lib_journal::op::SheetLogged::Copy { guids, .. }, .. }) = self.j.log().last().map(|l| l.ts_op()) {
                self.copy_guids.insert(self.applied.len(), guids.clone());
            }
            let OpKind::Sheet(crate::lib_journal::op::SheetCall::Copy { source, position, .. }) = *input.ts_kind() else { unreachable!() };
            // the source's position before the copy, its cells' positions now
            let source_id = ids_before[source];
            let moved: Vec<Cell> = self
                .seq_rec
                .targets
                .iter()
                .chain(&self.copy_targets)
                .filter(|c| c.0 == source_id)
                .filter_map(|&c| model_pre_copy.as_ref().and_then(|m| m.pos_of(c)))
                .map(|(_, at)| self.model.id_of((position, at)))
                .collect();
            self.seq_rec.targets.extend(moved.iter().copied());
            self.copy_targets.extend(moved);
            // a source cell the session wrote is written on the copy too: the copy's cell has no
            // cache because of that write, not a strip (#792: the flag clause compares copies)
            let written: Vec<Cell> = self
                .seq_rec
                .content_written
                .iter()
                .filter(|c| c.0 == source_id)
                .filter_map(|&c| model_pre_copy.as_ref().and_then(|m| m.pos_of(c)))
                .map(|(_, at)| self.model.id_of((position, at)))
                .collect();
            self.copy_written.extend(written.iter().copied());
            self.seq_rec.content_written.extend(written);
            // an array the session wrote on the source is one on the copy (#939); everything is
            // read after the copy, with the model after it (M1 of PR #943)
            let anchors: Vec<Cell> = journal_record_in(&self.j, &self.model)
                .array_anchors
                .into_iter()
                // (a copy of a copy: the source's own anchors came from an earlier copy)
                .chain(self.copy_array_anchors.iter().copied())
                .filter(|c| c.0 == source_id)
                .filter_map(|c| self.model.pos_of(c))
                .map(|(_, at)| self.model.id_of((position, at)))
                .collect();
            self.copy_array_anchors.extend(anchors);
            // a copy has the source's extent at the copy, not the Base's (#944): the upper bound
            // starts from it
            if let Some(extent) = source_extent {
                self.copy_extents.insert(self.model.sheet_id(position), extent);
            }
            copied_from = Some((source_id, position));
        }
        if sheet_op && rs.is_ok() {
            self.sheet_accepted.insert(self.applied.len());
            if is_add_chart(&input) || !self.chart_origins.is_empty() {
                self.record_chart_origins();
            }
            use crate::lib_journal::op::SheetCall as S;
            let OpKind::Sheet(call) = &input.ts_kind() else { unreachable!() };
            let named = |n: &String| names_before.iter().position(|x| x == n);
            let affected: Vec<usize> = match call {
                S::Add { position, .. } | S::AddChart { position, .. } => {
                    vec![self.model.sheet_id((*position).min(names_before.len()))]
                }
                S::Delete { name, .. } | S::Rename { name, .. } => {
                    named(name).map(|position| ids_before[position]).into_iter().collect()
                }
                S::Move { to } => vec![ids_before[input.ts_sheet()], ids_before[*to]],
                // the copy is held to every predicate (ADR-0031 §6.2): nothing is loosened
                S::AddWorksheet | S::Copy { .. } => Vec::new(),
            };
            self.seq_rec.loosened_sheets.extend(affected.iter().copied());
            self.loosened_sheets.extend(affected);
        }
        self.applied.push(input.clone());
        match (&rs, &rj) {
            // A same-name rename or same-position move leaves no trace (J2c), nor does a name
            // call the setter takes as a no-op (ADR-0031 §2.5), nor a tab colour already as asked (§4).
            (Ok(()), Ok(_))
                if (sheet_op
                    || matches!(input.ts_kind(), OpKind::Names(_) | OpKind::Table(_) | OpKind::MoveRange { .. } | OpKind::Barrier { call: crate::lib_journal::op::BarrierCall::SetTabColor(_), .. }))
                    && self.j.log().len() == log_len => {}
            (Ok(()), Ok(_)) => {
                if let Some(model_before) = model_before {
                    let base_model = Model::identity();
                    let start = self.dimension_epoch_start.as_ref().map_or(
                        (self.base.as_slice(), &base_model),
                        |(bytes, model)| (bytes.as_slice(), model),
                    );
                    // a move's own cells are judged after it too, as the header is
                    let own: BTreeSet<Cell> = match input.ts_kind() {
                        OpKind::MoveRange { .. } => candidates.iter().map(|c| c.0).collect(),
                        _ => header.into_iter().collect(),
                    };
                    for h in &own {
                        self.dimension_epoch_targets.remove(h);
                    }
                    self.dimension_carries.observe(
                        start,
                        (&before.bytes, &model_before),
                        &self.dimension_epoch_targets,
                    );
                    let after = self.j.shadow().to_bytes().unwrap();
                    self.dimension_carries.observe(start, (&after, &self.model), &own);
                    self.dimension_epoch_targets.clear();
                    self.dimension_epoch_start = Some((after, self.model.clone()));
                }
                if matches!(input.ts_kind(), OpKind::Barrier { .. }) && !candidates.is_empty() {
                    let before = Doc::of_model(&before.bytes, &self.model);
                    let after = Doc::of_model(&self.j.shadow().to_bytes().unwrap(), &self.model);
                    self.dimension_barrier_cells.extend(
                        candidates.into_iter().map(|(cell, _)| cell).filter(|&cell| {
                            predicates::cell_differs(&before, &after, cell)
                                || after.content_differs(&before, cell, true)
                        }),
                    );
                }
                self.check_accepted(&input, &before);
                if let Some(before) = charts_before {
                    self.check_chart_over_saved_prefix(&input, &before);
                }
            }
            (Err(es), Err(JournalError::Op(ej))) => {
                assert_eq!(
                    discriminant(es),
                    discriminant(ej),
                    "{input:?}: refused with {es:?} sequentially, {ej:?} by the Journal"
                );
                assert_eq!(
                    state_of_journal(&self.j),
                    before,
                    "{input:?}: a refusal changed the Journal"
                );
            }
            _ => panic!("{input:?}: sequential {rs:?}, Journal {rj:?}"),
        }
        // after the copy's own epoch is observed: the copy takes the source's carried marks, those
        // the copy closed included (#653)
        if let (Some((source_id, position)), Some(pre)) = (copied_from, &model_pre_copy) {
            let model = &self.model;
            self.dimension_carries.copy_sheet(|c| {
                (c.0 == source_id).then(|| pre.pos_of(c)).flatten().map(|(_, at)| model.id_of((position, at)))
            });
        }
        rs
    }

    /// PR #278 round 6 m7, owner decision 4: right after an accepted `add_chart_sheet`, the
    /// Journal's new chart parts equal, byte for byte, the chart a plain sequential
    /// `Workbook` builds over `save(prefix)`, where `prefix` is a fresh Journal that ran
    /// exactly the ops (structural ones included) before the chart. The prefix's own save
    /// is held to the sequential run by oracle 1's predicates (`finish`), so a wrong prefix
    /// save cannot hide a wrong chart. `before` is the shadow's chart parts before the op.
    fn check_chart_over_saved_prefix(&mut self, input: &OpInput, before: &std::collections::BTreeMap<String, String>) {
        let upto = self.applied.len() - 1;
        let mut j = Journal::open(self.base.clone()).unwrap();
        let mut next = self.struct_log.iter().peekable();
        for (n, input) in self.applied[..upto].iter().enumerate() {
            while let Some((_, op)) = next.next_if(|(at, _)| *at <= n) {
                journal_structural(&mut j, op).expect("accepted => replays");
            }
            let _ = j.append(Api::Native, input.clone());
        }
        for (_, op) in next.take_while(|(at, _)| *at <= upto) {
            journal_structural(&mut j, op).expect("accepted => replays");
        }
        let saved = journal_save(&mut j);
        let saved_parts = sheets::chart_parts(&saved);
        let mut plain = Workbook::from_bytes(saved).unwrap();
        crate::lib_journal::op::apply_seq(&mut plain, input).expect("the prefix save accepts the chart");
        let mut expected: Vec<String> = sheets::chart_parts(&plain.to_bytes().unwrap()).into_iter().filter(|(n, _)| !saved_parts.contains_key(n)).map(|(_, x)| x).collect();
        let mut got: Vec<String> = sheets::chart_parts(&self.j.shadow().to_bytes().unwrap()).into_iter().filter(|(n, _)| !before.contains_key(n)).map(|(_, x)| x).collect();
        expected.sort();
        got.sort();
        assert!(!expected.is_empty(), "{input:?}: a chart sheet adds a chart part");
        assert!(
            got == expected,
            "the Journal's chart differs from the plain chart over save(prefix)\nops: {:#?}\n{got:#?}\n{expected:#?}",
            self.applied
        );
    }

    /// One structural op: the sequential call, recording by id the cells it
    /// stripped (white-box, by diffing the output around the call: the
    /// structural direction's record, round 8, M6), then the model. With
    /// [`STRUCTURAL_OPS`] on, the Journal runs it too and must refuse
    /// exactly when the sequential call does.
    pub(crate) fn step_structural(&mut self, op: StructOp) -> Result<(), Error> {
        let before_bytes = self.seq.to_bytes().unwrap();
        let before = Doc::of_model(&before_bytes, &self.model);
        let _ = self.seq.take_structural_calc();
        let rs = op.apply_seq(&mut self.seq);
        match &rs {
            Ok(()) => {
                let calc = self.seq.take_structural_calc().expect("an accepted op records");
                // the record is in coordinates before the op: ids by the old vectors
                let strips = calc.ts_strips().iter().map(|&c| self.model.id_of(c)).collect();
                self.struct_sheet_ids.insert(self.model.sheet_id(op.sheet));
                self.model.apply(&op);
                let after = Doc::of_model(&self.seq.to_bytes().unwrap(), &self.model);
                self.seq_rec.note_structural(
                    &before,
                    &after,
                    strips,
                    calc.ts_removes_calc_chain(),
                    calc.ts_needs_full_calc(),
                );
                self.struct_log.push((self.applied.len(), op));
            }
            // Err => byte-identical
            Err(_) => assert_eq!(
                self.seq.to_bytes().unwrap(),
                before_bytes,
                "{op:?}: a refused structural op changed the workbook"
            ),
        }
        if STRUCTURAL_OPS {
            let rj = journal_structural(&mut self.j, &op);
            match (&rs, &rj) {
                (Ok(()), Ok(())) | (Err(_), Err(_)) => {}
                _ => panic!("{op:?}: sequential {rs:?}, Journal {rj:?}"),
            }
        }
        rs
    }

    /// The Journal side's record: its log and changed set, the style seeds,
    /// the probe, and the sequential side's structural record (round 1, M1).
    /// The structural direction is "checked by id against the sequential
    /// reference's own record" on the **Journal's output**, so the sequential
    /// strips go in here. `structural_calc_chain` and `structural_full_calc`
    /// are "of the side": they come from the Journal's own `StructuralCalc`
    /// records (`log_calc_flags`: structural and splice ops in the log, sheet
    /// ops in `j.calcs`) and are asserted equal to the sequential side's.
    pub(crate) fn journal_side_record(&self, j: &Journal) -> SideRecord {
        let mut rec = journal_record_in(j, &self.model);
        // Style seeds are net (§4.4, §7.1 R3; J1g): a sensitive style call's
        // target counts only while its style differs from the Base's; a
        // write R2 reverted is not a seed, so the Journal may keep the
        // dependent's Base cache
        rec.style_targets = self.net_style.clone();
        rec.structural_ops = !self.struct_log.is_empty();
        rec.moved_ranges = j.log().iter().any(|l| matches!(l.ts_op(), Op::MoveRange { .. }));
        rec.structural_sheets = self.struct_sheet_ids.clone();
        rec.loosened_sheets = self.loosened_sheets.clone();
        rec.dimension_barrier_cells = self.dimension_barrier_cells.clone();
        rec.dimension_carries = self.dimension_carries.clone();
        rec.targets.extend(self.copy_targets.iter().copied());
        // a copy's anchors are the source's (#944)
        rec.array_anchors.extend(self.copy_array_anchors.iter().copied());
        rec.copy_extents = self.copy_extents.clone();
        rec.content_written.extend(self.copy_written.iter().copied());
        // The sequential op's record lists the cells holding a cache when it
        // ran; one an earlier write already stripped is missing (round 1, M2:
        // write A1, revert, insert a row: `OFFSET(A1,2,0)` moves, its Base
        // `<v>` is stale, and the Journal nets A1 back and may keep it). The
        // probe starts from the Base, so it adds those cells.
        rec.structural_strips = self.seq_rec.structural_strips.clone();
        // the two flags are "of the side": the Journal's own records (§4.2
        // `calc`), asserted equal to the sequential side's. The fallback is only
        // for a Journal that holds none of the ops: the hand-built record tests
        // (`by_id.rs`) pass a fresh Journal with a hand-driven sequential side.
        let logged_ops = j.log().iter().any(|l| matches!(l.ts_op(), Op::Structural { .. } | Op::Splice { .. } | Op::Sheet { .. }) || j.ts_calcs().contains_key(&l.ts_seq()));
        let (chain, full) = if logged_ops {
            let (chain, full, strips) = log_calc_flags(j, &self.model);
            assert_eq!(chain, self.seq_rec.structural_calc_chain, "the logged calcChain flag");
            assert_eq!(full, self.seq_rec.structural_full_calc, "the logged fullCalcOnLoad flag");
            // every cell the sequential op stripped is in a logged record (the
            // shadow runs under `Deferred`, so its records list at least those)
            let logged: BTreeSet<Cell> = strips.into_iter().collect();
            // (a strip on a sheet deleted since is not in any save, ADR-0031 C1: a copy deleted later)
            let alive: BTreeSet<usize> = (0..j.ts_sheets().len()).map(|i| self.model.sheet_id(i)).collect();
            let wanted: BTreeSet<Cell> = self.seq_rec.structural_strips.iter().filter(|c| alive.contains(&c.0)).copied().collect();
            assert!(
                wanted.is_subset(&logged),
                "the Journal's records lack {:?}",
                wanted.difference(&logged).collect::<Vec<_>>()
            );
            (chain, full)
        } else {
            (self.seq_rec.structural_calc_chain, self.seq_rec.structural_full_calc)
        };
        rec.structural_calc_chain = chain;
        rec.structural_full_calc = full;
        rec.dead_formula_changed = j.ts_dead_fx_changed();
        rec.carried_content = j
            .ts_carried()
            .iter()
            .filter(|(_, c)| c.ts_content_seq().is_some())
            .filter(|(k, _)| j.cell_index(k).is_some())
            .map(|(k, _)| log_test_id(j, &self.model, k.ts_sheet(), k.ts_row(), k.ts_col()))
            .collect();
        (rec.probe_strips, rec.probe_refused) = self.probe();
        if !rec.probe_refused {
            rec.structural_strips.extend(rec.probe_strips.iter().copied());
        }
        if rec.structural_ops {
            PROBE_COUNTS.with(|c| {
                let (skipped, total) = c.get();
                c.set((skipped + u32::from(rec.probe_refused), total + 1));
            });
        }
        rec
    }

    /// The probe (round 9, M1): the Base with only the log's structural
    /// ops applied in order, and the cells each stripped, by id.
    pub(crate) fn probe(&self) -> (BTreeSet<Cell>, bool) {
        model::probe_strips(&self.base, &self.probe_ops())
    }

    /// The Base for the cell-level predicates: with the case's copies taken from the probe's
    /// output (ADR-0031 C1, `Doc::with_copies`). `None` when the case has a copy and the probe
    /// refuses: it replays no barrier, so a structural op a barrier made acceptable (a thread
    /// removed before a column delete) is refused there, and a Base without the copy would call
    /// the copy's kept cells foreign (#735, as #722 for `across`).
    fn base_doc(&self) -> Option<Doc> {
        let base = Doc::of(&self.base);
        if !self.applied.iter().any(|i| matches!(i.ts_kind(), OpKind::Sheet(crate::lib_journal::op::SheetCall::Copy { .. }))) {
            return Some(base);
        }
        model::probe_doc(&self.base, &self.probe_ops()).map(|(probe, model)| base.with_copies(&probe, &model))
    }

    fn probe_ops(&self) -> Vec<model::ProbeOp> {
        // the structural ops and the accepted sheet ops, in order (`struct_log` holds
        // the number of ops applied before each structural op)
        let mut ops: Vec<model::ProbeOp> = Vec::new();
        let mut next = self.struct_log.iter().peekable();
        for (n, input) in self.applied.iter().enumerate() {
            while let Some((_, op)) = next.next_if(|(at, _)| *at <= n) {
                ops.push(model::ProbeOp::Struct(*op));
            }
            if matches!(input.ts_kind(), OpKind::Sheet(_)) && self.sheet_accepted.contains(&n) {
                ops.push(model::ProbeOp::Sheet(Box::new(input.clone())));
            }
        }
        ops.extend(next.map(|(_, o)| model::ProbeOp::Struct(*o)));
        ops
    }

    /// After an accepted sheet op: forget the chart parts that are gone, and record, for each
    /// new one, the Base cell of every point (PR #336 round 2 M1). Points keep the numbering
    /// of the range as it was when the chart was added.
    fn record_chart_origins(&mut self) {
        let parts = sheets::chart_parts(&self.seq.to_bytes().unwrap());
        self.chart_origins.retain(|name, _| parts.contains_key(name));
        let names: Vec<String> = self.seq.sheet_names().map(str::to_owned).collect();
        for (name, xml) in parts {
            if !self.chart_origins.contains_key(&name) {
                let refs = sheets::chart_cache_parts(&xml).1;
                let origin = refs.iter().map(|(f, _)| sheets::range_origin(f, &names, &self.model)).collect();
                self.chart_origins.insert(name, origin);
            }
        }
    }

    /// After an accepted op: the write-back invariant, plus R1's skip
    /// assertions — a skipped op changes no byte, takes no snapshot,
    /// tracks nothing (oracle 1 §4(a)(b)).
    pub(crate) fn check_accepted(&mut self, input: &OpInput, before: &JournalState) {
        if !last_applied(self) {
            let after = state_of_journal(&self.j);
            assert_eq!(after.bytes, before.bytes, "{input:?}: a skipped op changed bytes");
            assert_eq!(after.open, before.open, "{input:?}: a skipped op took a snapshot");
            assert_eq!(
                after.tracked, before.tracked,
                "{input:?}: a skipped op tracked a cell"
            );
        }
        self.check_written_back(input);
    }

    /// Every tracked cell that is not changed has its snapshot's node.
    fn check_written_back(&mut self, input: &OpInput) {
        for (k, differs) in self.j.tracked_differs() {
            if differs {
                continue;
            }
            let Some(snap) = self.j.snapshot_node(&k).flatten().map(tree) else {
                continue;
            };
            let (sheet, at) = index_of_key(&self.j, &k);
            let cur = self.j.shadow_mut().snapshot_cell(sheet, at).unwrap();
            let cur = cur.node().map(tree);
            assert_eq!(
                cur.as_ref(),
                Some(&snap),
                "{input:?}: {k:?} is not changed but its node is not the snapshot's"
            );
        }
    }

    /// [`Pair::finish`] without the save predicates, for a Base the
    /// predicates cannot read (a dangling shared-string index).
    pub(crate) fn finish_p_only(&self) {
        let a = project(&self.seq.to_bytes().unwrap());
        let b = project(&self.j.shadow().to_bytes().unwrap());
        if let Some(d) = first_diff(&a, &b) {
            panic!("P differs at {d}\nops: {:#?}", self.applied);
        }
    }

    /// [`Pair::finish`], then the Journal under test itself saves (J1g, PR 206
    /// m4): a Journal that went through injected faults and the recoveries
    /// that followed saves exactly what a fresh replay of the accepted ops
    /// saves, so it meets every predicate that replay met. The Journal is
    /// reset by the save.
    pub(crate) fn finish_live(&mut self) -> Outputs {
        let outs = self.finish();
        let live = journal_save(&mut self.j);
        if Some(&live) != outs.journal.as_ref() {
            panic!("the live Journal's save differs from a fresh replay of the accepted ops\nops: {:#?}", self.applied);
        }
        // C6c: a rebased shadow is what a fresh open of the output is (oracle 13's white box)
        {
            let mut fresh = Journal::open(live.clone()).expect("the output opens");
            if let Err(e) = rebase::check_shadow(&mut self.j, &mut fresh, "after the save").and_then(|()| bisim::compare(&mut self.j, &mut fresh, "after the save")) {
                panic!("the rebased shadow differs from a fresh open of the output: {e}\nops: {:#?}", self.applied);
            }
        }
        self.dimension_epoch_start = Some((live, self.model.clone()));
        self.dimension_epoch_targets.clear();
        self.dimension_carries = DimensionCarries::default();
        outs
    }

    /// P(sequential) == P(shadow), then oracle 1's validity predicates (iv)
    /// on each side's save against the Base.
    pub(crate) fn finish(&mut self) -> Outputs {
        let (charts, base, origins) = (self.applied.iter().any(is_add_chart), self.base.clone(), self.chart_origins.clone());
        self.finish_with_projection(|seq, actual| p_equal_allowing_chart_caches(seq, actual, &base, &origins, charts))
    }

    fn finish_with_projection(
        &mut self,
        compare: impl Fn(&[u8], &[u8]) -> Result<(), String>,
    ) -> Outputs {
        let seq_out = self.seq.to_bytes().unwrap();
        if let Err(d) = compare(&seq_out, &self.j.shadow().to_bytes().unwrap()) {
            panic!("P differs at {d}\nops: {:#?}", self.applied);
        }
        // with no Base for the copies the case is held to P (and the checks below that do not
        // read it): its cell-level predicates are skipped and counted (#735)
        let base_doc = self.base_doc();
        if base_doc.is_none() {
            // only after a structural op, so a held case is one of `probe_report`'s skipped (PR #757 m2)
            assert!(!self.struct_log.is_empty(), "the probe refused a case without a structural op\nops: {:#?}", self.applied);
            HELD_TO_P.with(|c| c.set(c.get() + 1));
        }
        if let Some(base_doc) = &base_doc
            && let Err(e) = predicates::check_side_with(base_doc, &seq_out, &self.seq_rec, &self.model)
        {
            panic!("sequential side: {e}\nops: {:#?}", self.applied);
        }
        let mut journal = None;
        if JOURNAL_SAVE_ENABLED {
            // A save resets the Journal under test, which the tests that call
            // `finish` go on to inspect: save a replay of the accepted ops
            // on a fresh Journal over the same Base (refusals refuse again).
            let mut j = Journal::open(self.base.clone()).unwrap();
            *j.ts_mutant_mut() = self.mutant;
            *j.ts_structural_mutant_mut() = self.struct_mutant;
            let mut next = self.struct_log.iter().peekable();
            for (n, input) in self.applied.iter().enumerate() {
                while let Some((_, op)) = next.next_if(|(at, _)| *at <= n) {
                    journal_structural(&mut j, op).expect("accepted => replays");
                }
                *j.ts_replay_guids_mut() = self.copy_guids.get(&n).cloned();
                let _ = j.append(Api::Native, input.clone());
            }
            for (_, op) in next {
                journal_structural(&mut j, op).expect("accepted => replays");
            }
            // the record first: a save empties the log
            let rec = self.journal_side_record(&j);
            let out = {
                let _g = self.journal_hook.map(crate::mutant_hooks::Guard::set);
                journal_save(&mut j)
            };
            // (iii): the two outputs have equal projections
            if let Err(d) = compare(&seq_out, &out) {
                panic!("P(sequential) != P(Journal save) at {d}\nops: {:#?}", self.applied);
            }
            if let Some(base_doc) = &base_doc
                && let Err(e) = predicates::check_side_with(base_doc, &out, &rec, &self.model)
            {
                panic!("Journal side: {e}\nops: {:#?}", self.applied);
            }
            if let Err(e) =
                predicates::p_strip_subset_in(&self.base, &out, &seq_out, &self.model)
            {
                panic!("{e}\nops: {:#?}", self.applied);
            }
            // the sequential flag is sticky per call: it is set whenever the
            // Journal's is (R3 flags less, C3a (b))
            if Doc::of(&out).full_calc_on_load() && !Doc::of(&seq_out).full_calc_on_load() {
                panic!("the Journal sets fullCalcOnLoad and the sequential side does not\nops: {:#?}", self.applied);
            }
            journal = Some(out);
        }
        Outputs {
            seq: seq_out,
            journal,
        }
    }
}

/// P(sequential) == P(actual). J3e-a, owner decisions 4 and 9 (2026-12-03): with a chart sheet
/// in the case, the chart caches may differ where the Journal keeps the Base cache of a cell
/// back at the Base (R3's net rule); nothing else of P may. The Base cache a chart point was
/// built from is looked up through the case's structural and sheet ops (`model`), so the
/// allowance stays exact after them (PR #336 M1: there is no tolerance for "a chart, then a
/// structural op").
pub(crate) fn p_equal_allowing_chart_caches(seq: &[u8], actual: &[u8], base: &[u8], origins: &sheets::ChartOrigins, charts: bool) -> Result<(), String> {
    match first_diff(&project(seq), &project(actual)) {
        Some(d) if charts => sheets::chart_output_allowance(seq, actual, base, origins).map(drop).map_err(|e| format!("{d}\n{e}")),
        d => d.map_or(Ok(()), Err),
    }
}

fn is_add_chart(input: &OpInput) -> bool {
    matches!(&input.ts_kind(), OpKind::Sheet(crate::lib_journal::op::SheetCall::AddChart { .. }))
}

/// The last logged op was applied (not skipped by R1).
pub(crate) fn last_applied(p: &Pair) -> bool {
    p.j.log().last().expect("logged").ts_applied()
}

/// Runs `ops` through a [`Pair`] and compares the projections at the end.
pub(crate) fn run(base: &[u8], ops: impl IntoIterator<Item = OpInput>) -> Pair {
    let mut p = Pair::new(base);
    for op in ops {
        let _ = p.step(op);
    }
    p.finish();
    p
}

/// This thread's cases held to P by `Pair::finish` (#735): a subset of `probe_report`'s skipped
/// ones, since a probe that refuses also skips the probe clause.
pub(crate) fn held_to_p() -> u32 {
    HELD_TO_P.with(std::cell::Cell::get)
}

/// `(skipped, total)` probe counts of this thread's cases with a structural op
/// (round 1 m1; round 2 m2). Panics when more than half of at least 20 cases
/// skipped the clause: it would be mostly off. A generated run calls it after
/// each case.
pub(crate) fn probe_report() -> (u32, u32) {
    let (skipped, total) = PROBE_COUNTS.with(std::cell::Cell::get);
    assert!(total < 20 || skipped * 2 <= total, "the probe clause is skipped in {skipped} of {total} cases ({} held to P)", held_to_p());
    (skipped, total)
}
mod rich_declared; // ADR-0039 M3 RT
mod names_dn; // ADR-0039 M3 DN

mod validation_dv; // ADR-0039 M3 DV
