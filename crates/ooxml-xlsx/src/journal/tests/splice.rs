//! Splice (ADR-0024 §8.2 Q2 (A), §4.5), echo ends (§6.1) and oracle 11 across
//! epochs (J2d): the call is one `seq` of up to three sub-steps and atomic;
//! an echo ends by its id's death and by a structural op rewriting its
//! session formula; histories with noise save byte-identically within an
//! epoch and P-equal across one.
//!
//! Calc for structural ops is J2b's: no strips are checked here.

use std::collections::HashMap;

use proptest::prelude::*;

use super::fixtures::oracle_workbook;
use super::*;
use crate::journal::ids::{Axis, ColId, RowId, StepKind};
use crate::journal::commit::SaveMutant;
use crate::journal::op::{Field, Op, OpKind, SpliceStep, apply_seq};
use crate::journal::replay::tests::{feed, same, twin};
use crate::journal::view::Echo;

/// Hand mutants of splice atomicity and echo ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpliceMutant {
    /// A part-way refusal leaves the sub-steps it applied (no undo by replay).
    PartWayKeepsSteps,
    /// An echo is not ended by its id's death.
    EchoKeptOnDeath,
    /// An echo is not ended by a structural op rewriting its session formula.
    EchoKeptOnRewrite,
    /// The rewritten-formula check runs per structural sub-step, not on the
    /// net text after the whole splice.
    PerStepRewrite,
}

#[cfg(test)]
crate::mutant_env::named_mutant!(SpliceMutant, "splice.rs", [
    PartWayKeepsSteps,
    EchoKeptOnDeath,
    EchoKeptOnRewrite,
    PerStepRewrite,
]);

pub(super) fn base() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

pub(super) fn wn(v: f64) -> WriteValue {
    WriteValue::Number(v)
}

fn wf(t: &str) -> WriteValue {
    WriteValue::Formula(t.into())
}

fn ws(t: &str) -> WriteValue {
    WriteValue::String(t.into())
}

type Lines = Vec<Vec<(u32, WriteValue)>>;

fn splice_on(sheet: usize, axis: Axis, at: u32, delete: u32, values: Lines) -> OpInput {
    OpInput {
        sheet,
        kind: OpKind::Splice { axis, at, delete, values },
    }
}

pub(super) fn splice(axis: Axis, at: u32, delete: u32, values: Lines) -> OpInput {
    splice_on(0, axis, at, delete, values)
}

pub(super) fn ins_rows(at: u32, n: u32) -> OpInput {
    OpInput {
        sheet: 0,
        kind: OpKind::Structural { axis: Axis::Row, kind: StepKind::Insert, at, count: n },
    }
}

pub(super) fn del_rows(at: u32, n: u32) -> OpInput {
    OpInput {
        sheet: 0,
        kind: OpKind::Structural { axis: Axis::Row, kind: StepKind::Delete, at, count: n },
    }
}

pub(super) fn ins_cols(at: u32, n: u32) -> OpInput {
    OpInput {
        sheet: 0,
        kind: OpKind::Structural { axis: Axis::Col, kind: StepKind::Insert, at, count: n },
    }
}

fn del_cols(at: u32, n: u32) -> OpInput {
    OpInput {
        sheet: 0,
        kind: OpKind::Structural { axis: Axis::Col, kind: StepKind::Delete, at, count: n },
    }
}

fn open(base: &[u8]) -> Journal {
    Journal::open(base.to_vec()).unwrap()
}

fn key(j: &Journal, sheet: usize, a1: &str) -> Key {
    j.field_key(sheet, at(a1), Field::Content)
}

fn bytes(j: &Journal) -> Vec<u8> {
    j.shadow().to_bytes().unwrap()
}

/// The formula text and the number at a shadow cell.
fn formula_at(j: &mut Journal, sheet: usize, row: u32, col: u32) -> Option<String> {
    let ws = j.shadow_mut().worksheet_by_index(sheet).unwrap();
    ws.cell(row, col).unwrap().and_then(|c| c.formula())
}

fn number_at(j: &mut Journal, sheet: usize, row: u32, col: u32) -> Option<f64> {
    let ws = j.shadow_mut().worksheet_by_index(sheet).unwrap();
    match ws.cell(row, col).unwrap()?.value().unwrap() {
        crate::CellValue::Number(n) => Some(n),
        _ => None,
    }
}

/// Everything a refused call must leave alone, by name: the Journal's own
/// state, the vectors, tombstones, echo ends, snapshots and the sheet parts.
fn fp(j: &mut Journal) -> Vec<(&'static str, String)> {
    let sheets = j.shadow().sheets.len();
    let mut ends: Vec<String> = j.echo_ends.iter().map(|(k, v)| format!("{k:?}={v}")).collect();
    ends.sort();
    let mut keys: Vec<String> = j.keys.iter().map(|(k, v)| format!("{k:?}={v:?}")).collect();
    keys.sort();
    let parts: Vec<Option<String>> = (0..sheets).map(|s| j.sheet_part_text(s)).collect();
    vec![
        ("log", format!("{:?}", j.log)),
        ("next_seq", j.next_seq.to_string()),
        ("keys", keys.join(";")),
        ("echo ends", ends.join(";")),
        ("raw inputs", format!("{:?}", j.raw_input.keys().collect::<Vec<_>>())),
        ("snapshots", format!("{:?}", j.tracked_differs())),
        ("vectors", crate::journal::replay::tests::maps(j)),
        ("epoch", j.epoch.0.to_string()),
        ("carried", format!("{:?}", j.carried)),
        ("dead_fx_changed", j.dead_fx_changed.to_string()),
        ("sheet parts", format!("{parts:?}")),
    ]
}

/// The next id the counter would draw (it may only grow).
fn counter(j: &Journal) -> u64 {
    j.ids.clone().take(0)
}

fn first_difference(a: &[(&'static str, String)], b: &[(&'static str, String)]) -> Option<String> {
    a.iter().zip(b).find(|(x, y)| x != y).map(|(x, _)| x.0.to_owned())
}

// ---------------------------------------------------------------------
// the shape: one seq, up to three sub-steps, the sequential reference

pub(super) fn rows_values() -> Lines {
    vec![vec![(0, wn(5.0)), (1, wn(6.0))], vec![(2, wf("A1*2"))]]
}

#[test]
fn a_splice_is_one_logged_op_of_up_to_three_steps() {
    let mut j = open(&base());
    let op = splice(Axis::Row, 1, 1, rows_values());
    let seq = j.append(Api::Native, op.clone()).unwrap();
    assert_eq!((seq, j.next_seq()), (1, 2), "one seq");
    assert_eq!(j.log().len(), 1);
    let Op::Splice { steps, .. } = &j.log()[0].op else {
        panic!("a splice is one logged op");
    };
    assert_eq!(steps.len(), 3);
    assert!(matches!(&steps[0], SpliceStep::Structural { step, .. } if step.kind == StepKind::Delete && step.count == 1));
    assert!(matches!(&steps[1], SpliceStep::Structural { step, .. } if step.kind == StepKind::Insert && step.count == 2));
    assert!(matches!(&steps[2], SpliceStep::Write { cells, applied: true } if cells.len() == 3));
    // two structural steps, two epochs; the splice is born before both
    assert_eq!((j.epoch.0, j.log()[0].born.0), (2, 0));
    // the sequential reference is the same three calls
    let mut wb = Journal::open_shadow(j.base(), ooxml_core::ArchiveId::fresh()).unwrap();
    apply_seq(&mut wb, &op).unwrap();
    assert!(wb.to_bytes().unwrap() == bytes(&j), "the shadow is the sequential reference");
    // the values are where the splice put them, the delete is gone
    assert_eq!(number_at(&mut j, 0, 1, 0), Some(5.0));
    assert_eq!(number_at(&mut j, 0, 1, 1), Some(6.0));
    assert_eq!(formula_at(&mut j, 0, 2, 2).as_deref(), Some("A1*2"));
    // a replay re-runs the three steps with their ids
    let mut t = twin(&base(), &[op]);
    same(&mut j, &mut t);
    j.rebuild().unwrap();
    same(&mut j, &mut t);
}

#[test]
fn delete_only_insert_only_empty_and_column_splices() {
    let cases = [
        (splice(Axis::Row, 3, 2, vec![]), 1usize),
        (splice(Axis::Row, 3, 0, vec![vec![(0, wn(1.0))]]), 2),
        (splice(Axis::Row, 3, 0, vec![vec![], vec![]]), 1),
        (splice(Axis::Col, 1, 1, vec![vec![(0, wn(8.0)), (4, ws("z"))]]), 3),
        (splice(Axis::Row, 3, 0, vec![]), 0),
    ];
    for (op, steps) in cases {
        let mut j = open(&base());
        j.append(Api::Native, op.clone()).unwrap();
        let Op::Splice { steps: logged, .. } = &j.log()[0].op else {
            panic!("a splice");
        };
        assert_eq!(logged.len(), steps, "{op:?}");
        let mut wb = Journal::open_shadow(j.base(), ooxml_core::ArchiveId::fresh()).unwrap();
        apply_seq(&mut wb, &op).unwrap();
        assert!(wb.to_bytes().unwrap() == bytes(&j), "{op:?}");
        let mut t = twin(&base(), std::slice::from_ref(&op));
        same(&mut j, &mut t);
        j.rebuild().unwrap();
        same(&mut j, &mut t);
        assert!(!j.save().unwrap().is_empty());
    }
}

#[test]
fn the_values_echo_and_a_later_write_ends_the_echo() {
    let mut j = open(&base());
    let q = j.append(Api::Native, splice(Axis::Row, 1, 1, rows_values())).unwrap();
    let (k, kf) = (key(&j, 0, "B2"), key(&j, 0, "C3"));
    assert_eq!(j.echo_seq(&k).unwrap(), Some(q));
    assert!(matches!(j.echo(&k).unwrap(), Some(Echo::Write(WriteValue::Number(v))) if *v == 6.0));
    assert!(matches!(j.echo(&kf).unwrap(), Some(Echo::Write(WriteValue::Formula(t))) if t == "A1*2"));
    j.append(Api::Native, num("B2", 1.5)).unwrap();
    assert_eq!(j.echo_seq(&k).unwrap().unwrap(), 2);
    // the same ids after a save, reload and replay
    j.rebuild().unwrap();
    assert!(matches!(j.echo(&kf).unwrap(), Some(Echo::Write(WriteValue::Formula(_)))));
}

#[test]
fn a_replayed_splice_reuses_its_ids() {
    let mut j = open(&base());
    let ops = [
        num("A1", 3.0),
        splice(Axis::Row, 1, 1, rows_values()),
        splice(Axis::Col, 0, 0, vec![vec![(0, wn(1.0))]]),
        del_rows(0, 1),
    ];
    assert_eq!(feed(&mut j, &ops).len(), 4);
    let (maps_before, ids_before) = (crate::journal::replay::tests::maps(&j), counter(&j));
    j.rebuild().unwrap();
    assert_eq!(crate::journal::replay::tests::maps(&j), maps_before);
    assert_eq!(counter(&j), ids_before, "a replay draws nothing");
}

// ---------------------------------------------------------------------
// atomicity (oracle 3's part-way refusals; §4.5, §9.3)

fn with_last_row() -> Vec<OpInput> {
    vec![num("A1048576", 1.0), formula("E2", "A3*2"), num("A1", 9.0), c1("B2", CellCall::Font(bold()))]
}

/// A refused call's whole case: the call refuses, nothing named in §9.3
/// changed, the shadow's bytes are the same, the View reads are the same,
/// and the id counter only grew.
fn refuses_and_leaves_all(m: Option<SpliceMutant>, op: &OpInput, part_way: bool) -> Result<(), String> {
    let mut j = open(&base());
    j.splice_mutant = m;
    feed(&mut j, &with_last_row());
    let (e2, a1) = (key(&j, 0, "E2"), key(&j, 0, "A1"));
    let live = (j.echo_seq(&e2).unwrap(), j.echo_seq(&a1).unwrap());
    assert!(live.0.is_some() && live.1.is_some());
    let before = fp(&mut j);
    let (out, ctr) = (bytes(&j), counter(&j));
    let reads: Vec<_> = (0..8)
        .map(|r| (0..6).map(|c| format!("{:?}", j.read_normalized(0, CellIndex { row: r, col: c }).unwrap())).collect::<Vec<_>>())
        .collect();
    let r = j.append(Api::Native, op.clone());
    if !matches!(r, Err(JournalError::Op(_))) {
        return Err(format!("not refused: {r:?}"));
    }
    if let Some(what) = first_difference(&before, &fp(&mut j)) {
        return Err(format!("{what} changed"));
    }
    if bytes(&j) != out {
        return Err("the shadow's bytes changed".into());
    }
    if counter(&j) < ctr {
        return Err("the id counter went back".into());
    }
    if part_way && counter(&j) == ctr {
        return Err("a part-way refusal drew no ids (it did not run its steps)".into());
    }
    let after: Vec<_> = (0..8)
        .map(|r| (0..6).map(|c| format!("{:?}", j.read_normalized(0, CellIndex { row: r, col: c }).unwrap())).collect::<Vec<_>>())
        .collect();
    if reads != after {
        return Err("a View read changed".into());
    }
    if (j.echo_seq(&e2).unwrap(), j.echo_seq(&a1).unwrap()) != live {
        return Err("an echo changed".into());
    }
    // the Journal goes on as if the call was never made
    let mut t = twin(&base(), &with_last_row());
    if catch(|| same(&mut j, &mut t)).is_err() {
        return Err("not the twin's state".into());
    }
    Ok(())
}

fn catch<R>(f: impl FnOnce() -> R) -> std::thread::Result<R> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
}

/// The refusals: at the insert (`ShiftOffSheet`: the delete moved the last
/// row up by one, the insert pushes it off), at the row write (a column out
/// of range; a write into a merge's hidden cell the insert made), and at the
/// first step (nothing applied).
fn part_way_refusals() -> Vec<(&'static str, OpInput, bool)> {
    vec![
        ("insert off the sheet", splice(Axis::Row, 1, 1, vec![vec![], vec![]]), true),
        ("write out of range", splice(Axis::Row, 1, 1, vec![vec![(16_384, wn(1.0))]]), true),
        ("write into a merge", splice(Axis::Col, 2, 0, vec![vec![(3, wn(1.0))]]), true),
        ("write refused after two steps", splice(Axis::Row, 2, 2, vec![vec![(0, wn(1.0)), (0, wn(2.0))]]), true),
        ("delete refused", splice(Axis::Row, 1_048_575, 5, vec![vec![(0, wn(1.0))]]), false),
        ("no such sheet", splice_on(9, Axis::Row, 0, 1, vec![]), false),
    ]
}

#[test]
fn a_part_way_refusal_leaves_the_journal_as_it_was() {
    for (name, op, part_way) in part_way_refusals() {
        refuses_and_leaves_all(None, &op, part_way).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn a_refused_splice_saves_the_inputs_bytes() {
    // Err => byte-identical: nothing logged, so the save is the Base's
    for (name, op, _) in part_way_refusals() {
        if name == "insert off the sheet" {
            continue; // refused only with a written last row (below)
        }
        let mut j = open(&base());
        let r = j.append(Api::Native, op);
        assert!(matches!(r, Err(JournalError::Op(_))), "{name}: {r:?}");
        assert!(j.save().unwrap() == base(), "{name}: a refusal left a trace in the save");
    }
    // after earlier ops: the save equals the twin that never saw the call
    for (name, op, _) in part_way_refusals() {
        let mut j = open(&base());
        feed(&mut j, &with_last_row());
        let _ = j.append(Api::Native, op);
        let mut t = twin(&base(), &with_last_row());
        assert!(j.save().unwrap() == t.save().unwrap(), "{name}");
    }
}

#[test]
fn mutant_part_way_refusal_keeping_a_step_is_killed() {
    let (_, op, part_way) = part_way_refusals().remove(0);
    assert!(refuses_and_leaves_all(Some(SpliceMutant::PartWayKeepsSteps), &op, part_way).is_err());
    let (_, op, part_way) = part_way_refusals().remove(1);
    assert!(refuses_and_leaves_all(Some(SpliceMutant::PartWayKeepsSteps), &op, part_way).is_err());
}

#[cfg(feature = "fault-injection")]
mod faults {
    use super::*;
    use crate::workbook::ApplyStep;

    /// A fault (an `Err` or a panic) in the insert step, after the delete was
    /// applied, or in the write after both, is undone by replay: the twin's
    /// state, and the same seq for the retry.
    #[test]
    fn a_fault_in_a_later_splice_step_is_undone_by_replay() {
        let steps = [
            ApplyStep::StructuralRebuild,
            ApplyStep::StructuralReindex,
            ApplyStep::Target,
            ApplyStep::LaterTarget,
        ];
        for step in steps {
            for panic in [false, true] {
                let prefix = &with_last_row()[1..];
                let mut j = open(&base());
                feed(&mut j, prefix);
                let before = fp(&mut j);
                let out = bytes(&j);
                // armed once the delete step has succeeded: fires in a later step
                j.splice_fault_after_first = Some((step, panic));
                let op = splice(Axis::Row, 2, 1, vec![vec![(0, wn(1.0)), (1, wn(2.0))], vec![(0, wn(3.0))]]);
                let r = if panic {
                    let r = catch(|| j.append(Api::Native, op.clone()));
                    assert!(r.is_err(), "{step:?}: the injected panic got out");
                    j.settle().unwrap();
                    Err(())
                } else {
                    let r = j.append(Api::Native, op.clone());
                    assert!(matches!(r, Err(JournalError::Internal { .. })), "{step:?}: {r:?}");
                    Ok(())
                };
                let _ = r;
                assert!(!j.broken, "{step:?}");
                // the delete really was applied before the fault: ids were drawn
                assert!(counter(&j) > 0);
                assert_eq!(first_difference(&before, &fp(&mut j)), None, "{step:?} panic={panic}");
                assert!(bytes(&j) == out, "{step:?} panic={panic}: the shadow kept a step");
                let mut t = twin(&base(), prefix);
                same(&mut j, &mut t);
                let q = j.append(Api::Native, op.clone()).unwrap();
                assert_eq!(q, 4, "{step:?}");
                t.append(Api::Native, op).unwrap();
                // (the retry's ids are new ones: the counter only grows, so the
                // logs differ in ids; the shadows do not)
                assert!(bytes(&j) == bytes(&t), "{step:?} panic={panic}: the retry differs");
            }
        }
    }
}

// ---------------------------------------------------------------------
// echo ends (§6.1)

#[test]
fn an_echo_ends_when_its_id_dies() {
    // a row and a column delete, a splice's delete, and an insert that pushes
    // the cell off the sheet
    let cases: Vec<(&str, OpInput, &str)> = vec![
        ("row delete", del_rows(4, 1), "A5"),
        ("column delete", del_cols(3, 1), "D1"),
        ("splice delete", splice(Axis::Row, 4, 1, vec![vec![(0, wn(1.0))]]), "A5"),
        ("insert pushes off", ins_rows(0, 1), "A1048576"),
    ];
    for (name, op, a1) in cases {
        let mut j = open(&base());
        // (a cleared missing cell can be pushed off the sheet; a written one cannot)
        let first = if a1 == "A1048576" { c1(a1, CellCall::ClearValue) } else { num(a1, 4.0) };
        j.append(Api::Native, first).unwrap();
        let k = key(&j, 0, a1);
        // a row property on the same line, and a cell on a line that survives
        let keep = key(&j, 0, "B3");
        j.append(Api::Native, num("B3", 4.0)).unwrap();
        assert_eq!(j.echo_seq(&k).unwrap(), Some(1), "{name}");
        let q = j.append(Api::Native, op).unwrap();
        assert_eq!(j.echo_seq(&k).unwrap(), None, "{name}: the dead id still echoes");
        assert_eq!(j.echo_ends[&(k, 1)], q, "{name}: the end is the killing op's seq");
        assert_eq!(j.echo_seq(&keep).unwrap(), Some(2), "{name}: a live id keeps its echo");
        // a replay rebuilds the end
        j.rebuild().unwrap();
        assert_eq!(j.echo_seq(&k).unwrap(), None, "{name}: after a replay");
    }
}

#[test]
fn a_row_property_echo_ends_with_its_row() {
    let mut j = open(&base());
    j.append(Api::Native, crate::journal::replay::tests::row(4, crate::journal::op::RowCall::Height(20.0))).unwrap();
    j.append(Api::Native, crate::journal::replay::tests::cols(3, 3, crate::journal::op::ColCall::Width(9.0))).unwrap();
    let live = |j: &Journal| -> usize {
        j.keys.keys().filter(|k| matches!(k, Key::Row { .. } | Key::Col { .. }) && j.live_echo_seq(k).is_some()).count()
    };
    assert_eq!(live(&j), 2);
    j.append(Api::Native, del_rows(4, 1)).unwrap();
    assert_eq!(live(&j), 1);
    j.append(Api::Native, del_cols(3, 1)).unwrap();
    assert_eq!(live(&j), 0);
}

#[test]
fn an_echo_ends_when_a_structural_op_rewrites_its_formula() {
    let mut j = open(&base());
    j.append(Api::Native, formula("E1", "B5*2")).unwrap(); // moves with an insert above row 5
    j.append(Api::Native, formula("E2", "1+1")).unwrap(); // no reference
    j.append(Api::Native, formula("E3", "B2*2")).unwrap(); // above the insert
    j.append(Api::Native, cell(1, "B1", CellCall::Formula("Sheet1!B5+1".into()))).unwrap(); // another sheet
    let ks = [key(&j, 0, "E1"), key(&j, 0, "E2"), key(&j, 0, "E3"), key(&j, 1, "B1")];
    let live = |j: &mut Journal| -> Vec<bool> { ks.iter().map(|k| j.echo_seq(k).unwrap().is_some()).collect() };
    assert_eq!(live(&mut j), [true; 4]);
    // an insert below every reference rewrites nothing
    j.append(Api::Native, ins_rows(20, 1)).unwrap();
    assert_eq!(live(&mut j), [true; 4]);
    // an insert at row 3 rewrites B5 on both sheets, not B2 or `1+1`
    let q = j.append(Api::Native, ins_rows(2, 1)).unwrap();
    assert_eq!(live(&mut j), [false, true, true, false]);
    assert_eq!(j.echo_ends[&(ks[0], 1)], q);
    assert_eq!(j.echo_ends[&(ks[3], 4)], q);
    assert_eq!(formula_at(&mut j, 0, 0, 4).as_deref(), Some("B6*2"));
    // the End is stored as the op's seq: a replay rebuilds it
    j.rebuild().unwrap();
    assert_eq!(live(&mut j), [false, true, true, false]);
}

#[test]
fn a_splice_written_formula_echo_ends_when_a_later_op_rewrites_it() {
    let mut j = open(&base());
    j.append(Api::Native, splice(Axis::Row, 5, 0, vec![vec![(0, wf("B3*2")), (1, wf("1+1"))]])).unwrap();
    let (k1, k2) = (key(&j, 0, "A6"), key(&j, 0, "B6"));
    assert!(j.echo_seq(&k1).unwrap().is_some());
    // a splice that inserts above row 3 rewrites B3
    j.append(Api::Native, splice(Axis::Row, 0, 0, vec![vec![]])).unwrap();
    assert_eq!(j.echo_seq(&k1).unwrap(), None);
    assert!(j.echo_seq(&k2).unwrap().is_some(), "`1+1` has no reference to rewrite");
}

/// m1: a splice is one op, judged on the net text. Deleting row 2 and
/// inserting a row at row 2 leaves `B5*2` as it was: the echo stays.
fn cancelling_check(m: Option<SpliceMutant>) -> Result<(), String> {
    let mut j = open(&base());
    j.splice_mutant = m;
    j.append(Api::Native, formula("E1", "B5*2")).unwrap();
    let k = key(&j, 0, "E1");
    j.append(Api::Native, splice(Axis::Row, 1, 1, vec![vec![]])).unwrap();
    if formula_at(&mut j, 0, 0, 4).as_deref() != Some("B5*2") {
        return Err("the net text changed".into());
    }
    if j.echo_seq(&k).unwrap() != Some(1) {
        return Err("a cancelling splice ended the echo".into());
    }
    // an insert alone is a rewrite; and a splice that nets a rewrite ends it
    j.append(Api::Native, splice(Axis::Row, 1, 0, vec![vec![]])).unwrap();
    if j.echo_seq(&k).unwrap().is_some() {
        return Err("a net rewrite kept the echo".into());
    }
    Ok(())
}

#[test]
fn a_splice_whose_steps_cancel_a_rewrite_keeps_the_echo() {
    cancelling_check(None).unwrap();
}

#[test]
fn mutant_per_step_rewrite_check_is_killed() {
    assert!(cancelling_check(Some(SpliceMutant::PerStepRewrite)).is_err());
}

fn echo_ends_check(m: Option<SpliceMutant>) -> Result<(), String> {
    let mut j = open(&base());
    j.splice_mutant = m;
    j.append(Api::Native, formula("E1", "B5*2")).unwrap();
    j.append(Api::Native, num("A5", 4.0)).unwrap();
    let (kf, kn) = (key(&j, 0, "E1"), key(&j, 0, "A5"));
    j.append(Api::Native, ins_rows(2, 1)).unwrap();
    if j.echo_seq(&kf).unwrap().is_some() {
        return Err("rewritten formula still echoes".into());
    }
    j.append(Api::Native, del_rows(5, 1)).unwrap();
    if j.echo_seq(&kn).unwrap().is_some() {
        return Err("dead id still echoes".into());
    }
    Ok(())
}

#[test]
fn mutant_echo_kept_on_death_is_killed() {
    assert!(echo_ends_check(None).is_ok());
    assert!(echo_ends_check(Some(SpliceMutant::EchoKeptOnDeath)).is_err());
}

#[test]
fn mutant_echo_kept_on_text_rewrite_is_killed() {
    assert!(echo_ends_check(Some(SpliceMutant::EchoKeptOnRewrite)).is_err());
}

// ---------------------------------------------------------------------
// generated histories: the View law and oracle 11

#[derive(Clone, Debug)]
enum G {
    Num(u8, u8, u8),
    Str(u8, u8),
    Form(u8, u8, u8),
    /// A formula on `Sheet2`, over `Sheet1`.
    Other(u8),
    Ins(bool, u8, u8),
    Del(bool, u8, u8),
    /// An insert (`true`) or delete on `Sheet2` (round 1, m1: NoR2 shows across it).
    OnSheet2(bool, bool, u8, u8),
    Splice(bool, u8, u8, Vec<Vec<(u8, u8)>>),
}

const FORMULAS: [&str; 6] = ["A1*2", "SUM(A1:A3)", "B5+1", "C2", "1+1", "D4*2"];
const OTHERS: [&str; 3] = ["Sheet1!B5*2", "Sheet1!A1+1", "2+2"];

fn val(kind: u8, n: u8) -> WriteValue {
    match kind % 3 {
        0 => wn(f64::from(n)),
        1 => ws(["x", "yy", "zzz"][n as usize % 3]),
        _ => wf(FORMULAS[n as usize % FORMULAS.len()]),
    }
}

fn input_of_g(g: &G) -> OpInput {
    let axis = |b: bool| if b { Axis::Row } else { Axis::Col };
    match g {
        G::Num(r, c, n) => num(&format!("{}{}", (b'A' + c % 6) as char, r % 8 + 1), f64::from(*n)),
        G::Str(r, c) => c1(&format!("{}{}", (b'A' + c % 6) as char, r % 8 + 1), CellCall::String("s".into())),
        G::Form(r, c, f) => formula(&format!("{}{}", (b'A' + c % 6) as char, r % 8 + 1), FORMULAS[*f as usize % FORMULAS.len()]),
        G::Other(f) => cell(1, "B1", CellCall::Formula(OTHERS[*f as usize % OTHERS.len()].into())),
        G::Ins(r, at, n) => OpInput {
            sheet: 0,
            kind: OpKind::Structural { axis: axis(*r), kind: StepKind::Insert, at: u32::from(*at % 9), count: u32::from(n % 2 + 1) },
        },
        G::Del(r, at, n) => OpInput {
            sheet: 0,
            kind: OpKind::Structural { axis: axis(*r), kind: StepKind::Delete, at: u32::from(*at % 9), count: u32::from(n % 2 + 1) },
        },
        G::OnSheet2(r, ins, at, n) => OpInput {
            sheet: 1,
            kind: OpKind::Structural {
                axis: axis(*r),
                kind: if *ins { StepKind::Insert } else { StepKind::Delete },
                at: u32::from(*at % 9),
                count: u32::from(n % 2 + 1),
            },
        },
        G::Splice(r, at, d, lines) => splice(
            axis(*r),
            u32::from(*at % 9),
            u32::from(d % 3),
            lines
                .iter()
                .map(|l| l.iter().map(|(cross, v)| (u32::from(cross % 6), val(*v, *v / 3))).collect())
                .collect(),
        ),
    }
}

fn g_s() -> impl Strategy<Value = G> {
    prop_oneof![
        3 => (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c)| G::Num(a, b, c)),
        1 => (any::<u8>(), any::<u8>()).prop_map(|(a, b)| G::Str(a, b)),
        3 => (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c)| G::Form(a, b, c)),
        1 => any::<u8>().prop_map(G::Other),
        2 => (any::<bool>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c)| G::Ins(a, b, c)),
        2 => (any::<bool>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c)| G::Del(a, b, c)),
        2 => (any::<bool>(), any::<bool>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c, d)| G::OnSheet2(a, b, c, d)),
        3 => (any::<bool>(), any::<u8>(), any::<u8>(), prop::collection::vec(prop::collection::vec((any::<u8>(), any::<u8>()), 0..3), 0..3))
            .prop_map(|(a, b, c, d)| G::Splice(a, b, c, d)),
    ]
}

fn cases(n: u32) -> u32 {
    std::env::var("OOXML_J2D_CASES")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .map_or(n, |scale| scale.max(1) * n / 1000)
}

/// One written key the View law follows: the formula text the shadow held
/// right after the write (`None` for a constant), and whether the echo has
/// ended by the model's rule (sticky).
struct Written {
    key: Key,
    seq: u64,
    text: Option<String>,
    ended: bool,
}

/// The shadow's formula text at the cell a key's ids name now (`None`: dead).
fn text_now(j: &mut Journal, k: &Key) -> Option<Option<String>> {
    let Key::Cell { sheet, row, col, .. } = k else { return None };
    let si = j.sheet_index_of(*sheet)?;
    let (r, c) = (j.rows[sheet].index_of(*row)?, j.cols[sheet].index_of(*col)?);
    Some(formula_at(j, si, r, c))
}

/// The View law across structural ops: every accepted write echoes its input
/// until the key is written again, its id dies, or a structural op rewrites
/// its formula text; and an echo never ends for any other reason.
fn view_law_case(gs: &[G]) -> Result<(usize, usize), String> {
    let mut j = open(&base());
    let mut written: Vec<Written> = Vec::new();
    let (mut checked, mut ended_by_rewrite) = (0, 0);
    for (n, g) in gs.iter().enumerate() {
        let input = input_of_g(g);
        let Ok(seq) = j.append(Api::Native, input.clone()) else {
            continue;
        };
        // keys this op wrote, and what the shadow holds there
        let mut now: Vec<Key> = Vec::new();
        match &input.kind {
            OpKind::Cell { at, .. } => now.push(j.field_key(input.sheet, *at, Field::Content)),
            OpKind::Splice { axis, at, values, .. } => {
                for (i, line) in values.iter().enumerate() {
                    for (cross, _) in line {
                        let i = u32::try_from(i).unwrap();
                        let p = match axis {
                            Axis::Row => CellIndex { row: at + i, col: *cross },
                            Axis::Col => CellIndex { row: *cross, col: at + i },
                        };
                        now.push(j.field_key(0, p, Field::Content));
                    }
                }
            }
            _ => {}
        }
        // an earlier writer of a key is ended by the new one
        for w in &mut written {
            if now.contains(&w.key) {
                w.ended = true;
            }
        }
        for k in now {
            let text = text_now(&mut j, &k).ok_or("a written key is dead")?;
            written.retain(|w| w.key != k);
            written.push(Written { key: k, seq, text: text.filter(|_| !matches!(input.kind, OpKind::Cell { call: CellCall::Number(_) | CellCall::String(_), .. })), ended: false });
        }
        for w in &mut written {
            if w.ended || w.seq == seq {
                // the write itself: live
            } else {
                match text_now(&mut j, &w.key) {
                    None => w.ended = true,
                    Some(t) if t != w.text && w.text.is_some() => {
                        w.ended = true;
                        ended_by_rewrite += 1;
                    }
                    _ => {}
                }
            }
            let live = j.echo_seq(&w.key).map_err(|e| format!("{e:?}"))?;
            checked += 1;
            match (w.ended, live) {
                (false, Some(q)) if q == w.seq => {}
                (true, None) => {}
                (e, l) => return Err(format!("step {n} {g:?}: key {:?} ended={e} echo={l:?} (writer {})", w.key, w.seq)),
            }
        }
    }
    // the same ends after a replay (ends are derived state)
    let ends = fp(&mut j).into_iter().find(|(n, _)| *n == "echo ends").unwrap().1;
    j.rebuild().map_err(|e| format!("{e:?}"))?;
    let after = fp(&mut j).into_iter().find(|(n, _)| *n == "echo ends").unwrap().1;
    if ends != after {
        return Err("a replay rebuilt different echo ends".into());
    }
    Ok((checked, ended_by_rewrite))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(600)))]

    /// Oracle 2's View law with structural ops and splices.
    #[test]
    fn view_law_across_structural_ops(gs in prop::collection::vec(g_s(), 1..14)) {
        if let Err(e) = view_law_case(&gs) {
            prop_assert!(false, "{e}");
        }
    }
}

#[test]
fn the_view_law_generator_ends_echoes_by_rewrite() {
    if crate::journal::tests::skip_in_pr("the_view_law_generator_ends_echoes_by_rewrite") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let strat = prop::collection::vec(g_s(), 1..14);
    let (mut checked, mut rewrites) = (0, 0);
    for _ in 0..300 {
        let gs = strat.new_tree(&mut runner).unwrap().current();
        let (c, r) = view_law_case(&gs).unwrap();
        checked += c;
        rewrites += r;
    }
    assert!(checked > 1_000 && rewrites > 20, "{checked} reads, {rewrites} rewrites");
}

// ---- oracle 11 across structural ops ----

/// A Base cell noise may change and write back: Base 1-based row and column
/// ids, and the call that writes its Base content.
const NOISE_CELLS: [(u32, u32); 7] = [(1, 1), (2, 1), (3, 1), (3, 3), (4, 1), (1, 2), (2, 4)];

fn back_call(i: usize) -> CellCall {
    match i {
        0 => CellCall::Number(1.0),
        1 => CellCall::Number(2.0),
        2 => CellCall::Number(3.0),
        3 => CellCall::Number(7.0),
        4 => CellCall::Bool(true),
        5 => CellCall::String("x".into()),
        _ => CellCall::StringInline("il".into()),
    }
}

fn change_call(a: u8) -> CellCall {
    match a % 4 {
        0 => CellCall::Number(5.5),
        1 => CellCall::String("n1".into()),
        2 => CellCall::Bool(false),
        _ => CellCall::StringInline("n2".into()),
    }
}

#[derive(Clone, Debug)]
struct Block {
    cell: usize,
    change: u8,
    /// The change goes before F's op `a`, the write-back before op `b`.
    a: usize,
    b: usize,
}

struct Drove {
    bytes: Vec<u8>,
    results: Vec<Option<String>>,
    /// Blocks whose change and write-back were in one epoch, and not.
    closed: u32,
    spanning: u32,
    keys: Vec<Key>,
    dead: Vec<(RowId, ColId)>,
}

fn drive(f: &[OpInput], blocks: &[Block], noise: bool, m: Option<SaveMutant>) -> Result<Drove, String> {
    let mut j = open(&base());
    j.mutant = m;
    let mut results = Vec::new();
    let (mut closed, mut spanning) = (0, 0);
    let mut epochs: HashMap<usize, u32> = HashMap::new();
    let at_of = |j: &Journal, cell: usize| -> Option<CellIndex> {
        let (r, c) = NOISE_CELLS[cell];
        let sid = j.sheet_id(0);
        Some(CellIndex {
            row: j.rows[&sid].index_of(RowId::Base(r))?,
            col: j.cols[&sid].index_of(ColId::Base(c))?,
        })
    };
    for i in 0..=f.len() {
        if noise {
            for (n, b) in blocks.iter().enumerate() {
                if b.a == i
                    && let Some(p) = at_of(&j, b.cell)
                {
                    j.append(Api::Native, c1(&p.to_string(), change_call(b.change)))
                        .map_err(|e| format!("noise change {b:?}: {e:?}"))?;
                    epochs.insert(n, j.epoch.0);
                }
            }
            for (n, b) in blocks.iter().enumerate() {
                if b.b == i
                    && let Some(e) = epochs.remove(&n)
                    && let Some(p) = at_of(&j, b.cell)
                {
                    j.append(Api::Native, c1(&p.to_string(), back_call(b.cell)))
                        .map_err(|e| format!("noise write-back {b:?}: {e:?}"))?;
                    if e == j.epoch.0 {
                        closed += 1;
                    } else {
                        spanning += 1;
                    }
                }
            }
        }
        if let Some(op) = f.get(i) {
            results.push(match j.append(Api::Native, op.clone()) {
                Ok(_) => None,
                Err(JournalError::Op(e)) => Some(format!("{e:?}").split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_owned()),
                Err(e) => return Err(format!("F op {i} {op:?}: {e:?}")),
            });
        }
    }
    let sid = j.sheet_id(0);
    let dead = NOISE_CELLS
        .iter()
        .map(|&(r, c)| (RowId::Base(r), ColId::Base(c)))
        .filter(|(r, c)| j.rows[&sid].index_of(*r).is_none() || j.cols[&sid].index_of(*c).is_none())
        .collect();
    let keys: Vec<Key> = j.keys.keys().filter(|k| matches!(k, Key::Cell { sheet, .. } if *sheet == sid)).copied().collect();
    let bytes = j.save().map_err(|e| format!("save: {e:?}"))?;
    Ok(Drove { bytes, results, closed, spanning, keys, dead })
}

#[derive(Default, Debug)]
struct Counts {
    cases: u32,
    byte_asserted: u32,
    p_only: u32,
    p_only_byte_equal: u32,
    blocks_closed: u32,
    blocks_spanning: u32,
    structural_ok: u32,
}

/// Oracle 11 on one case: F against F with noise. Noise is on Base cells F
/// never writes and whose ids survive F. Byte-identical when every block is
/// inside one epoch; P-equal when one spans a structural op (§10 oracle 11).
fn oracle_11_case(gs: &[G], raw: &[Block], counts: &mut Counts, m: Option<SaveMutant>) -> Result<(), String> {
    let f: Vec<OpInput> = gs.iter().map(input_of_g).collect();
    let f_run = drive(&f, &[], false, m)?;
    let blocks: Vec<Block> = raw
        .iter()
        .map(|b| {
            let a = b.a % (f.len() + 1);
            Block { cell: b.cell % NOISE_CELLS.len(), change: b.change, a, b: a + b.b % (f.len() + 1 - a) }
        })
        .filter(|b| {
            let (r, c) = NOISE_CELLS[b.cell];
            let (row, col) = (RowId::Base(r), ColId::Base(c));
            let written = f_run.keys.iter().any(|k| matches!(k, Key::Cell { row: kr, col: kc, .. } if *kr == row && *kc == col));
            !written && !f_run.dead.contains(&(row, col))
        })
        .collect();
    let l_run = drive(&f, &blocks, true, m)?;
    if f_run.results != l_run.results {
        return Err(format!("F's refusals differ: {:?} vs {:?}", f_run.results, l_run.results));
    }
    let d = crate::journal::project::first_diff(&crate::journal::project::project(&f_run.bytes), &crate::journal::project::project(&l_run.bytes));
    if let Some(d) = d {
        return Err(format!("P differs at {}", d.chars().take(500).collect::<String>()));
    }
    counts.cases += 1;
    counts.blocks_closed += l_run.closed;
    counts.blocks_spanning += l_run.spanning;
    counts.structural_ok += f_run.results.iter().zip(&f).filter(|(r, op)| r.is_none() && matches!(op.kind, OpKind::Structural { .. } | OpKind::Splice { .. })).count() as u32;
    if l_run.spanning == 0 {
        counts.byte_asserted += 1;
        if f_run.bytes != l_run.bytes {
            return Err("every block is inside one epoch, but the outputs differ in bytes".into());
        }
    } else {
        counts.p_only += 1;
        counts.p_only_byte_equal += u32::from(f_run.bytes == l_run.bytes);
    }
    Ok(())
}

fn block_s() -> impl Strategy<Value = Block> {
    (0usize..16, any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(cell, change, a, b)| Block { cell, change, a: a as usize, b: b as usize })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(600)))]

    /// Oracle 11 across structural ops and splices.
    #[test]
    fn history_independence_across_epochs(
        gs in prop::collection::vec(g_s(), 1..12),
        blocks in prop::collection::vec(block_s(), 1..4),
    ) {
        let mut counts = Counts::default();
        if let Err(e) = oracle_11_case(&gs, &blocks, &mut counts, None) {
            prop_assert!(false, "{e}");
        }
    }
}

/// The generator reaches both kinds; the counts are reported (`--nocapture`).
#[test]
fn oracle_11_counts_across_epochs() {
    if crate::journal::tests::skip_in_pr("oracle_11_counts_across_epochs") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let strat = (prop::collection::vec(g_s(), 1..12), prop::collection::vec(block_s(), 1..4));
    let mut counts = Counts::default();
    let n = std::env::var("OOXML_J2D_COUNT_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    for _ in 0..n {
        let (gs, blocks) = strat.new_tree(&mut runner).unwrap().current();
        oracle_11_case(&gs, &blocks, &mut counts, None).unwrap_or_else(|e| panic!("{e}\n{gs:#?}\n{blocks:#?}"));
    }
    eprintln!("oracle 11 across epochs: {counts:?}");
    assert!(counts.byte_asserted > 20 && counts.p_only > 20 && counts.structural_ok > 100, "{counts:?}");
    assert!(counts.blocks_closed > 20 && counts.blocks_spanning > 20, "{counts:?}");
}

/// A hand mutant of the save (R2 removed) fails oracle 11 across epochs: the
/// noise cell on `Sheet1` is changed and written back, a structural op on
/// another sheet (`Sheet2`) closes the epoch without stripping the noise
/// cell's dependents, so unmutated F and the noisy run are byte-equal and
/// `NoR2` differs. (A structural op on `Sheet1` itself strips them in both
/// runs, which hides the mutant there; round 1, m1.)
#[test]
fn mutant_r2_removed_is_killed_across_epochs() {
    let gs = [G::Num(0, 5, 1), G::OnSheet2(true, true, 5, 0), G::Num(6, 5, 2)];
    for b in [Block { cell: 0, change: 0, a: 0, b: 0 }, Block { cell: 2, change: 1, a: 2, b: 2 }] {
        let mut counts = Counts::default();
        assert!(oracle_11_case(&gs, std::slice::from_ref(&b), &mut counts, None).is_ok(), "{b:?}");
        assert!(oracle_11_case(&gs, std::slice::from_ref(&b), &mut counts, Some(SaveMutant::NoR2)).is_err(), "{b:?} survived NoR2");
    }
}
