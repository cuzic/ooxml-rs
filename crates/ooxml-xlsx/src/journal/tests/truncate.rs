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
use super::oracle1::{Case, FaultQueue, Tally, case_s, drive, structural_case_s};

fn open(base: &[u8]) -> Journal {
    Journal::open(base.to_vec()).unwrap()
}

fn put(j: &mut Journal, op: OpInput) -> u64 {
    j.append(Api::Native, op).unwrap_or_else(|e| panic!("{e:?}"))
}

fn a2(j: &Journal) -> Key {
    j.field_key(0, at("A2"), Field::Content)
}

/// What a refused call must leave alone: everything `state_of_journal` holds,
/// the echo ends and the generation, and the saved bytes of the Journal.
type Frozen = (JournalState, Vec<((Key, u64), u64)>, u64, Vec<u8>);

fn frozen(j: &mut Journal) -> Frozen {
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
    (state, ends, gen_, bytes)
}

fn assert_refused_unchanged(j: &mut Journal, seq: u64) -> JournalError {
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

/// `TruncateInsideCall` cannot arise until a call logs several ops (a flush,
/// §11): every call is one op, so every `seq` is a boundary. Ledgered N/A;
/// what is checked is that `call_end` names a live boundary and nothing else.
#[test]
fn every_seq_is_a_call_boundary_until_a_flush_exists() {
    let mut j = open(&oracle());
    put(&mut j, num("A1", 1.0));
    put(&mut j, num("A2", 1.0));
    assert_eq!((0..=3).map(|s| j.call_end(s)).collect::<Vec<_>>(), [Some(0), Some(1), Some(2), None]);
    j.save().unwrap();
    put(&mut j, num("A3", 1.0));
    assert_eq!((0..=4).map(|s| j.call_end(s)).collect::<Vec<_>>(), [None, None, Some(2), Some(3), None]);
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
    // the truncation's own replay fails: eager, so `truncate` says so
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
enum Step {
    Input(Box<OpInput>),
    Structural(StructOp),
}

/// The calls of `case` as oracle 1 drove them (refused inputs included: a
/// Journal refuses them again), and the Base.
fn steps_of(case: &Case) -> (Vec<u8>, Vec<Step>) {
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
fn build(base: &[u8], steps: &[Step], upto: usize, save_after: Option<usize>) -> Journal {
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
fn observe(j: &mut Journal) -> String {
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

fn cases() -> u32 {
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
