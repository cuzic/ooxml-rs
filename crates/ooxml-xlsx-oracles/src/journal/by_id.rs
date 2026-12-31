//! J2h: oracle 1 by id. The test-side model, the records keyed by id, the
//! structural direction (round 8, M6) and the probe clause (round 9, M1),
//! with hand-built outputs (each is a mutation of the writer) and the
//! sequential side held to the predicates through real structural ops.
//!
//! The Journal has no structural op yet (J2a, J2b), so these tests run the
//! sequential side and the harness only; `STRUCTURAL_OPS` stays off.

use super::fixed::rezip_replace;
use super::fixtures::{group_workbook, oracle_workbook, position_workbook, position_workbook_flat};
use super::model::{Axis, FRESH, Model, StructOp, probe_strips};
use super::predicates::{Doc, SideRecord, Who, check_side_in, p_cache};
use super::*;

const SHEET1: &str = "xl/worksheets/sheet1.xml";

fn op(sheet: usize, axis: Axis, insert: bool, at: u32, count: u32) -> StructOp {
    StructOp {
        sheet,
        axis,
        insert,
        at,
        count,
    }
}

/// A cell id from a Base position: `id("C4")` is column C, row 4 of the Base.
fn id(a1: &str) -> Cell {
    (0, at(a1))
}

/// The position-dependent workbook after `insert_rows(2, 1)` on `Sheet1`
/// (before the third row): its Pair and the sequential output.
fn after_insert() -> (Pair, Vec<u8>) {
    let mut p = Pair::new(&position_workbook());
    p.step_structural(op(0, Axis::Row, true, 2, 1))
        .expect("accepted");
    let out = p.seq.to_bytes().unwrap();
    (p, out)
}

// ---- the model ----

#[test]
fn the_model_maps_positions_to_ids_through_insert_and_delete() {
    let mut m = Model::identity();
    assert_eq!(m.id_of(id("B5")), id("B5"));
    m.apply(&op(0, Axis::Row, true, 2, 2));
    // rows 0 and 1 stay, 2 and 3 are new, the old row 2 is now at 4
    assert_eq!(m.id_of((0, at("A1"))), id("A1"));
    assert_eq!(m.id_of((0, at("A5"))), id("A3"));
    assert!(m.id_of((0, at("A3"))).1.row >= FRESH);
    assert_ne!(m.id_of((0, at("A3"))), m.id_of((0, at("A4"))));
    // another sheet and the columns are untouched
    assert_eq!(m.id_of((1, at("A5"))), (1, at("A5")));
    assert_eq!(m.id_of((0, at("C1"))), id("C1"));
    // delete the old row 2 (now at 4): its id is dead, the next row moves up
    m.apply(&op(0, Axis::Row, false, 4, 1));
    assert_eq!(m.pos_of(id("A3")), None);
    assert_eq!(m.pos_of(id("A4")), Some((0, at("A5"))));
    assert_eq!(m.id_of((0, at("A5"))), id("A4"));
    // columns
    m.apply(&op(0, Axis::Col, true, 0, 1));
    assert_eq!(m.id_of((0, at("B1"))), id("A1"));
    assert_eq!(m.pos_of(id("A1")), Some((0, at("B1"))));
}

#[test]
fn no_id_is_issued_twice_across_ops() {
    let mut m = Model::identity();
    for k in 0..8u32 {
        m.apply(&op(0, Axis::Row, k % 3 != 2, 3 + k, 1 + k % 3));
        let ids: std::collections::BTreeSet<u32> = (0..4000)
            .map(|r| m.id_of((0, CellIndex { row: r, col: 0 })).1.row)
            .collect();
        assert_eq!(ids.len(), 4000, "after op {k}: two positions share an id");
    }
}

// ---- the record, by id ----

#[test]
fn the_sequential_record_names_the_stripped_cells_by_base_id() {
    let (p, _) = after_insert();
    let r = &p.seq_rec;
    assert!(r.structural_ops);
    // C4 `SUM(MyRange)` moved to C5 and was stripped; it is named by the Base's id
    assert!(
        r.structural_strips.contains(&id("C4")),
        "{:?}",
        r.structural_strips
    );
    // B1 `ROW()` is above the insertion: not stripped
    assert!(!r.structural_strips.contains(&id("B1")));
    // the position C5 is not an id of a stripped cell
    assert!(!r.structural_strips.contains(&(0, at("C5"))));
    assert!(r.structural_calc_chain && r.structural_full_calc);
}

#[test]
fn a_moved_cell_aligns_with_its_base_cell_by_id_only() {
    let (p, out) = after_insert();
    let base = Doc::of(&p.base);
    let by_id = Doc::of_model(&out, &p.model);
    let by_pos = Doc::of(&out);
    // A3 = 3 moved to A4
    assert!(!by_id.content_differs(&base, id("A3"), true));
    assert!(by_pos.content_differs(&base, id("A3"), true));
    // the inserted row's cells have no Base cell and are empty
    assert!(!by_id.content_differs(&base, (0, at("A3")), true));
}

#[test]
fn a_refused_structural_op_leaves_the_model_log_and_workbook_alone() {
    // a 3-D range that would change makes the sequential call refuse
    let mut p = Pair::new(&position_workbook());
    let before = p.seq.to_bytes().unwrap();
    p.step_structural(op(0, Axis::Row, true, 0, 1))
        .expect_err("a 3-D range refuses");
    assert_eq!(p.seq.to_bytes().unwrap(), before);
    assert!(p.model.is_identity() && p.struct_log.is_empty());
    assert!(!p.seq_rec.structural_ops);
}

/// PR #513 round 2 m1: the record of the sheets a structural op touched is by
/// id across a `move_sheet`, not by the position the op named. After `move_sheet`, position 0
/// holds the Base's sheet 1.
#[test]
fn the_structural_sheet_record_is_by_id_after_a_sheet_move() {
    let mut p = Pair::new(&oracle_workbook("A1:C5"));
    p.step(super::sheets::sheet_op(0, crate::lib_journal::op::SheetCall::Move { to: 1 })).unwrap();
    p.step_structural(op(0, Axis::Row, true, 4, 1)).expect("an insert after the data");
    assert_eq!(p.struct_log.len(), 1);
    assert_eq!(p.struct_sheet_ids, BTreeSet::from([1]), "position 0 is Base sheet 1");
    assert_eq!(p.journal_side_record(&p.j).structural_sheets, BTreeSet::from([1]));
}

/// PR #556 round 1 m1, PR #661 round 1 m1: the id is stable across `move_sheet`, a delete
/// and an add anywhere in the book; the writer (`struct_sheet_ids`) and the reader (the side
/// record that `p_dimension` checks) map positions through the same model.
#[test]
fn the_structural_sheet_record_is_by_id_after_a_delete_and_an_add() {
    // Sa, Sb, Sc, Sd: Sd is Base sheet 3
    let mut p = Pair::new(&super::sheets::book());
    p.step(super::sheets::del("Sb")).unwrap();
    p.step_structural(op(2, Axis::Row, true, 9, 1)).expect("an insert below the data of Sd");
    assert_eq!(p.struct_log.len(), 1);
    assert_eq!(p.struct_sheet_ids, BTreeSet::from([3]), "Sd is now at position 2: its Base id 3");
    assert_eq!(p.journal_side_record(&p.j).structural_sheets, BTreeSet::from([3]));
    // an add before it shifts the position the other way
    let mut p = Pair::new(&super::sheets::book());
    p.step(super::sheets::add("Sn", 1)).unwrap();
    p.step_structural(op(4, Axis::Row, true, 9, 1)).expect("an insert below the data of Sd");
    assert_eq!(p.struct_sheet_ids, BTreeSet::from([3]), "Sd is at position 4: its Base id 3");
    assert_eq!(p.journal_side_record(&p.j).structural_sheets, BTreeSet::from([3]));
}

/// PR #661 round 1 m1: a sheet added after a delete takes a fresh id, at the end and mid-book,
/// not the id of a sheet already in the book (the model gave both Sd and Sn id 3 after
/// `del("Sb")`, `add("Sn", 3)`, and `Doc::of_model` dropped one of them from the comparison).
#[test]
fn a_sheet_added_after_a_delete_has_its_own_id() {
    for (at, sd) in [(3, 2), (2, 3), (0, 3)] {
        let mut p = Pair::new(&super::sheets::book());
        p.step(super::sheets::del("Sb")).unwrap();
        p.step(super::sheets::add("Sn", at)).unwrap();
        let ids: Vec<usize> = (0..4).map(|i| p.model.sheet_id(i)).collect();
        let sn = ids[at];
        assert_eq!(ids[sd], 3, "add at {at}: Sd keeps its Base id: {ids:?}");
        assert_eq!(ids.iter().filter(|&&id| id == sn).count(), 1, "add at {at}: Sn has its own id: {ids:?}");
        assert!(![0, 1, 2, 3].contains(&sn), "add at {at}: Sn's id is no Base id: {ids:?}");
        p.step_structural(op(at, Axis::Row, true, 9, 1)).expect("an insert on Sn");
        p.step_structural(op(sd, Axis::Row, true, 9, 1)).expect("an insert below the data of Sd");
        assert_eq!(p.struct_sheet_ids, BTreeSet::from([sn, 3]), "add at {at}: two sheets, two ids");
        assert_eq!(p.journal_side_record(&p.j).structural_sheets, BTreeSet::from([sn, 3]));
    }
}

#[test]
fn the_sequential_side_satisfies_every_predicate_through_structural_ops() {
    let runs: Vec<(&str, Vec<u8>, Vec<StructOp>)> = vec![
        (
            "position: insert, delete, columns",
            position_workbook(),
            vec![
                op(0, Axis::Row, true, 2, 1),
                op(0, Axis::Row, false, 6, 1),
                op(0, Axis::Col, true, 3, 2),
                op(0, Axis::Row, false, 2, 2),
            ],
        ),
        (
            "oracle",
            oracle_workbook("A1:C5"),
            vec![
                op(0, Axis::Row, true, 2, 1),
                op(0, Axis::Col, false, 3, 1),
                op(0, Axis::Row, false, 0, 1),
            ],
        ),
        (
            "group",
            group_workbook("A1:H6"),
            vec![op(0, Axis::Row, true, 5, 2), op(0, Axis::Col, true, 7, 1)],
        ),
    ];
    for (name, base, ops) in runs {
        let mut p = Pair::new(&base);
        let mut accepted = 0;
        for o in ops {
            accepted += usize::from(p.step_structural(o).is_ok());
        }
        assert!(accepted > 0, "{name}: no op was accepted");
        let out = p.seq.to_bytes().unwrap();
        check_side_in(&p.base, &out, &p.seq_rec, &p.model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

// ---- the structural direction ----

/// The sequential output after `insert_rows`, with `C5 = SUM(MyRange)` given
/// back the cache the Base held at `C4`: the stale `<v>` a Journal that
/// skipped the structural strip would write.
fn with_stale_cache(out: &[u8]) -> Vec<u8> {
    rezip_replace(
        out,
        SHEET1,
        r#"<c r="C5"><f>SUM(MyRange)</f></c>"#,
        r#"<c r="C5"><f>SUM(MyRange)</f><v>9</v></c>"#,
    )
}

#[test]
fn the_structural_direction_fails_a_cell_the_sequential_op_stripped() {
    let (p, out) = after_insert();
    let stale = with_stale_cache(&out);
    let (b, o) = (Doc::of(&p.base), Doc::of_model(&stale, &p.model));
    // every cell it reads is equal, yet the cache is stale
    let e = p_cache(&b, &o, &p.seq_rec).expect_err("a stripped cell keeps its cache");
    assert!(e.contains("structural op strips it"), "{e}");
    // the unmutated output passes
    let (b, o) = (Doc::of(&p.base), Doc::of_model(&out, &p.model));
    p_cache(&b, &o, &p.seq_rec).expect("the sequential output");
}

// ---- the probe ----

#[test]
fn the_probe_equals_the_sequential_record_without_keyed_ops() {
    let (p, _) = after_insert();
    let (strips, refused) = p.probe();
    assert!(!refused);
    assert_eq!(strips, p.seq_rec.structural_strips);
}

#[test]
fn the_probe_clause_fails_a_targeted_cell_the_probe_stripped() {
    let (p, out) = after_insert();
    let stale = with_stale_cache(&out);
    let (b, o) = (Doc::of(&p.base), Doc::of_model(&stale, &p.model));
    // a Journal's record: no structural record of its own (the sequential
    // side's lists only cells that held a formula when the op ran), a log op
    // targeted C4, and the probe saw it stripped
    let mut rec = SideRecord::new(Who::Journal);
    rec.targets.insert(id("C4"));
    (rec.probe_strips, rec.probe_refused) = p.probe();
    let e = p_cache(&b, &o, &rec).expect_err("the probe stripped it");
    assert!(e.contains("(probe)"), "{e}");
    // a cell no log op targeted is not held to the clause
    rec.targets.clear();
    rec.targets.insert(id("A1"));
    p_cache(&b, &o, &rec).expect("not targeted");
    // a refused probe skips the clause
    rec.targets.insert(id("C4"));
    rec.probe_refused = true;
    p_cache(&b, &o, &rec).expect("probe refused");
    // the sequential side is not held to it
    rec.probe_refused = false;
    rec.side = Who::Sequential;
    p_cache(&b, &o, &rec).expect("Journal clause only");
}

#[test]
fn the_probe_stops_at_a_refused_structural_op() {
    // the first op is refused (a 3-D range would change); the probe reports
    // it and keeps what the earlier ops stripped
    let ops = [op(0, Axis::Row, true, 2, 1), op(0, Axis::Row, true, 0, 1)].map(super::model::ProbeOp::Struct);
    let (strips, refused) = probe_strips(&position_workbook(), &ops);
    assert!(refused);
    assert!(strips.contains(&id("C4")));
    let (strips, refused) = probe_strips(&position_workbook(), &ops[1..]);
    assert!(refused && strips.is_empty());
}

// ---- the position fixture through oracle 1 (keyed ops only) ----

#[test]
fn the_position_fixture_passes_oracle_1_on_fixed_keyed_ops() {
    for ops in [
        vec![num("A2", 9.0), formula("C5", "A2*2")],
        vec![num("B5", 7.0), remove_formula("B6"), num("A8", 1.0)],
        vec![formula("A2", "ROW()+1"), num("A2", 2.0)],
    ] {
        run(&position_workbook_flat(), ops);
    }
}

#[test]
fn the_journal_side_record_carries_the_sequential_structural_record() {
    // round 1, M1: `finish` builds the Journal's record through this; the
    // structural direction then runs on the real set against the Journal's output
    let (p, out) = after_insert();
    let j = Journal::open(p.base.clone()).unwrap();
    let rec = p.journal_side_record(&j);
    assert_eq!(rec.side, Who::Journal);
    assert_eq!(rec.structural_strips, p.seq_rec.structural_strips);
    assert!(rec.structural_calc_chain && rec.structural_full_calc);
    let stale = with_stale_cache(&out);
    let e = check_side_in(&p.base, &stale, &rec, &p.model).expect_err("stale cache");
    assert!(e.contains("structural op strips it"), "{e}");
    let (skipped, total) = super::probe_report();
    assert!(total >= 1 && skipped <= total);
}

#[test]
fn a_cell_stripped_earlier_is_still_in_the_journal_records_structural_set() {
    // round 1, M2: write A1, revert it, then insert a row. The writes strip
    // the dependents' caches, so the sequential op's own record
    // (`take_structural_calc`: cells holding a cache when the op ran) lacks
    // `B5 = OFFSET(A1,2,0)`, which moved and changed value; the Journal nets
    // A1 back to its Base and may keep B5's Base `<v>`. The probe starts from
    // the Base, so the Journal side's structural set (the record plus the
    // probe) has it, and a kept Base `<v>` there fails.
    let mut p = Pair::new(&position_workbook_flat());
    p.step(num("A1", 7.0)).unwrap();
    p.step(num("A1", 1.0)).unwrap();
    p.step_structural(op(0, Axis::Row, true, 1, 1)).unwrap();
    assert!(!p.seq_rec.structural_strips.contains(&id("B5")));
    let j = Journal::open(p.base.clone()).unwrap();
    let rec = p.journal_side_record(&j);
    assert!(
        rec.structural_strips.contains(&id("B5")),
        "{:?}",
        rec.structural_strips
    );
    // a Journal output that kept B5's Base cache (3), moved to B6, fails
    let out = p.seq.to_bytes().unwrap();
    let stale = rezip_replace(
        &out,
        SHEET1,
        r#"<c r="B6"><f>OFFSET(A1,2,0)</f></c>"#,
        r#"<c r="B6"><f>OFFSET(A1,2,0)</f><v>3</v></c>"#,
    );
    let e = check_side_in(&p.base, &stale, &rec, &p.model).expect_err("stale OFFSET cache");
    assert!(e.contains("B5") || e.contains("structural"), "{e}");
}

#[test]
fn the_sequential_record_reaches_the_journal_record_when_the_probe_refuses() {
    // round 2, m1: on the 3-D fixture the probe (the Base with only the
    // structural ops) refuses the insert, but the sequential side, where
    // `Sheet2!A1 = 5` first removed the 3-D formula, accepts it. The Journal's
    // structural set is then the sequential record alone.
    let mut p = Pair::new(&position_workbook());
    p.step(cell(1, "A1", CellCall::Number(5.0))).unwrap();
    p.step_structural(op(0, Axis::Row, true, 0, 1)).unwrap();
    let j = Journal::open(p.base.clone()).unwrap();
    let rec = p.journal_side_record(&j);
    assert!(rec.probe_refused);
    assert!(!p.seq_rec.structural_strips.is_empty());
    assert_eq!(rec.structural_strips, p.seq_rec.structural_strips);
    // a Journal output that kept `SUM(MyRange)`'s Base cache (C4, now C5)
    let out = p.seq.to_bytes().unwrap();
    let stale = rezip_replace(
        &out,
        SHEET1,
        r#"<c r="C5"><f>SUM(MyRange)</f></c>"#,
        r#"<c r="C5"><f>SUM(MyRange)</f><v>9</v></c>"#,
    );
    let e = check_side_in(&p.base, &stale, &rec, &p.model).expect_err("stale cache");
    assert!(e.contains("[cache/structural]"), "{e}");
}
