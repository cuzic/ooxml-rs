//! Row and column structural ops in the Journal (ADR-0024 J2a): ids and
//! vectors (oracle 6), refusals and faults (oracle 3), replay (oracle 12),
//! the epoch rule and carried marks (§4.4) and their mutants.
//!
//! Calc is out of scope (J2b): the strips a structural op records are not
//! checked here.

use std::collections::{HashMap, HashSet};

use proptest::prelude::*;

use super::fixtures::{oracle_workbook, package, custom_styles, plain};
use super::*;
use crate::journal::ids::{Axis, Epoch, HandleId, Run, StepKind, StepMap};
use crate::journal::op::{BarrierCall, Op, OpKind};
use crate::journal::replay::tests::{feed, maps, same, twin};
use crate::reference::CellRange;

/// Hand mutants of the structural ops (mutation checks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StructuralMutant {
    /// A replay draws fresh ids instead of reusing the logged ones (§3.2).
    ReplayDraws,
    /// Ids are handed out without moving the counter (an id issued twice).
    NoCounterAdvance,
    /// A structural op closes only its own sheet's snapshots (round 9 M1).
    OwnSheetOnly,
    /// A restore clears the carried mark (round 8 M3).
    RestoreClearsCarried,
    /// The step map is applied to logged formula text (§5.3).
    StepMapOnText,
    /// The shadow is kept after a failed call (round 2 M4).
    NoRecover,
    /// A structural op drops the style seeds of the cells it closes (round 1 M1).
    DropCarriedStyleSeeds,
    /// The op's calc record is not logged (round 8, M6: structural strip
    /// records dropped).
    CalcDropped,
}

#[cfg(test)]
crate::mutant_env::named_mutant!(StructuralMutant, "structural.rs", [
    ReplayDraws,
    NoCounterAdvance,
    OwnSheetOnly,
    RestoreClearsCarried,
    StepMapOnText,
    NoRecover,
    DropCarriedStyleSeeds,
    CalcDropped,
]);

/// `text` with the rows of its A1 references past the step shifted, as a
/// mutant that applies the step map to formula text would.
pub(crate) fn shift_text(text: &str, at: u32, count: u32, kind: StepKind) -> String {
    let b: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_uppercase() {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_uppercase() {
                j += 1;
            }
            let mut k = j;
            while k < b.len() && b[k].is_ascii_digit() {
                k += 1;
            }
            if k > j {
                let row: u32 = b[j..k].iter().collect::<String>().parse().unwrap();
                let row = if row > at {
                    match kind {
                        StepKind::Insert => row + count,
                        StepKind::Delete => row.saturating_sub(count).max(1),
                    }
                } else {
                    row
                };
                out.extend(&b[i..j]);
                out.push_str(&row.to_string());
                i = k;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn sop(sheet: usize, axis: Axis, kind: StepKind, at: u32, count: u32) -> OpInput {
    OpInput {
        sheet,
        kind: OpKind::Structural {
            axis,
            kind,
            at,
            count,
        },
    }
}

fn ins_rows(at: u32, n: u32) -> OpInput {
    sop(0, Axis::Row, StepKind::Insert, at, n)
}

fn del_rows(at: u32, n: u32) -> OpInput {
    sop(0, Axis::Row, StepKind::Delete, at, n)
}

fn ins_cols(at: u32, n: u32) -> OpInput {
    sop(0, Axis::Col, StepKind::Insert, at, n)
}

fn del_cols(at: u32, n: u32) -> OpInput {
    sop(0, Axis::Col, StepKind::Delete, at, n)
}

fn base() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

/// The formula text and the number at a shadow cell.
fn formula_at(j: &mut Journal, sheet: usize, a1: &str) -> Option<String> {
    let p = at(a1);
    let ws = j.shadow_mut().worksheet_by_index(sheet).unwrap();
    ws.cell(p.row, p.col).unwrap().and_then(|c| c.formula())
}

fn number_at(j: &mut Journal, sheet: usize, row: u32, col: u32) -> Option<f64> {
    let ws = j.shadow_mut().worksheet_by_index(sheet).unwrap();
    match ws.cell(row, col).unwrap()?.value().unwrap() {
        crate::CellValue::Number(n) => Some(n),
        _ => None,
    }
}

/// Everything a refusal must leave alone, and what a replay must rebuild:
/// the Journal's own state, the maps, the marks, the counter and the text of
/// every sheet part (serialization without the zip; [`bytes`] has the rest).
#[derive(Debug, PartialEq)]
struct Fp {
    log: usize,
    next_seq: u64,
    keys: HashMap<Key, Vec<u64>>,
    open: usize,
    tracked: Vec<(CellKey, bool)>,
    parts: Vec<Option<String>>,
    maps: String,
    epoch: u32,
    carried: String,
    dead_fx: bool,
    counter: String,
}

fn fp(j: &mut Journal) -> Fp {
    let sheets = j.shadow().sheets.len();
    Fp {
        log: j.log().len(),
        next_seq: j.next_seq(),
        keys: j.keys().clone(),
        open: j.open_snapshots(),
        tracked: j.tracked_differs(),
        parts: (0..sheets).map(|s| j.sheet_part_text(s)).collect(),
        maps: maps(j),
        epoch: j.epoch.0,
        carried: format!("{:?}", j.carried),
        dead_fx: j.dead_fx_changed,
        counter: format!("{:?}", j.ids),
    }
}

/// The shadow's whole output.
fn bytes(j: &Journal) -> Vec<u8> {
    j.shadow().to_bytes().unwrap()
}

fn mutant(j: &mut Journal, m: StructuralMutant) {
    j.structural_mutant = Some(m);
    crate::mutant_env::own();
}

// ---------------------------------------------------------------------
// fixed cases

#[test]
fn a_formula_follows_an_insert_and_the_log_keeps_its_text() {
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, formula("E1", "B5*2")).unwrap();
    j.append(Api::Native, ins_rows(3, 1)).unwrap();
    // the shadow's ADR-0018 operation rewrote the text; the log did not
    assert_eq!(formula_at(&mut j, 0, "E1").as_deref(), Some("B6*2"));
    let Op::Cell { call: CellCall::Formula(t), .. } = &j.log()[0].op else {
        panic!("a cell op");
    };
    assert_eq!(t, "B5*2");
    // a replay re-applies the op in its epoch and gets the same text
    j.rebuild().unwrap();
    assert_eq!(formula_at(&mut j, 0, "E1").as_deref(), Some("B6*2"));
    // epochs: the formula was born in epoch 0, the insert too, the next op in 1
    j.append(Api::Native, num("A9", 1.0)).unwrap();
    let born: Vec<u32> = j.log().iter().map(|o| o.born.0).collect();
    assert_eq!(born, vec![0, 0, 1]);
}

#[test]
fn mutant_step_map_on_text_is_caught_by_replay() {
    let mut j = Journal::open(base()).unwrap();
    mutant(&mut j, StructuralMutant::StepMapOnText);
    j.append(Api::Native, formula("E1", "B5*2")).unwrap();
    j.append(Api::Native, ins_rows(3, 1)).unwrap();
    assert_eq!(formula_at(&mut j, 0, "E1").as_deref(), Some("B6*2"));
    j.rebuild().unwrap();
    assert_ne!(
        formula_at(&mut j, 0, "E1").as_deref(),
        Some("B6*2"),
        "the mutant double-shifts on replay; the real Journal does not"
    );
}

#[test]
fn a_row_insert_and_delete_move_the_ids_of_the_cells() {
    let mut j = Journal::open(base()).unwrap();
    let a3 = j.cell_key(0, at("A3"));
    j.append(Api::Native, ins_rows(1, 2)).unwrap();
    // A3 is now at row index 4
    assert_eq!(j.rows[&j.sheet_id(0)].index_of(a3.row), Some(4));
    assert_eq!(number_at(&mut j, 0, 4, 0), Some(3.0));
    j.append(Api::Native, del_rows(1, 2)).unwrap();
    assert_eq!(j.rows[&j.sheet_id(0)].index_of(a3.row), Some(2));
    // the two inserted ids are dead: they are gone from the axis and tombstoned
    assert!(j
        .dead
        .iter()
        .any(|(_, a, r)| *a == Axis::Row && matches!(r, Run::New { first: 0, len: 2 })));
    // columns too
    let c1 = j.cell_key(0, at("C1"));
    j.append(Api::Native, ins_cols(0, 1)).unwrap();
    assert_eq!(j.cols[&j.sheet_id(0)].index_of(c1.col), Some(3));
}

#[test]
fn a_dead_id_is_a_stale_handle() {
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, num("A3", 9.0)).unwrap();
    let row = j.cell_key(0, at("A3")).row;
    j.append(Api::Native, del_rows(2, 1)).unwrap();
    let logged = j.log()[0].op.clone();
    let e = j.input_of(&logged).unwrap_err();
    assert!(
        matches!(e, JournalError::StaleHandle { id: HandleId::Row(r) } if r == row),
        "{e:?}"
    );
    // the delete itself resolves
    let del = j.log()[1].op.clone();
    assert!(j.input_of(&del).is_ok());
}

/// A cell's formula-ness when its id dies (R3's calcChain test keeps it).
#[test]
fn a_dead_cells_formula_change_is_kept() {
    // A3 is a constant in the Base; a formula there then deleted: changed
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, formula("A3", "1+1")).unwrap();
    assert!(!j.dead_fx_changed);
    j.append(Api::Native, del_rows(2, 1)).unwrap();
    assert!(j.dead_fx_changed, "a constant that became a formula died");
    // A5 is a Base formula (`1+1`); written over with a number, then deleted
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, num("A5", 4.0)).unwrap();
    j.append(Api::Native, del_rows(4, 1)).unwrap();
    assert!(j.dead_fx_changed, "a formula that became a constant died");
    // the same with the content mark carried (an op on the other sheet closes the epoch) and a
    // later style write, whose tracked entry has no content mark (PR #783 m1)
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, num("A5", 4.0)).unwrap();
    j.append(Api::Native, sop(1, Axis::Row, StepKind::Insert, 5, 1)).unwrap();
    j.append(Api::Native, c1("A5", CellCall::Font(bold()))).unwrap();
    j.append(Api::Native, del_rows(4, 1)).unwrap();
    assert!(j.dead_fx_changed, "a carried content mark under a style-only tracked entry died");
    // a restored cell and an untouched dead cell change nothing
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, num("A5", 4.0)).unwrap();
    j.append(Api::Native, formula("A5", "1+1")).unwrap();
    j.append(Api::Native, num("A2", 7.0)).unwrap();
    j.append(Api::Native, del_rows(4, 1)).unwrap();
    assert!(!j.dead_fx_changed);
    // the flag is a replayed fact too
    j.rebuild().unwrap();
    assert!(!j.dead_fx_changed);
}

#[test]
fn a_structural_op_ends_every_snapshot_and_marks_the_changed_ones() {
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, num("A1", 9.0)).unwrap(); // changed
    j.append(Api::Native, num("A2", 5.0)).unwrap();
    j.append(Api::Native, num("A2", 2.0)).unwrap(); // back: restored
    j.append(Api::Native, formula("A1", "1+2")).unwrap();
    assert_eq!(j.open_snapshots(), 2);
    // an op on the other sheet closes the cells of this one too
    j.append(Api::Native, sop(1, Axis::Row, StepKind::Insert, 5, 1)).unwrap();
    assert_eq!(j.open_snapshots(), 0, "every snapshot of the workbook is closed");
    let a1 = j.cell_key(0, at("A1"));
    let a2 = j.cell_key(0, at("A2"));
    assert!(j.carried.contains_key(&a1), "A1 differed");
    assert_eq!(j.carried[&a1].content_seq, Some(4), "its content differed");
    assert!(!j.carried.contains_key(&a2), "A2 was back in its snapshot state");
    assert!(!j.carried[&a1].base_formula);
    // the next write takes a new snapshot in the new epoch
    j.append(Api::Native, num("A2", 6.0)).unwrap();
    assert_eq!(j.open_snapshots(), 1);
    // only a save clears the marks
    j.save().unwrap();
    assert!(j.carried.is_empty());
    assert_eq!(j.epoch, Epoch(0));
}

#[test]
fn mutant_closing_only_the_own_sheet_is_caught() {
    let mut j = Journal::open(base()).unwrap();
    mutant(&mut j, StructuralMutant::OwnSheetOnly);
    j.append(Api::Native, num("A1", 9.0)).unwrap();
    j.append(Api::Native, sop(1, Axis::Row, StepKind::Insert, 5, 1)).unwrap();
    assert_eq!(j.open_snapshots(), 1, "the mutant leaves the other sheet open");
}

/// A workbook of two sheets: `Sa!A1 = MATCH(7,Sb!A:A,0)`, `Sa!B1 = Sb!A5*2`
/// (both with a cache), `Sa!C1 = 5`; `Sb!A1:A7 = 1..7` with 7 at `A3`.
fn two_sheets() -> Vec<u8> {
    let a = r#"<dimension ref="A1:C1"/><sheetData><row r="1"><c r="A1"><f>MATCH(7,Sb!A:A,0)</f><v>3</v></c><c r="B1"><f>Sb!A5*2</f><v>10</v></c><c r="C1"><v>5</v></c></row></sheetData>"#;
    let rows: String = (1..=7)
        .map(|r| {
            let v = if r == 3 { 7 } else { r };
            format!(r#"<row r="{r}"><c r="A{r}"><v>{v}</v></c></row>"#)
        })
        .collect();
    let b = format!(r#"<dimension ref="A1:A7"/><sheetData>{rows}</sheetData>"#);
    package(
        &[("Sa", a.to_owned()), ("Sb", b)],
        &[plain("x")],
        None,
        &custom_styles(false),
    )
}

fn seeds(j: &mut Journal) -> Vec<(usize, crate::reference::CellIndex)> {
    j.calc_inputs().unwrap().seeds
}

/// Round 9 M1, the structural half: a cell on another sheet, written and
/// then written back to its Base text across an `insert_rows` elsewhere,
/// stays content-changed (its carried mark); the probe and the strips are J2b.
#[test]
fn round_9_m1_a_cell_on_another_sheet_keeps_its_mark_across_the_insert() {
    for (cell, text) in [("A1", "MATCH(7,Sb!A:A,0)"), ("B1", "Sb!A5*2")] {
        let mut j = Journal::open(two_sheets()).unwrap();
        j.append(Api::Native, num(cell, 9.0)).unwrap();
        j.append(Api::Native, sop(1, Axis::Row, StepKind::Insert, 3, 1)).unwrap();
        j.append(Api::Native, formula(cell, text)).unwrap();
        let x = at(cell);
        assert!(
            seeds(&mut j).contains(&(0, x)),
            "{cell}: written to 9 before the insert, its text back after it: content-changed"
        );
        // and in the saved changed set, with its carried content mark
        let k = j.cell_key(0, x);
        assert_eq!(j.carried[&k].content_seq, Some(1));
    }
}

#[test]
fn round_9_m1_mutant_close_own_sheet_loses_the_mark() {
    for (cell, text) in [("A1", "MATCH(7,Sb!A:A,0)"), ("B1", "Sb!A5*2")] {
        let mut j = Journal::open(two_sheets()).unwrap();
        mutant(&mut j, StructuralMutant::OwnSheetOnly);
        j.append(Api::Native, num(cell, 9.0)).unwrap();
        j.append(Api::Native, sop(1, Axis::Row, StepKind::Insert, 3, 1)).unwrap();
        j.append(Api::Native, formula(cell, text)).unwrap();
        assert!(
            !seeds(&mut j).contains(&(0, at(cell))),
            "{cell}: the mutant restores it to the Base node (and its cache)"
        );
    }
}

/// Round 9 M1, third case, and review round 8 M3: a cell set from 5 to 9,
/// a structural op elsewhere, then 10 and 9: it keeps its carried mark and
/// its place in the changed set (so in `dimension`).
#[test]
fn round_9_m1_a_restored_cell_keeps_its_carried_mark() {
    let mut j = Journal::open(two_sheets()).unwrap();
    j.append(Api::Native, num("C1", 9.0)).unwrap();
    j.append(Api::Native, sop(1, Axis::Row, StepKind::Insert, 3, 1)).unwrap();
    j.append(Api::Native, num("C1", 10.0)).unwrap();
    j.append(Api::Native, num("C1", 9.0)).unwrap();
    let k = j.cell_key(0, at("C1"));
    assert!(j.carried.contains_key(&k));
    let changed = j.changed_by_sheet(false);
    assert!(changed[&0].contains(&at("C1")), "{changed:?}");
}

/// Review round 8 M3, `F20`: under `dimension` A1:C5, `set_number(F20, 6)`,
/// `insert_rows(100, 1)`, `set_number(F20, 7)`, `set_number(F20, 6)`: F20 is
/// in the Journal's `dimension`.
#[test]
fn m3_round_8_f20_stays_in_the_dimension() {
    let run_f20 = |m: Option<StructuralMutant>| {
        let mut j = Journal::open(base()).unwrap();
        j.structural_mutant = m;
        j.append(Api::Native, num("F20", 6.0)).unwrap();
        j.append(Api::Native, ins_rows(100, 1)).unwrap();
        j.append(Api::Native, num("F20", 7.0)).unwrap();
        j.append(Api::Native, num("F20", 6.0)).unwrap();
        j.dimension(0).unwrap()
    };
    let want = CellRange::parse("A1:F20").unwrap();
    assert_eq!(run_f20(None), Some(want));
    // mutant: a restore clears the carried mark and F20 leaves the dimension
    assert_ne!(
        run_f20(Some(StructuralMutant::RestoreClearsCarried)),
        Some(want)
    );
}

/// A save clears the marks, starts epoch 0 and keeps the ids (§10.1): the
/// maps a replay starts from are the post-save vectors.
#[test]
fn ids_keep_their_names_across_a_save_and_a_replay() {
    let mut j = Journal::open(base()).unwrap();
    let a4 = j.cell_key(0, at("A4"));
    j.append(Api::Native, ins_rows(0, 2)).unwrap();
    j.append(Api::Native, num("A9", 7.0)).unwrap();
    j.save().unwrap();
    assert_eq!(j.rows[&j.sheet_id(0)].index_of(a4.row), Some(5));
    // session 2: a structural op, a write at A4's id, then a rebuild
    j.append(Api::Native, ins_rows(0, 1)).unwrap();
    j.append(Api::Native, num("A7", 5.0)).unwrap();
    assert_eq!(j.cell_key(0, at("A7")).row, a4.row);
    let before = fp(&mut j);
    let bytes = j.shadow().to_bytes().unwrap();
    j.rebuild().unwrap();
    assert_eq!(fp(&mut j), before, "replay rebuilds the maps from the commit mark");
    assert!(j.shadow().to_bytes().unwrap() == bytes);
    assert_eq!(j.rows[&j.sheet_id(0)].index_of(a4.row), Some(6));
}

// ---------------------------------------------------------------------
// refusals (oracle 3): byte-identical, nothing allocated or logged

#[test]
fn a_refused_structural_op_changes_nothing() {
    let refused = [
        ins_rows(0, 0),                      // count 0
        del_rows(1, 0),
        del_rows(1_048_575, 2),              // beyond the grid
        ins_cols(16_383, 2),
        sop(0, Axis::Row, StepKind::Insert, 5, 1_048_576),
        sop(7, Axis::Row, StepKind::Insert, 0, 1), // no such sheet
    ];
    for op in refused {
        let mut j = Journal::open(base()).unwrap();
        j.append(Api::Native, num("A1", 9.0)).unwrap();
        j.append(Api::Native, ins_rows(4, 1)).unwrap();
        let (before, out) = (fp(&mut j), bytes(&j));
        let r = j.append(Api::Native, op.clone());
        assert!(matches!(r, Err(JournalError::Op(_))), "{op:?}: {r:?}");
        assert_eq!(fp(&mut j), before, "{op:?}: a refusal changed the Journal");
        assert!(bytes(&j) == out, "{op:?}: a refusal changed the shadow's bytes");
    }
}

/// The refusals the shadow's rules give on content: an insert that pushes a
/// written row off the sheet, a delete through an array.
#[test]
fn content_refusals_leave_the_journal_as_it_was() {
    let mut j = Journal::open(group()).unwrap();
    let before = fp(&mut j);
    // G2:G3 is an array: a delete of row 3 only splits it
    let r = j.append(Api::Native, del_rows(2, 1));
    assert!(matches!(r, Err(JournalError::Op(Error::ArrayFormulaSplit { .. }))), "{r:?}");
    assert_eq!(fp(&mut j), before);
    // a value in the last row cannot be pushed off the sheet
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, num("A1048576", 1.0)).unwrap();
    let before = fp(&mut j);
    let r = j.append(Api::Native, ins_rows(0, 1));
    assert!(matches!(r, Err(JournalError::Op(Error::ShiftOffSheet { .. }))), "{r:?}");
    assert_eq!(fp(&mut j), before);
    // and the id counter did not move: the next op's ids are the first ones
    j.append(Api::Native, del_rows(10, 1)).unwrap();
    let Op::Structural { fresh, .. } = &j.log().last().unwrap().op else {
        panic!("structural");
    };
    assert_eq!(fresh, &vec![Run::New { first: 0, len: 1 }]);
}

fn group() -> Vec<u8> {
    crate::journal::replay::tests::group()
}

// ---------------------------------------------------------------------
// faults (oracle 3) and replay (oracle 12)

#[cfg(feature = "fault-injection")]
mod faults {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;
    use crate::workbook::ApplyStep;

    /// markers, a structural op, markers, then the op under fault
    fn prefix() -> Vec<OpInput> {
        vec![
            num("A1", 9.0),
            formula("E2", "A3*2"),
            ins_rows(1, 2),
            num("B2", 4.0),
            sop(1, Axis::Col, StepKind::Insert, 0, 1),
            del_cols(5, 1),
            num("A7", 3.0),
        ]
    }

    /// The steps a row or column op reaches (`edit_grid`); `StructuralApply`
    /// belongs to the sheet ops (J2c).
    const STEPS: [ApplyStep; 6] = [
        ApplyStep::Strip,
        ApplyStep::HandOff,
        ApplyStep::Target,
        ApplyStep::LaterTarget,
        ApplyStep::StructuralRebuild,
        ApplyStep::StructuralReindex,
    ];

    #[test]
    fn a_fault_in_a_structural_op_is_undone_by_replay() {
        for step in STEPS {
            let mut j = Journal::open(base()).unwrap();
            let ok = feed(&mut j, &prefix());
            assert_eq!(ok.len(), prefix().len(), "the prefix is valid");
            let n = ok.len() as u64;
            j.shadow_mut().inject_apply_failure(step);
            let r = j.append(Api::Native, ins_rows(3, 1));
            let Err(JournalError::Internal { seq, source }) = r else {
                panic!("{step:?}: {r:?}");
            };
            assert!(matches!(source, Error::Poisoned(_)), "{step:?}: {source:?}");
            assert_eq!(seq, n + 1, "{step:?}");
            assert!(!j.broken, "{step:?}");
            let mut t = twin(&base(), &ok);
            same(&mut j, &mut t);
            // the next op gets the seq the failed one would have had, and
            // the same new ids as the twin's (none were issued)
            let seq = j.append(Api::Native, ins_rows(3, 1)).unwrap();
            assert_eq!(seq, n + 1, "{step:?}");
            t.append(Api::Native, ins_rows(3, 1)).unwrap();
            same(&mut j, &mut t);
            assert_eq!(maps(&j), maps(&t), "{step:?}");
        }
    }

    #[test]
    fn a_panic_in_a_structural_op_is_undone_on_the_next_call() {
        for step in STEPS {
            let mut j = Journal::open(base()).unwrap();
            let ok = feed(&mut j, &prefix());
            j.shadow_mut().inject_apply_panic(step);
            let r = catch_unwind(AssertUnwindSafe(|| j.append(Api::Native, del_rows(6, 2))));
            assert!(r.is_err(), "{step:?}: the injected panic got out");
            assert!(j.stale.is_some());
            let next = num("A12", 6.0);
            j.append(Api::Native, next.clone()).unwrap();
            let mut all = ok;
            all.push(next);
            let mut t = twin(&base(), &all);
            same(&mut j, &mut t);
        }
    }

    /// A fault in a later cell write recovers by a replay that re-applies
    /// the structural ops of the log, with their own ids.
    #[test]
    fn a_fault_after_structural_ops_replays_them_with_their_ids() {
        for step in [ApplyStep::Target, ApplyStep::LaterTarget, ApplyStep::Registries] {
            let mut j = Journal::open(base()).unwrap();
            let ok = feed(&mut j, &prefix());
            let before = maps(&j);
            j.shadow_mut().inject_apply_failure(step);
            let op = write_cells(&[
                ("A3", crate::journal::op::WriteValue::Number(1.0)),
                ("B3", crate::journal::op::WriteValue::Number(2.0)),
            ]);
            let r = j.append(Api::Native, op);
            assert!(matches!(r, Err(JournalError::Internal { .. })), "{step:?}: {r:?}");
            assert_eq!(maps(&j), before, "{step:?}: the same new ids");
            let mut t = twin(&base(), &ok);
            same(&mut j, &mut t);
        }
    }

    #[test]
    fn mutant_a_shadow_kept_after_a_failure_is_caught() {
        let mut j = Journal::open(base()).unwrap();
        let ok = feed(&mut j, &prefix());
        mutant(&mut j, StructuralMutant::NoRecover);
        j.shadow_mut().inject_apply_failure(ApplyStep::StructuralRebuild);
        let _ = j.append(Api::Native, ins_rows(3, 1));
        let mut t = twin(&base(), &ok);
        let caught = catch_unwind(AssertUnwindSafe(|| same(&mut j, &mut t))).is_err();
        assert!(caught, "a poisoned, half-edited shadow is not the twin's");
    }
}

#[test]
fn replay_equals_live_across_structural_ops() {
    let ops = vec![
        num("A1", 9.0),
        formula("E2", "A3*2"),
        ins_rows(1, 2),
        num("B2", 4.0),
        c1("B2", CellCall::Font(bold())),
        del_cols(5, 1),
        sop(1, Axis::Row, StepKind::Delete, 0, 1),
        ins_cols(0, 2),
        num("A7", 3.0),
        del_rows(0, 1),
        num("A1", 2.0),
    ];
    let mut j = Journal::open(base()).unwrap();
    let ok = feed(&mut j, &ops);
    assert!(ok.len() >= 9, "{} accepted", ok.len());
    let mut t = twin(&base(), &ok);
    j.rebuild().unwrap();
    same(&mut j, &mut t);
    // and goes on like the twin
    for op in [num("A2", 1.0), ins_rows(2, 1), num("A2", 8.0)] {
        j.append(Api::Native, op.clone()).unwrap();
        t.append(Api::Native, op).unwrap();
    }
    same(&mut j, &mut t);
}

#[test]
fn mutant_a_replay_that_draws_ids_again_is_caught() {
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, ins_rows(1, 2)).unwrap();
    j.append(Api::Native, del_cols(0, 1)).unwrap();
    j.append(Api::Native, num("A5", 3.0)).unwrap();
    let before = maps(&j);
    j.rebuild().unwrap();
    assert_eq!(maps(&j), before, "the real replay reuses the logged ids");
    mutant(&mut j, StructuralMutant::ReplayDraws);
    // the replay now fails (the op after the insert names ids that differ)
    // or yields other maps; either way it is not the live state
    // (a debug build trips the replay's own "logged as it was" assertion)
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| j.rebuild()));
    assert!(r.is_err() || r.unwrap().is_err() || maps(&j) != before);
}

#[test]
fn mutant_ids_issued_twice_are_caught() {
    let mut j = Journal::open(base()).unwrap();
    mutant(&mut j, StructuralMutant::NoCounterAdvance);
    j.append(Api::Native, ins_rows(1, 2)).unwrap();
    j.append(Api::Native, ins_rows(6, 2)).unwrap();
    let fresh: Vec<Run> = j
        .log()
        .iter()
        .filter_map(|o| match &o.op {
            Op::Structural { fresh, .. } => Some(fresh.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(!disjoint(&fresh), "the mutant issues {fresh:?}");
}

fn disjoint(runs: &[Run]) -> bool {
    let mut seen = HashSet::new();
    runs.iter().all(|r| match *r {
        Run::New { first, len } => (first..first + u64::from(len)).all(|n| seen.insert(n)),
        Run::Base { .. } => false,
    })
}

// ---------------------------------------------------------------------
// oracle 6: maps and ids (generated)

const ROW_WINDOW: u32 = 100;
const COL_WINDOW: u32 = 80;

/// An id by label: the test's own naive model, independent of `AxisVec`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum L {
    Base(u32),
    New(u64),
}

fn row_l(id: RowId) -> L {
    match id {
        RowId::Base(n) => L::Base(n),
        RowId::New(n) => L::New(n),
    }
}

fn col_l(id: ColId) -> L {
    match id {
        ColId::Base(n) => L::Base(n),
        ColId::New(n) => L::New(n),
    }
}

/// The known prefix of one axis of one sheet: the ids at positions
/// `0..known`, kept as a plain `Vec` that a step edits the obvious way.
#[derive(Clone)]
struct Line {
    ids: Vec<L>,
}

impl Line {
    fn new(len: u32) -> Line {
        Line {
            ids: (1..=len).map(L::Base).collect(),
        }
    }

    fn known(&self) -> u32 {
        self.ids.len() as u32
    }
}

#[derive(Clone, Debug)]
enum Step {
    Mark { sheet: usize, row: u32, col: u32 },
    Ins { sheet: usize, axis: Axis, at: u32, n: u32 },
    Del { sheet: usize, axis: Axis, at: u32, n: u32 },
    Merge { sheet: usize, row: u32, col: u32 },
    Save,
    Rebuild,
    /// An op the shadow must refuse.
    Bad { axis: Axis },
}

fn axis_s() -> impl Strategy<Value = Axis> {
    prop_oneof![Just(Axis::Row), Just(Axis::Col)]
}

fn step_s() -> impl Strategy<Value = Step> {
    prop_oneof![
        5 => (0..2usize, 0..60u32, 0..20u32).prop_map(|(sheet, row, col)| Step::Mark { sheet, row, col }),
        3 => (0..2usize, axis_s(), 0..40u32, 1..4u32).prop_map(|(sheet, axis, at, n)| Step::Ins { sheet, axis, at, n }),
        3 => (0..2usize, axis_s(), 0..40u32, 1..4u32).prop_map(|(sheet, axis, at, n)| Step::Del { sheet, axis, at, n }),
        1 => (0..2usize, 6..50u32, 6..15u32).prop_map(|(sheet, row, col)| Step::Merge { sheet, row, col }),
        1 => Just(Step::Save),
        1 => Just(Step::Rebuild),
        1 => axis_s().prop_map(|axis| Step::Bad { axis }),
    ]
}

/// The model of a run: per sheet and axis, the known prefix; the counter the
/// Journal's must equal; the markers by id; merges by corner ids.
struct Model {
    rows: [Line; 2],
    cols: [Line; 2],
    counter: u64,
    mark_ids: Vec<(usize, L, L, f64)>,
    merges: Vec<(usize, [L; 4])>,
    next_value: f64,
}

impl Model {
    fn new() -> Model {
        Model {
            rows: [Line::new(ROW_WINDOW), Line::new(ROW_WINDOW)],
            cols: [Line::new(COL_WINDOW), Line::new(COL_WINDOW)],
            counter: 0,
            mark_ids: Vec::new(),
            merges: Vec::new(),
            next_value: 1000.0,
        }
    }

    fn line(&mut self, sheet: usize, axis: Axis) -> &mut Line {
        match axis {
            Axis::Row => &mut self.rows[sheet],
            Axis::Col => &mut self.cols[sheet],
        }
    }

    /// The step on the naive vector. `known` shrinks by `n` on a delete: the
    /// ids pulled in from beyond the window are not modelled.
    fn step(&mut self, sheet: usize, axis: Axis, kind: StepKind, at: u32, n: u32) {
        let first = self.counter;
        self.counter += u64::from(n);
        let fresh = (0..u64::from(n)).map(|i| L::New(first + i));
        let line = self.line(sheet, axis);
        let at = at as usize;
        match kind {
            StepKind::Insert => {
                // the ids shifted past the old window stay known
                line.ids.splice(at..at, fresh);
            }
            StepKind::Delete => {
                line.ids.drain(at..at + n as usize);
            }
        }
    }
}

fn a1(row: u32, col: u32) -> String {
    crate::reference::CellIndex { row, col }.to_string()
}

fn check_vectors(j: &Journal, m: &Model) {
    for sheet in 0..2 {
        let sid = j.sheet_id(sheet);
        for (axis, line) in [(Axis::Row, &m.rows[sheet]), (Axis::Col, &m.cols[sheet])] {
            for (i, want) in line.ids.iter().enumerate() {
                let (got, back) = match axis {
                    Axis::Row => {
                        let v = &j.rows[&sid];
                        let id = v.id_at(i as u32);
                        (row_l(id), v.index_of(id))
                    }
                    Axis::Col => {
                        let v = &j.cols[&sid];
                        let id = v.id_at(i as u32);
                        (col_l(id), v.index_of(id))
                    }
                };
                assert_eq!(got, *want, "sheet {sheet} {axis:?} position {i}");
                assert_eq!(back, Some(i as u32), "sheet {sheet} {axis:?} {got:?}");
            }
        }
    }
}

/// A marker is read back at the vector index of its id; one whose id died
/// is gone. Returns how many were checked.
fn check_marks(j: &mut Journal, m: &Model) -> usize {
    let mut n = 0;
    for &(sheet, r, c, v) in &m.mark_ids {
        let sid = j.sheet_id(sheet);
        let ri = match r {
            L::Base(k) => j.rows[&sid].index_of(RowId::Base(k)),
            L::New(k) => j.rows[&sid].index_of(RowId::New(k)),
        };
        let ci = match c {
            L::Base(k) => j.cols[&sid].index_of(ColId::Base(k)),
            L::New(k) => j.cols[&sid].index_of(ColId::New(k)),
        };
        let (Some(ri), Some(ci)) = (ri, ci) else {
            continue;
        };
        assert_eq!(number_at(j, sheet, ri, ci), Some(v), "marker {v} of sheet {sheet} at ({ri}, {ci})");
        n += 1;
    }
    n
}

fn check_merges(j: &mut Journal, m: &Model) -> usize {
    let mut n = 0;
    for &(sheet, [fr, fc, lr, lc]) in &m.merges {
        let sid = j.sheet_id(sheet);
        let idx_r = |l: L| match l {
            L::Base(k) => j.rows[&sid].index_of(RowId::Base(k)),
            L::New(k) => j.rows[&sid].index_of(RowId::New(k)),
        };
        let idx_c = |l: L| match l {
            L::Base(k) => j.cols[&sid].index_of(ColId::Base(k)),
            L::New(k) => j.cols[&sid].index_of(ColId::New(k)),
        };
        let (Some(a), Some(b), Some(c), Some(d)) = (idx_r(fr), idx_c(fc), idx_r(lr), idx_c(lc)) else {
            continue; // a corner died: the shadow decided the extent alone
        };
        let want = CellRange {
            first: crate::reference::CellIndex { row: a, col: b },
            last: crate::reference::CellIndex { row: c, col: d },
        };
        let have = j
            .shadow_mut()
            .worksheet_by_index(sheet)
            .unwrap()
            .merged_ranges();
        assert!(have.contains(&want), "corner ids give {want:?}; the shadow has {have:?}");
        n += 1;
    }
    n
}

/// `(markers read back, merge extents checked by corner ids)`.
fn run_case(steps: &[Step]) -> (usize, usize) {
    let mut j = Journal::open(base()).unwrap();
    let mut m = Model::new();
    let (mut checked, mut merges) = (0, 0);
    for s in steps {
        let before = fp(&mut j);
        match s {
            Step::Mark { sheet, row, col } => {
                let (row, col) = (row % m.rows[*sheet].known(), col % m.cols[*sheet].known());
                let v = m.next_value;
                m.next_value += 1.0;
                let op = cell(*sheet, &a1(row, col), CellCall::Number(v));
                if j.append(Api::Native, op).is_ok() {
                    let (r, c) = (m.rows[*sheet].ids[row as usize], m.cols[*sheet].ids[col as usize]);
                    m.mark_ids.retain(|&(s2, r2, c2, _)| (s2, r2, c2) != (*sheet, r, c));
                    m.mark_ids.push((*sheet, r, c, v));
                } else {
                    assert_eq!(fp(&mut j), before, "a refused write changed the Journal");
                }
            }
            Step::Ins { sheet, axis, at, n } | Step::Del { sheet, axis, at, n } => {
                let kind = if matches!(s, Step::Ins { .. }) { StepKind::Insert } else { StepKind::Delete };
                let known = m.line(*sheet, *axis).known();
                // an addressable, fully modelled band
                let at = at % known.saturating_sub(*n).max(1);
                if at + n > known {
                    continue;
                }
                match j.append(Api::Native, sop(*sheet, *axis, kind, at, *n)) {
                    Ok(_) => {
                        let want_fresh = Run::New { first: m.counter, len: *n };
                        m.step(*sheet, *axis, kind, at, *n);
                        let Op::Structural { fresh, step, .. } = &j.log().last().unwrap().op else {
                            panic!("a structural op is logged as one");
                        };
                        assert_eq!(fresh, &vec![want_fresh], "the op's own new ids");
                        assert_eq!(*step, StepMap { axis: *axis, kind, at, count: *n });
                        // the merge ids model does not move: corners are ids
                    }
                    Err(JournalError::Op(_)) => {
                        assert_eq!(fp(&mut j), before, "a refused structural op changed the Journal");
                    }
                    Err(e) => panic!("{s:?}: {e:?}"),
                }
            }
            Step::Merge { sheet, row, col } => {
                let range = format!("{}:{}", a1(*row, *col), a1(row + 1, col + 1));
                let op = OpInput {
                    sheet: *sheet,
                    kind: OpKind::Barrier {
                        range: Some(range),
                        call: BarrierCall::Merge,
                    },
                };
                if j.append(Api::Native, op).is_ok() {
                    let (r0, r1) = (m.rows[*sheet].ids.get(*row as usize), m.rows[*sheet].ids.get(*row as usize + 1));
                    let (c0, c1) = (m.cols[*sheet].ids.get(*col as usize), m.cols[*sheet].ids.get(*col as usize + 1));
                    if let (Some(&r0), Some(&r1), Some(&c0), Some(&c1)) = (r0, r1, c0, c1) {
                        m.merges.push((*sheet, [r0, c0, r1, c1]));
                    }
                } else {
                    assert_eq!(fp(&mut j), before, "a refused merge changed the Journal");
                }
            }
            Step::Save => {
                j.save().expect("an accepted Journal saves");
            }
            Step::Rebuild => {
                let bytes = j.shadow().to_bytes().unwrap();
                j.rebuild().unwrap();
                assert_eq!(fp(&mut j).maps, before.maps, "replay rebuilds the maps");
                // The shadow's unsaved bytes equal a replay's but for the `sst` `@count`:
                // a registry kept active over a rebased save (C6d) counts a string
                // overwritten by a number at once, a replayed shadow's registry is
                // inactive and leaves the Base's count until R4 sets it at the save
                // (both saves agree: oracles 12 and 13).
                let strip_count = |b: &[u8]| {
                    let mut p = super::commit::parts(b);
                    if let Some(sst) = p.get_mut("xl/sharedStrings.xml") {
                        let t = String::from_utf8_lossy(sst).into_owned();
                        let t = match t.find(" count=\"") {
                            Some(i) => {
                                let end = t[i + 8..].find('"').map_or(i, |e| i + 8 + e + 1);
                                format!("{}{}", &t[..i], &t[end..])
                            }
                            None => t,
                        };
                        *sst = t.into_bytes();
                    }
                    p
                };
                assert!(strip_count(&j.shadow().to_bytes().unwrap()) == strip_count(&bytes), "replay rebuilds the shadow");
            }
            Step::Bad { axis } => {
                let r = j.append(Api::Native, sop(0, *axis, StepKind::Delete, 0, 0));
                assert!(matches!(r, Err(JournalError::Op(_))));
                assert_eq!(fp(&mut j), before);
            }
        }
        check_vectors(&j, &m);
        checked += check_marks(&mut j, &m);
        merges += check_merges(&mut j, &m);
        // no id twice: the Journal's counter is the model's
        assert_eq!(j.ids.clone().take(0), m.counter, "the counter");
    }
    // oracle 12 at the end: replay, then the same reads
    let before = fp(&mut j);
    j.rebuild().unwrap();
    assert_eq!(fp(&mut j).maps, before.maps);
    assert_eq!(fp(&mut j).carried, before.carried);
    check_vectors(&j, &m);
    check_marks(&mut j, &m);
    check_merges(&mut j, &m);
    let fresh: Vec<Run> = j
        .log()
        .iter()
        .filter_map(|o| match &o.op {
            Op::Structural { fresh, .. } => Some(fresh.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(disjoint(&fresh), "no id issued twice: {fresh:?}");
    (checked, merges)
}

fn cases(n: u32) -> u32 {
    std::env::var("OOXML_J2A_CASES")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .map_or(n, |scale| scale.max(1) * n / 1000)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(1300)))]

    /// Oracle 6: a marker written at an id's cell is read back at the
    /// vector's index of that id after any op sequence; vectors equal the
    /// naive model; corner ids give the shadow's extent; no id twice across
    /// appends, refusals, replays and saves; a refusal changes nothing.
    #[test]
    fn maps_and_ids(steps in prop::collection::vec(step_s(), 1..14)) {
        run_case(&steps);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(500)))]

    /// `insert(p, n)` then `delete(p, n)` is the identity on survivors
    /// (ADR-0018 oracle 3's analogue), through the Journal.
    #[test]
    fn insert_then_delete_is_the_identity_on_survivors(
        axis in axis_s(), at in 0..60u32, n in 1..5u32,
        warm in prop::collection::vec(step_s(), 0..6),
    ) {
        let mut j = Journal::open(base()).unwrap();
        for s in &warm {
            if let Step::Ins { sheet: 0, axis, at, n } | Step::Del { sheet: 0, axis, at, n } = s {
                let kind = if matches!(s, Step::Ins { .. }) { StepKind::Insert } else { StepKind::Delete };
                let _ = j.append(Api::Native, sop(0, *axis, kind, at % 50, *n));
            }
        }
        let sid = j.sheet_id(0);
        let ids = |j: &Journal| -> Vec<L> {
            (0..ROW_WINDOW).map(|i| match axis {
                Axis::Row => row_l(j.rows[&sid].id_at(i)),
                Axis::Col => col_l(j.cols[&sid].id_at(i)),
            }).collect()
        };
        let before = ids(&j);
        if j.append(Api::Native, sop(0, axis, StepKind::Insert, at, n)).is_ok() {
            j.append(Api::Native, sop(0, axis, StepKind::Delete, at, n))
                .expect("the delete of what was just inserted");
            prop_assert_eq!(ids(&j), before);
        }
    }
}

#[test]
fn the_generator_reaches_markers_merges_refusals_and_deaths() {
    if crate::journal::tests::skip_in_pr("the_generator_reaches_markers_merges_refusals_and_deaths") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let (mut marks, mut deaths, mut merges) = (0, 0, 0);
    let strat = prop::collection::vec(step_s(), 1..14);
    for _ in 0..200 {
        let steps = strat.new_tree(&mut runner).unwrap().current();
        let (a, b) = run_case(&steps);
        marks += a;
        merges += b;
        deaths += steps.iter().filter(|s| matches!(s, Step::Del { .. })).count();
    }
    assert!(marks > 200, "markers read back: {marks}");
    assert!(deaths > 100, "deletes: {deaths}");
    assert!(merges > 20, "merge extents checked by corner ids: {merges}");
}

// ---------------------------------------------------------------------
// round 1: carried style seeds (M1) and the changed set (m1)

fn style_seeds(j: &mut Journal) -> Vec<(usize, crate::reference::CellIndex, u64)> {
    j.calc_inputs().unwrap().style_seeds
}

fn sensitive() -> Vec<u8> {
    super::normalized::sensitive_workbook()
}

/// M1: `E1 = CELL("format", A1)` cached; bold on `A1`, then an insert far
/// away: the style seed survives the structural op and the save strips `E1`.
#[test]
fn m1_a_sensitive_style_write_before_a_structural_op_stays_a_seed() {
    let mut j = Journal::open(sensitive()).unwrap();
    j.append(Api::Native, c1("A1", CellCall::Font(bold()))).unwrap();
    assert_eq!(style_seeds(&mut j), vec![(0, at("A1"), 1)]);
    j.append(Api::Native, ins_rows(50, 1)).unwrap();
    assert_eq!(style_seeds(&mut j), vec![(0, at("A1"), 1)], "the carried mark keeps it");
    let out = j.save().unwrap();
    let mut wb = Workbook::from_bytes(out).unwrap();
    let e1 = wb.worksheet().unwrap().cell(0, 4).unwrap().unwrap().value().unwrap();
    assert_eq!(e1, crate::CellValue::Empty, "the sequential side strips E1 too");
}

/// The net rule: the style written back to the Base's after the op is no seed.
#[test]
fn m1_a_style_reverted_after_the_structural_op_is_not_a_seed() {
    let mut j = Journal::open(sensitive()).unwrap();
    j.append(Api::Native, c1("A1", CellCall::Font(bold()))).unwrap();
    j.append(Api::Native, ins_rows(50, 1)).unwrap();
    j.append(Api::Native, c1("A1", CellCall::Format(crate::Format::new()))).unwrap();
    assert_eq!(style_seeds(&mut j), vec![], "the net style is the Base's");
    // and a later style change counts again
    j.append(Api::Native, c1("A1", CellCall::Font(italic()))).unwrap();
    assert_eq!(style_seeds(&mut j).len(), 1);
}

#[test]
fn m1_mutant_dropping_carried_style_seeds_is_caught() {
    let mut j = Journal::open(sensitive()).unwrap();
    mutant(&mut j, StructuralMutant::DropCarriedStyleSeeds);
    j.append(Api::Native, c1("A1", CellCall::Font(bold()))).unwrap();
    j.append(Api::Native, ins_rows(50, 1)).unwrap();
    assert_eq!(style_seeds(&mut j), vec![]);
}

/// m1: the changed set of the test helpers includes a carried, restored cell.
#[test]
fn m1_changed_cells_include_carried_marks() {
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, num("A1", 9.0)).unwrap();
    j.append(Api::Native, ins_rows(50, 1)).unwrap();
    j.append(Api::Native, num("A1", 8.0)).unwrap();
    j.append(Api::Native, num("A1", 9.0)).unwrap(); // restored to the epoch-1 snapshot
    let k = j.cell_key(0, at("A1"));
    assert!(j.changed_cells().contains(&k));
    assert!(super::journal_record(&j).changed.contains(&(0, at("A1"))));
}
