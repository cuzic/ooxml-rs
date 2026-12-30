//! J2b: structural ops in the Commit (ADR-0024 §7.1 R3's structural clauses,
//! R4's sst cross-check, C5/C7 across epochs, decision 7) through oracle 1's
//! harness: fixed cases on row and column ops from review rounds 7-10, the
//! structural-only save (`nothing_written`), the splice's per-step records,
//! normalized reads, and the J2b mutants of the ledger.

use super::commit::{parts, text};
use super::fixtures::{custom_styles, group_workbook, oracle_workbook, package, plain, position_workbook_flat};
use super::ledger::{kills, kills_hook};
use super::model::{Axis, StructOp};
use super::predicates::Doc;
use crate::lib_journal::structural::StructuralMutant;
use super::*;
use crate::lib_journal::commit::SaveMutant as M;
use crate::lib_journal::op::CellCall;
use crate::mutant_hooks::Hook;

/// One step of a case: a keyed op, or a structural op (by name, as the
/// generator draws it).
#[derive(Clone)]
pub(super) enum S {
    K(Box<OpInput>),
    R(StructOp),
}

fn k(op: OpInput) -> S {
    S::K(Box::new(op))
}

pub(super) fn rows(sheet: usize, insert: bool, at: u32, count: u32) -> S {
    S::R(StructOp { sheet, axis: Axis::Row, insert, at, count })
}

pub(super) fn cols(sheet: usize, insert: bool, at: u32, count: u32) -> S {
    S::R(StructOp { sheet, axis: Axis::Col, insert, at, count })
}

/// The steps over `base` through oracle 1's pair: every op must be accepted
/// (a refusal is its own test); then `finish_live`.
pub(super) fn run(base: &[u8], steps: &[S], m: Option<M>, sm: Option<StructuralMutant>) -> (Pair, Outputs) {
    let mut p = Pair::new(base);
    p.mutant = m;
    *p.j.ts_mutant_mut() = m;
    p.struct_mutant = sm;
    *p.j.ts_structural_mutant_mut() = sm;
    for s in steps {
        match s {
            S::K(op) => p.step((**op).clone()).unwrap_or_else(|e| panic!("{op:?}: {e:?}")),
            S::R(op) => p.step_structural(*op).unwrap_or_else(|e| panic!("{op:?}: {e:?}")),
        }
    }
    let out = p.finish_live();
    (p, out)
}

/// `scenario` for the ledger: the case under a save mutant.
fn case(base: Vec<u8>, steps: Vec<S>) -> impl Fn(Option<M>) {
    move |m| {
        run(&base, &steps, m, None);
    }
}

fn sheet1(bytes: &[u8]) -> String {
    text(&parts(bytes), "xl/worksheets/sheet1.xml")
}

fn has_part(bytes: &[u8], name: &str) -> bool {
    parts(bytes).contains_key(name)
}

fn full_calc(bytes: &[u8]) -> bool {
    text(&parts(bytes), "xl/workbook.xml").contains("fullCalcOnLoad")
}

fn italic_at(sheet: usize, a1: &str) -> S {
    k(cell(sheet, a1, CellCall::Font(italic())))
}

/// Sheets `A` and `B`: `A!A1` = 5, `A!A2` = `MATCH(7,B!A:A,0)` (4), `A!A3` =
/// `B!A5*2` (14), `A!A4` = `B!A1` with no cache; `B!A4` = `B!A5` = 7, `B!A1` = 3.
fn ab() -> Vec<u8> {
    let a = r#"<dimension ref="A1:A4"/><sheetData><row r="1"><c r="A1"><v>5</v></c></row><row r="2"><c r="A2"><f>MATCH(7,B!A:A,0)</f><v>4</v></c></row><row r="3"><c r="A3"><f>B!A5*2</f><v>14</v></c></row><row r="4"><c r="A4"><f>B!A1</f></c></row></sheetData>"#;
    let b = r#"<dimension ref="A1:A5"/><sheetData><row r="1"><c r="A1"><v>3</v></c></row><row r="4"><c r="A4"><v>7</v></c></row><row r="5"><c r="A5"><v>7</v></c></row></sheetData>"#;
    package(
        &[("A", a.to_owned()), ("B", b.to_owned())],
        &[plain("x")],
        Some(r#"<c r="A2"/><c r="A3"/><c r="A4"/>"#),
        &custom_styles(false),
    )
}

fn oracle() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

// ---- fixed cases (rounds 7-10, J2 rows), the sequential side and the
// Journal through every predicate ----

/// Round 10, m3: `=B!A1` with no `<v>`, then `insert_rows(B, 0, 1)`: nothing
/// is stripped, yet both sides set `fullCalcOnLoad`.
#[test]
fn an_uncached_formula_on_another_sheet_still_sets_the_flag() {
    let a = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><f>B!A1</f></c></row></sheetData>"#;
    let b = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>3</v></c></row></sheetData>"#;
    let base = package(&[("A", a.to_owned()), ("B", b.to_owned())], &[plain("x")], None, &custom_styles(false));
    let (_, out) = run(&base, &[rows(1, true, 0, 1)], None, None);
    assert!(full_calc(&out.seq));
    assert!(full_calc(out.journal.as_ref().unwrap()), "the structural clause sets the flag");
}

/// A save whose log holds only structural ops still runs R3 (`nothing_written`).
#[test]
fn a_structural_only_log_runs_finish_calc() {
    let (_, out) = run(&oracle(), &[rows(0, true, 0, 1)], None, None);
    let j = out.journal.unwrap();
    assert!(full_calc(&j) && !has_part(&j, "xl/calcChain.xml"));
    assert!(!has_part(&out.seq, "xl/calcChain.xml"));
}

#[test]
fn mutant_nothing_written_ignoring_structural_is_killed() {
    kills(M::NothingWrittenIgnoresStructural, case(oracle(), vec![rows(0, true, 0, 1)]));
}

/// Round 7, M3: a formula moves under a calcChain, then a style patch on the
/// moved cell: no `calcChain.xml` on either side.
fn moved_formula() -> (Vec<u8>, Vec<S>) {
    (oracle(), vec![rows(0, true, 0, 1), italic_at(0, "C2")])
}

#[test]
fn a_moved_formula_drops_the_calc_chain() {
    let (base, steps) = moved_formula();
    let (_, out) = run(&base, &steps, None, None);
    assert!(!has_part(out.journal.as_ref().unwrap(), "xl/calcChain.xml"));
}

#[test]
fn mutant_calc_chain_kept_after_a_moved_formula_is_killed() {
    let (base, steps) = moved_formula();
    kills(M::ChainKept, case(base, steps));
}

/// Round 8, M6: the structural strip records. `ROW()` and the like move with
/// no cell they read changing; a style patch follows.
fn position_steps() -> Vec<S> {
    vec![
        rows(0, true, 2, 1),
        italic_at(0, "B2"),
        italic_at(0, "C5"),
        rows(0, false, 1, 2),
        italic_at(0, "B5"),
        cols(0, true, 0, 1),
    ]
}

#[test]
fn structural_strips_hold_through_row_and_column_ops() {
    run(&position_workbook_flat(), &position_steps(), None, None);
}

#[test]
fn mutant_structural_strip_records_dropped_is_killed() {
    kills(M::StructuralStripsDropped, case(position_workbook_flat(), position_steps()));
}

/// The same, with the record dropped at the append (the log has no strips).
#[test]
fn mutant_unlogged_calc_is_killed() {
    let ok = std::panic::catch_unwind(|| run(&position_workbook_flat(), &position_steps(), None, None)).is_ok();
    assert!(ok);
    let killed = std::panic::catch_unwind(|| {
        run(&position_workbook_flat(), &position_steps(), None, Some(StructuralMutant::CalcDropped))
    })
    .is_err();
    assert!(killed, "a record that is not logged survives");
}

/// Spike (`adr_dead_mark_drops_fx`): `A5` was `=1+1` and is in calcChain,
/// `set_number(A5, 5)`, `delete_rows(4, 1)`: no calcChain on either side.
fn dead_fx() -> (Vec<u8>, Vec<S>) {
    (oracle(), vec![k(num("A5", 5.0)), rows(0, false, 4, 1)])
}

#[test]
fn a_dead_cell_that_lost_its_formula_drops_the_calc_chain() {
    let (base, steps) = dead_fx();
    let (_, out) = run(&base, &steps, None, None);
    let j = out.journal.unwrap();
    assert!(!has_part(&j, "xl/calcChain.xml") && full_calc(&j));
}

#[test]
fn mutant_dead_mark_drops_fx_is_killed() {
    let (base, steps) = dead_fx();
    kills(M::DeadMarkDropsFx, case(base, steps));
}

/// Round 8, M3: `F20` is written, a structural op elsewhere closes its
/// snapshot, and it is written back; it stays in `dimension`.
#[test]
fn a_cell_written_across_an_epoch_stays_in_the_dimension() {
    let steps = vec![k(num("F20", 6.0)), rows(0, true, 99, 1), k(num("F20", 7.0)), k(num("F20", 6.0))];
    let (_, out) = run(&oracle(), &steps, None, None);
    let doc = Doc::of(out.journal.as_ref().unwrap());
    assert_eq!(doc.dimension(0).as_deref(), Some("A1:F20"));
}

/// `D10` written, then `delete_rows(9, 1)` under `A1:C5`: its id is dead, so
/// it is not in the changed set (the sequential side grew `A1:D9`).
#[test]
fn a_dead_cell_is_not_in_the_dimension() {
    let (_, out) = run(&oracle(), &[k(num("D10", 1.0)), rows(0, false, 9, 1)], None, None);
    let doc = Doc::of(out.journal.as_ref().unwrap());
    assert_eq!(doc.dimension(0).as_deref(), Some("A1:C5"));
}

/// Round 7, m2 (as the ADR's note settles it, C4a counts directly): `delete_rows`
/// over a `t="s"` cell written earlier as a number and over Base `t="s"` cells.
#[test]
fn deleted_shared_string_cells_are_counted_directly() {
    let steps = vec![k(num("B1", 5.0)), rows(0, false, 0, 1), rows(0, false, 2, 1)];
    let (_, out) = run(&oracle(), &steps, None, None);
    let sst = text(&parts(out.journal.as_ref().unwrap()), "xl/sharedStrings.xml");
    assert!(sst.contains(r#"count="0""#), "{sst}");
}

/// A log of structural ops alone: R4's cross-check of `sst_cells_removed`
/// against the direct count runs in the save (it asserts).
#[test]
fn a_structural_only_log_cross_checks_the_sst_count() {
    let (_, out) = run(&oracle(), &[rows(0, false, 0, 1)], None, None);
    let sst = text(&parts(out.journal.as_ref().unwrap()), "xl/sharedStrings.xml");
    assert!(sst.contains(r#"count="1""#), "{sst}");
}

/// Round 9, M1: a cache the Base held, an input rewritten and put back
/// across a structural op on another sheet. The probe clause sees it.
#[test]
fn match_over_a_shifted_column_has_no_cache_after_the_formula_is_written_back() {
    let steps = vec![
        k(cell(0, "A2", CellCall::Number(9.0))),
        rows(1, true, 3, 1),
        k(cell(0, "A2", CellCall::Formula("MATCH(7,B!A:A,0)".into()))),
    ];
    run(&ab(), &steps, None, None);
}

#[test]
fn a_reference_that_shifts_has_no_cache_after_the_same_text_is_written_back() {
    let steps = vec![
        k(cell(0, "A3", CellCall::Number(9.0))),
        rows(1, true, 3, 1),
        k(cell(0, "A3", CellCall::Formula("B!A5*2".into()))),
    ];
    run(&ab(), &steps, None, None);
}

/// A cell on `A` set from 5 to 9, `insert_rows(B, 3, 1)`, then 10 and 9: `A!A1`
/// keeps its carried mark and its row in `dimension`.
#[test]
fn a_carried_cell_keeps_its_mark_and_its_dimension_row() {
    let steps = vec![
        k(cell(0, "A1", CellCall::Number(9.0))),
        rows(1, true, 3, 1),
        k(cell(0, "A1", CellCall::Number(10.0))),
        k(cell(0, "A1", CellCall::Number(9.0))),
    ];
    run(&ab(), &steps, None, None);
}

/// A shared group split by a delete, and a column op on the group fixture.
#[test]
fn structural_ops_over_the_group_fixture() {
    let steps = vec![
        k(num("A2", 99.0)),
        cols(0, true, 1, 1),
        k(num("A2", 1.0)),
        rows(0, false, 3, 1),
        italic_at(0, "D2"),
    ];
    run(&group_workbook("A1:H6"), &steps, None, None);
}

// ---- C7 across epochs (round 7, m3) ----

/// `B5` (missing, under a bold column) is given xf 0, a structural op closes
/// its snapshot, then it is written and cleared back to the snapshot's state:
/// the restore leaves the closed epoch's node, and the carried mark makes C7
/// write it canonically (`<c r="B5"/>`, as without the structural op).
fn restored_to_a_later_snapshot(m: Option<M>) {
    let steps = vec![
        k(c1("B5", CellCall::StyleIndex(0))),
        rows(0, true, 99, 1),
        k(num("B5", 9.0)),
        k(c1("B5", CellCall::ClearValue)),
    ];
    let (_, out) = run(&oracle(), &steps, m, None);
    let s = sheet1(out.journal.as_ref().unwrap());
    assert!(s.contains(r#"<c r="B5"/>"#), "B5 is not canonical: {s}");
}

#[test]
fn mutant_c7_skipping_a_cell_restored_to_a_later_epoch_is_killed() {
    kills(M::C7SkipsCarried, restored_to_a_later_snapshot);
}

// ---- decision 7: a shifted Base row keeps its attribute order ----

fn spans_before_r() -> Vec<u8> {
    let s1 = r#"<dimension ref="A1:A3"/><sheetData><row spans="1:1" r="1"><c r="A1"><v>1</v></c></row><row spans="1:1" r="2"><c r="A2"><v>2</v></c></row><row spans="1:1" r="3" ht="20" customHeight="1"><c r="A3"><v>3</v></c></row></sheetData>"#;
    package(&[("Sheet1", s1.to_owned())], &[plain("x")], None, &custom_styles(false))
}

fn shifted_row_order() {
    let (_, out) = run(&spans_before_r(), &[rows(0, true, 1, 1)], None, None);
    let s = sheet1(out.journal.as_ref().unwrap());
    // the shifted Base rows keep their tag but `r`
    assert!(s.contains(r#"<row spans="1:1" r="3">"#), "{s}");
    assert!(s.contains(r#"<row spans="1:1" r="4" ht="20" customHeight="1">"#), "{s}");
}

#[test]
fn a_shifted_base_row_keeps_the_base_attribute_order() {
    shifted_row_order();
}

#[test]
fn mutant_a_shifted_row_counted_as_changed_is_killed() {
    kills_hook(Hook::ShiftedRowIsChanged, shifted_row_order);
}

// ---- normalized reads see the structural records ----

#[test]
fn a_normalized_read_sees_the_structural_strip() {
    normalized_read(None);
}

#[test]
fn mutant_a_normalized_read_without_the_structural_records_is_killed() {
    use crate::lib_journal::normalized::NormMutant;
    assert!(std::panic::catch_unwind(|| normalized_read(None)).is_ok());
    assert!(std::panic::catch_unwind(|| normalized_read(Some(NormMutant::NoStructural))).is_err());
}

fn normalized_read(m: Option<crate::lib_journal::normalized::NormMutant>) {
    use crate::worksheet::CellValue;
    let mut j = Journal::open(position_workbook_flat()).unwrap();
    *j.ts_norm_mutant_mut() = m;
    // B5 = OFFSET(A1,2,0) holds a cache; after the insert it moves to B6, stale
    assert_ne!(*j.read_normalized(0, at("B5")).unwrap().ts_value(), CellValue::Empty);
    j.append(
        Api::Native,
        OpInput::ts_new(0, OpKind::Structural {
                axis: crate::lib_journal::ids::Axis::Row,
                kind: crate::lib_journal::ids::StepKind::Insert,
                at: 1,
                count: 1,
            }),
    )
    .unwrap();
    let read = |j: &mut Journal| j.read_normalized(0, at("B6")).unwrap();
    assert_eq!(*read(&mut j).ts_value(), CellValue::Empty, "the strip is pending");
    // and the save agrees
    let out = j.save().unwrap();
    let mut wb = crate::Workbook::from_bytes(out).unwrap();
    let ws = wb.worksheet_by_index(0).unwrap();
    assert!(matches!(ws.cell(5, 1).unwrap().map(|c| c.value()), None | Some(Ok(CellValue::Empty))));
}

// ---- splice: one record per structural sub-step ----

#[test]
fn a_splice_logs_a_record_per_structural_step_and_saves_like_the_sequential_calls() {
    use crate::lib_journal::ids::Axis as JAxis;
    use crate::lib_journal::op::{SpliceStep, WriteValue};
    let base = position_workbook_flat();
    let splice = OpInput::ts_new(0, OpKind::Splice {
            axis: JAxis::Row,
            at: 1,
            delete: 1,
            values: vec![vec![(0, WriteValue::Number(5.0))], vec![(0, WriteValue::Number(6.0))]],
        });
    let mut j = Journal::open(base.clone()).unwrap();
    j.append(Api::Native, splice.clone()).unwrap();
    let Op::Splice { steps, .. } = &j.log()[0].ts_op() else { panic!("a splice") };
    let recs: Vec<_> = steps
        .iter()
        .filter_map(|s| match s {
            SpliceStep::Structural { calc, .. } => Some(calc.clone()),
            SpliceStep::Write { .. } => None,
        })
        .collect();
    assert_eq!(recs.len(), 2, "one record per structural step");
    assert!(recs.iter().all(|c| c.ts_removes_calc_chain() || !c.ts_strips().is_empty() || c.ts_needs_full_calc()));
    let journal = j.save().unwrap();
    let mut seq = crate::Workbook::from_bytes(base).unwrap();
    crate::lib_journal::op::apply_seq(&mut seq, &splice).unwrap();
    let seq = seq.to_bytes().unwrap();
    let (a, b) = (Doc::of(&seq), Doc::of(&journal));
    assert_eq!(a.caches(), b.caches(), "the same cached cells");
    assert_eq!(has_part(&seq, "xl/calcChain.xml"), has_part(&journal, "xl/calcChain.xml"));
    assert_eq!(full_calc(&seq), full_calc(&journal));
}
