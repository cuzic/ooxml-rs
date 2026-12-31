//! J1g's mutant ledger (ADR-0024 oracle 9): every §7.1 rule mutant and every
//! oracle-9 mutant J1 can hold has a `#[cfg(test)]` switch and a test here (or,
//! where a slice already had one, there) that passes unmutated and fails with
//! the switch on. The table in the ADR's "J1 acceptance" note maps each mutant
//! to its test; mutants that need J2-J4 machinery are listed there as deferred.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

use super::allowed::{expected, locality, scan_base};
use super::commit::{open, run_ops, saved, sheets_dirty, text, parts};
use super::fixtures::{group_workbook, oracle_workbook};
use super::saved::match_workbook;
use super::*;
use crate::lib_journal::commit::SaveMutant as M;
use crate::mutant_hooks::{Guard, Hook};

fn oracle() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

fn group() -> Vec<u8> {
    group_workbook("A1:H6")
}

thread_local! {
    /// The file of the last panic on this thread.
    static LAST_PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn install_panic_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            LAST_PANIC.with(|l| *l.borrow_mut() = info.location().map(|l| l.file().replace('\\', "/")));
            prev(info);
        }));
    });
}

/// `f` panics from a test assertion or an oracle (the Journal tests' own files
/// and the shared p4 judge), not from an internal `debug_assert!` or `assert!`
/// of the code under test (round 1, M1): an incidental panic is no kill.
pub(super) fn caught(f: impl FnOnce()) -> bool {
    install_panic_hook();
    LAST_PANIC.with(|l| *l.borrow_mut() = None);
    let r = catch_unwind(AssertUnwindSafe(f));
    r.is_err() && LAST_PANIC.with(|l| l.borrow().as_deref().is_some_and(|f| f.contains("ooxml-xlsx-oracles/src/") || f.contains("tests/common/")))
}

/// `scenario` passes unmutated and an oracle fails it with `m` on.
fn kills_with(name: &str, scenario: impl Fn(Option<M>)) {
    install_panic_hook();
    let ok = catch_unwind(AssertUnwindSafe(|| scenario(None)));
    assert!(ok.is_ok(), "{name}: the scenario fails unmutated");
}

pub(super) fn kills(m: M, scenario: impl Fn(Option<M>)) {
    kills_with(&format!("{m:?}"), &scenario);
    assert!(caught(|| scenario(Some(m))), "{m:?} survives (or only an internal assertion fired)");
}

/// Oracle 1 (with the save) over `ops`: the sequential side and the Journal
/// agree in P, both meet every predicate, the refusals match.
fn oracle1(base: &[u8], ops: &[OpInput]) -> impl Fn(Option<M>) {
    let (base, ops) = (base.to_vec(), ops.to_vec());
    move |m| {
        let mut p = Pair::new(&base);
        p.mutant = m;
        *p.j.ts_mutant_mut() = m;
        for op in &ops {
            let _ = p.step(op.clone());
        }
        p.finish();
    }
}

/// A hook mutant (outside the Journal) with `scenario`.
pub(super) fn kills_hook(h: Hook, scenario: impl Fn()) {
    install_panic_hook();
    assert!(catch_unwind(AssertUnwindSafe(&scenario)).is_ok(), "{h:?}: the scenario fails unmutated");
    assert!(
        caught(|| {
            let _g = Guard::set(h);
            scenario();
        }),
        "{h:?} survives (or only an internal assertion fired)"
    );
}

fn italic_c1() -> OpInput {
    c1("C1", CellCall::Font(italic()))
}

// ---- §7.1 R1 ----

/// R1 removed: an op that repeats the Base value is skipped and leaves no
/// dirty node (oracle 5's white-box clause).
fn r1_scenario(m: Option<M>) {
    let mut j = open(&oracle(), m);
    run_ops(&mut j, &[num("A1", 1.0), c1("A3", CellCall::StyleIndex(1))]);
    assert!(j.log().iter().all(|o| !o.ts_applied()), "both are skipped");
    assert!(!sheets_dirty(&mut j));
}

#[test]
fn mutant_no_r1_is_killed() {
    kills(M::NoR1, r1_scenario);
}

/// R1 judged before validation (F13): a write of the value a merge follower
/// or an array result cell already holds is refused on both sides.
#[test]
fn mutant_r1_before_validation_is_killed() {
    kills(M::R1BeforeValidation, oracle1(&group(), &[num("B6", 5.0), num("G3", 4.0)]));
}

/// R1 (b) dropped (`mutant_r1_skip_group` and `mutant_r1_group_cells`) is
/// **equivalent in J1** (ADR review round 10, n3): a rewrite of a shared or
/// array cell with its own state differs from the skipped op in storage only
/// (the group splits), which P and every predicate ignore, and C1's report
/// already carries the group in `state_same`. The candidates below and the
/// generated cases (`equivalent_mutants_survive_generated_cases`) never tell
/// the mutant from the rule; if one ever does, this test fails and the rule
/// has become observable.
#[test]
fn mutant_r1_skip_group_is_equivalent_in_j1() {
    let g = group();
    let candidates: Vec<Vec<OpInput>> = vec![
        vec![formula("E3", "$A3+E$1"), write_cells(&[("D2", WriteValue::Number(1.0)), ("E3", WriteValue::Number(2.0))])],
        vec![formula("E3", "$A3+E$1"), num("E3", 5.0)],
        vec![formula("D2", "$A2+D$1"), num("A2", 9.0)],
        vec![formula("G2", "A2:A3*2")],
        vec![formula("C2", "$A2+C$1"), num("D2", 7.0)],
        vec![num("A3", 99.0), formula("E3", "$A3+E$1")],
    ];
    for ops in candidates {
        let f = oracle1(&g, &ops);
        f(None);
        f(Some(M::R1SkipGroup));
    }
}

/// R1 skipping part of a `write_cells`: one write-back and one change.
#[test]
fn mutant_r1_any_cell_is_killed() {
    kills(
        M::R1AnyCell,
        oracle1(&oracle(), &[write_cells(&[("A1", WriteValue::Number(1.0)), ("A2", WriteValue::Number(9.0))])]),
    );
}

/// R1 (a) dropped: `set_style_index(0)` on a missing cell under a column
/// style makes a present, empty `c` (round 5, M1).
#[test]
fn mutant_r1_missing_as_noop_is_killed() {
    kills(M::R1MissingAsNoop, oracle1(&oracle(), &[c1("B5", CellCall::StyleIndex(0))]));
}

/// `dimension` grown by a cell R1 skipped (a write-back under `A1:A2`).
#[test]
fn mutant_skip_grows_dimension_is_killed() {
    kills(M::SkipGrowsDimension, oracle1(&oracle_workbook("A1:A2"), &[num("C3", 7.0)]));
}

// ---- §7.1 R2 ----

/// `restore_cell` that keeps the dirty flags: written and written back, the
/// shadow holds no dirty node.
#[test]
fn mutant_restore_keeps_dirty_flags_is_killed() {
    kills_hook(Hook::KeepDirty, || {
        let mut j = open(&oracle(), None);
        run_ops(&mut j, &[num("A2", 9.0), num("A2", 2.0)]);
        assert!(!sheets_dirty(&mut j), "a restored cell is clean");
    });
}

/// `restore_cell` that does not put back the derived state (round 8, M2): a
/// constant over a formula, the formula written back, then an input changes.
#[test]
fn mutant_restore_without_derived_state_is_killed() {
    kills_hook(Hook::NoDerived, || {
        oracle1(
            &oracle(),
            &[
                cell(1, "A1", CellCall::Number(7.0)),
                cell(1, "A1", CellCall::Formula("Sheet1!A1+1".into())),
                num("A1", 9.0),
            ],
        )(None);
    });
}

// ---- §7.1 R3 ----

/// B1: the whole changed set is subtracted, not the content-changed cells.
#[test]
fn mutant_r3_subtract_changed_set_is_killed() {
    kills(M::R3SubtractChanged, oracle1(&oracle(), &[num("A1", 5.0), italic_c1()]));
}

/// Round 9, M2: a hand-off's new master is subtracted (seeded).
#[test]
fn mutant_r3_hand_off_new_master_seeded_is_killed() {
    // `Sheet2!A1 = Sheet1!C2*2` reads the new master, which no op wrote: its cache stays
    kills(M::R3HandoffSeeded, oracle1(&group(), &[num("D2", 1.0)]));
}

/// `adr_r3_seed_raw`: seeds by §4.4's raw equality, not P's. The member's own
/// text written back is a seed by raw equality (its storage changed) but not
/// by P, so its dependents' caches would be stripped and `fullCalcOnLoad` set
/// where no content changed (the generated cases of the group fixture find it).
#[test]
fn mutant_r3_seed_raw_is_killed() {
    kills(M::R3SeedRaw, oracle1(&group(), &[formula("C3", "$A3+C$1")]));
}

/// `adr_missing_is_content`: a cell a style patch created counts as a content
/// change (`set_font` on a missing cell under a whole-column match).
#[test]
fn mutant_r3_missing_is_content_is_killed() {
    kills(M::R3MissingIsContent, oracle1(&match_workbook(), &[cell(1, "A7", CellCall::Font(bold()))]));
}

/// `adr_r3_formula_only`: the strip test without array result cells. Only the
/// Journal's save runs with the hook (the sequential reference is the
/// unmutated rule), so the Journal side's cache predicate is what kills it.
#[test]
fn mutant_r3_formula_only_is_killed() {
    let run = |hook: Option<Hook>| {
        let mut p = Pair::new(&group());
        p.journal_hook = hook;
        let _ = p.step(num("A2", 99.0));
        p.finish();
    };
    run(None);
    assert!(caught(|| run(Some(Hook::FormulaOnly))), "FormulaOnly survives");
}

// ---- §7.1 R4 and C7 ----

/// C4 that leaves a reverted registry part dirty (round 9, m1): a string
/// written and reverted saves as the Base.
#[test]
fn mutant_c4_keeps_a_reverted_sst_dirty_is_killed() {
    kills_hook(Hook::NoSstReset, || {
        // a Base whose `sst` is not in the writer's own form (the root's quotes),
        // so a part that was re-rendered differs from the Base's bytes
        let base = super::fixed::rezip_replace(
            &oracle(),
            "xl/sharedStrings.xml",
            r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#,
            r#"<sst  xmlns='http://schemas.openxmlformats.org/spreadsheetml/2006/main'"#,
        );
        let out = saved(&base, &[c1("A2", CellCall::String("zz".into())), num("A2", 2.0)], None);
        assert!(out == base, "a reverted string saves as the Base");
    });
}

/// `mutant_c7_created_keeps_s0`: a style round trip on a created cell leaves
/// no `s="0"`.
#[test]
fn mutant_c7_created_keeps_s0_is_killed() {
    kills_hook(Hook::C7KeepsS0, || {
        let base = oracle();
        let long = [num("D3", 9.0), c1("D3", CellCall::Font(bold())), c1("D3", CellCall::StyleIndex(0))];
        let (a, b) = (saved(&base, &long, None), saved(&base, &[num("D3", 9.0)], None));
        assert_eq!(
            text(&parts(&a), "xl/worksheets/sheet1.xml"),
            text(&parts(&b), "xl/worksheets/sheet1.xml")
        );
    });
}

// ---- §4.4 targets (round 7, M2) ----

/// Snapshots for the op's own cell only: `D2`'s write hands the group off to
/// `C2`, which oracle 4 sees as a changed cell only if it was snapshotted.
#[test]
fn mutant_snapshots_for_the_ops_own_cell_only_is_killed() {
    kills(M::OwnCellSnapshots, |m| {
        let base = group();
        let mut j = open(&base, m);
        run_ops(&mut j, &[num("D2", 1.0)]);
        let changed: Vec<(usize, String)> = j
            .tracked_differs()
            .into_iter()
            .filter(|(_, d)| *d)
            .map(|(k, _)| {
                let (sheet, at) = index_of_key(&j, &k);
                (sheet, at.to_string())
            })
            .collect();
        let out = j.save().unwrap();
        let mut wb = Workbook::from_bytes(base.clone()).unwrap();
        let exp = expected(&mut wb, &scan_base(&base), &[&num("D2", 1.0)]);
        locality(&base, &out, &changed, &exp).unwrap_or_else(|e| panic!("{e}"));
    });
}

/// Generated oracle-1 cases (the generator of `oracle1.rs`, with the save)
/// that fail with `m` on, out of `n`.
fn generated_kills(m: M, n: u32) -> u32 {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut killed = 0;
    for _ in 0..n {
        let case = super::oracle1::keyed_case_s().new_tree(&mut runner).unwrap().current();
        killed += u32::from(caught(|| {
            let mut tally = super::oracle1::Tally::default();
            tally.mutant = Some(m);
            crate::mutant_env::own();
            super::oracle1::drive(&case, &mut tally, &mut super::oracle1::FaultQueue::new()).finish();
        }));
    }
    killed
}

/// The mutants the generator catches but the fixed cases above need not
/// (R3's seeds), and the equivalent one it never catches (R1 (b)).
#[test]
fn the_generated_cases_catch_r3_seed_mutants_and_never_r1_group() {
    // R3SeedRaw: a fixed generator-shaped case. The draws of `case_s` differ
    // by feature set, so a count of random draws was order-/build-dependent.
    let case = super::oracle1::group_member_revert_case();
    super::oracle1::drive_with_mutant(&case, None);
    assert!(caught(|| super::oracle1::drive_with_mutant(&case, Some(M::R3SeedRaw))), "R3SeedRaw");
    // (500 draws: the keyed stream shifts whenever a generator arm is added, C6j)
    if crate::journal::skip_in_pr("the_generated_cases_catch_r3_seed_mutants_and_never_r1_group (generated part)") {
        return;
    }
    assert!(generated_kills(M::R3HandoffSeeded, 500) > 0, "R3HandoffSeeded");
    assert_eq!(generated_kills(M::R1SkipGroup, 150), 0, "R1SkipGroup became observable");
}

// ---- follow-up (b): a recovery that drops the last op ----

/// Oracle 1 saves the Journal that went through a recovery: a replay that drops
/// the last logged op leaves a shadow that differs from the sequential side.
#[test]
fn mutant_recovery_drops_the_last_op_is_killed() {
    kills(M::RecoveryDropsLastOp, |m| {
        let mut p = Pair::new(&oracle());
        *p.j.ts_mutant_mut() = m;
        p.step(num("A1", 5.0)).unwrap();
        p.step(num("A2", 9.0)).unwrap();
        p.j.rebuild().unwrap();
        p.finish_live();
    });
}
