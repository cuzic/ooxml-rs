//! J3a: echo records and the rest of §10.1 (ADR-0024 oracle 7): a save keeps
//! each live echo as a record, an ended one is dropped, a second save of an
//! empty Journal is byte-identical, a replay after a save rebuilds the keys
//! and ends. One mutant for each piece of code.

use std::assert_matches;

use proptest::prelude::*;

use super::barrier::merge_clearing;
use super::oracle1::{FaultQueue, Tally, case_s, drive, structural_case_s};
use super::*;
use crate::lib_journal::commit::SaveMutant;
use crate::lib_journal::ids::{Axis, StepKind};
use crate::lib_journal::op::{Field, StyleGroup};
use crate::journal::replay::oracle;
use crate::lib_journal::view::Echo;

const FONT: Field = Field::Style(StyleGroup::Font);
const FILL: Field = Field::Style(StyleGroup::Fill);

fn open(base: &[u8], m: Option<SaveMutant>) -> Journal {
    let mut j = Journal::open(base.to_vec()).unwrap();
    *j.ts_mutant_mut() = m;
    j
}

fn put(j: &mut Journal, op: OpInput) -> u64 {
    j.append(Api::Native, op).unwrap_or_else(|e| panic!("{e:?}"))
}

fn k(j: &Journal, a1: &str, field: Field) -> Key {
    j.field_key(0, at(a1), field)
}

fn rows(kind: StepKind, at: u32, count: u32) -> OpInput {
    OpInput::ts_new(0, OpKind::Structural { axis: Axis::Row, kind, at, count })
}

/// The echo as text (`None`: the normalized read).
fn shown(j: &mut Journal, key: &Key) -> Option<String> {
    j.echo(key).unwrap().map(|e| format!("{e:?}"))
}

// ---- fixed cases ----

#[test]
fn a_save_keeps_the_echo_and_a_second_save_is_the_first_output() {
    let mut j = open(&oracle(), None);
    let q = put(&mut j, num("A2", 7.0));
    let key = k(&j, "A2", Field::Content);
    let out = j.save().unwrap();
    assert_eq!(j.echo_seq(&key).unwrap(), Some(q));
    assert_matches!(j.echo(&key).unwrap(), Some(Echo::Cell(CellCall::Number(v))) if *v == 7.0);
    assert!(j.save().unwrap() == out, "an empty Journal saves the Base");
    assert_eq!(j.echo_seq(&key).unwrap(), Some(q));
    assert_eq!(j.records().len(), 1);
    assert!(j.ts_dead().is_empty() && j.ts_dead_sheets().is_empty(), "the tombstones go at the save");
}

/// The commit mark uses both records carried from earlier saves and records
/// created by the latest save when truncation replays the kept prefix.
#[test]
fn truncate_to_commit_restores_saved_echo_records() {
    let mut j = open(&oracle(), None);
    let first_seq = put(&mut j, num("A2", 7.0));
    j.save().unwrap();
    let second_seq = put(&mut j, num("E9", 1.0));
    let saved = j.save().unwrap();
    let mark = j.current_seq();
    assert_eq!(mark, second_seq);

    let first = k(&j, "A2", Field::Content);
    let second = k(&j, "E9", Field::Content);
    let overwrite_first = put(&mut j, num("A2", 70.0));
    let overwrite_second = put(&mut j, num("E9", 10.0));
    assert_eq!(j.echo_seq(&first).unwrap(), Some(overwrite_first));
    assert_eq!(j.echo_seq(&second).unwrap(), Some(overwrite_second));

    j.truncate(mark).unwrap();

    assert_eq!(j.current_seq(), mark);
    assert_eq!(j.echo_seq(&first).unwrap(), Some(first_seq));
    assert_eq!(j.echo_seq(&second).unwrap(), Some(second_seq));
    assert_matches!(j.echo(&first).unwrap(), Some(Echo::Cell(CellCall::Number(v))) if *v == 7.0);
    assert_matches!(j.echo(&second).unwrap(), Some(Echo::Cell(CellCall::Number(v))) if *v == 1.0);
    assert!(j.save().unwrap() == saved, "saving after rollback preserves the last output");
}

#[test]
fn mutant_fold_origins_at_compaction_is_killed() {
    let scenario = |m| {
        let mut j = open(&oracle(), m);
        put(&mut j, num("A2", 7.0));
        let key = k(&j, "A2", Field::Content);
        j.save().unwrap();
        assert!(j.echo_seq(&key).unwrap().is_some(), "the record survives the save");
    };
    scenario(None);
    assert!(super::ledger::caught(|| scenario(Some(SaveMutant::FoldOriginsAtCompaction))));
}

#[test]
fn a_font_record_survives_set_fill_and_is_ended_by_set_font() {
    let mut j = open(&oracle(), None);
    let q = put(&mut j, c1("A2", CellCall::Font(italic())));
    let (font, fill) = (k(&j, "A2", FONT), k(&j, "A2", FILL));
    j.save().unwrap();
    let f = put(&mut j, c1("A2", CellCall::Fill(red())));
    assert_eq!(j.echo_seq(&font).unwrap(), Some(q), "a fill write ends no font echo");
    assert_eq!(j.echo_seq(&fill).unwrap(), Some(f));
    let g = put(&mut j, c1("A2", CellCall::Font(bold())));
    assert_eq!(j.echo_seq(&font).unwrap(), Some(g), "set_font ends the record");
    // and the new echo is the new input
    assert_matches!(j.echo(&font).unwrap(), Some(Echo::Cell(CellCall::Font(_))));
}

/// Writes `A2 = 7` (and what `before` adds), saves, runs `after`, and says
/// whether the key still echoes.
fn ended_by(before: &[OpInput], after: &[OpInput], a1: &str, m: Option<SaveMutant>) -> (bool, Journal) {
    let mut j = open(&oracle(), m);
    for op in before {
        put(&mut j, op.clone());
    }
    let key = k(&j, a1, Field::Content);
    j.save().unwrap();
    assert!(j.echo_seq(&key).unwrap().is_some(), "{a1} echoes after the save");
    for op in after {
        put(&mut j, op.clone());
    }
    (j.echo_seq(&key).unwrap().is_some(), j)
}

#[test]
fn a_record_ends_by_id_death() {
    let (live, _) = ended_by(&[num("A5", 7.0)], &[rows(StepKind::Delete, 4, 1)], "A5", None);
    assert!(!live);
    // a shift is not a death: the echo follows the id
    let (live, _) = ended_by(&[num("A5", 7.0)], &[rows(StepKind::Insert, 0, 1)], "A5", None);
    assert!(live);
}

#[test]
fn a_record_ends_by_a_formula_rewritten_by_a_structural_op() {
    let (live, _) = ended_by(&[formula("E1", "B5*2")], &[rows(StepKind::Insert, 1, 1)], "E1", None);
    assert!(!live, "owner decision 2: a pre-save record ends too");
    // a structural op that leaves the text alone keeps it
    let (live, _) = ended_by(&[formula("E1", "B1*2")], &[rows(StepKind::Insert, 3, 1)], "E1", None);
    assert!(live);
}

#[test]
fn a_record_ends_by_a_barrier_op() {
    let (live, _) = ended_by(&[num("B2", 7.0)], &[merge_clearing("A2:C2")], "B2", None);
    assert!(!live);
}

#[test]
fn an_ended_record_is_dropped_at_the_next_save() {
    let scenario = |m| {
        let (_, mut j) = ended_by(&[num("A5", 7.0)], &[rows(StepKind::Delete, 4, 1)], "A5", m);
        assert_eq!(j.records().len(), 1, "the ended record waits for the save");
        j.save().unwrap();
        assert!(j.records().is_empty(), "an ended record is dropped");
        assert!(j.keys().is_empty());
    };
    scenario(None);
    assert!(super::ledger::caught(|| scenario(Some(SaveMutant::SaveKeepsEndedRecord))));
}

/// The Journal's echo state, white-box.
fn echo_state(j: &Journal) -> String {
    let mut keys: Vec<String> = j.keys().iter().map(|(k, v)| format!("{k:?} {v:?}")).collect();
    keys.sort();
    let mut ends: Vec<String> = j.ts_echo_ends().iter().map(|(k, v)| format!("{k:?} {v}")).collect();
    ends.sort();
    let mut recs: Vec<String> = j.records().iter().map(|(k, v)| format!("{k:?} {v:?}")).collect();
    recs.sort();
    format!("{keys:#?}\n{ends:#?}\n{recs:#?}")
}

#[test]
fn a_replay_after_a_save_rebuilds_the_keys_and_the_ends() {
    let scenario = |m| {
        let mut j = open(&oracle(), m);
        put(&mut j, num("A2", 7.0));
        put(&mut j, c1("A3", CellCall::Font(italic())));
        let (a2, a3) = (k(&j, "A2", Field::Content), k(&j, "A3", FONT));
        j.save().unwrap();
        put(&mut j, num("A2", 8.0)); // ends the A2 record
        put(&mut j, c1("A3", CellCall::Fill(red())));
        let before = echo_state(&j);
        let echoes = (shown(&mut j, &a2), shown(&mut j, &a3));
        j.rebuild().unwrap();
        assert_eq!(echo_state(&j), before, "replay rebuilds the keys and ends");
        assert_eq!((shown(&mut j, &a2), shown(&mut j, &a3)), echoes);
        assert!(echoes.1.is_some(), "the font record is still live");
    };
    scenario(None);
    assert!(super::ledger::caught(|| scenario(Some(SaveMutant::ReplayDropsRecords))));
}

#[test]
#[cfg(feature = "fault-injection")]
fn a_failed_save_leaves_the_records_keys_and_ends_unchanged() {
    use super::commit::STEPS;
    for step in STEPS {
        let mut j = open(&oracle(), None);
        put(&mut j, num("A2", 7.0));
        put(&mut j, c1("A3", CellCall::Font(italic())));
        j.save().unwrap();
        put(&mut j, num("A2", 8.0));
        put(&mut j, c1("A4", CellCall::Font(bold())));
        let before = echo_state(&j);
        let base = j.base().clone();
        *j.ts_save_fault_mut() = Some((step, false));
        assert!(j.save().is_err(), "{step:?}");
        assert_eq!(echo_state(&j), before, "{step:?}: Err changes no record, key or end");
        assert!(j.base() == &base, "{step:?}");
    }
}

// ---- oracle 7, generated ----

fn j3_cases() -> u32 {
    crate::journal::case_count("OOXML_J3_CASES", 256)
}

/// Every key's echo, with the cell its ids resolve to.
fn echo_view(j: &mut Journal) -> Vec<String> {
    let mut keys: Vec<Key> = j.keys().keys().copied().collect();
    keys.sort_by_key(|k| format!("{k:?}"));
    let mut out = Vec::new();
    for key in keys {
        let seq = j.echo_seq(&key).unwrap();
        let echo = shown(j, &key);
        let index = match key {
            Key::Cell { sheet, row, col, .. } => j.cell_index(&CellKey::ts_new(sheet, row, col)),
            _ => None,
        };
        if echo.is_some() {
            out.push(format!("{key:?} {seq:?} {echo:?} {index:?}"));
        }
    }
    out
}

/// Where every cell key the Journal knows now resolves (tracked, carried and
/// echo keys alike).
pub(super) fn cell_keys(j: &Journal) -> Vec<CellKey> {
    let mut ks: Vec<CellKey> = j.ts_tracked().keys().chain(j.ts_carried().keys()).copied().collect();
    for k in j.keys().keys() {
        if let Key::Cell { sheet, row, col, .. } = *k {
            ks.push(CellKey::ts_new(sheet, row, col));
        }
    }
    ks.sort();
    ks.dedup();
    ks
}

fn indexes(j: &Journal, ks: &[CellKey]) -> Vec<String> {
    ks.iter().map(|k| format!("{k:?} {:?}", j.cell_index(k))).collect()
}

/// Session 2: each `(a, b)` picks an op near a key the first session wrote
/// (a write to the same key, another group, a row delete or insert) or an
/// unrelated write. A refused op is skipped.
pub(super) fn session_two(j: &mut Journal, ks: &[CellKey], s2: &[(u8, u8)]) {
    for &(a, b) in s2 {
        let (row, col) = ks
            .get(usize::from(a) % ks.len().max(1))
            .and_then(|k| j.cell_index(k))
            .map_or((u32::from(a % 5), u32::from(b % 3)), |(_, ix)| (ix.row, ix.col));
        let cell = CellIndex { row, col };
        let op = match b % 6 {
            0 => OpInput::ts_new(0, OpKind::Cell { at: cell, call: CellCall::Number(f64::from(a)) }),
            1 => OpInput::ts_new(0, OpKind::Cell { at: cell, call: CellCall::Font(italic()) }),
            2 => rows(StepKind::Delete, row, 1),
            3 => rows(StepKind::Insert, row, 1),
            4 => OpInput::ts_new(0, OpKind::Cell { at: CellIndex { row: 20, col: 9 }, call: CellCall::Number(1.0) }),
            _ => OpInput::ts_new(0, OpKind::Cell { at: cell, call: CellCall::Fill(red()) }),
        };
        let _ = j.append(Api::Native, op);
    }
}

/// Oracle 7 over one generated case, then a second session `s2`: every echo
/// live before a save reads the same after it, after a replay and (the
/// session's saves compact) after the second save; the second save of an
/// empty Journal is the first output; every cell key resolves to the same
/// index across each save and replay.
pub(super) fn check_compaction(case: &super::oracle1::Case, s2: &[(u8, u8)], m: Option<SaveMutant>) -> Result<(), String> {
    let _twins = crate::comments::threads::StateGuids::on();
    let mut tally = Tally::default();
    tally.mutant = m;
    let mut p = drive(case, &mut tally, &mut FaultQueue::new());
    let ks = cell_keys(&p.j);
    let (before, ix_before) = (echo_view(&mut p.j), indexes(&p.j, &ks));
    let out1 = p.j.save().map_err(|e| format!("{e:?}"))?;
    if echo_view(&mut p.j) != before || indexes(&p.j, &ks) != ix_before {
        return Err(format!("echoes or indexes differ across the save\nbefore {before:#?}"));
    }
    if p.j.save().map_err(|e| format!("{e:?}"))? != out1 {
        return Err("the second save is not the first output".into());
    }
    p.j.rebuild().map_err(|e| format!("{e:?}"))?;
    if echo_view(&mut p.j) != before || indexes(&p.j, &ks) != ix_before {
        return Err("echoes or indexes differ across a replay".into());
    }
    // session 2: records end (same key or group, id death, structural
    // rewrite) or survive an unrelated write; the save compacts
    session_two(&mut p.j, &ks, s2);
    let (mid, ix_mid) = (echo_view(&mut p.j), indexes(&p.j, &ks));
    p.j.rebuild().map_err(|e| format!("{e:?}"))?;
    if echo_view(&mut p.j) != mid || indexes(&p.j, &ks) != ix_mid {
        return Err(format!("a replay with session-2 ops differs\nbefore {mid:#?}"));
    }
    let out2 = p.j.save().map_err(|e| format!("{e:?}"))?;
    if echo_view(&mut p.j) != mid || indexes(&p.j, &ks) != ix_mid {
        return Err(format!("echoes or indexes differ across the second compaction\nbefore {mid:#?}"));
    }
    p.j.rebuild().map_err(|e| format!("{e:?}"))?;
    if echo_view(&mut p.j) != mid || p.j.save().map_err(|e| format!("{e:?}"))? != out2 {
        return Err("a replay or a third save differs".into());
    }
    Ok(())
}

pub(super) fn s2_s() -> impl Strategy<Value = Vec<(u8, u8)>> {
    prop::collection::vec((any::<u8>(), any::<u8>()), 0..6)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(j3_cases()))]

    #[test]
    fn oracle_7_keyed_cases(case in case_s(), s2 in s2_s()) {
        check_compaction(&case, &s2, None).map_err(TestCaseError::fail)?;
    }

    #[test]
    fn oracle_7_structural_cases(case in structural_case_s(), s2 in s2_s()) {
        check_compaction(&case, &s2, None).map_err(TestCaseError::fail)?;
    }
}

#[test]
fn a_session_one_record_survives_an_unrelated_write_and_a_save() {
    let scenario = |m| {
        let mut j = open(&oracle(), m);
        let q = put(&mut j, num("A2", 7.0));
        let key = k(&j, "A2", Field::Content);
        j.save().unwrap();
        put(&mut j, num("E9", 1.0));
        let out = j.save().unwrap(); // a non-empty log: the save compacts
        assert_eq!(j.echo_seq(&key).unwrap(), Some(q), "the record outlives the second save");
        assert_matches!(j.echo(&key).unwrap(), Some(Echo::Cell(CellCall::Number(v))) if *v == 7.0);
        assert!(!out.is_empty());
    };
    scenario(None);
    assert!(super::ledger::caught(|| scenario(Some(SaveMutant::DropRecordsAtCompaction))));
}

/// The generated cases catch the compaction mutants too (they reach a live
/// echo before a save).
#[test]
fn generated_cases_kill_fold_and_replay_mutants() {
    if crate::journal::skip_in_pr("generated_cases_kill_fold_and_replay_mutants") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    for m in [
        SaveMutant::FoldOriginsAtCompaction,
        SaveMutant::ReplayDropsRecords,
        SaveMutant::DropRecordsAtCompaction,
    ] {
        let mut runner = TestRunner::deterministic();
        let mut killed = false;
        for _ in 0..400 {
            let (case, s2) = (case_s(), s2_s()).new_tree(&mut runner).unwrap().current();
            if check_compaction(&case, &s2, Some(m)).is_err() {
                killed = true;
                break;
            }
        }
        assert!(killed, "{m:?} survived 400 generated cases");
    }
}

// ---- J3e-b (PR #285 round 2, m1): the record's `api` ----

/// Each record keeps the `api` of the call that wrote it: when the save
/// makes it (a session op above the mark), when a later save carries it, and
/// after a replay rebuilds the Journal from the commit mark.
#[test]
fn an_echo_record_keeps_the_api_of_its_call() {
    let mut j = open(&oracle(), None);
    let apis = [("A2", Api::Python), ("B2", Api::SheetJs), ("C2", Api::ExcelJs), ("A3", Api::Native)];
    for (a1, api) in apis {
        j.append(api, num(a1, 7.0)).unwrap();
    }
    let check = |j: &Journal, when: &str| {
        for (a1, api) in apis {
            let r = j.records().get(&k(j, a1, Field::Content)).unwrap_or_else(|| panic!("{when}: no record for {a1}"));
            assert_eq!(r.ts_api(), api, "{when}: {a1}");
        }
    };
    j.save().unwrap();
    check(&j, "after the first save");
    // a second session: a write with another api to one key, then a save that carries the rest
    j.append(Api::Python, num("E9", 1.0)).unwrap();
    j.save().unwrap();
    check(&j, "carried by the second save");
    assert_eq!(j.records()[&k(&j, "E9", Field::Content)].ts_api(), Api::Python);
    // a replay seeds the keys from the records and keeps them
    j.rebuild().unwrap();
    check(&j, "after a replay");
    // a rewrite of the key replaces the record's api at the next save
    j.append(Api::ExcelJs, num("A2", 8.0)).unwrap();
    j.save().unwrap();
    assert_eq!(j.records()[&k(&j, "A2", Field::Content)].ts_api(), Api::ExcelJs);
    for (a1, api) in &apis[1..] {
        assert_eq!(j.records()[&k(&j, a1, Field::Content)].ts_api(), *api, "{a1} after the third save");
    }
}
