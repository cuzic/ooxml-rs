//! Decision tables DT-7, DT-8 and DT-9 (issue #739, item 4). Same shape as `table.rs`: one row is a
//! fixed case plus what it must do, and the oracle's own entry point (`check_compaction`,
//! `bisimulate` / `run_case`, `law_case`) judges it. They stand in, on a pull request, for the
//! generated tests that will be skipped there: the oracle properties (7, 13, 2) and the mutant
//! kills of the generators in `compaction.rs`, `bisim.rs`, `normalized.rs` and `rebase.rs`.
//!
//! The mutant rows are shrunk draws of the generators' own deterministic loops
//! (`TestRunner::deterministic()`, `--all-features`, first draw the mutant fails, then proptest's
//! `simplify`/`complicate` walk with "the mutant fails and the unmutated run passes" as the
//! predicate), frozen as rows.

use super::*;
use crate::lib_journal::commit::SaveMutant;
use crate::lib_journal::op::{Field, StyleGroup};
use super::super::bisim::{bisimulate, covered, run_case};
use crate::worksheet::CellValue;
use super::super::compaction::{cell_keys, check_compaction, session_two};
use super::super::normalized::law_case_with;
use crate::lib_journal::normalized::NormMutant;

fn w(r: u32, c: u32) -> Where {
    Where::Grid(r, c)
}

fn num(wh: Where, n: f64) -> GenOp {
    GenOp::Content(wh, Value::Lit(Lit::Number(n)))
}

fn lit(wh: Where, l: Lit) -> GenOp {
    GenOp::Content(wh, Value::Lit(l))
}

const O: Fx = Fx::Oracle("A1:C5");

// ---- DT-7 echo_compaction ---------------------------------------------------------------

/// What session 2 did to the echo session 1 left on a key (ADR-0024 §6.1, J3a (a)(b)).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Echo7 {
    /// The record's own `seq` is still the key's echo.
    Same,
    /// A later write to the key gave it a newer echo.
    Replaced,
    /// No echo is left (id death, or a structural op that rewrote the formula's text).
    Gone,
}
use Echo7::{Gone, Replaced, Same};

/// `session_two`'s op number `b % 6`.
const S2_OPS: [&str; 6] = ["number", "font", "delete_row", "insert_row", "unrelated", "fill"];

/// The echo session 1 leaves: a Content echo on `A2`, a font-group echo on `A2`, a Content echo
/// on the formula `E1 = B5*2`.
const STATES: [&str; 3] = ["number", "font", "formula"];

/// `WANT[state][s2 op]`, each cell read against ADR-0024 (not frozen from a run):
/// - same key, same group: written again, so the echo is the new write (§6.1 "an echo ends when
///   its key is written again (per style group, §4.3)"; J1d (a));
/// - another group of the same cell (number vs font, fill vs font): no end ("a later write to one
///   group does not end the echo of another", J1d (a), F3);
/// - `delete_row` of the key's row: id death ends it (§6.1); `insert_row` at that row moves the id,
///   it does not kill it, so the echo follows the id (J2 notes, `a_record_ends_by_id_death`), except
///   that the formula `B5*2` is rewritten to `B6*2` by the insert: a structural op that rewrites a
///   formula's text ends the echo of a record too (J3a (b), owner decision 2026-12-02);
/// - an unrelated write (`J21`) ends nothing.
const WANT7: [[Echo7; 6]; 3] = [
    //  number    font     delete  insert  unrelated  fill
    [Replaced, Same, Gone, Same, Same, Same],
    [Same, Replaced, Gone, Same, Same, Same],
    [Replaced, Same, Gone, Gone, Same, Same],
];

fn state7(s: usize) -> (Vec<GenOp>, &'static str, Field) {
    let font = Field::Style(StyleGroup::Font);
    match s {
        0 => (vec![num(w(1, 0), 7.0)], "A2", Field::Content),
        1 => (vec![GenOp::Style(w(1, 0), StyleK::Font(true))], "A2", font),
        _ => (vec![lit(w(0, 4), Lit::Formula("B5*2"))], "E1", Field::Content),
    }
}

fn run7(name: &str, ops: &[GenOp], key: Option<(&str, Field)>, s2: &[(u8, u8)], want: Option<Echo7>) {
    let case = Case { fx: O, ops: ops.to_vec(), fault: None };
    let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
    assert_eq!(p.j.log().len(), ops.len(), "{name}: session 1 is accepted whole");
    if let Some((a1, field)) = key {
        let key = p.j.field_key(0, at(a1), field);
        let q = p.j.echo_seq(&key).unwrap().unwrap_or_else(|| panic!("{name}: session 1 left no echo"));
        let ks = cell_keys(&p.j);
        p.j.save().unwrap();
        assert_eq!(p.j.echo_seq(&key).unwrap(), Some(q), "{name}: J3a (a): a live echo survives the save");
        let n = p.j.log().len();
        session_two(&mut p.j, &ks, s2);
        assert_eq!(p.j.log().len(), n + s2.len(), "{name}: every session-2 op is accepted");
        let got = match p.j.echo_seq(&key).unwrap() {
            Some(s) if s == q => Same,
            Some(s) => {
                assert!(s > q, "{name}: the new echo is later");
                Replaced
            }
            None => Gone,
        };
        assert_eq!(Some(got), want, "{name}: echo after session 2");
        // the second save compacts and keeps what is live; a rebuild finds the same
        let live = p.j.echo_seq(&key).unwrap();
        p.j.save().unwrap();
        assert_eq!(p.j.echo_seq(&key).unwrap(), live, "{name}: the second save keeps the echo as it is");
        p.j.rebuild().unwrap();
        assert_eq!(p.j.echo_seq(&key).unwrap(), live, "{name}: a replay finds the same echo");
    }
    check_compaction(&case, s2, None).unwrap_or_else(|e| panic!("{name}: oracle 7: {e}"));
}

/// Rows: states (3) x session-2 ops (6) in full (the two axes that decide the outcome: which
/// group the op touches and whether it kills or moves the id), plus the empty session 1 against
/// the two ops that need a key to be a no-op for (a delete, a write): 20 rows. `a = 0` picks the
/// first key `session_two` knows, which is the one session 1 wrote.
#[test]
fn dt7_echo_compaction() {
    let mut n = 0;
    for (s, sname) in STATES.iter().enumerate() {
        let (ops, a1, field) = state7(s);
        for (b, oname) in S2_OPS.iter().enumerate() {
            run7(&format!("dt7/{sname}/{oname}"), &ops, Some((a1, field)), &[(0, b as u8)], Some(WANT7[s][b]));
            n += 1;
        }
    }
    // nothing to echo: session 2 on a Journal with no keys (`session_two` falls back to a cell
    // from the numbers), then the same save/replay checks
    for b in [0u8, 2] {
        run7(&format!("dt7/none/{}", S2_OPS[usize::from(b)]), &[], None, &[(3, b)], None);
        n += 1;
    }
    assert_eq!(n, 20);
}

/// Mutant rows: (mutant, ops, session 2). Shrunk first kills of
/// `generated_cases_kill_fold_and_replay_mutants`'s loop (and, for `SaveKeepsEndedRecord`, of the
/// same loop over `case_s`): the unmutated run passes, the mutated one fails `check_compaction`.
type S2 = Vec<(u8, u8)>;

fn dt7_mutants() -> Vec<(SaveMutant, Vec<GenOp>, S2)> {
    let rev = |i| GenOp::Content(Where::Hot(i), Value::Revert);
    vec![
        // a live echo before a save: the fold of the origins at compaction drops it
        (SaveMutant::FoldOriginsAtCompaction, vec![rev(0)], vec![]),
        // a replay after the save rebuilds the keys from the records
        (SaveMutant::ReplayDropsRecords, vec![rev(0)], vec![]),
        // session 2 writes (a, b) = (0, 0): the first key's cell again; compaction drops the
        // records of the keys that session 2 left alone
        (SaveMutant::DropRecordsAtCompaction, vec![rev(0), rev(0), rev(1)], vec![(0, 0)]),
        // session 2 deletes a row (b % 6 = 2) of a key: an ended record is dropped at the next save
        (SaveMutant::SaveKeepsEndedRecord, vec![GenOp::SharedBait, rev(0), rev(2), rev(0), rev(0)], vec![(123, 104)]),
    ]
}

#[test]
fn dt7_mutant_rows() {
    for (m, ops, s2) in dt7_mutants() {
        let case = Case { fx: O, ops, fault: None };
        check_compaction(&case, &s2, None).unwrap_or_else(|e| panic!("{m:?}: the unmutated run: {e}"));
        assert!(check_compaction(&case, &s2, Some(m)).is_err(), "{m:?} survived its row");
    }
}

// ---- DT-8 second_session_bisim ----------------------------------------------------------

/// DT-8 backs oracle 13 (ADR-0024 §10.1, §10.2, Test oracle 13; ADR-0029 §1, §5): run a first
/// session L1 and save; open the output as a second Journal; run the same second session L2 on
/// both; every refusal, read and next output agrees. `bisimulate` is the oracle, and the row also
/// pins what the rebase did (`outcomes()` is the number of saves the core rebased, `full_outcomes()`
/// those among them that took the full rebuild, ADR-0029 §1/§5) and what L2's steps did
/// (`bisim::covered()`: accepted, refused, accepted structural, accepted sheet ops, sheet draws
/// with nothing to do, refused sheet ops), the two things `the_generators_reach_rebased_saves` and
/// `the_generators_reach_refusals_and_structural_ops_in_the_second_session` count over generated cases.
///
/// Axes: L1 (7: empty, a number, a formula and a font, a string, a row delete, a sheet added and
/// deleted, a dynamic array) x L2 (6: a write and its write-back, a refused write, a row insert,
/// a style, a sheet rename, a formula) x save mode (default, forced full). 15 rows, pairwise:
/// row `i` takes L1 `i % 7` and L2 `i % 6` (every L1 meets 2 or 3 L2s and every L2 2 or 3 L1s;
/// 7 and 6 are coprime, so no pair repeats before 42 rows), and `forced` is `i >= 7`
/// (every L1 and every L2 meets both modes: `i` and `i + 7` share an L1, `i`, `i + 6` and `i + 12` an L2, and the
/// test checks it). The refused L2 needs the array of `Fx::Group`, so
/// those rows run over it; the others over `Oracle`.
struct Row8 {
    name: String,
    fx: Fx,
    forced: bool,
    l1: Vec<GenOp>,
    l2: Vec<GenOp>,
    cover: [u32; 6],
    /// The row's L1 and L2 indices (the axes of the table).
    at: (usize, usize),
    /// How many of the saves took the full rebuild (`None`: not pinned by the row).
    full: Option<u32>,
}

fn l1_8(i: usize) -> (&'static str, Vec<GenOp>) {
    let add = || GenOp::SheetOp(SheetG { kind: 0, which: 0, name: 0 });
    match i {
        0 => ("empty", vec![]),
        1 => ("number", vec![num(w(0, 0), 6.0)]),
        2 => ("formula_font", vec![lit(w(2, 0), Lit::Formula("A1+1")), GenOp::Style(w(1, 0), StyleK::Font(true))]),
        3 => ("string", vec![lit(w(1, 1), Lit::Str("new"))]),
        4 => ("row_delete", vec![GenOp::Structural(SGen { sheet: 0, row: true, insert: false, at: 3, count: 1 })]),
        5 => ("sheet_add_delete", vec![add(), GenOp::SheetOp(SheetG { kind: 4, which: 0, name: 0 })]),
        _ => ("dynamic", vec![lit(w(5, 0), Lit::Dynamic("_xlfn.SEQUENCE(3)"))]),
    }
}

fn l2_8(i: usize) -> (&'static str, Vec<GenOp>, [u32; 6]) {
    match i {
        0 => ("write_back", vec![num(w(0, 0), 7.0), num(w(0, 0), 6.0)], [2, 0, 0, 0, 0, 0]),
        // a member of the array of `Fx::Group`: refused (`ArrayResultCell`, ADR-0003)
        1 => ("refused", vec![num(w(2, 6), 1.0)], [0, 1, 0, 0, 0, 0]),
        2 => ("row_insert", vec![GenOp::Structural(SGen { sheet: 0, row: true, insert: true, at: 1, count: 1 })], [0, 0, 1, 0, 0, 0]),
        3 => ("style", vec![GenOp::Style(w(1, 0), StyleK::Fill(true))], [1, 0, 0, 0, 0, 0]),
        4 => ("sheet_rename", vec![GenOp::SheetOp(SheetG { kind: 6, which: 0, name: 1 })], [1, 0, 0, 1, 0, 0]),
        _ => ("formula", vec![lit(w(2, 2), Lit::Formula("A1+A2"))], [1, 0, 0, 0, 0, 0]),
    }
}

fn rows8() -> Vec<Row8> {
    (0..15)
        .map(|i| {
            let ((n1, l1), (n2, l2, cover)) = (l1_8(i % 7), l2_8(i % 6));
            let fx = if i % 6 == 1 { Fx::Group } else { O };
            Row8 { name: format!("dt8/{n1}/{n2}"), fx, forced: i >= 7, l1, l2, cover, at: (i % 7, i % 6), full: None }
        })
        .collect()
}

fn run8(row: &Row8) {
    let _g = row.forced.then(super::super::rebase::force_full);
    let (r0, f0, c0) = (super::super::rebase::outcomes(), super::super::rebase::full_outcomes(), covered());
    let case = Case { fx: row.fx, ops: row.l1.clone(), fault: None };
    let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
    let l1_logged = p.j.log().len();
    assert_eq!(l1_logged, row.l1.len(), "{}: session 1 is accepted whole", row.name);
    let l2 = Case { fx: row.fx, ops: row.l2.clone(), fault: None };
    bisimulate(&mut p.j, &steps_of(&l2), None).unwrap_or_else(|e| panic!("{}: oracle 13: {e}", row.name));
    let (rebased, full) = (super::super::rebase::outcomes() - r0, super::super::rebase::full_outcomes() - f0);
    let c1 = covered();
    let d: [u32; 6] = std::array::from_fn(|i| c1[i] - c0[i]);
    assert_eq!(d, row.cover, "{}: what L2 did (accepted, refused, structural, sheet, nothing, sheet refused)", row.name);
    // ADR-0029 §1: a save with a non-empty log is rebased (L1's save; then the live Journal's and
    // J2's final saves once L2 logged something); an empty log is the Base, not a rebase
    let saves = u32::from(l1_logged > 0) + 2 * u32::from(d[0] + d[2] > 0);
    assert_eq!(rebased, saves, "{}: rebased saves", row.name);
    // ADR-0029 §5: forced, every one takes the full rebuild; else only a plan the core cannot vouch for does
    if let Some(want) = row.full {
        assert_eq!(full, want, "{}: full rebuilds (rebased {rebased})", row.name);
    } else if row.forced {
        assert_eq!(full, rebased, "{}: forced full", row.name);
    } else {
        assert!(full <= rebased, "{}: full {full} of {rebased}", row.name);
    }
}

#[test]
fn dt8_second_session_bisim() {
    let rows = rows8();
    assert_eq!(rows.len(), 15);
    // the axes the comment promises: every L1 and every L2 meets both save modes, and every L1
    // meets at least two L2s and the other way round
    for (axis, n) in [(0, 7), (1, 6)] {
        for v in 0..n {
            let on: Vec<&Row8> = rows.iter().filter(|r| [r.at.0, r.at.1][axis] == v).collect();
            assert!(on.iter().any(|r| r.forced) && on.iter().any(|r| !r.forced), "axis {axis} value {v}: one save mode only");
            assert!(on.len() >= 2, "axis {axis} value {v}: {} rows", on.len());
        }
    }
    for row in &rows {
        run8(row);
    }
}

/// Rows for the mutants the 15 above do not reach, all unforced (a forced full rebuild does not
/// use the copies of derived state these mutants corrupt): a first session that touches both
/// sheets, a string and a deleted sheet (as `bisim::saved_with`), a dynamic array (`cm` blocks), a
/// strip of an array anchor on `Fx::Group`, an image (object bookkeeping), tables with the highest
/// id removed (registry), a note and a thread (comment state).
fn extra8() -> Vec<Row8> {
    let add = |name| GenOp::SheetOp(SheetG { kind: 0, which: 0, name });
    let b = |g| GenOp::Barrier(g);
    let sheets = vec![num(w(0, 0), 6.0), lit(w(2, 1), Lit::Str("new")), add(0), GenOp::SheetOp(SheetG { kind: 4, which: 0, name: 0 })];
    let row = |name: &str, fx, l1, l2| Row8 { name: format!("dt8/extra/{name}"), fx, forced: false, l1, l2, cover: [0; 6], at: (0, 0), full: None };
    vec![
        row("sheets", O, sheets, vec![add(0)]),
        row("dynamic", O, vec![lit(w(5, 0), Lit::Dynamic("_xlfn.SEQUENCE(3)"))], vec![num(w(0, 0), 7.0)]),
        row("array_anchor_strip", Fx::Group, vec![num(w(1, 0), 99.0)], vec![num(w(1, 0), 98.0)]),
        row("image", O, vec![b(BGen::Image { kind: 0, at: 0 })], vec![b(BGen::Image { kind: 0, at: 1 })]),
        row("tables", O, vec![b(BGen::Table { kind: 0, r: 0 }), b(BGen::Table { kind: 0, r: 3 }), b(BGen::Table { kind: 1, r: 1 })], vec![num(w(0, 0), 7.0)]),
        row("note", O, vec![b(BGen::Note { cell: 0, kind: 0 })], vec![b(BGen::Note { cell: 1, kind: 0 })]),
        row("thread", Fx::Thread, vec![b(BGen::Thread(1))], vec![num(w(0, 0), 7.0)]),
    ]
}

/// Rows for the three L2 paths the other rows do not fix (PR #758 review round 1, m2; on a pull
/// request the generators' reach tests that count them are skipped): a sheet op that is refused, a
/// sheet draw with nothing to do, and an unforced save that falls back to the full rebuild. Each
/// row also pins `bisim::covered()` (the L2 counters), so a row that stopped reaching its path
/// would fail instead of passing as a plain no-op.
/// - refused sheet ops: ADR-0031 (post-acceptance note, "Generators": a copy draws "names fresh or taken", a taken one
///   is a refused copy, ADR-0018 §4.1's refusal kinds; `Err => byte-identical`) and a duplicate
///   `Add` (`check_new_name`: names fold case-insensitively, so `sheet1` is `Sheet1`); ADR-0024
///   Test oracle 13 (ADR-0024 §10.1): both Journals refuse with the same error.
/// - nothing to do: ADR-0031 (same note: the delete kind deletes only a sheet the session made), so with
///   no such sheet the draw is `None` and L2 changes nothing (`bisim::covered()` "nothing").
fn paths8() -> Vec<Row8> {
    let sh = |kind, which, name| GenOp::SheetOp(SheetG { kind, which, name });
    let row = |name: &str, l2, cover| Row8 { name: format!("dt8/paths/{name}"), fx: O, forced: false, l1: vec![num(w(0, 0), 6.0)], l2, cover, at: (0, 0), full: None };
    vec![
        // `COPY_NAMES[15 / 5 % 4]` = "sheet1": taken
        row("refused_copy", vec![sh(8, 0, 15)], [0, 1, 0, 0, 0, 1]),
        // `SHEET_NAMES[3]` = "Sheet2": taken
        row("refused_add", vec![sh(0, 0, 3)], [0, 1, 0, 0, 0, 1]),
        // a delete when the session made no sheet
        row("nothing", vec![sh(4, 0, 0)], [0, 0, 0, 0, 1, 0]),
    ]
}

#[test]
fn dt8_sheet_ops_that_are_refused_or_draw_nothing() {
    for row in paths8() {
        run8(&row);
    }
}

/// ADR-0029 §1/§2 ("cannot vouch: a re-rendered part"): a rename rewrites the reference of a
/// worksheet chart, so the save of L1 is rebased with a full rebuild without being forced. No `Fx`
/// has a worksheet chart, so this row builds its Journal over `chart_drawing_base`; the oracle
/// is the same `bisimulate`. L1's save is the only full one (the rename is in the Base after it,
/// so the saves of L2 are vouched); the live Journal, J2 and the final saves make 3 rebased.
#[test]
fn dt8_an_unforced_save_that_falls_back_to_the_full_rebuild() {
    use super::super::rebase::{chart_drawing_base, full_outcomes, outcomes};
    let (r0, f0) = (outcomes(), full_outcomes());
    let mut j = Journal::open(chart_drawing_base()).unwrap();
    j.append(Api::Native, super::super::sheets::ren("Sheet1", "Data")).unwrap();
    bisimulate(&mut j, &super::super::bisim::steps(&[super::super::num("A1", 7.0)]), None).unwrap_or_else(|e| panic!("oracle 13: {e}"));
    let (rebased, full) = (outcomes() - r0, full_outcomes() - f0);
    println!("DT8 FULL rebased {rebased} full {full}");
    assert_eq!((rebased, full), (3, 1), "rebased saves, and those that took the full rebuild");
}

#[test]
fn dt8_mutant_rows() {
    let mutants = [
        SaveMutant::DirtyNonSheetParts,
        SaveMutant::StaleCensusPosition,
        SaveMutant::StaleGraphEdge,
        SaveMutant::StaleSstLookup,
        SaveMutant::StaleRemovedSheetIds,
        SaveMutant::ReversedSheetIds,
        SaveMutant::RebaseSkipsPart,
        SaveMutant::RebaseFails,
        SaveMutant::RebaseStaleCensusEntry,
        SaveMutant::RebaseKeepsResultsStripped,
        SaveMutant::RebaseIgnoresDisturbed,
        SaveMutant::RebaseKeepsStaleGraph,
        SaveMutant::RebaseKeepsDirty,
        SaveMutant::RebaseKeepsOldPackage,
        SaveMutant::RebaseKeepsRegistries,
        SaveMutant::RebaseStaleSstCount,
        SaveMutant::RebaseKeepsStaleCmSet,
        SaveMutant::RebaseSkipsMetadataRebuild,
        SaveMutant::RebaseKeepsRemovedSheetIds,
        SaveMutant::RebaseKeepsCommentState,
        SaveMutant::RebaseKeepsTableRegistry,
        SaveMutant::RebaseKeepsObjectState,
    ];
    for row in extra8() {
        let (l1, l2) = (Case { fx: row.fx, ops: row.l1.clone(), fault: None }, Case { fx: row.fx, ops: row.l2.clone(), fault: None });
        run_case(&l1, &l2, None, None).unwrap_or_else(|e| panic!("{}: unmutated: {e}", row.name));
    }
    let rows: Vec<Row8> = rows8().into_iter().chain(extra8()).collect();
    let mut survivors = Vec::new();
    for m in mutants {
        let killer = rows.iter().find(|row| {
            let _g = row.forced.then(super::super::rebase::force_full);
            let (l1, l2) = (Case { fx: row.fx, ops: row.l1.clone(), fault: None }, Case { fx: row.fx, ops: row.l2.clone(), fault: None });
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_case(&l1, &l2, Some(m), None).is_err())).unwrap_or(true)
        });
        match killer {
            Some(row) => println!("DT8 KILL {m:?} by {}", row.name),
            None => survivors.push(m),
        }
    }
    println!("DT8 SURVIVORS {survivors:?}");
    assert!(survivors.is_empty(), "no row kills {survivors:?}");
}

// ---- DT-9 reload_law_steps --------------------------------------------------------------

/// DT-9 backs oracle 2 (ADR-0024 §6.1: the Reload law `get(load(save(j)), k) = normalize(echo(x))`
/// and the replay clause: a rebuild or a failed save leaves every normalized read as it was).
/// `law_case` runs the clause for one failing save step (`STEPS`, 7) and one failure mode
/// (`Err` or panic) over a case. Axes: the 7 save steps x {Err, panic} in full (14 rows: the two
/// modes recover by different paths, and each step fails at a different point of the save), the
/// fixture rotated through the 4 that differ in what a write strips (`FX9[(step + 2*panic) % 4]`:
/// every fixture meets both modes and 3 or 4 steps; only pairwise, since a full product would be 56
/// rows). Each row also pins the normalized reads the law is about (§6.1 normalized rule: a
/// dependent of a written cell reads without its cache, an independent one keeps it, the written
/// cell reads what was written), so a `law_case` that passed vacuously would not pass the row.
const FX9: [Fx; 4] = [Fx::Oracle("A1:C5"), Fx::Sensitive, Fx::Position, Fx::Group];

/// Ops and `(sheet, row, col, value)` reads after them, per fixture.
/// `(sheet, row, col, normalized value)`.
type Read9 = (usize, u32, u32, CellValue);

fn ops9(fx: Fx) -> (Vec<GenOp>, Vec<Read9>) {
    use CellValue::{Empty, Number};
    match fx {
        // `A1 = 9` strips `C1 = A1*2`, `C2 = SUM(A1:A3)` and `Sheet2!A1`; `C3`, `A5` keep theirs
        // (`a_pending_strip_reads_without_its_cache`)
        Fx::Oracle(_) => (vec![num(w(0, 0), 9.0)], vec![(0, 0, 0, Number(9.0)), (0, 0, 2, Empty), (0, 1, 2, Empty), (1, 0, 0, Empty), (0, 2, 2, Number(7.0)), (0, 4, 0, Number(2.0))]),
        // a font on `A1` is a seed: `E1 = CELL("format", A1)` and `C1 = A1*2` lose their caches
        Fx::Sensitive => (vec![GenOp::Style(w(0, 0), StyleK::Font(true))], vec![(0, 0, 4, Empty), (0, 0, 2, Empty), (0, 2, 2, Number(7.0))]),
        // `A1 = 9` strips `C1 = SUM(A:A)`; `B1 = ROW()` reads no cell and keeps its cache
        Fx::Position => (vec![num(w(0, 0), 9.0)], vec![(0, 0, 0, Number(9.0)), (0, 0, 2, Empty), (0, 0, 1, Number(1.0))]),
        // a member of the shared group written: it reads what was written
        _ => (vec![num(w(2, 2), 5.0)], vec![(0, 2, 2, Number(5.0))]),
    }
}

struct Row9 {
    name: String,
    fx: Fx,
    ops: Vec<GenOp>,
    reads: Vec<Read9>,
    step: usize,
    panic: bool,
}

fn rows9() -> Vec<Row9> {
    let mut rows = Vec::new();
    for step in 0..7 {
        for panic in [false, true] {
            let fx = FX9[(step + 2 * usize::from(panic)) % 4];
            let (ops, reads) = ops9(fx);
            rows.push(Row9 { name: format!("dt9/{step}/{}/{fx:?}", if panic { "panic" } else { "err" }), fx, ops, reads, step, panic });
        }
    }
    use CellValue::{Empty, Number};
    // R2's restore: `C1` written away and its own text written back reads with its cache
    // (`a_restored_formula_reads_with_its_cache`, ADR-0024 §7.1 R2: restore_cell puts the cache back)
    rows.push(Row9 { name: "dt9/restore".into(), fx: O, ops: vec![num(w(0, 2), 5.0), lit(w(0, 2), Lit::Formula("A1*2"))], reads: vec![(0, 0, 2, Number(2.0))], step: 0, panic: false });
    // a row inserted above everything: the value follows its id (A1 -> A2, ADR-0024 §4), `ROW()`
    // depends on the position and loses its cache (J2b structural strips)
    let ins = GenOp::Structural(SGen { sheet: 0, row: true, insert: true, at: 0, count: 1 });
    rows.push(Row9 { name: "dt9/structural".into(), fx: Fx::Position, ops: vec![ins], reads: vec![(0, 1, 0, Number(1.0)), (0, 1, 1, Empty)], step: 4, panic: false });
    rows
}

fn run9(row: &Row9) {
    let case = Case { fx: row.fx, ops: row.ops.clone(), fault: None };
    law_case_with(&case, row.step, row.panic, None, None);
    let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
    assert_eq!(p.j.log().len(), case.ops.len(), "{}: the ops are accepted", row.name);
    for (sheet, r, c, want) in &row.reads {
        let got = p.j.read_normalized(*sheet, CellIndex { row: *r, col: *c }).unwrap().ts_value().clone();
        assert_eq!(&got, want, "{}: normalized read of {sheet}!({r},{c})", row.name);
    }
}

#[test]
fn dt9_reload_law_steps() {
    let rows = rows9();
    assert_eq!(rows.len(), 16);
    for row in &rows {
        run9(row);
    }
}

/// Mutant rows: the normalized-read mutants and the save mutants that `law_case` sees. A mutant is
/// killed when some row's `law_case_with` panics under it (the same row passes unmutated, above).
/// `NoSettle` (a read after a panicked write; needs a fault in `drive`) and `OldCacheKey` (a cut
/// log; no generated draw reaches it either) are killed by `a_read_after_a_panicked_write_is_the_pre_panic_read`
/// and `the_calc_cache_does_not_survive_a_cut_log`, not by a row.
#[test]
fn dt9_mutant_rows() {
    let norms = [NormMutant::IgnoreStrip, NormMutant::DropRestoredCache, NormMutant::NoStyleSeeds, NormMutant::NoStructural];
    // `PublishEarly` empties the log before serialization succeeds: only a failing save step shows it
    #[cfg(feature = "fault-injection")]
    let saves = [SaveMutant::PublishEarly, SaveMutant::NoR3];
    #[cfg(not(feature = "fault-injection"))]
    let saves = [SaveMutant::NoR3];
    let rows = rows9();
    let kills = |m: Option<SaveMutant>, n: Option<NormMutant>| {
        rows.iter().find(|row| {
            let case = Case { fx: row.fx, ops: row.ops.clone(), fault: None };
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| law_case_with(&case, row.step, row.panic, m, n))).is_err()
        })
    };
    for n in norms {
        let k = kills(None, Some(n)).unwrap_or_else(|| panic!("{n:?} survived every row"));
        println!("DT9 KILL {n:?} by {}", k.name);
    }
    for m in saves {
        let k = kills(Some(m), None).unwrap_or_else(|| panic!("{m:?} survived every row"));
        println!("DT9 KILL {m:?} by {}", k.name);
    }
}
