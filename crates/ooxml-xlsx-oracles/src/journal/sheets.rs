//! Sheet ops in the Journal (ADR-0024 J2c): ids and vectors (§5.6), the
//! epoch rule (§4.4), echo ends (§6.1), the records (`StructuralCalc` by id,
//! §4.2), replay, refusals, and their mutants.
//!
//! The records are stored here and applied at the save by J2b.

use std::collections::HashMap;

use super::model::{FRESH, Model};
use super::predicates::Cell;
use super::fixtures::{custom_styles, oracle_workbook, package, plain};
use super::*;
use crate::lib_journal::ids::{Axis, Epoch, HandleId, Run, SheetId, StepKind};
use crate::lib_journal::op::{BarrierCall, DeleteMode, Op, SheetCall, SheetLogged};
use crate::journal::replay::{maps, same};
use crate::lib_journal::sheets::SheetMutant;
use crate::reference::{MAX_COLS, MAX_ROWS};

pub(super) fn sheet_op(sheet: usize, call: SheetCall) -> OpInput {
    OpInput::ts_new(sheet, OpKind::Sheet(call))
}

pub(super) fn add(name: &str, position: usize) -> OpInput {
    sheet_op(0, SheetCall::Add { name: name.into(), position, id: None })
}

pub(super) fn del(name: &str) -> OpInput {
    sheet_op(0, SheetCall::Delete { name: name.into(), mode: DeleteMode::Lenient })
}

pub(super) fn del_strict(name: &str) -> OpInput {
    sheet_op(0, SheetCall::Delete { name: name.into(), mode: DeleteMode::Strict })
}

pub(super) fn ren(name: &str, new_name: &str) -> OpInput {
    sheet_op(0, SheetCall::Rename { name: name.into(), new_name: new_name.into() })
}

pub(super) fn mv(from: usize, to: usize) -> OpInput {
    sheet_op(from, SheetCall::Move { to })
}

/// `Sa` (A1 `SUM(Sb:Sd!A1)`, A2 `Sb!A1+1`, A3 5, A6 `MATCH(7,Sb!A:A,0)`, all
/// with a cache) over `Sb`, `Sc`, `Sd` (`A1` = 1, 2, 3; `Sb!A3` = 7); a
/// calcChain lists the three formulas.
pub(super) fn book() -> Vec<u8> {
    let a = r#"<dimension ref="A1:A6"/><sheetData><row r="1"><c r="A1"><f>SUM(Sb:Sd!A1)</f><v>6</v></c></row><row r="2"><c r="A2"><f>Sb!A1+1</f><v>2</v></c></row><row r="3"><c r="A3"><v>5</v></c></row><row r="6"><c r="A6"><f>MATCH(7,Sb!A:A,0)</f><v>3</v></c></row></sheetData>"#;
    let b = r#"<dimension ref="A1:A3"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="3"><c r="A3"><v>7</v></c></row></sheetData>"#;
    let c = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>2</v></c></row></sheetData>"#;
    let d = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>3</v></c></row></sheetData>"#;
    package(
        &[("Sa", a.to_owned()), ("Sb", b.to_owned()), ("Sc", c.to_owned()), ("Sd", d.to_owned())],
        &[plain("x")],
        Some(r#"<c r="A1" i="1"/><c r="A2"/><c r="A6"/>"#),
        &custom_styles(false),
    )
}

fn j() -> Journal {
    Journal::open(book()).unwrap()
}

fn mutant(j: &mut Journal, m: SheetMutant) {
    *j.ts_sheet_mutant_mut() = Some(m);
    crate::mutant_env::own();
}

fn bytes(j: &Journal) -> Vec<u8> {
    j.shadow().to_bytes().unwrap()
}

fn names(j: &Journal) -> Vec<String> {
    j.shadow().ts_sheets().iter().map(|s| s.ts_name().clone()).collect()
}

/// Everything a refusal must leave alone.
fn fp(j: &mut Journal) -> String {
    let parts: Vec<Option<String>> = (0..j.shadow().ts_sheets().len()).map(|s| j.sheet_part_text(s)).collect();
    format!(
        "{} {} {:?} {} {} {} {:?} {:?} {:?} {:?} {}",
        j.log().len(),
        j.next_seq(),
        j.keys().iter().map(|(k, v)| format!("{k:?}{v:?}")).collect::<std::collections::BTreeSet<_>>(),
        j.open_snapshots(),
        maps(j),
        j.ts_epoch().get(),
        j.ts_carried(),
        j.ts_calcs(),
        j.ts_ids(),
        parts,
        names(j).join(","),
    )
}

fn seeds(j: &mut Journal) -> Vec<(usize, CellIndex)> {
    j.calc_inputs().unwrap().ts_seeds().clone()
}

fn record(j: &Journal, seq: u64) -> crate::lib_journal::sheets::LoggedCalc {
    j.structural_calcs().get(&seq).cloned().unwrap_or_else(|| panic!("no record for seq {seq}"))
}

// ---------------------------------------------------------------------
// ids and vectors (§5.6)

#[test]
fn an_added_sheet_has_a_new_id_and_one_new_run_per_axis() {
    let mut j = j();
    let before = j.ts_sheets().clone();
    j.append(Api::Native, add("Sn", 2)).unwrap();
    assert_eq!(j.ts_sheets().len(), 5);
    let id = j.ts_sheets()[2];
    assert!(matches!(id, SheetId::New(_)), "{id:?}");
    assert_eq!([&j.ts_sheets()[..2], &j.ts_sheets()[3..]].concat(), before, "the others keep their ids and order");
    assert_eq!(names(&j), ["Sa", "Sb", "Sn", "Sc", "Sd"]);
    assert_eq!(j.ts_rows()[&id].run_count(), 1);
    assert_eq!(j.ts_cols()[&id].run_count(), 1);
    assert_eq!((j.ts_rows()[&id].len(), j.ts_cols()[&id].len()), (MAX_ROWS, MAX_COLS));
    assert!(matches!(j.ts_rows()[&id].id_at(0), RowId::New(_)));
    // the ids the op drew are logged: sheet, rows, columns
    let Op::Sheet { call: SheetLogged::Add { id: logged, .. }, fresh } = &j.log()[0].ts_op() else {
        panic!("a sheet op");
    };
    assert_eq!(*logged, id);
    assert_eq!(fresh.len(), 3);
    assert_eq!(fresh[1].len(), MAX_ROWS);
    // a cell of the new sheet is writable and keyed by the new ids
    j.append(Api::Native, cell(2, "B2", CellCall::Number(4.0))).unwrap();
    let k = j.cell_key(2, at("B2"));
    assert_eq!(k.ts_sheet(), id);
}

#[test]
fn rename_and_move_keep_the_sheet_id() {
    let mut j = j();
    let ids = j.ts_sheets().clone();
    j.append(Api::Native, ren("Sc", "Cc")).unwrap();
    assert_eq!(*j.ts_sheets(), ids);
    j.append(Api::Native, mv(2, 1)).unwrap();
    assert_eq!(*j.ts_sheets(), vec![ids[0], ids[2], ids[1], ids[3]]);
    assert_eq!(names(&j), ["Sa", "Cc", "Sb", "Sd"]);
    // the logged ops name the sheet by id; a replay finds it where it is now
    let Op::Sheet { call: SheetLogged::Move { sheet, to }, .. } = &j.log()[1].ts_op() else {
        panic!("a move");
    };
    assert_eq!((*sheet, *to), (ids[2], 1));
}

#[test]
fn a_deleted_sheet_is_a_dead_id_and_stays_dead() {
    let mut j = j();
    j.append(Api::Native, cell(2, "B2", CellCall::Number(4.0))).unwrap();
    let sc = j.ts_sheets()[2];
    j.append(Api::Native, del("Sc")).unwrap();
    assert!(j.ts_dead_sheets().contains(&sc));
    assert!(!j.ts_sheets().contains(&sc) && !j.ts_rows().contains_key(&sc) && !j.ts_cols().contains_key(&sc));
    // an op that names it is a stale handle, the delete itself resolves
    let e = j.input_of(&j.log()[0].ts_op().clone()).unwrap_err();
    assert!(matches!(e, JournalError::StaleHandle { id: HandleId::Sheet(s) } if s == sc), "{e:?}");
    // (the delete itself names it too: a replay resolves it in order, with
    // the vectors of its moment)
    assert!(matches!(j.input_of(&j.log()[1].ts_op().clone()), Err(JournalError::StaleHandle { .. })));
    // a new sheet never takes a dead id (§5.1), and the old op stays stale
    j.append(Api::Native, add("Sn", 2)).unwrap();
    let sn = j.ts_sheets()[2];
    assert_ne!(sn, sc);
    assert!(j.sheet_index_of(sc).is_none(), "a dead id stays off the axis");
    assert!(matches!(
        j.input_of(&j.log()[0].ts_op().clone()),
        Err(JournalError::StaleHandle { id: HandleId::Sheet(s) }) if s == sc
    ));
    // the cells of the dead sheet left the maps
    assert!(j.cell_index(&CellKey::ts_new(sc, RowId::Base(2), ColId::Base(2))).is_none());
}

#[test]
fn mutant_a_dead_sheet_id_reused_is_caught() {
    let mut j = j();
    mutant(&mut j, SheetMutant::ReuseDeadId);
    j.append(Api::Native, cell(2, "B2", CellCall::Number(4.0))).unwrap();
    let sc = j.ts_sheets()[2];
    j.append(Api::Native, del("Sc")).unwrap();
    j.append(Api::Native, add("Sn", 2)).unwrap();
    // the mutant gives the new sheet the dead id (what the real Journal's
    // previous test forbids: `sheet_index_of(dead)` stays `None`)
    assert_eq!(j.ts_sheets()[2], sc);
    assert!(j.sheet_index_of(sc).is_some() && j.ts_dead_sheets().contains(&sc), "a dead id is live again");
}

// ---------------------------------------------------------------------
// the epoch rule (§4.4)

#[test]
fn every_sheet_op_closes_every_snapshot_and_bumps_the_epoch() {
    let ops: Vec<(&str, OpInput)> = vec![
        ("add", add("Sn", 4)),
        ("delete", del("Sd")),
        ("rename", ren("Sd", "Se")),
        ("move", mv(3, 2)),
    ];
    for (what, op) in ops {
        let mut j = j();
        j.append(Api::Native, num("A3", 9.0)).unwrap();
        j.append(Api::Native, cell(1, "B2", CellCall::Number(1.0))).unwrap();
        assert_eq!(j.open_snapshots(), 2, "{what}");
        j.append(Api::Native, op).unwrap();
        assert_eq!(j.open_snapshots(), 0, "{what}: every snapshot of the workbook is closed");
        assert_eq!(j.ts_epoch(), Epoch::new(1), "{what}");
        let a3 = j.cell_key(0, at("A3"));
        assert!(j.ts_carried().contains_key(&a3), "{what}: a changed cell is carried");
        // the next write opens a new snapshot in the new epoch
        j.append(Api::Native, num("A3", 3.0)).unwrap();
        assert_eq!(j.open_snapshots(), 1, "{what}");
    }
}

#[test]
fn mutant_closing_only_the_own_sheet_misses_a_sheet_op() {
    let mut j = j();
    *j.ts_structural_mutant_mut() = Some(crate::lib_journal::structural::StructuralMutant::OwnSheetOnly);
    crate::mutant_env::own();
    j.append(Api::Native, num("A3", 9.0)).unwrap();
    j.append(Api::Native, add("Sn", 4)).unwrap();
    assert_eq!(j.open_snapshots(), 1, "the mutant leaves Sa's snapshot open");
}

/// Round 9 M1, the sheet-op variants: `Sa!A6 = MATCH(7,Sb!A:A,0)` with a
/// cache, overwritten, a sheet op elsewhere, then written back to its Base
/// text: the cell stays content-changed (its carried mark), so R3 strips its
/// dependents whatever the sheet op did to its meaning.
fn m1_ops() -> Vec<(&'static str, OpInput)> {
    vec![
        ("add_sheet", add("Sn", 1)),
        ("move_sheet", mv(1, 2)),
        ("rename_sheet", ren("Sb", "Sx")),
        ("delete_sheet", del("Sd")),
    ]
}

#[test]
fn round_9_m1_a_sheet_op_keeps_the_mark_of_a_written_back_cell() {
    for (what, op) in m1_ops() {
        let mut j = j();
        j.append(Api::Native, num("A6", 9.0)).unwrap();
        j.append(Api::Native, op).unwrap();
        // (a rename rewrote the text in the shadow's Base formula: the write
        // back is the Base text as the session first saw it)
        j.append(Api::Native, formula("A6", "MATCH(7,Sb!A:A,0)")).unwrap();
        let sa = j.sheet_index_of(j.sheet_id(0)).unwrap();
        assert!(seeds(&mut j).contains(&(sa, at("A6"))), "{what}: the written-back cell is a seed");
    }
}

#[test]
fn round_9_m1_mutant_own_sheet_only_loses_the_mark() {
    for (what, op) in m1_ops() {
        let mut j = j();
        *j.ts_structural_mutant_mut() = Some(crate::lib_journal::structural::StructuralMutant::OwnSheetOnly);
        crate::mutant_env::own();
        j.append(Api::Native, num("A6", 9.0)).unwrap();
        j.append(Api::Native, op).unwrap();
        j.append(Api::Native, formula("A6", "MATCH(7,Sb!A:A,0)")).unwrap();
        let sa = j.sheet_index_of(j.sheet_id(0)).unwrap();
        // R2 put the Base node back across the sheet op: no seed, a stale cache
        assert!(!seeds(&mut j).contains(&(sa, at("A6"))), "{what}");
    }
}

// ---------------------------------------------------------------------
// P against the sequential calls, refusals

fn pair_run(ops: &[OpInput]) -> Pair {
    let mut p = Pair::new(&book());
    for op in ops {
        let _ = p.step(op.clone());
    }
    p.finish_p_only();
    p
}

#[test]
fn p_equals_the_sequential_calls_for_every_sheet_op() {
    let cases: Vec<Vec<OpInput>> = vec![
        // move_sheet out of and into a 3-D range, and one that reverses it
        vec![mv(2, 0)],
        vec![mv(2, 0), mv(0, 2)],
        vec![mv(1, 3)],
        vec![mv(3, 1)],
        vec![mv(1, 2)],
        // add_sheet into a 3-D range, outside it, and first
        vec![add("Sn", 2)],
        vec![add("Sn", 1)],
        vec![add("Sn", 4)],
        vec![add("Sn", 0)],
        // rename: a formula text and a name follow
        vec![ren("Sb", "Sx")],
        vec![ren("Sb", "Sd")],
        // delete: calcChain, 3-D range endpoints
        vec![del("Sd")],
        vec![del("Sc")],
        vec![del("Sb")],
        vec![del("Sa")],
        vec![del_strict("Sc")],
        vec![del_strict("Sb")],
        // mixed with cell writes in between
        vec![num("A3", 1.0), add("Sn", 2), cell(2, "A1", CellCall::Number(8.0)), num("A3", 5.0), ren("Sn", "Sm"), del("Sd")],
        vec![formula("A3", "Sc!A1*2"), mv(2, 0), del("Sc"), num("A3", 2.0)],
    ];
    for ops in &cases {
        pair_run(ops);
    }
}

#[test]
fn a_refused_sheet_op_changes_nothing_and_equals_the_sequential_refusal() {
    let refused: Vec<(&str, OpInput)> = vec![
        ("add: name exists", add("Sb", 1)),
        ("add: position past the end", add("Sn", 9)),
        ("add: empty name", add("", 1)),
        ("delete: no such sheet", del("Nope")),
        ("move: past the end", mv(1, 9)),
        ("move: from past the end", mv(9, 1)),
        ("rename: to an existing name", ren("Sb", "Sc")),
        ("rename: no such sheet", ren("Nope", "X")),
        ("add_worksheet", sheet_op(0, SheetCall::AddWorksheet)),
    ];
    for (what, op) in refused {
        let mut j = j();
        j.append(Api::Native, num("A3", 9.0)).unwrap();
        j.append(Api::Native, add("Sz", 4)).unwrap();
        let (b, f) = (bytes(&j), fp(&mut j));
        let mut seq = Workbook::from_bytes(book()).unwrap();
        seq.worksheet_by_index(0).unwrap().cell_mut(2, 0).unwrap().set_number(9.0).unwrap();
        seq.add_sheet("Sz", 4).unwrap();
        let es = crate::lib_journal::op::apply_seq(&mut seq, &op).expect_err(what);
        let ej = j.append(Api::Native, op).expect_err(what);
        let JournalError::Op(ej) = ej else { panic!("{what}: {ej:?}") };
        assert_eq!(discriminant(&es), discriminant(&ej), "{what}: {es:?} / {ej:?}");
        assert!(bytes(&j) == b, "{what}: Err changed the shadow's bytes");
        assert_eq!(fp(&mut j), f, "{what}: Err changed the Journal");
        // and a replay agrees
        j.rebuild().unwrap();
        assert!(bytes(&j) == b, "{what}: replay");
    }
}

/// `S2!A1` constant: `Sa!A7 = Sd!A1` reads a constant on the sheet to delete.
#[test]
fn delete_sheet_strict_refuses_a_sheet_a_formula_reads_and_changes_nothing() {
    let mut j = j();
    j.append(Api::Native, formula("A7", "Sd!A1")).unwrap();
    let (b, f) = (bytes(&j), fp(&mut j));
    let mut seq = Workbook::from_bytes(book()).unwrap();
    seq.worksheet_by_index(0).unwrap().cell_mut(6, 0).unwrap().set_formula("Sd!A1").unwrap();
    let es = seq.delete_sheet_strict("Sd").expect_err("in use");
    let JournalError::Op(ej) = j.append(Api::Native, del_strict("Sd")).expect_err("in use") else {
        panic!("a refusal");
    };
    assert_eq!(discriminant(&es), discriminant(&ej), "{es:?} / {ej:?}");
    assert!(bytes(&j) == b);
    assert_eq!(fp(&mut j), f);
    // the lenient delete takes it, and P equals the sequential lenient call
    pair_run(&[formula("A7", "Sd!A1"), del("Sd")]);
    // a sheet nothing reads is deleted by the strict call
    pair_run(&[formula("A7", "Sd!A1"), del_strict("Sc")]);
}

#[test]
fn rename_that_makes_a_name_resolve() {
    // Sa!A8 names a sheet that does not exist yet; renaming Sc to it makes the
    // reference resolve (or the call refuses): the Journal does what the
    // sequential call does, and a replay reproduces it
    let ops = [formula("A8", "Later!A1+1"), ren("Sc", "Later"), num("A3", 4.0)];
    let mut p = Pair::new(&book());
    for op in &ops {
        let _ = p.step(op.clone());
    }
    p.finish_p_only();
    let mut live = p.j;
    let live_bytes = bytes(&live);
    live.rebuild().unwrap();
    assert!(bytes(&live) == live_bytes);
}

#[test]
fn a_chart_sheet_is_a_sheet_op() {
    use crate::{Chart, ChartType, Series};
    let chart = Chart::new(ChartType::Column).series(Series::values("Sb!$A$1:$A$3"));
    let op = sheet_op(0, SheetCall::AddChart { name: "Plot".into(), chart: Box::new(chart), position: 4 });
    let mut j = j();
    j.append(Api::Native, op.clone()).unwrap();
    assert_eq!(names(&j).last().map(String::as_str), Some("Plot"));
    assert_eq!(j.ts_sheets().len(), 5);
    assert!(matches!(j.ts_sheets()[4], SheetId::New(_)));
    let b = bytes(&j);
    j.rebuild().unwrap();
    assert!(bytes(&j) == b, "replay");
    // deleting it again
    j.append(Api::Native, del("Plot")).unwrap();
    assert_eq!(j.ts_sheets().len(), 4);
    pair_run(&[op]);
}

// ---------------------------------------------------------------------
// replay

#[test]
fn replay_reproduces_vectors_records_and_bytes() {
    let ops = vec![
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
    ];
    let mut live = Journal::open(book()).unwrap();
    for op in &ops {
        // sheet indexes in the inputs are the caller's, today's: the ops are
        // written against the sheet order at their moment
        let _ = live.append(Api::Native, op.clone());
    }
    let accepted = live.log().len();
    assert!(accepted >= 8, "{accepted}");
    // the logged ops round-trip through `input_of` (a dead sheet's are stale)
    for l in live.log().to_vec() {
        if let Err(e) = live.input_of(l.ts_op()) {
            assert!(matches!(e, JournalError::StaleHandle { .. }), "{e:?}");
        }
    }
    let before = bytes(&live);
    let recorded = live.ts_calcs().clone();
    live.rebuild().unwrap();
    assert!(bytes(&live) == before, "shadow bytes");
    assert_eq!(*live.ts_calcs(), recorded, "records");
    // a fresh Journal over the same ops reaches the same state
    let mut t2 = Journal::open(book()).unwrap();
    for op in &ops {
        let _ = t2.append(Api::Native, op.clone());
    }
    same(&mut live, &mut t2);
    assert!(bytes(&t2) == before);
}

#[test]
fn ids_survive_a_save_and_a_replay() {
    let mut j = j();
    j.append(Api::Native, add("Sn", 1)).unwrap();
    let sn = j.ts_sheets()[1];
    j.append(Api::Native, del("Sc")).unwrap();
    let dead = j.ts_dead_sheets().clone();
    j.save().unwrap();
    assert_eq!(j.ts_sheets()[1], sn, "ids keep their names");
    assert!(j.ts_calcs().is_empty(), "a save clears the records");
    // J3a: the tombstones go at the save; the counter keeps the ids unissued
    assert!(!dead.is_empty() && j.ts_mark_maps().ts_dead_sheets().is_empty() && j.ts_dead_sheets().is_empty());
    // a replay after the save starts from the new maps
    j.append(Api::Native, ren("Sn", "So")).unwrap();
    let b = bytes(&j);
    j.rebuild().unwrap();
    assert!(bytes(&j) == b);
    assert_eq!(j.ts_sheets()[1], sn);
    assert!(j.ts_dead_sheets().is_empty());
    // the counter never went back: a new sheet takes a new id
    j.append(Api::Native, add("Sp", 0)).unwrap();
    assert!(![sn].contains(&j.ts_sheets()[0]) && !dead.contains(&j.ts_sheets()[0]));
}

// ---------------------------------------------------------------------
// the records (§4.2; J2b applies them)

#[test]
fn every_sheet_op_stores_its_record_by_id() {
    // delete_sheet with a calcChain: the chain goes, and the formulas that read
    // the sheet are the strips (Sa!A1's 3-D range, Sa!A2, Sa!A6), by id
    let mut j = j();
    let a1 = j.cell_key(0, at("A1"));
    let a2 = j.cell_key(0, at("A2"));
    let a6 = j.cell_key(0, at("A6"));
    let seq = j.append(Api::Native, del("Sb")).unwrap();
    let r = record(&j, seq);
    assert!(r.ts_removes_calc_chain(), "delete_sheet always removes calcChain");
    assert!(r.ts_needs_full_calc());
    for k in [a1, a2, a6] {
        assert!(r.ts_strips().contains(&k), "{k:?} reads Sb and holds a cache: {r:?}");
    }
    // a cell of the deleted sheet is not a strip
    assert!(r.ts_strips().iter().all(|k| k.ts_sheet() == j.sheet_id(0)), "{r:?}");

    // add_sheet: 3-D ranges and every `Everything` formula lose their cache
    let mut j2 = j2_fresh();
    let seq = j2.append(Api::Native, add("Sn", 2)).unwrap();
    let r = record(&j2, seq);
    assert!(r.ts_strips().contains(&a1), "the 3-D range through the new sheet: {r:?}");
    assert!(!r.ts_removes_calc_chain());

    // move_sheet across a 3-D range endpoint is refused; one inside is not
    let mut j3 = j2_fresh();
    let seq = j3.append(Api::Native, mv(1, 2)).unwrap();
    assert!(record(&j3, seq).ts_strips().contains(&a1), "{:?}", record(&j3, seq));

    // a rename rewrites text, strips nothing of its own here
    let mut j4 = j2_fresh();
    let seq = j4.append(Api::Native, ren("Sb", "Sx")).unwrap();
    let r4 = record(&j4, seq);
    assert!(!r4.ts_removes_calc_chain());
    // a no-op rename records nothing (and is not logged, `a_no_op_sheet_call_leaves_no_trace`)
    let n = j4.structural_calcs().len();
    j4.append(Api::Native, ren("Sx", "Sx")).unwrap();
    assert_eq!(j4.structural_calcs().len(), n);
}

fn j2_fresh() -> Journal {
    j()
}

#[test]
fn a_record_names_cells_by_the_ids_before_the_op() {
    // Sa!A1 sits at row 1; after `insert_rows` it is at row 2, and a later
    // sheet op's record still names the cell by its id
    let mut j = j();
    let a1 = j.cell_key(0, at("A1"));
    j.append(Api::Native, OpInput::ts_new(0, OpKind::Structural { axis: Axis::Row, kind: StepKind::Insert, at: 0, count: 1 }))
    .unwrap();
    let seq = j.append(Api::Native, del("Sb")).unwrap();
    let r = record(&j, seq);
    assert!(r.ts_strips().contains(&a1), "{r:?}");
    assert_eq!(j.cell_index(&a1).unwrap().1, at("A2"));
}

#[test]
fn mutant_a_sheet_op_that_records_no_strips_is_caught() {
    let mut j = j();
    mutant(&mut j, SheetMutant::NoStrips);
    let a1 = j.cell_key(0, at("A1"));
    let seq = j.append(Api::Native, del("Sb")).unwrap();
    assert!(!record(&j, seq).ts_strips().contains(&a1), "the mutant's record is empty");
    // (the real record has it: `every_sheet_op_stores_its_record_by_id`)
}

#[test]
fn mutant_delete_sheet_keeping_the_calc_chain_is_caught() {
    let mut j = j();
    mutant(&mut j, SheetMutant::DeleteKeepsChain);
    let seq = j.append(Api::Native, del("Sb")).unwrap();
    assert!(!record(&j, seq).ts_removes_calc_chain(), "the mutant's record keeps calcChain");
}

// ---------------------------------------------------------------------
// echoes (§6.1)

fn content_key(j: &Journal, sheet: usize, a1: &str) -> Key {
    let k = j.cell_key(sheet, at(a1));
    Key::Cell { sheet: k.ts_sheet(), row: k.ts_row(), col: k.ts_col(), field: crate::lib_journal::op::Field::Content }
}

#[test]
fn deleting_a_sheet_ends_the_echo_of_its_cells() {
    let mut j = j();
    j.append(Api::Native, cell(2, "B2", CellCall::Number(4.0))).unwrap();
    let key = content_key(&j, 2, "B2");
    assert!(j.echo(&key).unwrap().is_some(), "live before the delete");
    let seq = j.append(Api::Native, del("Sc")).unwrap();
    assert!(j.echo(&key).unwrap().is_none(), "the echo ended with the sheet");
    assert_eq!(j.ts_echo_ends().get(&(key, 1)), Some(&seq), "by the delete's seq");
    // a replay rebuilds the end
    j.rebuild().unwrap();
    assert!(j.echo(&key).unwrap().is_none());
    // an echo on another sheet is still live
    let mut j = self::j();
    j.append(Api::Native, cell(1, "B2", CellCall::Number(4.0))).unwrap();
    let key = content_key(&j, 1, "B2");
    j.append(Api::Native, del("Sc")).unwrap();
    assert!(j.echo(&key).unwrap().is_some());
}

#[test]
fn mutant_an_echo_not_ended_on_sheet_deletion_is_caught() {
    let mut j = j();
    mutant(&mut j, SheetMutant::EchoKeptOnDelete);
    j.append(Api::Native, cell(2, "B2", CellCall::Number(4.0))).unwrap();
    let key = content_key(&j, 2, "B2");
    j.append(Api::Native, del("Sc")).unwrap();
    assert!(j.echo(&key).unwrap().is_some(), "the mutant keeps the dead sheet's echo");
}

#[test]
fn a_rename_that_rewrites_a_session_formula_ends_its_echo() {
    let mut j = j();
    j.append(Api::Native, formula("A9", "Sb!A1+1")).unwrap();
    let key = content_key(&j, 0, "A9");
    assert!(j.echo(&key).unwrap().is_some());
    let seq = j.append(Api::Native, ren("Sb", "Sx")).unwrap();
    assert!(j.echo(&key).unwrap().is_none(), "the shadow's text is now `Sx!A1+1`");
    assert_eq!(j.ts_echo_ends().get(&(key, 1)), Some(&seq));
    // a sheet op that leaves the text alone ends nothing
    let mut j = self::j();
    j.append(Api::Native, formula("A9", "Sb!A1+1")).unwrap();
    let key = content_key(&j, 0, "A9");
    j.append(Api::Native, add("Sn", 4)).unwrap();
    assert!(j.echo(&key).unwrap().is_some());
}

// ---------------------------------------------------------------------
// barrier ops and a replay across sheet ops

#[test]
fn a_barrier_op_on_a_moved_sheet_replays_on_it() {
    let mut j = j();
    j.append(Api::Native, OpInput::ts_new(2, OpKind::Barrier { range: Some("A1:B2".into()), call: BarrierCall::Merge }))
    .unwrap();
    j.append(Api::Native, mv(2, 0)).unwrap();
    let b = bytes(&j);
    j.rebuild().unwrap();
    assert!(bytes(&j) == b);
    assert_eq!(names(&j), ["Sc", "Sa", "Sb", "Sd"]);
}

/// The id counter hands out each id once across sheet ops, refusals and replays.
#[test]
fn no_id_is_issued_twice_across_sheet_ops() {
    let mut j = j();
    let mut runs: Vec<Run> = Vec::new();
    for op in [add("S1", 0), del("S1"), add("S2", 0), add("Sb", 0) /* refused */, add("S3", 1)] {
        let _ = j.append(Api::Native, op);
    }
    j.rebuild().unwrap();
    for l in j.log() {
        if let Op::Sheet { fresh, .. } = &l.ts_op() {
            runs.extend(fresh.iter().copied());
        }
    }
    assert_eq!(runs.len(), 9);
    let ids: HashMap<String, usize> = runs.iter().fold(HashMap::new(), |mut m, r| {
        *m.entry(format!("{r:?}")).or_default() += 1;
        m
    });
    assert!(ids.values().all(|n| *n == 1), "{ids:?}");
    // each run starts past the previous one's end
    let mut next = 0u64;
    for r in &runs {
        let Run::New { first, len } = *r else { panic!() };
        assert!(first >= next, "{r:?} overlaps an earlier run");
        next = first + u64::from(len);
    }
}

#[test]
fn a_deleted_sheets_cell_that_gained_a_formula_is_a_dead_formula_change() {
    // Sd!B2 is a constant (missing) in the Base; a formula there, then the sheet goes
    let mut j = j();
    j.append(Api::Native, cell(3, "B2", CellCall::Formula("1+1".into()))).unwrap();
    assert!(!j.ts_dead_fx_changed());
    j.append(Api::Native, del("Sd")).unwrap();
    assert!(j.ts_dead_fx_changed(), "R3's formula-set test counts a dead id's last write");
    j.rebuild().unwrap();
    assert!(j.ts_dead_fx_changed(), "and a replay reproduces it");
    // a deleted sheet without such a cell changes nothing
    let mut j = self::j();
    j.append(Api::Native, cell(3, "A1", CellCall::Number(8.0))).unwrap();
    j.append(Api::Native, del("Sd")).unwrap();
    assert!(!j.ts_dead_fx_changed());
}

#[cfg(feature = "fault-injection")]
mod faults {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;
    use crate::journal::replay::{feed, twin};
    use crate::workbook::ApplyStep;

    fn prefix() -> Vec<OpInput> {
        vec![num("A3", 9.0), add("Sn", 2), cell(2, "B2", CellCall::Number(4.0)), mv(3, 1), ren("Sb", "Sx")]
    }

    const STEPS: [ApplyStep; 6] = [
        ApplyStep::RemoveCalcChain,
        ApplyStep::CalcPr,
        ApplyStep::Strip,
        ApplyStep::Registry,
        ApplyStep::StructuralApply,
        ApplyStep::StructuralRebuild,
    ];

    fn under_test() -> Vec<OpInput> {
        vec![add("Sp", 1), del("Sc"), ren("Sd", "Sy"), mv(1, 2)]
    }

    /// A fault inside a sheet op is undone by replay: the Journal equals its
    /// never-failed twin, the next op gets the same seq and the same ids.
    #[test]
    fn a_fault_in_a_sheet_op_is_undone_by_replay() {
        let mut reached = 0;
        for op in under_test() {
            for step in STEPS {
                let mut j = Journal::open(book()).unwrap();
                let ok = feed(&mut j, &prefix());
                assert_eq!(ok.len(), prefix().len());
                let n = ok.len() as u64;
                j.shadow_mut().inject_apply_failure(step);
                match j.append(Api::Native, op.clone()) {
                    Err(JournalError::Internal { seq, .. }) => {
                        reached += 1;
                        assert_eq!(seq, n + 1);
                        assert!(!j.ts_broken());
                        let mut t = twin(&book(), &ok);
                        same(&mut j, &mut t);
                        assert_eq!(j.append(Api::Native, op.clone()).unwrap(), n + 1);
                        t.append(Api::Native, op.clone()).unwrap();
                        same(&mut j, &mut t);
                        assert!(bytes(&j) == bytes(&t), "{op:?} at {step:?}");
                    }
                    other => {
                        // the step is not on this op's path
                        let _ = other;
                    }
                }
            }
        }
        assert!(reached >= 4, "faults reached {reached} sheet ops");
    }

    /// A panic inside the Journal's AddChart: the Journal stays usable and
    /// saves what a Journal that never attempted the chart saves (before and
    /// after a following write).
    #[test]
    fn a_panic_in_add_chart_leaves_the_journal_as_if_never_attempted() {
        let mut reached = 0;
        let steps = [ApplyStep::RemoveCalcChain, ApplyStep::CalcPr, ApplyStep::Strip, ApplyStep::Registry, ApplyStep::StructuralApply, ApplyStep::StructuralRebuild];
        for step in steps {
            for pre in [vec![], vec![num("A1", 5.0)]] {
                let open = || Journal::open(oracle_workbook("A1:C5")).unwrap();
                let mut j = open();
                let ok = feed(&mut j, &pre);
                j.shadow_mut().inject_apply_panic(step);
                if catch_unwind(AssertUnwindSafe(|| j.append(Api::Native, chart_over("Sheet1!$C$1:$C$3")))).is_err() {
                    reached += 1;
                    let mut never = twin(&oracle_workbook("A1:C5"), &ok);
                    assert_eq!(j.save().unwrap(), never.save().unwrap(), "{step:?}: save after the panic");
                    // and again with a following write, on fresh journals
                    let mut j = open();
                    feed(&mut j, &pre);
                    j.shadow_mut().inject_apply_panic(step);
                    let _ = catch_unwind(AssertUnwindSafe(|| j.append(Api::Native, chart_over("Sheet1!$C$1:$C$3"))));
                    let next = num("A7", 6.0);
                    j.append(Api::Native, next.clone()).unwrap();
                    let mut all = ok;
                    all.push(next);
                    let mut t = twin(&oracle_workbook("A1:C5"), &all);
                    same(&mut j, &mut t);
                    assert_eq!(j.save().unwrap(), t.save().unwrap(), "{step:?}: save after a later write");
                }
            }
        }
        assert!(reached >= 1, "no panic reached AddChart");
    }

    #[test]
    fn a_panic_in_a_sheet_op_is_undone_on_the_next_call() {
        let mut reached = 0;
        for op in under_test() {
            for step in STEPS {
                let mut j = Journal::open(book()).unwrap();
                let ok = feed(&mut j, &prefix());
                j.shadow_mut().inject_apply_panic(step);
                if catch_unwind(AssertUnwindSafe(|| j.append(Api::Native, op.clone()))).is_err() {
                    reached += 1;
                    let next = num("A7", 6.0);
                    j.append(Api::Native, next.clone()).unwrap();
                    let mut all = ok;
                    all.push(next);
                    let mut t = twin(&book(), &all);
                    same(&mut j, &mut t);
                }
            }
        }
        assert!(reached >= 4, "panics reached {reached} sheet ops");
    }
}

// ---------------------------------------------------------------------
// review round 1: M1 (sst after a sheet delete), m1 (no-op calls)

/// The save of a Journal and the sequential output reopened, compared by P.
fn save_equals_sequential(ops: &[OpInput]) {
    let mut j = j();
    let mut seq = Workbook::from_bytes(book()).unwrap();
    for op in ops {
        let a = crate::lib_journal::op::apply_seq(&mut seq, op);
        let b = j.append(Api::Native, op.clone());
        assert_eq!(a.is_ok(), b.is_ok(), "{op:?}: {a:?} / {b:?}");
    }
    let out = j.save().unwrap_or_else(|e| panic!("save after {ops:?}: {e:?}"));
    Workbook::from_bytes(out.clone()).expect("the output reopens");
    let seq_out = Workbook::from_bytes(seq.to_bytes().unwrap()).unwrap().to_bytes().unwrap();
    if let Some(d) = crate::lib_journal::project::first_diff(
        &crate::lib_journal::project::project(&seq_out),
        &crate::lib_journal::project::project(&out),
    ) {
        panic!("P differs at {d}\nops: {ops:?}");
    }
}

#[test]
fn m1_a_string_written_on_a_sheet_that_is_then_deleted_saves() {
    save_equals_sequential(&[cell(1, "A3", CellCall::String("s".into())), del("Sb")]);
    save_equals_sequential(&[add("Q", 0), cell(0, "A1", CellCall::String("s".into())), del("Q")]);
    // a string that survives on another sheet
    save_equals_sequential(&[
        cell(0, "A9", CellCall::String("keep".into())),
        cell(1, "A3", CellCall::String("gone".into())),
        del("Sb"),
    ]);
}

#[test]
fn m1_the_save_of_a_detached_sst_is_deterministic_and_replays() {
    let mut j = j();
    j.append(Api::Native, cell(1, "A3", CellCall::String("s".into()))).unwrap();
    j.append(Api::Native, del("Sb")).unwrap();
    let a = j.save().unwrap();
    let mut j2 = self::j();
    j2.append(Api::Native, cell(1, "A3", CellCall::String("s".into()))).unwrap();
    j2.append(Api::Native, del("Sb")).unwrap();
    j2.rebuild().unwrap();
    assert!(j2.save().unwrap() == a);
}

/// A few hundred random sequences of sheet ops and string, number and
/// formula writes, saved part-way and at the end.
#[test]
fn random_sheet_ops_with_strings_save_and_equal_sequential() {
    let mut state = 0x2545F4914F6CDD1Du64;
    let mut next = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    for case in 0..300 {
        let mut j = j();
        let mut seq = Workbook::from_bytes(book()).unwrap();
        let mut serial = 0;
        let mut log: Vec<OpInput> = Vec::new();
        for step in 0..(2 + next(8)) {
            let n = j.shadow().ts_sheets().len();
            let pick = |k: u64| (k % n.max(1) as u64) as usize;
            let op = match next(8) {
                0 => {
                    serial += 1;
                    add(&format!("N{serial}"), pick(next(9)))
                }
                1 => del(&names(&j)[pick(next(9))]),
                2 => {
                    serial += 1;
                    ren(&names(&j)[pick(next(9))], &format!("R{serial}"))
                }
                3 => mv(pick(next(9)), pick(next(9))),
                4 | 5 => cell(pick(next(9)), &format!("A{}", 1 + next(8)), CellCall::String(format!("s{}", next(3)))),
                6 => cell(pick(next(9)), &format!("A{}", 1 + next(8)), CellCall::Number(next(5) as f64)),
                _ => cell(pick(next(9)), &format!("B{}", 1 + next(8)), CellCall::Formula(format!("SUM(Sa!A1:A{})", 1 + next(5)))),
            };
            let a = crate::lib_journal::op::apply_seq(&mut seq, &op);
            let b = j.append(Api::Native, op.clone());
            assert_eq!(a.is_ok(), b.is_ok(), "case {case}: {op:?}: {a:?} / {b:?}");
            if a.is_ok() {
                log.push(op);
            }
            if step == 3 && next(2) == 0 {
                // a save part-way: the Journal and the sequential output restart from it
                let out = j.save().unwrap_or_else(|e| panic!("case {case}: {log:?}: {e:?}"));
                seq = Workbook::from_bytes(seq.to_bytes().unwrap()).unwrap();
                let _ = out;
            }
        }
        let out = j.save().unwrap_or_else(|e| panic!("case {case}: {log:?}: {e:?}"));
        Workbook::from_bytes(out.clone()).unwrap_or_else(|e| panic!("case {case}: reopen: {e:?}"));
        let seq_out = Workbook::from_bytes(seq.to_bytes().unwrap()).unwrap().to_bytes().unwrap();
        if let Some(d) = crate::lib_journal::project::first_diff(
            &crate::lib_journal::project::project(&seq_out),
            &crate::lib_journal::project::project(&out),
        ) {
            panic!("case {case}: P differs at {d}\nops: {log:?}");
        }
    }
}

#[test]
fn a_no_op_sheet_call_leaves_no_trace() {
    for (what, op) in [("move_sheet(i, i)", mv(1, 1)), ("rename to the same name", ren("Sc", "Sc"))] {
        let mut j = j();
        j.append(Api::Native, num("A3", 9.0)).unwrap();
        let f = fp(&mut j);
        let b = bytes(&j);
        assert_eq!(j.open_snapshots(), 1);
        j.append(Api::Native, op).unwrap();
        assert_eq!(fp(&mut j), f, "{what}: log, epoch, keys, marks, records unchanged");
        assert_eq!(j.open_snapshots(), 1, "{what}: the snapshot stays open");
        assert!(bytes(&j) == b);
        assert!(j.ts_carried().is_empty());
    }
    // validation still runs: an out-of-range move is refused, a case-only rename is not a no-op
    let mut j = j();
    assert!(matches!(j.append(Api::Native, mv(9, 9)), Err(JournalError::Op(_))));
    j.append(Api::Native, ren("Sc", "SC")).unwrap();
    assert_eq!(j.log().len(), 1);
    assert_eq!(names(&j)[2], "SC");
}

// ---------------------------------------------------------------------
// J2b: the records are applied at the save

/// The calc state of an output: calcChain, `fullCalcOnLoad`, every cache.
type Caches = std::collections::BTreeMap<(usize, CellIndex), (Option<String>, String)>;

fn calc_state(bytes: &[u8]) -> (bool, bool, Caches) {
    let parts = super::commit::parts(bytes);
    let doc = super::predicates::Doc::of(bytes);
    (
        parts.contains_key("xl/calcChain.xml"),
        super::commit::text(&parts, "xl/workbook.xml").contains("fullCalcOnLoad"),
        doc.caches(),
    )
}

fn calc_cases() -> Vec<Vec<OpInput>> {
    vec![
        vec![mv(2, 0)],
        vec![mv(1, 3)],
        vec![mv(3, 1)],
        vec![add("Sn", 2)],
        vec![add("Sn", 4)],
        vec![ren("Sb", "Sx")],
        vec![del("Sd")],
        vec![del("Sc")],
        vec![del("Sb")],
        vec![del("Sa")],
        vec![del_strict("Sc")],
        vec![num("A3", 1.0), add("Sn", 2), cell(2, "A1", CellCall::Number(8.0)), ren("Sn", "Sm"), del("Sd")],
    ]
}

/// What a sheet op strips, the calcChain it removes and the flag it sets are
/// the sequential call's (R3's structural clauses; sheet ops are logged in
/// `Journal.calcs` and the Commit applies them).
fn sheet_ops_save_the_sequential_calc_state(m: Option<SheetMutant>) {
    for ops in calc_cases() {
        let mut j = j();
        *j.ts_sheet_mutant_mut() = m;
        let mut seq = Workbook::from_bytes(book()).unwrap();
        for op in &ops {
            let a = crate::lib_journal::op::apply_seq(&mut seq, op);
            let b = j.append(Api::Native, op.clone());
            assert_eq!(a.is_ok(), b.is_ok(), "{op:?}");
        }
        let seq_out = Workbook::from_bytes(seq.to_bytes().unwrap()).unwrap().to_bytes().unwrap();
        let out = j.save().unwrap();
        let (a, b) = (calc_state(&seq_out), calc_state(&out));
        // a sequence with a cell write strips by its seeds too, and the
        // Journal strips no more than the sequential side
        if ops.len() == 1 {
            assert_eq!(a, b, "{ops:?}");
        } else {
            assert_eq!((a.0, a.1), (b.0, b.1), "{ops:?}");
        }
    }
}

#[test]
fn the_save_applies_the_sheet_ops_calc_records() {
    sheet_ops_save_the_sequential_calc_state(None);
}

#[test]
fn mutant_sheet_ops_without_strips_or_chain_removal_are_killed_at_the_save() {
    for m in [SheetMutant::NoStrips, SheetMutant::DeleteKeepsChain] {
        let r = std::panic::catch_unwind(|| sheet_ops_save_the_sequential_calc_state(Some(m)));
        assert!(r.is_err(), "{m:?} survives the save");
    }
}

/// J2e blocker: a chart sheet's `numCache` reads the values the save will
/// produce (the normalized read), as the sequential workbook, which stripped
/// the dependents' caches at the op, holds them.
pub(super) fn chart_over(range: &str) -> OpInput {
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values(range));
    sheet_op(0, SheetCall::AddChart { name: "Plot".into(), chart: Box::new(chart), position: 2 })
}

#[test]
fn a_chart_sheet_after_a_structural_op_matches_the_sequential_call() {
    use super::model::StructOp;
    let mut p = Pair::new(&oracle_workbook("A1:C5"));
    p.step_structural(StructOp { sheet: 0, axis: super::model::Axis::Col, insert: false, at: 0, count: 2 }).unwrap();
    p.step(chart_over("Sheet1!$A$1:$A$3")).unwrap();
    p.finish();
}

#[test]
fn a_chart_sheet_without_a_strip_keeps_the_cached_values() {
    // nothing pending: C1:C3 keep their caches in both
    let mut p = Pair::new(&oracle_workbook("A1:C5"));
    p.step(chart_over("Sheet1!$C$1:$C$3")).unwrap();
    p.finish();
}

#[test]
fn a_chart_sheet_after_a_keyed_write_matches_the_sequential_call() {
    // A1 = 5 strips C1 = A1*2 and C2 = SUM(A1:A3) (R3): the chart cache omits them
    let mut p = Pair::new(&oracle_workbook("A1:C5"));
    p.step(num("A1", 5.0)).unwrap();
    p.step(chart_over("Sheet1!$C$1:$C$3")).unwrap();
    p.finish();
}

#[test]
fn a_chart_sheet_in_the_replayed_shadow_is_the_same() {
    use super::model::StructOp;
    let mut p = Pair::new(&oracle_workbook("A1:C5"));
    p.step_structural(StructOp { sheet: 0, axis: super::model::Axis::Col, insert: false, at: 0, count: 2 }).unwrap();
    p.step(chart_over("Sheet1!$A$1:$A$3")).unwrap();
    p.j.rebuild().unwrap();
    p.finish();
}

// ---- PR 278 M1: the allowed net-zero difference -----------------------------

/// Each `numRef`'s formula and its points (idx, text).
type NumRefs = Vec<(String, Vec<(usize, String)>)>;

/// One point of exactly the form `<c:pt idx="i"><c:v>v</c:v></c:pt>` at the
/// start of `s`: (idx, text, bytes consumed). Another attribute or child
/// makes it no point (it then stays in the skeleton).
fn strict_point(s: &str) -> Option<(usize, String, usize)> {
    const HEAD: &str = "<c:pt idx=\"";
    const MID: &str = "\"><c:v>";
    const TAIL: &str = "</c:v></c:pt>";
    let r = s.strip_prefix(HEAD)?;
    let q = r.find('"')?;
    // the literal is the canonical one (no `00`, no sign)
    let idx: usize = r[..q].parse().ok().filter(|i: &usize| i.to_string() == r[..q])?;
    let r = r[q..].strip_prefix(MID)?;
    let v = &r[..r.find('<')?];
    r[v.len()..].strip_prefix(TAIL)?;
    Some((idx, v.to_owned(), HEAD.len() + q + MID.len() + v.len() + TAIL.len()))
}

/// The chart with the first run of consecutive strict points of every
/// `numCache` cut out (a `\u{1}` marks the spot), and each `numRef`'s formula
/// and points. Everything else, in its place and byte for byte, is the
/// skeleton: `ptCount`, `formatCode`, a point of another form, whatever
/// follows the run (`extLst`, a second run, other caches), and every other
/// part of the chart.
pub(super) fn chart_cache_parts(xml: &str) -> (String, NumRefs) {
    let mut skeleton = String::new();
    let mut refs = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<c:numRef>") {
        let end = rest[i..].find("</c:numRef>").unwrap() + i;
        let seg = &rest[i..end];
        let f = seg[seg.find("<c:f>").unwrap() + 5..seg.find("</c:f>").unwrap()].to_owned();
        let cache = seg.find("<c:numCache>").unwrap();
        let from = seg[cache..].find("<c:pt ").map(|k| k + cache).or_else(|| seg.find("</c:numCache>")).unwrap();
        skeleton.push_str(&rest[..i + from]);
        skeleton.push('\u{1}');
        let mut pts = Vec::new();
        let mut at = from;
        while let Some((idx, v, n)) = strict_point(&seg[at..]) {
            pts.push((idx, v));
            at += n;
        }
        refs.push((f, pts));
        rest = &rest[i + at..];
    }
    skeleton.push_str(rest);
    (skeleton, refs)
}

/// The allowance of PR 278 M1 (ADR-0024 note), exactly. The Journal's chart
/// equals the sequential one byte for byte, except that a numCache may hold
/// `c:pt` elements the sequential one lacks (the `ptCount`, `formatCode` and
/// everything else are equal, nothing follows from the missing points). Such
/// a point is allowed only if `base(formula, idx)` is its value: the Base
/// cache of a cell whose content and inputs (style-sensitive ones included)
/// are back to Base. Within one cache the points of both sides have strictly
/// increasing `idx` (no duplicate, no reordering), and the Journal's points
/// the sequential side has are the sequential ones. #898: the Journal may also omit a
/// sequential point when `stripped(formula, idx)` says its source cell is a result cell of
/// an array anchor (the sheet part's P treats such a cell as a cache: R3 strips it).
fn chart_cache_allowed(
    base: &dyn Fn(usize, usize) -> Option<String>,
    stripped: &dyn Fn(&str, usize) -> bool,
    seq: &str,
    journal: &str,
) -> Result<(), String> {
    let (s_skel, s_refs) = chart_cache_parts(seq);
    let (j_skel, j_refs) = chart_cache_parts(journal);
    if s_skel != j_skel || s_refs.len() != j_refs.len() {
        return Err("the charts differ outside their points".into());
    }
    for (ref_i, ((f, sp), (_, jp))) in s_refs.iter().zip(&j_refs).enumerate() {
        let increasing = |p: &[(usize, String)]| p.windows(2).all(|w| w[0].0 < w[1].0);
        if !increasing(sp) || !increasing(jp) {
            return Err(format!("{f}: duplicate or reordered points"));
        }
        let shared: Vec<_> = jp.iter().filter(|(i, _)| sp.iter().any(|(j, _)| j == i)).cloned().collect();
        let kept: Vec<_> = sp.iter().filter(|(i, _)| jp.iter().any(|(j, _)| j == i) || !stripped(f, *i)).cloned().collect();
        if shared != kept {
            return Err(format!("{f}: the sequential points {sp:?} are not the Journal's {shared:?}"));
        }
        for (idx, v) in jp.iter().filter(|(i, _)| !sp.iter().any(|(j, _)| j == i)) {
            if base(ref_i, *idx).as_deref() != Some(v.as_str()) {
                return Err(format!("{f}[{idx}]: the Journal's {v} is not the Base cache of a cell back to Base"));
            }
        }
    }
    Ok(())
}

/// Per chart part (by name), per `numRef` in document order: the cell each point `idx` was
/// built from, as the Base ids of its sheet, row and column (`None`: no Base cell, a line
/// the case inserted). Recorded when the chart is added, in the coordinates of that moment
/// (PR #336 round 2 M1): points keep the numbering of the range at the AddChart step, and
/// a later structural op moves the range but renumbers nothing.
pub(crate) type ChartOrigins = std::collections::BTreeMap<String, Vec<Vec<Option<Cell>>>>;

/// The cells of `f` (`Sheet1!$C$1:$C$3`: one column or one row) as `(sheet position, cell)`,
/// in point order. `names` are the sheet names by position now.
fn range_cells(f: &str, names: &[String]) -> Vec<(usize, CellIndex)> {
    let range = || {
        let (sheet, range) = f.split_once('!')?;
        let position = names.iter().position(|n| n.eq_ignore_ascii_case(sheet.trim_matches('\'')))?;
        let (a, b) = range.replace('$', "").split_once(':').map(|(a, b)| (a.to_owned(), b.to_owned()))?;
        Some((position, at(&a), at(&b)))
    };
    let Some((position, a, b)) = range() else { return Vec::new() };
    let cells: Vec<CellIndex> = if a.col == b.col && b.row >= a.row {
        (a.row..=b.row).map(|row| CellIndex { row, col: a.col }).collect()
    } else if a.row == b.row && b.col >= a.col {
        (a.col..=b.col).map(|col| CellIndex { row: a.row, col }).collect()
    } else {
        Vec::new()
    };
    cells.into_iter().map(|c| (position, c)).collect()
}

/// [`range_cells`] as Base ids (`None`: a line the case inserted).
pub(crate) fn range_origin(f: &str, names: &[String], model: &Model) -> Vec<Option<Cell>> {
    range_cells(f, names)
        .into_iter()
        .map(|c| model.id_of(c))
        .map(|id| (id.1.row < FRESH && id.1.col < FRESH).then_some(id))
        .collect()
}

/// The Base cache (a number) of a cell given by Base ids, if it has one.
fn base_cache(base: &std::cell::RefCell<Workbook>, base_names: &[String], id: Option<Cell>) -> Option<String> {
    let (sheet, at) = id?;
    let mut base = base.borrow_mut();
    let i = base.sheet_index(base_names.get(sheet)?).ok()?;
    match base.worksheet_by_index(i).ok()?.cell(at.row, at.col).ok()??.value().ok()? {
        crate::worksheet::CellValue::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// The real sequential run against the Journal's shadow: everything outside
/// the chart caches is equal in P; inside them a difference is only a point
/// absent on the sequential side whose Journal value is the Base cache and
/// whose `idx` is inside the referenced range. `Ok` with the number of chart
/// parts that differ. (It does not judge whether such a point is stale: that is
/// [`chart_equals_plain_chart_over_saved_prefix`].)
fn chart_allowance(p: &Pair, base: &[u8]) -> Result<usize, String> {
    chart_output_allowance(
        &p.seq.to_bytes().unwrap(),
        &p.j.shadow().to_bytes().unwrap(),
        base,
        &p.chart_origins,
    )
}

pub(super) fn chart_output_allowance(seq: &[u8], journal: &[u8], base: &[u8], origins: &ChartOrigins) -> Result<usize, String> {
    use crate::lib_journal::project::{diff_keys, project};
    let keys = diff_keys(&project(seq), &project(journal));
    if !keys.iter().all(|k| k.starts_with("xl/charts/chart")) {
        return Err(format!("P differs outside the chart caches: {keys:?}"));
    }
    let base_wb = std::cell::RefCell::new(Workbook::from_bytes(base.to_vec()).unwrap());
    let base_names: Vec<String> = base_wb.borrow().sheet_names().map(str::to_owned).collect();
    let seq_wb = std::cell::RefCell::new(Workbook::from_bytes(seq.to_vec()).unwrap());
    for k in &keys {
        // the Base cell each point came from, never a position in the output's range
        let lookup = |ref_i: usize, idx: usize| {
            let id = origins.get(k.as_str()).and_then(|refs| refs.get(ref_i)).and_then(|cells| cells.get(idx)).copied().flatten();
            base_cache(&base_wb, &base_names, id)
        };
        let read = |bytes: &[u8]| String::from_utf8(Workbook::from_bytes(bytes.to_vec()).unwrap().ts_pkg().read_part(k).unwrap().to_vec()).unwrap();
        // #898: the sequential output's cell under the point is an array result cell
        let stripped = |f: &str, idx: usize| {
            let names: Vec<String> = seq_wb.borrow().sheet_names().map(str::to_owned).collect();
            let Some((sheet, at)) = range_cells(f, &names).get(idx).copied() else { return false };
            let mut wb = seq_wb.borrow_mut();
            wb.worksheet_by_index(sheet).is_ok_and(|ws| ws.is_array_result_cell(at))
        };
        chart_cache_allowed(&lookup, &stripped, &read(seq), &read(journal)).map_err(|e| format!("{k}: {e}"))?;
    }
    Ok(keys.len())
}

fn finish_allowing_chart_caches(p: &Pair, base: &[u8]) {
    let n = chart_allowance(p, base).unwrap();
    assert!(n > 0, "no difference at all: the case does not test the allowance");
}

pub(super) fn chart_parts(bytes: &[u8]) -> std::collections::BTreeMap<String, String> {
    let wb = Workbook::from_bytes(bytes.to_vec()).unwrap();
    let names: Vec<String> = wb.ts_pkg().part_names().filter(|n| n.starts_with("xl/charts/chart")).map(str::to_owned).collect();
    names.into_iter().map(|n| (String::from_utf8(wb.ts_pkg().read_part(&n).unwrap().to_vec()).unwrap(), n)).map(|(x, n)| (n, x)).collect()
}

/// The judgment at the time of AddChart (PR 278 M4, owner question "written,
/// put back, and THEN the chart is added"): the Journal's chart parts equal,
/// byte for byte, the chart a plain sequential `Workbook` builds when it opens
/// `save(prefix)`, where `prefix` is a fresh Journal that ran exactly the ops
/// before the chart. The prefix's own save is held to the sequential run by
/// oracle 1 (`Pair::finish`: P and the cache predicates), so a wrong prefix
/// save cannot hide a wrong chart. Then the real sequential run is compared
/// by [`chart_allowance`]. `ops[chart_at]` is the AddChart; `mutant` is set on
/// the Journal under test only.
fn chart_equals_plain_chart_over_saved_prefix(base: &[u8], ops: &[OpInput], chart_at: usize, mutant: Option<SheetMutant>) -> Result<(), String> {
    let mut prefix = Pair::new(base);
    for op in &ops[..chart_at] {
        prefix.step(op.clone()).unwrap();
    }
    let saved = prefix.finish().journal.expect("the Journal save is enabled");
    let mut plain = Workbook::from_bytes(saved).unwrap();
    crate::lib_journal::op::apply_seq(&mut plain, &ops[chart_at]).unwrap();
    let expected = chart_parts(&plain.to_bytes().unwrap());
    let mut p = Pair::new(base);
    *p.j.ts_sheet_mutant_mut() = mutant;
    for op in ops {
        p.step(op.clone()).unwrap();
    }
    let got = chart_parts(&p.j.shadow().to_bytes().unwrap());
    assert!(!expected.is_empty());
    if got != expected {
        return Err(format!("the Journal's chart differs from the plain chart over save(prefix):\n{got:#?}\n{expected:#?}"));
    }
    chart_allowance(&p, base).map(|_| ())
}

#[test]
fn the_chart_allowance_is_exact() {
    let base = |_: usize, i: usize| (i == 0).then(|| "2".to_owned());
    let no = |_: &str, _: usize| false;
    let chart = |pts: &str, extra: &str| {
        format!("<c:x/><c:numRef><c:f>S!$C$1:$C$3</c:f><c:numCache><c:ptCount val=\"3\"/>{pts}</c:numCache></c:numRef><c:y>{extra}</c:y>")
    };
    let pt = |i: usize, v: &str| format!("<c:pt idx=\"{i}\"><c:v>{v}</c:v></c:pt>");
    // the Journal holds the Base cache where sequential holds none: allowed
    assert_eq!(chart_cache_allowed(&base, &no, &chart("", ""), &chart(&pt(0, "2"), "")), Ok(()));
    // not the Base cache
    assert!(chart_cache_allowed(&base, &no, &chart("", ""), &chart(&pt(0, "3"), "")).is_err());
    // a point the Base has none for
    assert!(chart_cache_allowed(&base, &no, &chart("", ""), &chart(&pt(1, "2"), "")).is_err());
    // the sequential side's value is the Journal's own, or it is a difference
    assert!(chart_cache_allowed(&base, &no, &chart(&pt(0, "2"), ""), &chart(&pt(0, "5"), "")).is_err());
    assert!(chart_cache_allowed(&base, &no, &chart(&pt(0, "2"), ""), &chart("", "")).is_err());
    // anything else of the chart
    assert!(chart_cache_allowed(&base, &no, &chart("", "a"), &chart(&pt(0, "2"), "b")).is_err());
    // m4: only the missing point may differ. A second point of the same idx
    let dup = format!("{}{}", pt(0, "2"), pt(0, "99"));
    assert!(chart_cache_allowed(&base, &no, &chart("", ""), &chart(&dup, "")).is_err());
    assert!(chart_cache_allowed(&base, &no, &chart(&pt(0, "2"), ""), &chart(&dup, "")).is_err());
    // reordered points (the second is the Base cache too)
    let base2 = |_: usize, i: usize| (i < 2).then(|| "2".to_owned());
    let (p0, p1) = (pt(0, "2"), pt(1, "2"));
    assert_eq!(chart_cache_allowed(&base2, &no, &chart("", ""), &chart(&format!("{p0}{p1}"), "")), Ok(()));
    assert!(chart_cache_allowed(&base2, &no, &chart("", ""), &chart(&format!("{p1}{p0}"), "")).is_err());
    assert!(chart_cache_allowed(&base2, &no, &chart(&format!("{p1}{p0}"), ""), &chart(&format!("{p1}{p0}"), "")).is_err());
    // an extra attribute on the point
    let attr = "<c:pt idx=\"0\" formatCode=\"0.0\"><c:v>2</c:v></c:pt>";
    assert!(chart_cache_allowed(&base, &no, &chart("", ""), &chart(attr, "")).is_err());
    // content after the points inside the cache, or a second cache run
    let trail = format!("{}<c:extLst/>", pt(0, "2"));
    assert!(chart_cache_allowed(&base, &no, &chart("", ""), &chart(&trail, "")).is_err());
    let later = format!("{}<c:extLst/>{}", pt(0, "2"), pt(1, "2"));
    assert!(chart_cache_allowed(&base2, &no, &chart("", ""), &chart(&later, "")).is_err());
    // m6: a point whose idx is past the referenced range (3 points)
    let wb = std::cell::RefCell::new(Workbook::from_bytes(oracle_workbook("A1:C5")).unwrap());
    let names = vec!["Sheet1".to_owned()];
    let look = |f: &str, idx: usize| base_cache(&wb, &names, range_origin(f, &names, &Model::identity()).get(idx).copied().flatten());
    assert_eq!(look("Sheet1!$C$3:$C$3", 0), Some("7".to_owned()));
    assert_eq!(look("Sheet1!$C$1:$C$3", 2), Some("7".to_owned()));
    assert_eq!(look("Sheet1!$C$1:$C$2", 2), None, "C3 is past the two-point range");
    assert_eq!(look("Sheet1!$A$1:$C$1", 3), None, "past a one-row range");
    // n3: a non-canonical idx literal is no point
    let zeros = "<c:pt idx=\"00\"><c:v>2</c:v></c:pt>";
    assert!(chart_cache_allowed(&base, &no, &chart("", ""), &chart(zeros, "")).is_err());
    // #898: a sequential point may be missing from the Journal only where `stripped` says so
    let only = |i: usize| move |_: &str, j: usize| j == i;
    let seq0 = chart(&pt(0, "2"), "");
    assert_eq!(chart_cache_allowed(&base, &only(0), &seq0, &chart("", "")), Ok(()));
    assert!(chart_cache_allowed(&base, &only(1), &seq0, &chart("", "")).is_err(), "a point of a cell that is not stripped");
    assert!(chart_cache_allowed(&base, &only(0), &seq0, &chart(&pt(0, "5"), "")).is_err(), "a changed value is no omission");
    // a changed ptCount does not follow from a missing point
    let count = chart(&pt(0, "2"), "").replace("ptCount val=\"3\"", "ptCount val=\"1\"");
    assert!(chart_cache_allowed(&base, &no, &chart("", ""), &count).is_err());
}

/// `C5 = CELL("format",B9)` (8) and `D5 = C5+1` (9) over the sensitive
/// workbook; `B9` is absent from the Base.
fn absent_style_workbook() -> Vec<u8> {
    let mut wb = Workbook::from_bytes(super::normalized::sensitive_workbook()).unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(4, 2).unwrap().set_formula_with_result(r#"CELL("format",B9)"#, crate::worksheet::CellValue::Number(8.0)).unwrap();
        ws.cell_mut(4, 3).unwrap().set_formula_with_result("C5+1", crate::worksheet::CellValue::Number(9.0)).unwrap();
    }
    wb.to_bytes().unwrap()
}

#[test]
fn the_stale_cache_mutant_fails_the_prefix_comparison() {
    let stale = Some(SheetMutant::ChartReadsStaleCache);
    let base = oracle_workbook("A1:C5");
    let chart = || chart_over("Sheet1!$C$1:$C$3");
    // without the mutant, written then put back before the chart (net zero), and
    // not put back, both equal the plain chart over save(prefix)
    chart_equals_plain_chart_over_saved_prefix(&base, &[num("A1", 5.0), num("A1", 1.0), chart()], 2, None).unwrap();
    chart_equals_plain_chart_over_saved_prefix(&base, &[num("A1", 5.0), chart()], 1, None).unwrap();
    // the round 4 probe: A1 = 5 not reverted
    let e = chart_equals_plain_chart_over_saved_prefix(&base, &[num("A1", 5.0), chart()], 1, stale).unwrap_err();
    assert!(e.contains("differs from the plain chart"), "{e}");
    // (b) PR 278 M4: the input is put back only after the chart
    let e = chart_equals_plain_chart_over_saved_prefix(&base, &[num("A1", 5.0), chart(), num("A1", 1.0)], 1, stale).unwrap_err();
    assert!(e.contains("differs from the plain chart"), "{e}");
    // the style version of (b)
    let sens = super::normalized::sensitive_workbook();
    let ops = [c1("A1", CellCall::Font(bold())), chart_over("Sheet1!$C$1:$E$1"), c1("A1", CellCall::StyleIndex(0))];
    chart_equals_plain_chart_over_saved_prefix(&sens, &ops, 1, None).unwrap();
    let e = chart_equals_plain_chart_over_saved_prefix(&sens, &ops, 1, stale).unwrap_err();
    assert!(e.contains("differs from the plain chart"), "{e}");
    // (a) an unreverted style on a cell absent from the Base, read by CELL("format",B9)
    let abs = absent_style_workbook();
    let ops = [c1("B9", CellCall::Font(bold())), chart_over("Sheet1!$C$5:$D$5")];
    chart_equals_plain_chart_over_saved_prefix(&abs, &ops, 1, None).unwrap();
    let e = chart_equals_plain_chart_over_saved_prefix(&abs, &ops, 1, stale).unwrap_err();
    assert!(e.contains("differs from the plain chart"), "{e}");
}

/// Owner decisions 8 and 9 (2026-12-03, #319): an equivalent XF left in place
/// (not reverted) is no R3 seed, so the Journal's chart keeps the Base point
/// that sequential code does not have; the strict comparison against the plain
/// chart over `save(prefix)` still holds. A non-equivalent XF is a seed on both
/// sides and gets no allowance: the stale-cache mutant must be caught there.
#[test]
fn an_equivalent_xf_left_in_place_is_allowed_a_non_equivalent_one_is_not() {
    let stale = Some(SheetMutant::ChartReadsStaleCache);
    let sheet = r#"<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1" t="str"><f>CELL("format",A1)</f><v>G</v></c><c r="C1"><f>LEN(B1)</f><v>1</v></c></row></sheetData>"#;
    let base = package(&[("Sheet1", sheet.into()), ("Other", "<sheetData/>".into())], &[], None, &custom_styles(true));
    let ops = |index: u32| [c1("A1", CellCall::StyleIndex(index)), chart_over("Sheet1!$C$1:$C$1")];
    // equivalent (4 resolves like 1), not reverted: strict equality, and the
    // sequential side differs by exactly the Base point
    chart_equals_plain_chart_over_saved_prefix(&base, &ops(4), 1, None).unwrap();
    let mut p = Pair::new(&base);
    for op in ops(4) {
        p.step(op).unwrap();
    }
    finish_allowing_chart_caches(&p, &base);
    // non-equivalent (3: numFmt 14, so CELL("format") reads "D4" instead of "G",
    // PR #322 round 5 m2): a seed, the chart has no point; no allowance, so the
    // stale-cache mutant is a difference
    chart_equals_plain_chart_over_saved_prefix(&base, &ops(3), 1, None).unwrap();
    let e = chart_equals_plain_chart_over_saved_prefix(&base, &ops(3), 1, stale).unwrap_err();
    assert!(e.contains("differs from the plain chart"), "{e}");
    let mut p = Pair::new(&base);
    for op in ops(3) {
        p.step(op).unwrap();
    }
    assert_eq!(chart_allowance(&p, &base), Ok(0));
}

#[test]
fn a_write_straddling_the_chart_has_the_stated_caches_on_both_sides() {
    // m5: A1 = 9 before add_chart_sheet, its revert after. C1 = A1*2 and
    // C2 = SUM(A1:A3) are stripped by the first write on both sides; the chart
    // caches only C3 = 7 (idx 2). The later revert does not touch the chart.
    let base = oracle_workbook("A1:C5");
    let mut p = Pair::new(&base);
    p.step(num("A1", 9.0)).unwrap();
    p.step(chart_over("Sheet1!$C$1:$C$3")).unwrap();
    p.step(num("A1", 1.0)).unwrap();
    let chart = |bytes: Vec<u8>| {
        let wb = Workbook::from_bytes(bytes).unwrap();
        let name = wb.ts_pkg().part_names().find(|n| n.starts_with("xl/charts/chart")).unwrap().to_owned();
        String::from_utf8(wb.ts_pkg().read_part(&name).unwrap().to_vec()).unwrap()
    };
    let (_, s) = chart_cache_parts(&chart(p.seq.to_bytes().unwrap()));
    let (_, j) = chart_cache_parts(&chart(p.j.shadow().to_bytes().unwrap()));
    let want = vec![("Sheet1!$C$1:$C$3".to_owned(), vec![(2, "7".to_owned())])];
    assert_eq!(s, want, "sequential");
    assert_eq!(j, want, "Journal");
    p.finish();
}

#[test]
fn a_chart_after_an_input_written_and_reverted_may_keep_the_base_caches() {
    // PR 278 M1 (value): A1 5, then back to the Base's 1. Sequential stripped
    // C1 and C2 at the first write; the Journal's net rule keeps them.
    let base = oracle_workbook("A1:C5");
    let mut p = Pair::new(&base);
    p.step(num("A1", 5.0)).unwrap();
    p.step(num("A1", 1.0)).unwrap();
    p.step(chart_over("Sheet1!$C$1:$C$3")).unwrap();
    finish_allowing_chart_caches(&p, &base);
}

#[test]
fn a_chart_after_a_style_written_and_reverted_may_keep_the_base_caches() {
    // PR 278 M1 (style): a style seed on a style-sensitive workbook, reverted.
    use super::normalized::sensitive_workbook;
    let base = sensitive_workbook();
    let mut p = Pair::new(&base);
    p.step(c1("A1", CellCall::Font(bold()))).unwrap();
    p.step(c1("A1", CellCall::StyleIndex(0))).unwrap();
    p.step(chart_over("Sheet1!$C$1:$E$1")).unwrap();
    finish_allowing_chart_caches(&p, &base);
}



/// A dedicated Oracle 1 profile keeps the shared sheet generator unchanged.
fn generated_chart_prefix(
    value: i16,
    third_row: bool,
    revert: bool,
    insert_rows: u32,
    mutant: Option<SheetMutant>,
) -> Result<(), String> {
    use super::model::{Axis, StructOp};

    let base = oracle_workbook("A1:C5");
    let mut p = Pair::new(&base);
    if insert_rows != 0 {
        p.step_structural(StructOp {
            sheet: 0,
            axis: Axis::Row,
            insert: true,
            at: 0,
            count: insert_rows,
        })
        .unwrap();
    }
    let row = if third_row { 3 } else { 1 };
    let input = format!("A{}", row + insert_rows);
    let range = format!("Sheet1!$C${}:$C${}", 1 + insert_rows, 3 + insert_rows);
    p.step(num(&input, f64::from(value))).unwrap();
    if revert {
        p.step(num(&input, f64::from(row))).unwrap();
    }

    let prefix = p.finish().journal.unwrap();
    let call = chart_over(&range);
    let mut plain = Workbook::from_bytes(prefix).unwrap();
    crate::lib_journal::op::apply_seq(&mut plain, &call).unwrap();
    let expected = chart_parts(&plain.to_bytes().unwrap());
    assert_eq!(expected.len(), 1);
    assert!(
        expected
            .values()
            .any(|chart| chart_cache_parts(chart).1.iter().any(|(_, points)| !points.is_empty()))
    );

    *p.j.ts_sheet_mutant_mut() = mutant;
    p.step(call).unwrap();
    if chart_parts(&p.j.shadow().to_bytes().unwrap()) != expected {
        return Err("live chart differs from the plain chart over save(prefix)".into());
    }
    let allow_base_points = revert && insert_rows == 0;
    let origins = p.chart_origins.clone();
    let out = if allow_base_points {
        p.finish_with_projection(|seq, journal| {
            let differences = chart_output_allowance(seq, journal, &base, &origins)?;
            if differences == 1 {
                Ok(())
            } else {
                Err(format!("expected one chart part with Base cache points, got {differences}"))
            }
        })
    } else {
        p.finish()
    };
    let saved = out.journal.unwrap();
    assert_eq!(chart_parts(&saved), expected);
    assert_eq!(super::journal_save(&mut p.j), saved);
    Ok(())
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(32))]

    #[test]
    fn generated_add_chart_matches_the_saved_prefix(
        value in 4i16..1024, third_row: bool, inserted in 1u32..4,
    ) {
        // Also compare a fresh Journal after its chart source moves. A row
        // insertion strips the affected formula caches even if we revert the write.
        generated_chart_prefix(value, third_row, false, inserted, None).unwrap();
        generated_chart_prefix(value, third_row, true, inserted, None).unwrap();
        generated_chart_prefix(value, third_row, false, 0, None).unwrap();
        generated_chart_prefix(value, third_row, true, 0, None).unwrap();
    }
}

#[test]
fn generated_add_chart_rejects_the_stale_cache_mutant() {
    for insert_rows in [0, 1] {
        let error =
            generated_chart_prefix(9, false, false, insert_rows, Some(SheetMutant::ChartReadsStaleCache))
                .unwrap_err();
        assert_eq!(
            error,
            "live chart differs from the plain chart over save(prefix)"
        );
    }
}
