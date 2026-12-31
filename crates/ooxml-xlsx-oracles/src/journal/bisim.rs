//! J3c: oracle 13 generated (ADR-0024 Test oracle 13, §10.1, §10.2). Bisimulation
//! after a save: run a first session L1 on a Journal and save it; open the
//! output as a second Journal J2; run the same second session L2 on both. The
//! refusals (variant and message), the normalized reads over the used range plus
//! one row and one column before and after L2, the next outputs (in P and in
//! bytes) and, white-box, the census, the row index and the dependents of every
//! cell read are equal.
//!
//! The shadow is rebased in place after a save (C6; ADR-0029: the only path), so
//! the comparison is C6's gate.

use proptest::prelude::*;

use super::fixtures::oracle_workbook;
use super::normalized::{Grid, first_diff_grid};
use super::oracle1::{FaultQueue, Step, Tally, drive, paired_case_s, Case};
use super::*;
use crate::UsedRange;
use crate::lib_journal::commit::SaveMutant;

fn cases() -> u32 {
    crate::journal::case_count("OOXML_J3C_CASES", 256)
}

/// The sheets of every fixture (`Sheet1`, `Sheet2`).
const SHEETS: usize = 2;

/// Reads over the used range of each sheet plus one row and one column (the
/// larger of the two Journals' ranges), by position, and the extents.
fn read_all(j: &mut Journal, dims: &[(u32, u32); SHEETS], scan: &[Vec<u32>]) -> Grid {
    let mut out = Vec::new();
    for (sheet, &(_, cols)) in dims.iter().enumerate() {
        for &row in &scan[sheet] {
            for col in 0..cols {
                let p = CellIndex { row, col };
                let c = j.read_normalized(sheet, p).map_err(|e| format!("{e:?}"));
                out.push(((sheet, p), c));
            }
        }
    }
    out
}

/// Rows below this are compared position by position. Past it only the rows that hold a cell in
/// either Journal (and the row after the used range) are: a cell at the last row of the sheet
/// (ADR-0041's moves) would otherwise make `read_all` hold a million rows of reads, GBs of memory.
/// Every fixture and generated case of the other oracles stays under it, so they compare in full.
const DENSE_ROWS: u32 = 4096;

/// Relies on `extent` having settled both Journals (`used_range` runs `settle()`) before this reads the shadow.
fn scan_rows(live: &mut Journal, j2: &mut Journal, sheet: usize, rows: u32) -> Result<Vec<u32>, String> {
    let mut at: BTreeSet<u32> = (0..rows.min(DENSE_ROWS)).collect();
    if rows > DENSE_ROWS {
        at.insert(rows - 1);
        for j in [live, j2] {
            let ws = j.shadow_mut().worksheet_by_index(sheet).map_err(|e| format!("rows of sheet {sheet}: {e:?}"))?;
            let nums = ws.row_numbers().map_err(|e| format!("rows of sheet {sheet}: {e:?}"))?;
            at.extend(nums.map(|r| r - 1));
        }
    }
    Ok(at.into_iter().collect())
}

fn extent(j: &mut Journal, sheet: usize) -> String {
    format!(
        "{:?} {:?}",
        j.used_range(sheet, UsedRange::Stored).map_err(|e| format!("{e:?}")),
        j.used_range(sheet, UsedRange::Values).map_err(|e| format!("{e:?}"))
    )
}

fn dims_of(j: &mut Journal, sheet: usize) -> (u32, u32) {
    match j.used_range(sheet, UsedRange::Stored) {
        Ok(Some(r)) => (r.last.row + 2, r.last.col + 2),
        _ => (2, 2),
    }
}

/// The derived state a later refusal or strip reads, for a cell by position:
/// its census entry, `vm` membership, row index entry and dependents.
fn derived_at(j: &mut Journal, sheet: usize, at: CellIndex) -> String {
    let wb = j.shadow_mut();
    let part = wb.ts_sheets()[sheet].ts_part().clone().unwrap();
    let fcell = wb
        .ts_census()
        .at(sheet, at)
        .and_then(|f| wb.ts_census().get(f))
        .map(|c| format!("{c:?}"));
    let vm = wb.ts_census().ts_vm_cells().contains(&(sheet, at));
    let located = wb
        .ts_indexes()
        .get(&sheet)
        .map(|i| format!("{:?}", i.locate(&part, at)));
    let mut cells: Vec<String> = wb
        .compute_dependents(sheet, at)
        .ts_cells()
        .iter()
        .map(|(s, c)| format!("{s}!{c}"))
        .collect();
    cells.sort();
    format!("{fcell:?} {vm} {located:?} {cells:?}")
}

/// Compares the two Journals' reads and derived state; `Err` names the first
/// difference.
pub(super) fn compare(live: &mut Journal, j2: &mut Journal, when: &str) -> Result<(), String> {
    let mut dims = [(0, 0); SHEETS];
    let sheets = live.ts_sheets().len().min(SHEETS);
    for (s, d) in dims.iter_mut().enumerate().take(sheets) {
        let (a, b) = (extent(live, s), extent(j2, s));
        if a != b {
            return Err(format!("{when}: used range of sheet {s}: {a} != {b}"));
        }
        let (x, y) = (dims_of(live, s), dims_of(j2, s));
        *d = (x.0.max(y.0), x.1.max(y.1));
    }
    let scan = dims
        .iter()
        .enumerate()
        .map(|(s, d)| scan_rows(live, j2, s, d.0).map_err(|e| format!("{when}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let (a, b) = (read_all(live, &dims, &scan), read_all(j2, &dims, &scan));
    if let Some(d) = first_diff_grid(&a, &b) {
        return Err(format!("{when}: normalized read {d}"));
    }
    for (sheet, &(_, cols)) in dims.iter().enumerate() {
        for &row in &scan[sheet] {
            for col in 0..cols {
                let p = CellIndex { row, col };
                let (x, y) = (derived_at(live, sheet, p), derived_at(j2, sheet, p));
                if x != y {
                    return Err(format!("{when}: derived state of {sheet}!{p}: {x} != {y}"));
                }
            }
        }
    }
    let (x, y) = (dirty_parts(live), dirty_parts(j2));
    if x != y {
        return Err(format!("{when}: dirty parts {x:?} != {y:?}"));
    }
    let (x, y) = (whole_state(live), whole_state(j2));
    if x != y {
        let at = x.iter().zip(&y).position(|(a, b)| a != b).unwrap_or(x.len().min(y.len()));
        return Err(format!("{when}: {} differs: {:?} != {:?}", STATE_NAMES.get(at).unwrap_or(&"state"), x.get(at), y.get(at)));
    }
    let (x, y) = (live.shadow().__index_fingerprint(), j2.shadow().__index_fingerprint());
    if x != y {
        return Err(format!("{when}: index fingerprint {x:?} != {y:?}"));
    }
    Ok(())
}

/// Every part the shadow has parsed whose tree holds a dirty node (the save
/// must clear them all, C6: worksheets, shared strings, styles, workbook).
pub(super) fn dirty_parts(j: &mut Journal) -> Vec<String> {
    let pkg = &j.shadow().ts_pkg();
    let mut names: Vec<String> = pkg.part_names().map(str::to_owned).collect();
    names.sort();
    names.retain(|n| pkg.parsed_part(n).is_some_and(|d| d.root().subtree_dirty()));
    names
}

const STATE_NAMES: [&str; 10] = [
    "census cells",
    "census positions",
    "vm cells",
    "implicit references and block",
    "dependency graph",
    "shared-string reverse lookup",
    "Base counts",
    "shared-string cache",
    "removed sheet ids",
    "id vectors",
];

/// The state a later edit reads that no cell read shows: the whole census, the
/// whole dependency graph, the shared-string registry's reverse lookup, the
/// Base counts, the deleted sheet ids and the per-sheet id vectors. Cells are
/// named by position, not by formula id (a fresh open numbers them densely).
fn whole_state(j: &mut Journal) -> Vec<String> {
    let ids: Vec<_> = (0..j.ts_sheets().len()).map(|i| j.sheet_id(i)).collect();
    let axes: Vec<String> = ids.iter().map(|id| format!("{:?} {:?}", j.ts_rows().get(id).map(|a| a.len()), j.ts_cols().get(id).map(|a| a.len()))).collect();
    let (base_counts, base_sst) = (format!("{:?}", j.ts_base_counts()), format!("{:?}", j.ts_base_sst()));
    let wb = j.shadow();
    let c = &wb.ts_census();
    let mut cells: Vec<String> = c.alive().map(|(_, f)| format!("{f:?}")).collect();
    cells.sort();
    let mut positions: Vec<String> = c.ts_by_pos().iter().map(|(&(s, at), &fid)| format!("{s}!{at} -> {}", c.get(fid).map_or("dead".to_owned(), |f| format!("{}!{}", f.ts_sheet(), f.ts_at())))).collect();
    positions.sort();
    let mut vm: Vec<String> = c.ts_vm_cells().iter().map(|(s, at)| format!("{s}!{at}")).collect();
    vm.sort();
    let mut implicit: Vec<_> = c.ts_implicit_references().iter().copied().collect();
    implicit.sort();
    vec![
        format!("{cells:?}"),
        format!("{positions:?}"),
        format!("{vm:?}"),
        format!("{implicit:?} {:?} {}", c.ts_block(), c.ts_bx_any()),
        format!("{:?}", wb.ts_graph().as_ref().map(|g| g.dump(c))),
        format!("{:?}", wb.ts_registries().ts_strings().as_ref().map(|s| s.lookup_dump())),
        format!("{base_counts} {base_sst}"),
        format!("{:?}", wb.ts_shared_strings()),
        format!("{:?}", wb.ts_removed_sheet_ids()),
        format!("{axes:?}"),
    ]
}

thread_local! {
    /// `(accepted, refused, accepted structural, accepted sheet ops, sheet draws with nothing to do, refused sheet ops)` of L2 steps on this thread.
    static COVER: std::cell::Cell<[u32; 6]> = const { std::cell::Cell::new([0; 6]) };
}

/// The counts of [`COVER`] so far on this thread (DT-8 reads deltas of it).
pub(super) fn covered() -> [u32; 6] {
    COVER.with(std::cell::Cell::get)
}

fn cover(i: usize) {
    COVER.with(|c| {
        let mut v = c.get();
        v[i] += 1;
        c.set(v);
    });
}

fn apply(j: &mut Journal, step: &Step) -> Result<(), String> {
    match step {
        Step::Op(op) => j.append(Api::Native, op.clone()).map(drop),
        Step::Structural(s) => journal_structural(j, s),
        Step::Sheet(_) => unreachable!("`bisimulate` resolves a sheet step to an op first"),
    }
    .map_err(|e| format!("{e:?}"))
}

/// A sheet step as the call against the sheets `live` holds now (`None`: nothing to do, as in `drive`).
fn resolve(live: &Journal, step: &Step) -> Option<Step> {
    match step {
        Step::Sheet(g) => {
            g.input(live).map(Step::Op)
        }
        s => Some(s.clone()),
    }
}

/// Oracle 13 over a saved `live` and the L2 `steps`. `skip_on_j2` is the
/// harness's own mutant: it drops that L2 step on J2 only.
pub(super) fn bisimulate(
    live: &mut Journal,
    steps: &[Step],
    skip_on_j2: Option<usize>,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let _twins = crate::comments::threads::StateGuids::on();
    let ids_of = |j: &Journal| (0..j.ts_sheets().len()).map(|i| (j.sheet_id(i), j.shadow().ts_sheets()[i].ts_name().clone())).collect::<Vec<_>>();
    let ids_before = ids_of(live);
    let out1 = live.save().map_err(|e| format!("save of L1: {e:?}"))?;
    // a save keeps every sheet's id (§10.1): the id vector is not reordered or rebuilt
    let ids_after = ids_of(live);
    if ids_before != ids_after {
        return Err(format!("sheet ids changed over the save: {ids_before:?} != {ids_after:?}"));
    }
    let mut j2 = Journal::open(out1.clone()).map_err(|e| format!("open of the output: {e:?}"))?;
    // C6c: field by field, the live shadow is a fresh open of the output. First: `compare` below
    // reads through both shadows and builds their memos.
    super::rebase::check_shadow(live, &mut j2, "before L2")?;
    compare(live, &mut j2, "before L2")?;
    for (i, step) in steps.iter().enumerate() {
        let is_sheet = matches!(step, Step::Sheet(_));
        // both sides run the one call, drawn against the (equal) sheets they hold
        let Some(step) = &resolve(live, step) else {
            cover(4);
            continue;
        };
        let a = apply(live, step);
        let b = if skip_on_j2 == Some(i) { a.clone() } else { apply(&mut j2, step) };
        if is_sheet {
            cover(if a.is_ok() { 3 } else { 5 });
        }
        match (&a, step) {
            (Ok(()), Step::Structural(_)) => cover(2),
            (Ok(()), _) => cover(0),
            (Err(_), _) => cover(1),
        }
        if a != b {
            return Err(format!("refusals of {step:?}: {a:?} != {b:?}"));
        }
    }
    compare(live, &mut j2, "after L2")?;
    let (a, b) = (live.save().map_err(|e| format!("{e:?}")), j2.save().map_err(|e| format!("{e:?}")));
    match (a, b) {
        (Ok(a), Ok(b)) => {
            if let Some(d) = first_diff(&project(&a), &project(&b)) {
                return Err(format!("the next outputs differ in P at {d}"));
            }
            if a != b {
                return Err("the next outputs differ in bytes".into());
            }
            Ok((out1, a))
        }
        (a, b) => Err(format!("the next saves: {:?} != {:?}", a.map(drop), b.map(drop))),
    }
}

pub(super) fn run_case(l1: &Case, l2: &Case, mutant: Option<SaveMutant>, skip: Option<usize>) -> Result<(), String> {
    let mut tally = Tally::default();
    tally.mutant = mutant;
    let mut p = drive(l1, &mut tally, &mut FaultQueue::new());
    bisimulate(&mut p.j, &super::oracle1::steps_of(l2), skip)
        .map(drop)
        .map_err(|e| format!("{e}\nL1: {l1:#?}\nL2: {l2:#?}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 13 over oracle 1's generator.
    #[test]
    fn bisimulation_after_a_save((l1, l2) in paired_case_s(false)) {
        if let Err(e) = run_case(&l1, &l2, None, None) { panic!("{e}"); }
        super::rebase::print_tally("oracle13");
    }

    /// The same over the structural generator (position-dependent fixtures).
    #[test]
    fn bisimulation_after_a_save_with_structural_ops((l1, l2) in paired_case_s(true)) {
        if let Err(e) = run_case(&l1, &l2, None, None) { panic!("{e}"); }
        super::rebase::print_tally("oracle13s");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 13 with the full rebuild forced on every save (ADR-0029 §5, R1).
    #[test]
    fn bisimulation_with_the_full_rebuild_forced((l1, l2) in paired_case_s(false)) {
        let _g = super::rebase::force_full();
        if let Err(e) = run_case(&l1, &l2, None, None) { panic!("{e}"); }
        super::rebase::print_tally("oracle13 forced full");
    }

    /// The same over the structural generator.
    #[test]
    fn bisimulation_with_the_full_rebuild_forced_with_structural_ops((l1, l2) in paired_case_s(true)) {
        let _g = super::rebase::force_full();
        if let Err(e) = run_case(&l1, &l2, None, None) { panic!("{e}"); }
        super::rebase::print_tally("oracle13s forced full");
    }
}

// ---- fixed cases ----

fn run_ops(j: &mut Journal, ops: &[OpInput]) {
    for op in ops {
        j.append(Api::Native, op.clone()).unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    }
}

pub(super) fn steps(ops: &[OpInput]) -> Vec<Step> {
    ops.iter().cloned().map(Step::Op).collect()
}

/// Round 7 M1: session 1 sets `A1` 5 then 6 and saves; L2 writes 7 then 6.
/// The next output is the first output, byte for byte (the write-back restores it).
#[test]
fn m1_a_saved_cell_written_and_back_in_the_second_session() {
    let mut live = Journal::open(oracle_workbook("A1:C5")).unwrap();
    run_ops(&mut live, &[num("A1", 5.0), num("A1", 6.0)]);
    let (first, next) = bisimulate(&mut live, &steps(&[num("A1", 7.0), num("A1", 6.0)]), None).unwrap();
    assert!(next == first, "M1: L2 is a net no-op");
}

/// Round 8 M4: session 1 writes `A1` and `A3` and saves; L2 writes `A5` (later
/// in the same part, a clean node whose span the save moved) and back.
#[test]
fn m4_a_later_clean_node_written_and_back_in_the_second_session() {
    let mut live = Journal::open(oracle_workbook("A1:C5")).unwrap();
    run_ops(&mut live, &[num("A1", 6.0), num("A3", 4.5)]);
    let (first, next) = bisimulate(&mut live, &steps(&[num("A5", 8.0), formula("A5", "1+1")]), None).unwrap();
    assert!(next == first, "M4: L2 is a net no-op");
}

/// A refusal in L2 is the same refusal on both.
#[test]
fn a_refusal_is_the_same_refusal_after_a_save() {
    let mut live = Journal::open(oracle_workbook("A1:C5")).unwrap();
    run_ops(&mut live, &[num("A1", 6.0)]);
    let bad = c1("A1", CellCall::Formula(String::new()));
    bisimulate(&mut live, &steps(&[bad, num("A2", 1.0)]), None).unwrap();
}

// ---- mutants of the comparison itself ----

/// PR #908 round 1 M1: past `DENSE_ROWS` the rows holding a cell are still compared.
fn past_dense(a: Option<f64>, b: Option<f64>) -> Result<(), String> {
    let mut js = [a, b].map(|v| {
        let mut j = Journal::open(oracle_workbook("A1:C5")).unwrap();
        run_ops(&mut j, &[num("A6000", 1.0)]);
        if let Some(v) = v {
            run_ops(&mut j, &[num("A5000", v)]);
        }
        j
    });
    let [x, y] = &mut js;
    compare(x, y, "t")
}

#[test]
fn rows_past_the_dense_limit_agree_when_equal() {
    past_dense(Some(1.0), Some(1.0)).unwrap();
}

#[test]
fn rows_past_the_dense_limit_with_different_values_differ() {
    assert!(past_dense(Some(1.0), Some(2.0)).is_err());
}

#[test]
fn rows_past_the_dense_limit_with_a_one_sided_cell_differ() {
    assert!(past_dense(Some(1.0), None).is_err());
}

/// A live-side save mutant the bisimulation must see, on a first session that
/// touches both sheets, a string, a style and a delete.
pub(super) fn saved_with(m: SaveMutant, l2: &[OpInput]) -> Result<(Vec<u8>, Vec<u8>), String> {
    use crate::lib_journal::op::{DeleteMode, SheetCall};
    let mut live = Journal::open(oracle_workbook("A1:C5")).unwrap();
    *live.ts_mutant_mut() = Some(m);
    crate::mutant_env::own();
    let sheet = |call| OpInput::ts_new(0, OpKind::Sheet(call));
    run_ops(
        &mut live,
        &[
            num("A1", 6.0),
            c1("B3", CellCall::String("new".into())),
            sheet(SheetCall::Add { name: "Extra".into(), position: 2, id: None }),
            sheet(SheetCall::Delete { name: "Extra".into(), mode: DeleteMode::Lenient }),
        ],
    );
    bisimulate(&mut live, &steps(l2), None)
}

/// Round 1 m1 (PR #280): a styles or shared-strings part left dirty after the
/// save is seen although the worksheets are clean (and the bytes agree).
#[test]
fn a_dirty_styles_part_after_a_save_is_seen() {
    let r = saved_with(SaveMutant::DirtyNonSheetParts, &[]);
    assert!(r.as_ref().is_err_and(|e| e.contains("dirty")), "{:?}", r.map(drop));
    saved_with(SaveMutant::NoR2, &[]).ok();
}

/// PR #280 round 1 m2: the whole census, the whole dependency graph and the
/// shared-string reverse lookup are compared, not only the grid's cells or the
/// output bytes. Each stale entry lies outside the grid (or in no output) and the
/// second session writes nothing.
#[test]
fn stale_derived_state_outside_the_grid_is_seen() {
    for (m, what) in [
        (SaveMutant::StaleCensusPosition, "census"),
        (SaveMutant::StaleGraphEdge, "dependency graph"),
        (SaveMutant::StaleSstLookup, "shared-string"),
    ] {
        let r = saved_with(m, &[]);
        assert!(r.as_ref().is_err_and(|e| e.contains(what)), "{m:?}: {:?}", r.map(drop));
    }
}

/// PR #270 round 2 m5: the deleted sheet ids of session 1 are not carried over
/// the save. A fixed case: L1 adds and deletes a sheet, L2 adds one.
#[test]
fn stale_removed_sheet_ids_after_a_save_are_seen() {
    use crate::lib_journal::op::SheetCall;
    let add = OpInput::ts_new(0, OpKind::Sheet(SheetCall::Add { name: "Again".into(), position: 2, id: None }));
    let r = saved_with(SaveMutant::StaleRemovedSheetIds, std::slice::from_ref(&add));
    assert!(r.as_ref().is_err_and(|e| e.contains("sheet ids")), "{:?}", r.map(drop));
    // the unmutated Journal passes the same case
    let r = saved_with(SaveMutant::NoR2, &[add]);
    assert!(r.is_ok(), "{:?}", r.map(drop));
}

/// PR #270 round 2 m6: the Journal's `SheetId` vector keeps its order over a
/// save. Seen by oracle 13's before/after comparison of each sheet's id.
#[test]
fn a_reversed_sheet_id_vector_after_a_save_is_seen() {
    let r = saved_with(SaveMutant::ReversedSheetIds, &[]);
    assert!(r.as_ref().is_err_and(|e| e.contains("sheet ids")), "{:?}", r.map(drop));
    let mut j = Journal::open(oracle_workbook("A1:C5")).unwrap();
    let before: Vec<_> = (0..2).map(|i| j.sheet_id(i)).collect();
    run_ops(&mut j, &[num("A1", 6.0)]);
    j.save().unwrap();
    let after: Vec<_> = (0..2).map(|i| j.sheet_id(i)).collect();
    assert_eq!(before, after, "the ids keep their sheets");
    *j.ts_mutant_mut() = Some(SaveMutant::ReversedSheetIds);
    crate::mutant_env::own();
    run_ops(&mut j, &[num("A1", 7.0)]);
    j.save().unwrap();
    assert_ne!(before, (0..2).map(|i| j.sheet_id(i)).collect::<Vec<_>>());
}

/// PR #629 m2: oracle 13's own check on the R2 path. A save that keeps the old package
/// (`RebaseKeepsOldPackage`: its original and spans stay the shadow's) is not a fresh open
/// of the output, and the bisimulation's comparison (not the save) says so.
#[test]
fn a_kept_shadow_is_not_a_fresh_open() {
    let ops = [num("A1", 6.0), c1("B3", CellCall::String("new".into())), formula("A3", "A1+1")];
    let mut live = Journal::open(oracle_workbook("A1:C5")).unwrap();
    *live.ts_mutant_mut() = Some(SaveMutant::RebaseKeepsOldPackage);
    crate::mutant_env::own();
    run_ops(&mut live, &ops);
    let r = bisimulate(&mut live, &[], None);
    assert!(r.as_ref().is_err_and(|e| !e.starts_with("save of L1") && !e.starts_with("open of the output")), "RebaseKeepsOldPackage survived the bisimulation: {:?}", r.map(drop));
    let mut ok = Journal::open(oracle_workbook("A1:C5")).unwrap();
    run_ops(&mut ok, &ops);
    bisimulate(&mut ok, &[], None).unwrap();
}

/// A divergence the oracle must see: J2 misses one L2 op (the harness's own
/// switch). The next outputs or the reads differ.
#[test]
fn a_dropped_l2_op_on_one_side_is_seen() {
    let mut live = Journal::open(oracle_workbook("A1:C5")).unwrap();
    run_ops(&mut live, &[num("A1", 6.0)]);
    let r = bisimulate(&mut live, &steps(&[num("A2", 99.0)]), Some(0));
    assert!(r.is_err(), "a skipped op on J2 went unseen: {:?}", r.map(drop));
}

/// The generators reach what the oracle is about: accepted and refused L2 ops,
/// accepted structural ones in L2, and a second session after a non-empty first.
#[test]
fn the_generators_reach_refusals_and_structural_ops_in_the_second_session() {
    if crate::journal::skip_in_pr("the_generators_reach_refusals_and_structural_ops_in_the_second_session") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut non_empty_l1 = 0;
    for structural in [false, true] {
        let s = paired_case_s(structural);
        let sheet_before = COVER.with(std::cell::Cell::get)[3];
        for _ in 0..60 {
            let (l1, l2) = s.new_tree(&mut runner).unwrap().current();
            let mut tally = Tally::default();
            let mut p = drive(&l1, &mut tally, &mut FaultQueue::new());
            non_empty_l1 += usize::from(!p.j.log().is_empty());
            bisimulate(&mut p.j, &super::oracle1::steps_of(&l2), None).unwrap();
        }
        // each generator's second session runs sheet ops on both sides (none is filtered out)
        let sheet_ok = COVER.with(std::cell::Cell::get)[3] - sheet_before;
        assert!(sheet_ok > 0, "structural={structural}: no accepted sheet op in the second sessions");
    }
    let [ok, refused, structural_ok, sheet_ok, _, sheet_refused] = COVER.with(std::cell::Cell::get);
    assert!(ok > 100 && refused > 10 && structural_ok > 5 && non_empty_l1 > 100, "{ok} {refused} {structural_ok} {non_empty_l1}");
    // J2e: the second session runs sheet ops on both sides (none is filtered out)
    assert!(sheet_ok > 5 && sheet_refused > 0, "sheet ops in L2: {sheet_ok} accepted, {sheet_refused} refused");
}
