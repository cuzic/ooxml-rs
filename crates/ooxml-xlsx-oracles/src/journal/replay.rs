// Imports of the library module these tests used to sit in (unused ones are removed by cargo fix).
use std::sync::Arc;
use crate::lib_journal::ids::{ColId, HandleId, RowId, SheetId};
use crate::lib_journal::op::{Op, OpInput, OpKind, SheetCall, SheetLogged};
use crate::error::{Error, Result};
use crate::reference::CellIndex;
use crate::workbook::{CalcPolicy, Workbook};

#[cfg(feature = "fault-injection")]
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::lib_journal::replay::*;
use crate::lib_journal::state::{CellState, Tree};
use crate::lib_journal::CellKey;
use crate::lib_journal::op::{Api, CellCall, ColCall, RowCall, WriteValue};
use crate::journal::fixtures::{group_workbook, large_workbook, oracle_workbook};
use crate::journal::{
    bold, blue, c1, formula, full_format, index_of_key, italic, num, red, remove_formula,
    write_cells,
};
use crate::lib_journal::{part_unchanged, Journal, JournalError};
#[cfg(feature = "fault-injection")]
use crate::workbook::ApplyStep;

pub(crate) fn oracle() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

pub(crate) fn group() -> Vec<u8> {
    group_workbook("A1:H6")
}

pub(crate) fn row(row: u32, call: RowCall) -> OpInput {
    OpInput::ts_new(0, OpKind::Row { row, call })
}

pub(crate) fn cols(first: u32, last: u32, call: ColCall) -> OpInput {
    OpInput::ts_new(0, OpKind::Cols { first, last, call })
}

/// Appends every op; the accepted ones, in order.
pub(crate) fn feed(j: &mut Journal, ops: &[OpInput]) -> Vec<OpInput> {
    let mut ok = Vec::new();
    for op in ops {
        if j.append(Api::Native, op.clone()).is_ok() {
            ok.push(op.clone());
        }
    }
    ok
}

/// A journal that never failed, fed the same accepted inputs.
pub(crate) fn twin(base: &[u8], ops: &[OpInput]) -> Journal {
    let mut t = Journal::open(base.to_vec()).unwrap();
    for op in ops {
        t.append(Api::Native, op.clone())
            .unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    }
    t
}

/// What replay must reproduce for a cell: the census entry, `vm`
/// membership, the row index entry, and the dependents of its inputs.
pub(crate) fn derived(j: &mut Journal, k: &CellKey) -> String {
    let (sheet, at) = index_of_key(j, k);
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

/// The vectors of every sheet, in sheet order, and the tombstones.
pub(crate) fn maps(j: &Journal) -> String {
    let mut out = String::new();
    for s in j.ts_sheets() {
        out.push_str(&format!("{s:?} {:?} {:?}\n", j.ts_rows()[s], j.ts_cols()[s]));
    }
    out.push_str(&format!("{:?} {:?}", j.ts_dead(), j.ts_dead_sheets()));
    out
}

/// White-box equality of a (recovered or rebuilt) Journal with its twin.
pub(crate) fn same(live: &mut Journal, twin: &mut Journal) {
    let log = |j: &Journal| {
        j.log()
            .iter()
            .map(|o| format!("{} {:?} {:?}", o.ts_seq(), o.ts_origin(), o.ts_op()))
            .collect::<Vec<_>>()
    };
    assert_eq!(log(live), log(twin), "log");
    assert_eq!(live.next_seq(), twin.next_seq(), "next_seq");
    assert_eq!(live.keys(), twin.keys(), "keys");
    // J2a: the id maps, the epoch and the marks (the id counter may differ:
    // a refused call discards ids unissued, §4.5)
    assert_eq!(maps(live), maps(twin), "id maps");
    assert_eq!(live.ts_epoch(), twin.ts_epoch(), "epoch");
    assert_eq!(live.ts_calcs(), twin.ts_calcs(), "sheet-op records");
    assert_eq!(live.ts_carried(), twin.ts_carried(), "carried marks");
    assert_eq!(live.ts_dead_fx_changed(), twin.ts_dead_fx_changed(), "dead_fx_changed");
    type Row = (CellKey, bool, Option<Tree>, CellState, Option<u64>, Vec<u64>);
    let tracked = |j: &Journal| -> Vec<Row> {
        j.ts_tracked()
            .iter()
            .map(|(k, t)| (*k, t.ts_differs(), t.ts_snap().node().map(crate::lib_journal::state::tree), t.ts_state().clone(), t.ts_content_seq(), t.ts_style_seqs().clone()))
            .collect()
    };
    assert_eq!(tracked(live), tracked(twin), "tracked");
    assert!(
        live.shadow().to_bytes().unwrap() == twin.shadow().to_bytes().unwrap(),
        "shadow bytes"
    );
    assert_eq!(
        live.shadow().__index_fingerprint(),
        twin.shadow().__index_fingerprint(),
        "index fingerprint"
    );
    let keys: Vec<CellKey> = live.ts_tracked().keys().copied().collect();
    for k in keys {
        assert_eq!(derived(live, &k), derived(twin, &k), "derived {k:?}");
    }
}

/// 12 valid ops on the oracle fixture: hand-offs of nothing, full and
/// content restores, row/col, P1, dynamic. `blue` is left unused.
pub(crate) fn oracle_prefix() -> Vec<OpInput> {
    vec![
        num("A1", 9.0),
        num("A1", 1.0), // full restore
        formula("C3", "1+1"),
        remove_formula("C3"),
        c1("B5", CellCall::ClearValue), // P1 on a missing cell
        row(5, RowCall::Height(20.0)),
        cols(0, 2, ColCall::Width(20.0)),
        c1("A6", CellCall::DynamicFormula("1+1".into())),
        c1("B5", CellCall::Font(italic())),
        c1("D1", CellCall::String("abc".into())),
        c1("C3", CellCall::ClearValue),
        num("C3", 7.0), // write-back after P1
    ]
}

pub(crate) fn group_prefix() -> Vec<OpInput> {
    vec![
        num("A2", 3.0),
        c1("C3", CellCall::Font(bold())),
        row(3, RowCall::Hidden(true)),
        cols(1, 1, ColCall::Outline(2)),
        c1("H1", CellCall::ClearValue),
        formula("B4", "D3+2"),
        num("G4", 1.0),
        row(3, RowCall::Hidden(false)),
        c1("E3", CellCall::Fill(red())),
        write_cells(&[("A1", WriteValue::Number(1.0)), ("B1", WriteValue::ClearValue)]),
        num("A2", 1.0),
        cols(0, 0, ColCall::Hidden(true)),
    ]
}

#[test]
fn replay_rebuild_equals_live() {
    for (base, prefix) in [(oracle(), oracle_prefix()), (group(), group_prefix())] {
        let mut ops = prefix.clone();
        // 40 ops: the prefix, then a second mixed round
        ops.extend([
            c1("A2", CellCall::Number(5.0)),
            c1("A2", CellCall::RemoveFormula),
            c1("B2", CellCall::Bool(true)),
            c1("C2", CellCall::Border(crate::journal::thin())),
            row(7, RowCall::Outline(2)),
            row(7, RowCall::Outline(0)),
            cols(3, 5, ColCall::Width(10.0)),
            cols(4, 4, ColCall::Hidden(true)),
            c1("D2", CellCall::Number(2.0)),
            c1("D2", CellCall::ClearValue),
            c1("C2", CellCall::StyleIndex(1)),
            c1("A1", CellCall::DynamicFormula("1+".into())), // refused
            c1("A8", CellCall::DynamicFormula("2+2".into())),
            c1("A8", CellCall::String("t".into())),
            write_cells(&[("A3", WriteValue::ClearValue), ("B3", WriteValue::Number(2.0))]),
            num("D2", 7.0),
            num("C2", 1.0),
            c1("E3", CellCall::Number(1.5)),
            formula("A9", "A1*2"),
            c1("A9", CellCall::ClearValue),
            row(0, RowCall::Height(30.0)),
            row(0, RowCall::Height(15.0)),
            c1("B1", CellCall::NumFormat("0.00".into())),
            num("B1", 4.0),
        ]);
        let mut j = Journal::open(base.clone()).unwrap();
        let ok = feed(&mut j, &ops);
        assert!(ok.len() >= 30, "{} accepted", ok.len());
        let mut t = twin(&base, &ok);
        j.rebuild().unwrap();
        same(&mut j, &mut t);
        // and the rebuilt Journal goes on like the twin
        let more = [num("A1", 2.0), row(1, RowCall::Height(18.0))];
        feed(&mut j, &more);
        feed(&mut t, &more);
        same(&mut j, &mut t);
    }
}

/// (fixture, prefix, step, the op that reaches it)
#[cfg(feature = "fault-injection")]
fn poison_cases() -> Vec<(Vec<u8>, Vec<OpInput>, ApplyStep, OpInput)> {
    vec![
        (oracle(), oracle_prefix(), ApplyStep::Target, num("A2", 5.0)),
        (
            oracle(),
            oracle_prefix(),
            ApplyStep::LaterTarget,
            write_cells(&[("A2", WriteValue::Number(1.0)), ("A3", WriteValue::Number(2.0))]),
        ),
        (
            oracle(),
            oracle_prefix(),
            ApplyStep::Registries,
            c1("A3", CellCall::Fill(blue())),
        ),
        (group(), group_prefix(), ApplyStep::HandOff, num("D2", 7.0)),
        (oracle(), oracle_prefix(), ApplyStep::Index, formula("A3", "1+1")),
        (
            oracle(),
            oracle_prefix(),
            ApplyStep::RangeFeature,
            row(8, RowCall::Hidden(true)),
        ),
        (
            oracle(),
            oracle_prefix(),
            ApplyStep::Registry,
            c1("A7", CellCall::DynamicFormula("3+3".into())),
        ),
    ]
}

#[test]
#[cfg(feature = "fault-injection")]
fn poison_recovers_without_the_op() {
    for (base, prefix, step, op) in poison_cases() {
        let mut j = Journal::open(base.clone()).unwrap();
        let ok = feed(&mut j, &prefix);
        assert_eq!(ok.len(), prefix.len(), "{step:?}: the prefix is valid");
        let n = ok.len() as u64;
        j.shadow_mut().inject_apply_failure(step);
        let r = j.append(Api::Native, op.clone());
        let Err(JournalError::Internal { seq, source }) = r else {
            panic!("{step:?}: {r:?}");
        };
        assert!(matches!(source, Error::Poisoned(_)), "{step:?}: {source:?}");
        assert_eq!(seq, n + 1, "{step:?}");
        assert!(!j.ts_broken(), "{step:?}");
        let mut t = twin(&base, &ok);
        same(&mut j, &mut t);
        // the next op is Ok with the seq the failed one would have had
        let seq = j.append(Api::Native, num("A2", 6.0)).unwrap();
        assert_eq!(seq, n + 1, "{step:?}");
        t.append(Api::Native, num("A2", 6.0)).unwrap();
        same(&mut j, &mut t);
    }
}

#[test]
#[cfg(feature = "fault-injection")]
fn panic_recovers_on_the_next_call() {
    let mut j = Journal::open(oracle()).unwrap();
    let ok = feed(&mut j, &oracle_prefix());
    j.shadow_mut().inject_apply_panic(ApplyStep::Target);
    let r = catch_unwind(AssertUnwindSafe(|| j.append(Api::Native, num("A2", 5.0))));
    assert!(r.is_err(), "the injected panic got out");
    assert!(j.ts_stale().is_some(), "a call that panicked leaves its mark");
    let next = num("A3", 6.0);
    let seq = j.append(Api::Native, next.clone()).unwrap();
    assert_eq!(seq, ok.len() as u64 + 1);
    let mut all = ok;
    all.push(next);
    let mut t = twin(&oracle(), &all);
    same(&mut j, &mut t);
}

#[test]
fn restore_failure_recovers() {
    let mut j = Journal::open(oracle()).unwrap();
    let ok = feed(&mut j, &oracle_prefix());
    // A2 is untouched so far: a change then its revert is a full restore
    assert!(j.append(Api::Native, num("A2", 9.0)).is_ok());
    let mut prefix = ok;
    prefix.push(num("A2", 9.0));
    *j.ts_fail_restore_once_mut() = Some(false);
    let r = j.append(Api::Native, num("A2", 2.0));
    let Err(JournalError::Internal { seq, .. }) = r else {
        panic!("{r:?}");
    };
    assert_eq!(seq, prefix.len() as u64 + 1);
    assert!(!j.ts_broken());
    let mut t = twin(&oracle(), &prefix);
    same(&mut j, &mut t);
    j.append(Api::Native, num("A2", 2.0)).unwrap();
    t.append(Api::Native, num("A2", 2.0)).unwrap();
    same(&mut j, &mut t);
}

/// A panic outside the workbook's own apply leaves the shadow unpoisoned:
/// only the stale mark tells the next call to recover.
#[test]
fn a_panic_outside_the_workbook_recovers_on_the_next_call() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let mut j = Journal::open(oracle()).unwrap();
    let mut ok = feed(&mut j, &oracle_prefix());
    ok.extend(feed(&mut j, &[num("A2", 9.0)]));
    *j.ts_fail_restore_once_mut() = Some(true);
    let r = catch_unwind(AssertUnwindSafe(|| j.append(Api::Native, num("A2", 2.0))));
    assert!(r.is_err());
    assert!(j.shadow().check_poisoned().is_ok(), "not poisoned");
    assert!(j.ts_stale().is_some());
    let next = c1("A3", CellCall::Number(4.0));
    let seq = j.append(Api::Native, next.clone()).unwrap();
    assert_eq!(seq, ok.len() as u64 + 1);
    ok.push(next);
    let mut t = twin(&oracle(), &ok);
    same(&mut j, &mut t);
}

#[test]
#[cfg(feature = "fault-injection")]
fn replay_failure_breaks() {
    let mut j = Journal::open(oracle()).unwrap();
    feed(&mut j, &[num("A1", 9.0), num("A2", 1.0)]);
    // the first replayed op fails, so the recovery fails
    *j.ts_replay_fault_mut() = Some((ApplyStep::Target, false));
    j.shadow_mut().inject_apply_failure(ApplyStep::Target);
    let r = j.append(Api::Native, num("A3", 4.0));
    assert!(matches!(r, Err(JournalError::Internal { .. })), "{r:?}");
    assert!(j.ts_broken());
    let r = j.append(Api::Native, num("A3", 4.0));
    assert!(matches!(r, Err(JournalError::Broken { .. })), "{r:?}");
}

/// M1 (round 1): a panic inside a recovery's replay must not leave a
/// half-rebuilt Journal that accepts calls. ADR 0024 §3.2/§9.3: a replay
/// that does not return `Ok` leaves the Journal broken.
#[test]
#[cfg(feature = "fault-injection")]
fn a_panic_during_replay_leaves_the_journal_broken() {
    let mut j = Journal::open(oracle()).unwrap();
    feed(&mut j, &[num("A1", 9.0), num("A1", 1.0), num("B1", 5.0)]);
    *j.ts_fail_restore_once_mut() = Some(true);
    j.shadow_mut().inject_apply_failure(ApplyStep::Target);
    // the apply fails, recover replays, and the replay's restore panics
    let r = catch_unwind(AssertUnwindSafe(|| j.append(Api::Native, num("A2", 5.0))));
    assert!(r.is_err(), "the panic got out of the replay");
    assert!(j.ts_broken(), "a replay that did not finish keeps the mark");
    let r = j.append(Api::Native, c1("C1", CellCall::Number(2.0)));
    assert!(matches!(r, Err(JournalError::Broken { .. })), "{r:?}");
    // an explicit rebuild succeeds and equals the twin
    j.rebuild().unwrap();
    let mut t = twin(
        &oracle(),
        &[num("A1", 9.0), num("A1", 1.0), num("B1", 5.0)],
    );
    same(&mut j, &mut t);
}

/// m1 (round 1): the failing op touches a new cell (C3, never touched
/// before: writing its own value is a no-op write-back) and then fails;
/// replay must clear `tracked`, or C3 stays tracked after the recovery.
#[test]
fn restore_failure_after_a_new_cell_recovers() {
    let mut j = Journal::open(oracle()).unwrap();
    let ok = feed(&mut j, &[num("A1", 9.0), num("A1", 1.0), num("B1", 5.0)]);
    *j.ts_fail_restore_once_mut() = Some(false);
    // same content, other style: applies, then a content restore fails
    // (a same-value write would skip under R1 and restore nothing)
    let r = j.append(
        Api::Native,
        c1("C3", CellCall::NumberWithFormat(7.0, full_format())),
    );
    assert!(matches!(r, Err(JournalError::Internal { .. })), "{r:?}");
    assert!(!j.ts_broken());
    let mut t = twin(&oracle(), &ok);
    same(&mut j, &mut t);
}

#[test]
fn m1_none_is_changed() {
    let s = |t: &str| Some(t.to_owned());
    assert!(part_unchanged(&s("a"), &s("a")));
    assert!(!part_unchanged(&s("a"), &s("b")));
    assert!(!part_unchanged(&None, &s("a")));
    assert!(!part_unchanged(&s("a"), &None));
    assert!(!part_unchanged(&None, &None), "None is never 'the same'");
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "an untracked target without a snapshot error")]
fn n1_untracked_target_asserts() {
    let mut j = Journal::open(oracle()).unwrap();
    *j.ts_drop_fresh_once_mut() = true;
    // a changing write (a same-value write would skip under R1)
    let _ = j.append(Api::Native, num("A1", 9.0));
}

/// The input of a logged op is the op the caller gave (ids round trip).
#[test]
fn input_of_round_trips() {
    let mut j = Journal::open(oracle()).unwrap();
    let ok = feed(&mut j, &oracle_prefix());
    for (lo, input) in j.log().to_vec().iter().zip(&ok) {
        let back = j.input_of(&lo.ts_op()).unwrap();
        assert_eq!(format!("{back:?}"), format!("{input:?}"));
    }
}

/// Replay cost: 1,000 and 2,000 mixed ops, `rebuild()` against the total
/// append time and `from_bytes` (oracle 10; not a gate).
///
/// `cargo test -p ooxml-xlsx --release --all-features --lib journal::replay -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn replay_cost() {
    use std::time::Instant;
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }
    fn ops(rows: u32, n: u32) -> Vec<OpInput> {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        (0..n)
            .map(|_| {
                let at = CellIndex {
                    row: (rng.next() % u64::from(rows)) as u32,
                    col: (rng.next() % 10) as u32,
                };
                let call = match rng.next() % 4 {
                    0 | 1 => CellCall::Number((rng.next() % 1000) as f64),
                    2 => CellCall::String(format!("s{}", rng.next() % 50)),
                    _ if rng.next().is_multiple_of(2) => CellCall::Font(
                        if rng.next().is_multiple_of(2) { bold() } else { italic() },
                    ),
                    _ => CellCall::Fill(if rng.next().is_multiple_of(2) { red() } else { blue() }),
                };
                OpInput::ts_new(0, OpKind::Cell { at, call })
            })
            .collect()
    }
    println!(
        "profile: {}",
        if cfg!(debug_assertions) { "debug" } else { "release" }
    );
    for rows in [10_000u32, 100_000] {
        let base = large_workbook(rows);
        let from_bytes = {
            let t = Instant::now();
            drop(Workbook::from_bytes(base.clone()).unwrap());
            t.elapsed().as_secs_f64() * 1e3
        };
        for n in [1_000u32, 2_000] {
            let all = ops(rows, n);
            let mut j = Journal::open(base.clone()).unwrap();
            let t = Instant::now();
            for op in &all {
                let _ = j.append(Api::Native, op.clone());
            }
            let append_ms = t.elapsed().as_secs_f64() * 1e3;
            let mut runs: Vec<f64> = (0..3)
                .map(|_| {
                    let t = Instant::now();
                    j.rebuild().unwrap();
                    t.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            runs.sort_by(f64::total_cmp);
            println!(
                "rows {rows:>7}, {n} ops ({} logged): rebuild median {:.1} ms, appends {append_ms:.1} ms, from_bytes {from_bytes:.1} ms",
                j.log().len(),
                runs[1]
            );
        }
    }
}
