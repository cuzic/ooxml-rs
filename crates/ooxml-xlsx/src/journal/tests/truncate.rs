//! J3b: `truncate(seq)` (ADR-0024 §10.3, Test oracle 8): the fixed cases, a
//! mutant for each rule, and oracle 8 over oracle 1's generators.
//!
//! Oracle 8: a Journal that ran a generated case and was cut back at a call
//! boundary is the Journal that ran only the kept ops: the same normalized
//! reads, the same key index, echo ends and echoes, the same bytes when both
//! save. The kept ops are rerun from the case, not read back from the log, so
//! the comparison does not rest on the Journal's own record of them.

use std::assert_matches;

use proptest::prelude::*;

use super::*;
use crate::journal::ids::Axis as JAxis;
use crate::journal::op::{Field, StyleGroup};
use crate::journal::replay::tests::oracle;
use crate::journal::truncate::TruncMutant;
use crate::journal::view::Echo;
use super::model::{Axis, StructOp};
use crate::journal::replay::tests::same;
use super::oracle1::{Case, FaultQueue, Tally, case_s, drive, structural_case_s};

pub(super) fn open(base: &[u8]) -> Journal {
    Journal::open(base.to_vec()).unwrap()
}

pub(super) fn put(j: &mut Journal, op: OpInput) -> u64 {
    j.append(Api::Native, op).unwrap_or_else(|e| panic!("{e:?}"))
}

fn a2(j: &Journal) -> Key {
    j.field_key(0, at("A2"), Field::Content)
}

/// What a refused call must leave alone: everything `state_of_journal` holds,
/// the echo ends and the generation, and the saved bytes of the Journal.
pub(super) type Frozen = (JournalState, Vec<((Key, u64), u64)>, u64, Vec<u8>, String);

pub(super) fn frozen(j: &mut Journal) -> Frozen {
    let mut ends: Vec<_> = j.echo_ends.iter().map(|(k, v)| (*k, *v)).collect();
    ends.sort_by_key(|(k, _)| format!("{k:?}"));
    let gen_ = j.generation;
    let state = JournalState {
        log: j.log().len(),
        next_seq: j.next_seq(),
        keys: j.keys().clone(),
        open: j.open_snapshots(),
        tracked: j.tracked_differs(),
        // a poisoned shadow of a broken Journal has no bytes to give
        bytes: j.shadow().to_bytes().unwrap_or_default(),
    };
    let bytes = format!("{:?}{}", j.log(), j.broken).into_bytes();
    // everything else a refusal must leave alone (review round 1, n1)
    let rest = format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {}",
        j.raw_input,
        j.ids,
        crate::journal::replay::tests::maps(j),
        j.calcs,
        j.carried,
        j.commit_mark,
        j.epoch,
        j.dead_fx_changed
    );
    (state, ends, gen_, bytes, rest)
}

pub(super) fn assert_refused_unchanged(j: &mut Journal, seq: u64) -> JournalError {
    let before = frozen(j);
    let e = j.truncate(seq).expect_err("a refusal");
    assert_eq!(frozen(j), before, "{e:?} changed the Journal");
    e
}

// ---- fixed cases ----

/// Oracle 2's rollback clause: `set(k,1)`, `set(k,2)`, `truncate(1)` reads 1,
/// by echo and by normalized read, and saves what a Journal of `set(k,1)` saves.
#[test]
fn truncate_to_the_first_of_two_writes_reads_the_first() {
    let mut j = open(&oracle());
    let q1 = put(&mut j, num("A2", 1.0));
    put(&mut j, num("A2", 2.0));
    j.truncate(q1).unwrap();
    let key = a2(&j);
    assert_eq!(j.echo_seq(&key).unwrap(), Some(q1));
    assert_matches!(j.echo(&key).unwrap(), Some(Echo::Cell(CellCall::Number(v))) if *v == 1.0);
    assert_eq!(j.read_normalized(0, at("A2")).unwrap().value, crate::CellValue::Number(1.0));
    assert_eq!(j.keys().get(&key), Some(&vec![q1]));
    let mut t = open(&oracle());
    put(&mut t, num("A2", 1.0));
    assert_eq!(j.save().unwrap(), t.save().unwrap());
}

/// Mutant `KeepsEndsAboveT`: the end the second write made stays.
#[test]
fn a_cut_op_leaves_no_echo_end() {
    for (m, keeps) in [(None, false), (Some(TruncMutant::KeepsEndsAboveT), true)] {
        let mut j = open(&oracle());
        j.trunc_mutant = m;
        let q1 = put(&mut j, num("A2", 1.0));
        put(&mut j, num("A2", 2.0));
        j.truncate(q1).unwrap();
        let key = a2(&j);
        assert_eq!(j.echo_seq(&key).unwrap().is_none(), keeps, "mutant {m:?}");
        assert_eq!(j.echo_ends.is_empty(), !keeps, "mutant {m:?}");
    }
}

#[test]
fn next_seq_rolls_back_and_the_cut_seqs_are_taken_again() {
    let mut j = open(&oracle());
    put(&mut j, num("A1", 1.0));
    let q2 = put(&mut j, num("A2", 1.0));
    put(&mut j, num("A3", 1.0));
    assert_eq!(j.current_seq(), 3);
    j.truncate(q2).unwrap();
    assert_eq!((j.current_seq(), j.next_seq()), (2, 3));
    assert_eq!(put(&mut j, num("A3", 9.0)), 3);
    j.truncate(0).unwrap();
    assert_eq!((j.current_seq(), j.log().len()), (0, 0));
    assert_eq!(put(&mut j, num("A1", 5.0)), 1);
}

/// Truncating at the last seq changes nothing, and does not replay.
#[test]
fn truncate_at_the_last_seq_changes_nothing() {
    let mut j = open(&oracle());
    put(&mut j, num("A1", 1.0));
    let last = put(&mut j, num("A2", 2.0));
    let before = frozen(&mut j);
    j.truncate(last).unwrap();
    assert_eq!(frozen(&mut j), before);
    // an empty Journal, at 0
    let mut e = open(&oracle());
    let before = frozen(&mut e);
    e.truncate(0).unwrap();
    assert_eq!(frozen(&mut e), before);
}

#[test]
fn past_the_end_is_refused_and_changes_nothing() {
    let mut j = open(&oracle());
    put(&mut j, num("A1", 1.0));
    let q = put(&mut j, num("A2", 2.0));
    let e = assert_refused_unchanged(&mut j, q + 1);
    assert_matches!(e, JournalError::TruncatePastEnd { seq, last } if (seq, last) == (q + 1, q));
    // also after a cut: the cut seqs are past the end
    j.truncate(1).unwrap();
    let e = assert_refused_unchanged(&mut j, q);
    assert_matches!(e, JournalError::TruncatePastEnd { seq, last } if (seq, last) == (q, 1));
}

/// Mutant `BelowMark`: a truncation below the commit mark cut the Base's ops.
#[test]
fn below_the_commit_mark_is_refused_and_changes_nothing() {
    for (m, refused) in [(None, true), (Some(TruncMutant::BelowMark), false)] {
        let mut j = open(&oracle());
        j.trunc_mutant = m;
        put(&mut j, num("A1", 1.0));
        put(&mut j, num("A2", 2.0));
        j.save().unwrap();
        let mark = j.current_seq();
        put(&mut j, num("A3", 3.0));
        let before = frozen(&mut j);
        let r = j.truncate(mark - 1);
        if refused {
            assert_matches!(r, Err(JournalError::TruncateBeforeCommit { seq, committed }) if (seq, committed) == (mark - 1, mark));
            assert_eq!(frozen(&mut j), before);
            // at the mark: the session's ops go, the Base's stay
            j.truncate(mark).unwrap();
            assert_eq!(j.log().len(), 0);
            assert_eq!(j.current_seq(), mark);
        } else {
            assert!(r.is_ok(), "the mutant accepts a cut below the mark");
        }
    }
}

/// A call of one op ends where it is, so every `seq` is a boundary; `call_end` names a live
/// boundary and nothing else. Multi-op calls: `truncate_inside_a_multi_op_call_is_refused`.
#[test]
fn every_seq_of_single_op_calls_is_a_call_boundary() {
    let mut j = open(&oracle());
    put(&mut j, num("A1", 1.0));
    put(&mut j, num("A2", 1.0));
    assert_eq!((0..=3).map(|s| j.call_end(s)).collect::<Vec<_>>(), [Some(0), Some(1), Some(2), None]);
    j.save().unwrap();
    put(&mut j, num("A3", 1.0));
    assert_eq!((0..=4).map(|s| j.call_end(s)).collect::<Vec<_>>(), [None, None, Some(2), Some(3), None]);
}

/// ADR-0024 §10.3: a call that logged several ops (`begin_call`/`end_call`) is cut whole or not at all.
#[test]
fn truncate_inside_a_multi_op_call_is_refused() {
    let mut j = open(&oracle());
    put(&mut j, num("A1", 1.0)); // seq 1
    let entry = j.begin_call();
    for (i, a1) in ["B1", "B2", "B3"].into_iter().enumerate() {
        put(&mut j, num(a1, i as f64)); // seqs 2..=4
    }
    j.end_call(entry);
    put(&mut j, num("A9", 1.0)); // seq 5
    assert_eq!((1..=5).map(|s| j.call_end(s)).collect::<Vec<_>>(), [Some(1), Some(4), Some(4), Some(4), Some(5)]);
    let before = frozen(&mut j);
    for inside in [2, 3] {
        assert_matches!(j.truncate(inside), Err(JournalError::TruncateInsideCall { seq, call_end: 4 }) if seq == inside);
        assert_eq!(frozen(&mut j), before, "a refused cut changes nothing");
        assert_eq!(j.current_seq(), 5);
    }
    j.truncate(4).unwrap(); // the call's end
    assert_eq!(j.current_seq(), 4);
    j.truncate(1).unwrap(); // the seq before the call
    assert_eq!(j.call_end(2), None, "the cut dropped the record");
    // seqs 2 and 3 again: the old record {2: 4} must be gone, or the cut at 2 is "inside" it (m2)
    put(&mut j, num("C1", 1.0));
    put(&mut j, num("C2", 1.0));
    j.truncate(2).unwrap();
    assert_eq!(j.current_seq(), 2);
}

/// After a commit the call below the mark no longer matters; a call above it still does.
#[test]
fn a_multi_op_call_below_the_commit_mark_is_settled() {
    let mut j = open(&oracle());
    let entry = j.begin_call();
    put(&mut j, num("B1", 1.0));
    put(&mut j, num("B2", 1.0));
    j.end_call(entry);
    j.save().unwrap();
    let mark = j.commit_mark();
    assert_eq!(j.call_end(mark), Some(mark));
    let entry = j.begin_call();
    put(&mut j, num("C1", 1.0));
    put(&mut j, num("C2", 1.0));
    j.end_call(entry);
    assert_matches!(j.truncate(mark + 1), Err(JournalError::TruncateInsideCall { .. }));
    j.truncate(mark).unwrap();
}

fn insert_row() -> StructOp {
    StructOp { sheet: 0, axis: Axis::Row, insert: true, at: 2, count: 1 }
}

fn fresh_runs(j: &Journal) -> Vec<String> {
    j.log()
        .iter()
        .filter_map(|o| match &o.op {
            crate::journal::op::Op::Structural { fresh, .. } => Some(format!("{fresh:?}")),
            _ => None,
        })
        .collect()
}

/// §5.1: the id counter never rolls back, so a handle that named a cut op's
/// id names nothing later. Mutant `RollsBackIdCounter`.
#[test]
fn ids_are_never_reissued_after_a_truncate() {
    for (m, reissued) in [(None, false), (Some(TruncMutant::RollsBackIdCounter), true)] {
        let mut j = open(&oracle());
        j.trunc_mutant = m;
        journal_structural(&mut j, &insert_row()).unwrap();
        let first = fresh_runs(&j);
        j.truncate(0).unwrap();
        assert!(fresh_runs(&j).is_empty());
        journal_structural(&mut j, &insert_row()).unwrap();
        assert_eq!(fresh_runs(&j) == first, reissued, "mutant {m:?}");
    }
}

/// A truncation across a structural op is a truncation of its ids too: the
/// rows come back, and an op that named a killed id is a `StaleHandle` no more.
#[test]
fn truncate_across_a_structural_op_restores_the_rows() {
    let mut j = open(&oracle());
    let q1 = put(&mut j, num("A3", 7.0));
    let key = j.cell_key(0, at("A3"));
    journal_structural(&mut j, &StructOp { sheet: 0, axis: Axis::Row, insert: false, at: 2, count: 1 }).unwrap();
    assert_matches!(j.cell_index(&key), None);
    j.truncate(q1).unwrap();
    assert_eq!(j.cell_index(&key), Some((0, at("A3"))));
    let mut t = open(&oracle());
    put(&mut t, num("A3", 7.0));
    assert_eq!(j.save().unwrap(), t.save().unwrap());
    let _ = JAxis::Row;
}

/// Eager replay: a replay that fails is the caller's `Err`, the Journal is
/// broken at the commit mark, and `truncate(at)` recovers it.
#[test]
#[cfg(feature = "fault-injection")]
fn a_journal_broken_by_a_replay_fault_recovers_by_truncate_at() {
    use crate::workbook::ApplyStep;
    let mut j = open(&oracle());
    put(&mut j, num("A1", 1.0));
    put(&mut j, num("A2", 2.0));
    j.save().unwrap();
    let mark = j.current_seq();
    put(&mut j, num("A3", 33.0));
    put(&mut j, num("A4", 44.0));
    // the truncation's own replay fails: eager, so `truncate` says so (the fast
    // path would not replay this cut at all: it is switched off here)
    j.fast_off = true;
    j.replay_fault = Some((ApplyStep::Target, false));
    let r = j.truncate(mark + 1);
    assert_matches!(r, Err(JournalError::Internal { .. }));
    assert!(j.broken);
    assert_matches!(j.append(Api::Native, num("A5", 1.0)), Err(JournalError::Broken { at }) if at == mark);
    // above `at`: refused, and nothing changes
    let before = frozen(&mut j);
    assert_matches!(j.truncate(mark + 1), Err(JournalError::Broken { at }) if at == mark);
    assert_matches!(j.truncate(mark + 7), Err(JournalError::Broken { at }) if at == mark);
    assert_eq!(frozen(&mut j), before);
    // below the mark: the usual refusal
    assert_matches!(j.truncate(mark - 1), Err(JournalError::TruncateBeforeCommit { .. }));
    assert_eq!(frozen(&mut j), before);
    // at `at`: recovered, the session's ops are gone and the Journal works
    j.truncate(mark).unwrap();
    assert!(!j.broken);
    assert_eq!(j.log().len(), 0);
    assert_eq!(put(&mut j, num("A3", 33.0)), mark + 1);
    let mut t = open(&oracle());
    put(&mut t, num("A1", 1.0));
    put(&mut t, num("A2", 2.0));
    t.save().unwrap();
    put(&mut t, num("A3", 33.0));
    assert_eq!(j.save().unwrap(), t.save().unwrap());
}

/// A call that panicked left its mark; the truncation settles it first.
#[test]
#[cfg(feature = "fault-injection")]
fn truncate_settles_an_interrupted_call_first() {
    use crate::workbook::ApplyStep;
    let mut j = open(&oracle());
    let q1 = put(&mut j, num("A1", 1.0));
    j.shadow_mut().inject_apply_panic(ApplyStep::Target);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| j.append(Api::Native, num("A2", 22.0))));
    assert!(r.is_err());
    j.truncate(q1).unwrap();
    assert_eq!(j.current_seq(), q1);
    assert_eq!(put(&mut j, num("A2", 3.0)), q1 + 1);
}

// ---- oracle 8 ----

/// One accepted call of a driven case, in the order the Journal took it.
#[derive(Clone, Debug)]
pub(super) enum Step {
    Input(Box<OpInput>),
    Structural(StructOp),
}

/// The calls of `case` as oracle 1 drove them (refused inputs included: a
/// Journal refuses them again), and the Base.
pub(super) fn steps_of(case: &Case) -> (Vec<u8>, Vec<Step>) {
    let p = drive(&case.prefix(case.len()), &mut Tally::default(), &mut FaultQueue::new());
    let mut steps = Vec::new();
    let mut next = p.struct_log.iter().peekable();
    for (n, input) in p.applied.iter().enumerate() {
        while let Some((_, op)) = next.next_if(|(at, _)| *at <= n) {
            steps.push(Step::Structural(*op));
        }
        steps.push(Step::Input(Box::new(input.clone())));
    }
    steps.extend(next.map(|(_, op)| Step::Structural(*op)));
    (p.base.clone(), steps)
}

/// A Journal over `base` that took the first `upto` steps, saving after the
/// `save_after`-th (an earlier save: the Base then holds those ops).
pub(super) fn build(base: &[u8], steps: &[Step], upto: usize, save_after: Option<usize>) -> Journal {
    let mut j = Journal::open(base.to_vec()).unwrap();
    if save_after == Some(0) {
        let _ = j.save();
    }
    for (n, step) in steps[..upto].iter().enumerate() {
        match step {
            Step::Input(i) => drop(j.append(Api::Native, (**i).clone())),
            Step::Structural(s) => journal_structural(&mut j, s).expect("accepted => replays"),
        }
        if save_after == Some(n + 1) {
            let _ = j.save();
        }
    }
    j
}

/// Everything a reader of the Journal sees: normalized reads over a grid, the
/// key index, the echo ends, each key's echo, the counters.
pub(super) fn observe(j: &mut Journal) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for sheet in 0..j.shadow().sheets.len() {
        for row in 1..=10 {
            for col in 'A'..='H' {
                let r = j.read_normalized(sheet, at(&format!("{col}{row}")));
                writeln!(out, "{sheet}{col}{row} {r:?}").unwrap();
            }
        }
    }
    let mut keys: Vec<_> = j.keys().iter().map(|(k, v)| (format!("{k:?}"), v.clone())).collect();
    keys.sort();
    writeln!(out, "keys {keys:?}").unwrap();
    let mut ends: Vec<_> = j.echo_ends.iter().map(|(k, v)| (format!("{k:?}"), *v)).collect();
    ends.sort();
    writeln!(out, "ends {ends:?}").unwrap();
    let ks: Vec<Key> = j.keys().keys().copied().collect();
    let mut echoes: Vec<String> = ks
        .iter()
        .map(|k| format!("{k:?} {:?} {:?}", j.echo_seq(k), j.echo(k)))
        .collect();
    echoes.sort();
    writeln!(out, "echoes {echoes:?}").unwrap();
    writeln!(out, "tracked {:?}", j.tracked_differs()).unwrap();
    writeln!(out, "seqs {} {} {}", j.next_seq(), j.commit_mark, j.log().len()).unwrap();
    out
}

/// What a case's truncation did, for the coverage test.
#[derive(Default, Debug, Clone, Copy)]
struct Counts {
    cut: u32,
    kept_all: u32,
    saved_before: u32,
    structural: u32,
    below_mark: u32,
    skipped: u32,
}

impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, o: Counts) {
        self.cut += o.cut;
        self.kept_all += o.kept_all;
        self.saved_before += o.saved_before;
        self.structural += o.structural;
        self.below_mark += o.below_mark;
        self.skipped += o.skipped;
    }
}

/// Runs `case`, cuts it back to the end of its first `k` ops and compares it
/// with a Journal that ran only those. `save_at`: an earlier save after that
/// many ops, on both.
fn oracle8(case: &Case, k: usize, save_at: Option<usize>) -> Counts {
    let _twins = crate::comments::threads::StateGuids::on();
    let (base, steps) = steps_of(case);
    let k = k % (steps.len() + 1);
    let save_at = save_at.map(|m| m % (steps.len() + 1));
    let mut c = Counts::default();
    let mut a = build(&base, &steps, steps.len(), save_at);
    // the Journal that never had the ops saves only if its save came in time
    let mut b = build(&base, &steps, k, save_at.filter(|&m| m <= k));
    let t = b.current_seq();
    c.structural = u32::from(steps.iter().any(|s| matches!(s, Step::Structural(_))));
    if a.commit_mark > t {
        // the earlier save came after the cut point: the ops are committed
        c.below_mark = 1;
        let before = frozen(&mut a);
        assert_matches!(a.truncate(t), Err(JournalError::TruncateBeforeCommit { .. }));
        assert_eq!(frozen(&mut a), before, "a refusal changed the Journal");
        return c;
    }
    if a.commit_mark != b.commit_mark {
        // saved right after a refused op past the cut: not the same state
        c.skipped = 1;
        return c;
    }
    c.saved_before = u32::from(a.commit_mark > 0);
    c.cut = u32::from(a.current_seq() > t);
    c.kept_all = u32::from(a.current_seq() == t);
    let ids_before = a.ids.clone();
    a.truncate(t).unwrap_or_else(|e| panic!("truncate({t}): {e:?}\nk = {k}, steps = {steps:#?}"));
    // the id counter never rolls back
    assert_eq!(format!("{:?}", a.ids), format!("{ids_before:?}"));
    assert_eq!(a.current_seq(), t);
    let (oa, ob) = (observe(&mut a), observe(&mut b));
    assert!(oa == ob, "a truncated Journal reads differently from one that never had the ops\nk = {k}, t = {t}, save_at = {save_at:?}\nsteps = {steps:#?}\ntruncated:\n{oa}\nfresh:\n{ob}");
    let (sa, sb) = (a.save(), b.save());
    match (sa, sb) {
        (Ok(x), Ok(y)) => assert!(x == y, "the saved bytes differ\nk = {k}, t = {t}, save_at = {save_at:?}\nsteps = {steps:#?}"),
        (Err(_), Err(_)) => {}
        (x, y) => panic!("one side saves: {:?} vs {:?}", x.map(|v| v.len()), y.map(|v| v.len())),
    }
    c
}

pub(super) fn cases() -> u32 {
    std::env::var("OOXML_J3_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(256)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 8 over the keyed and barrier generator.
    #[test]
    fn truncate_equals_never_having_had_the_ops(case in case_s(), k in 0usize..40, save_at in prop::option::of(0usize..12)) {
        oracle8(&case, k, save_at);
    }

    /// The same over cases with structural ops (ids, epochs, style chains).
    #[test]
    fn truncate_equals_never_having_had_the_ops_with_structural_ops(case in structural_case_s(), k in 0usize..40, save_at in prop::option::of(0usize..12)) {
        oracle8(&case, k, save_at);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("OOXML_J3_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000)
    ))]

    #[test]
    #[ignore = "20,000 cases: run by hand (OOXML_J3_CASES)"]
    fn oracle8_20k(case in case_s(), k in 0usize..40, save_at in prop::option::of(0usize..12)) {
        oracle8(&case, k, save_at);
    }

    #[test]
    #[ignore = "20,000 cases: run by hand (OOXML_J3_CASES)"]
    fn oracle8_structural_20k(case in structural_case_s(), k in 0usize..40, save_at in prop::option::of(0usize..12)) {
        oracle8(&case, k, save_at);
    }
}

/// The generators reach the cases oracle 8 is about: a cut that drops ops, a
/// cut at the end, an earlier save, a cut below the mark, structural ops.
#[test]
fn oracle8_generators_reach_every_kind_of_cut() {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut total = Counts::default();
    for i in 0..300 {
        let case = if i % 2 == 0 { case_s().new_tree(&mut runner).unwrap().current() } else { structural_case_s().new_tree(&mut runner).unwrap().current() };
        let k = (0usize..40).new_tree(&mut runner).unwrap().current();
        let save_at = prop::option::of(0usize..12).new_tree(&mut runner).unwrap().current();
        total += oracle8(&case, k, save_at);
    }
    eprintln!("oracle 8 coverage over 300 draws: {total:?}");
    assert!(total.cut >= 50, "{total:?}");
    assert!(total.kept_all >= 5, "{total:?}");
    assert!(total.saved_before >= 20, "{total:?}");
    assert!(total.structural >= 50, "{total:?}");
    assert!(total.below_mark >= 1, "{total:?}");
    let _ = StyleGroup::Font;
}

// ---- review round 1 ----

/// M1: `begin = current_seq()` after a call that panicked is the seq of the
/// settled Journal, so `truncate(begin)` rolls back what came after.
#[test]
#[cfg(feature = "fault-injection")]
fn current_seq_after_a_panicked_call_is_the_settled_seq() {
    let mut j = open(&oracle());
    put(&mut j, num("A2", 9.0));
    j.fail_restore_once = Some(true);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| j.append(Api::Native, num("A2", 2.0))));
    assert!(r.is_err());
    let begin = j.current_seq();
    assert_eq!(begin, 1, "the panicked op is not taken");
    let s = put(&mut j, num("B2", 77.0));
    assert!(s > begin);
    j.truncate(begin).unwrap();
    assert_eq!(j.current_seq(), begin);
    assert_eq!(j.read_normalized(0, at("B2")).unwrap().value, crate::CellValue::Empty);
    let mut t = open(&oracle());
    put(&mut t, num("A2", 9.0));
    same(&mut j, &mut t);
    assert_eq!(j.save().unwrap(), t.save().unwrap());
}

/// A `seq` that was never logged is refused, whatever panicked before.
#[test]
#[cfg(feature = "fault-injection")]
fn a_seq_that_was_never_logged_is_refused_after_a_panic() {
    let mut j = open(&oracle());
    put(&mut j, num("A2", 9.0));
    j.fail_restore_once = Some(true);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| j.append(Api::Native, num("A2", 2.0))));
    assert!(r.is_err());
    // seq 2 was the panicked op's: the settle undoes it, so it is past the end
    assert_matches!(j.truncate(2), Err(JournalError::TruncatePastEnd { seq: 2, last: 1 }));
    assert_eq!(j.current_seq(), 1);
}

/// m2: cuts at every call boundary of a sequence with sheet ops (calc records)
/// or splices, with and without an earlier save: ids, epoch, records, marks,
/// tracked, shadow, echo ends and bytes equal a Journal that took only the
/// kept calls, and so do the bytes after the cut calls are taken again.
fn cut_everywhere(base: &[u8], ops: &[OpInput], save_after: Option<usize>) -> bool {
    let build = |n: usize| {
        let mut j = open(base);
        for (i, op) in ops[..n].iter().enumerate() {
            j.append(Api::Native, op.clone()).unwrap_or_else(|e| panic!("op {i} refused: {e:?}"));
            if save_after == Some(i + 1) {
                j.save().unwrap();
            }
        }
        j
    };
    let mut records_dropped = false;
    for n in save_after.unwrap_or(0)..=ops.len() {
        let mut twin = build(n);
        let mut a = build(ops.len());
        let t = twin.current_seq();
        let had_calcs = !a.calcs.is_empty();
        a.truncate(t).unwrap_or_else(|e| panic!("n = {n}, t = {t}: {e:?}"));
        records_dropped |= had_calcs && a.calcs.len() < build(ops.len()).calcs.len();
        same(&mut a, &mut twin);
        assert_eq!(a.echo_ends, twin.echo_ends, "n = {n}");
        for (i, op) in ops[n..].iter().enumerate() {
            a.append(Api::Native, op.clone()).unwrap_or_else(|e| panic!("n = {n}: cut op {} refused again: {e:?}", n + i));
            twin.append(Api::Native, op.clone()).unwrap_or_else(|e| panic!("n = {n}: cut op {} refused by the twin: {e:?}", n + i));
        }
        assert!(a.save().unwrap() == twin.save().unwrap(), "n = {n}: bytes after taking the cut calls again");
    }
    records_dropped
}

fn sheet_ops() -> Vec<OpInput> {
    use super::sheets::{add, del, mv, ren};
    vec![
        num("A3", 1.0),
        add("Sn", 2),
        cell(2, "B2", CellCall::Number(3.0)),
        mv(3, 0),
        ren("Sb", "Sx"),
        formula("A9", "Sx!A1+1"),
        del("Sc"),
        add("Sm", 0),
        cell(0, "A1", CellCall::String("hi".into())),
        del("Sn"),
    ]
}

fn splice_ops() -> Vec<OpInput> {
    use super::splice::{del_rows, ins_cols, rows_values, splice};
    use crate::journal::ids::Axis as A;
    vec![
        num("A1", 3.0),
        splice(A::Row, 1, 1, rows_values()),
        splice(A::Col, 0, 0, vec![vec![(0, super::splice::wn(1.0))]]),
        del_rows(0, 1),
        ins_cols(1, 1),
        num("B2", 4.0),
    ]
}

#[test]
fn cutting_sheet_ops_at_every_boundary_equals_never_taking_them() {
    for save_after in [None, Some(3), Some(7)] {
        // the sheet ops' calc records go with the ops that made them
        assert!(cut_everywhere(&super::sheets::book(), &sheet_ops(), save_after), "no calc record was dropped (save_after = {save_after:?})");
    }
}

#[test]
fn cutting_splices_at_every_boundary_equals_never_taking_them() {
    for save_after in [None, Some(2), Some(4)] {
        // a splice leaves no calc record to drop
        let dropped = cut_everywhere(&super::splice::base(), &splice_ops(), save_after);
        assert!(!dropped, "splices unexpectedly made calc records (save_after = {save_after:?})");
    }
}

/// The records of cut sheet ops are dropped with them.
#[test]
fn the_calc_records_of_cut_sheet_ops_are_dropped() {
    let mut j = open(&super::sheets::book());
    for op in sheet_ops() {
        let _ = j.append(Api::Native, op);
    }
    assert!(!j.calcs.is_empty());
    j.truncate(0).unwrap();
    assert!(j.calcs.is_empty());
}
