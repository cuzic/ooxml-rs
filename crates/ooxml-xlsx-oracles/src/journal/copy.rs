//! `copy_sheet` as a Journal op (ADR-0031 §6, unit C1): ids and the epoch, the inherited
//! changed set (m6), the source's recorded strips (round 1 B1) and result cells (round 2 M1),
//! the copy's own strips, the GUID log (round 1 M1), truncation, faults, refusals, and the
//! mutants `CopyRedrawsGuids`, `CopyStripsDropped`, `CopyNoInheritance`, `CopyFreshRedrawn`,
//! `CopyNoEpoch`, `CopyDropsPendingRecords`, `CopyForkConsumesQueue`, `CopySkipsResultCells`,
//! `CopyMapsFutureStrips`.

use super::commit::run_ops;
use super::fixed::rezip_replace;
use super::fixtures::{custom_styles, package, plain, position_workbook_flat};
use super::*;
use crate::lib_journal::ids::Epoch;
use crate::lib_journal::op::{SheetCall, SheetLogged};
use crate::lib_journal::sheets::SheetMutant;

pub(super) fn copy(source: usize, name: &str, position: usize) -> OpInput {
    OpInput::ts_new(0, OpKind::Sheet(SheetCall::Copy { source, new_name: name.into(), position }))
}

fn part(bytes: &[u8], name: &str) -> String {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pkg.read_part(name).unwrap().to_vec()).unwrap()
}

/// The XML of the worksheet named `sheet`.
fn sheet_xml(bytes: &[u8], sheet: &str) -> String {
    let wb = Workbook::from_bytes(bytes.to_vec()).unwrap();
    let i = wb.sheet_index(sheet).unwrap();
    part(bytes, wb.ts_sheets()[i].ts_part().as_deref().unwrap())
}

/// The `<c>` element of `a1` in `xml`, or `None`.
fn cell_xml(xml: &str, a1: &str) -> Option<String> {
    let start = xml.find(&format!(r#"<c r="{a1}""#))?;
    let end = start + xml[start..].find("</c>").map_or_else(|| xml[start..].find("/>").unwrap() + 2, |e| e + 4);
    Some(xml[start..end].to_owned())
}

/// S2's workbook: `Sheet1` = `A1` 1, `B1 = A1*2` (2), `C1 = Sheet2!A1+1` (6), `D1 = SHEET()`
/// (1); `Sheet2!A1` = 5.
fn s2_base() -> Vec<u8> {
    let s1 = r#"<dimension ref="A1:D1"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>A1*2</f><v>2</v></c><c r="C1"><f>Sheet2!A1+1</f><v>6</v></c><c r="D1"><f>SHEET()</f><v>1</v></c></row></sheetData>"#.to_owned();
    let s2 = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>5</v></c></row></sheetData>"#.to_owned();
    package(&[("Sheet1", s1), ("Sheet2", s2)], &[plain("x")], None, &custom_styles(false))
}

/// The rebuilds and the outcome are as in `tables.rs`; the save here is the live one.
fn save(base: &[u8], ops: &[OpInput], m: Option<SheetMutant>) -> Vec<u8> {
    let mut j = Journal::open(base.to_vec()).unwrap();
    *j.ts_sheet_mutant_mut() = m;
    run_ops(&mut j, ops);
    j.save().unwrap()
}

/// Oracle 1 (P with exact `xr:uid`s and thread ids, the cache, `dimension` and changed-set
/// predicates) and the live save; the save's bytes.
fn check(base: &[u8], ops: &[OpInput]) -> Vec<u8> {
    run(base, ops.to_vec()).finish_live();
    save(base, ops, None)
}

/// Oracle 1 with a mutant on: `true` when it holds.
fn holds_with(base: &[u8], ops: &[OpInput], m: SheetMutant) -> bool {
    // outside catch_unwind: a skip must not be swallowed (it would leave the test logged as a skip while a later real failure counts as one)
    crate::mutant_env::own();
    let (base, ops) = (base.to_vec(), ops.to_vec());
    std::panic::catch_unwind(move || {
        let mut p = Pair::new(&base);
        *p.j.ts_sheet_mutant_mut() = Some(m);
        for op in ops {
            let _ = p.step(op);
        }
        p.finish_live();
    })
    .is_ok()
}

/// Replay rebuilds the shadow byte for byte, and its `calcs`, epoch and marks (oracle 12).
fn replays(base: &[u8], ops: &[OpInput], m: Option<SheetMutant>) -> bool {
    let (base, ops) = (base.to_vec(), ops.to_vec());
    std::panic::catch_unwind(move || {
        let mut j = Journal::open(base).unwrap();
        *j.ts_sheet_mutant_mut() = m;
        run_ops(&mut j, &ops);
        let before = (j.shadow().to_bytes().unwrap(), j.ts_calcs().clone(), j.ts_epoch(), j.ts_carried().clone(), format!("{:?}", j.log().iter().map(|l| l.ts_op()).collect::<Vec<_>>()));
        j.rebuild().unwrap();
        assert_eq!(*j.ts_shadow().ts_guid_source(), crate::workbook::GuidSource::Draw, "the source is `Draw` after a replay");
        before == (j.shadow().to_bytes().unwrap(), j.ts_calcs().clone(), j.ts_epoch(), j.ts_carried().clone(), format!("{:?}", j.log().iter().map(|l| l.ts_op()).collect::<Vec<_>>()))
    })
    .unwrap_or(false)
}

fn guids_of(j: &Journal, seq: u64) -> Vec<String> {
    match &j.log().iter().find(|l| l.ts_seq() == seq).unwrap().ts_op() {
        Op::Sheet { call: SheetLogged::Copy { guids, .. }, .. } => guids.clone(),
        other => panic!("not a copy: {other:?}"),
    }
}

// ---------------------------------------------------------------- S2 (§6.2)

/// S2, the copy's own strips: the copy's `B1` (it touches the copy) and `D1` (position
/// dependent) are stripped by the copy rule; under `Deferred` only the record carries them.
#[test]
fn s2_the_copy_keeps_its_own_strips_in_its_record() {
    let base = s2_base();
    let ops = vec![cell(1, "A1", CellCall::Number(9.0)), copy(0, "Copy", 1)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    let copy_id = j.ts_sheets()[1];
    let strips = &j.ts_calcs()[&2].ts_strips();
    for a1 in ["B1", "D1"] {
        assert!(strips.contains(&j.cell_key(1, at(a1))), "{a1} is in the copy op's record: {strips:?}");
    }
    assert!(strips.iter().any(|k| k.ts_sheet() == copy_id));
    for a1 in ["B1", "C1", "D1"] {
        let read = j.read_range(1, crate::CellRange::parse(a1).unwrap(), &crate::ReadOptions::default()).unwrap();
        assert_eq!(read.cells[0].value, crate::ReadValue::Blank, "{a1}: the pending strip is masked");
    }
    let out = check(&base, &ops);
    let xml = sheet_xml(&out, "Copy");
    for a1 in ["B1", "C1", "D1"] {
        assert!(!cell_xml(&xml, a1).unwrap().contains("<v>"), "{a1}: {xml}");
    }
}

#[test]
fn mutant_copy_strips_dropped_keeps_stale_caches() {
    let base = s2_base();
    let ops = vec![copy(0, "Copy", 1)];
    let out = save(&base, &ops, Some(SheetMutant::CopyStripsDropped));
    assert!(cell_xml(&sheet_xml(&out, "Copy"), "D1").unwrap().contains("<v>1</v>"), "the mutant keeps `SHEET()`'s stale cache");
    assert!(!holds_with(&base, &ops, SheetMutant::CopyStripsDropped), "oracle 1's cache predicate kills it");
}

/// S2, a pending source cache: `Sheet2!A1` written, then the copy: the copy's `C1` (only a
/// prefixed reference) keeps its cache in the copy and is stripped by R3 at the save.
#[test]
fn s2_a_pending_source_cache_is_stripped_on_the_copy() {
    let base = s2_base();
    let ops = vec![cell(1, "A1", CellCall::Number(9.0)), copy(0, "Copy", 2)];
    let out = check(&base, &ops);
    assert!(!cell_xml(&sheet_xml(&out, "Copy"), "C1").unwrap().contains("<v>"));
    assert!(!cell_xml(&sheet_xml(&out, "Sheet1"), "C1").unwrap().contains("<v>"));
    assert!(replays(&base, &ops, None));
}

// ---------------------------------------------------------------- ids, epoch, keys (§6.1, §6.4)

#[test]
fn a_copy_takes_new_ids_closes_the_epoch_and_is_keyed_by_its_seq() {
    let base = s2_base();
    let ops = vec![num("A1", 3.0), copy(0, "Copy", 1)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops[..1]);
    assert_eq!(j.open_snapshots(), 1);
    let ids_before = j.ts_ids().clone();
    run_ops(&mut j, &ops[1..]);
    assert_eq!((j.open_snapshots(), j.ts_epoch()), (0, Epoch::new(1)), "every snapshot closed, the epoch bumped");
    assert_eq!(super::barrier::barrier_seqs(&j), vec![2], "keyed `Key::Barrier(seq)` (§2.2)");
    assert_eq!(j.ts_sheets().len(), 3);
    let Op::Sheet { call: SheetLogged::Copy { source, id, .. }, fresh } = &j.log()[1].ts_op() else { panic!() };
    assert_eq!((*source, *id, fresh.len()), (j.ts_sheets()[0], j.ts_sheets()[1], 3));
    assert!(matches!(id, crate::lib_journal::ids::SheetId::New(_)), "a `New` id");
    assert_ne!(format!("{ids_before:?}"), format!("{:?}", j.ts_ids()), "drawn from the counter");
    assert!(j.ts_carried().contains_key(&j.cell_key(0, at("A1"))), "the source's cell is carried");
    check(&base, &ops);
    assert!(replays(&base, &ops, None));
}

#[test]
fn mutant_copy_no_epoch_is_killed_by_the_write_back() {
    // a copy then a write back of a source cell: the epoch closed, so the write-back is judged
    // against a new snapshot, as sequentially
    let base = position_workbook_flat();
    let ops = vec![num("C4", 9.0), copy(0, "Copy", 2), formula("C4", "SUM(MyRange)")];
    let out = check(&base, &ops);
    assert!(!cell_xml(&sheet_xml(&out, "Sheet1"), "C4").unwrap().contains("<v>"), "the write-back is a formula without a cache");
    assert!(!holds_with(&base, &ops, SheetMutant::CopyNoEpoch), "oracle 1 kills CopyNoEpoch");
}

#[test]
fn mutant_copy_fresh_redrawn_is_killed_by_replay() {
    let base = s2_base();
    let ops = vec![num("A1", 3.0), copy(0, "Copy", 1), cell(1, "E2", CellCall::Number(1.0))];
    assert!(replays(&base, &ops, None));
    assert!(!replays(&base, &ops, Some(SheetMutant::CopyFreshRedrawn)));
}

// ---------------------------------------------------------------- the inherited changed set (§6.2, m6)

/// A copy after writes outside the Base `dimension` (C5): the copy's `dimension` grows at the
/// save as the source's does, and the copied cells are canonicalized (C7).
#[test]
fn a_copy_after_writes_outside_the_dimension_grows_its_dimension() {
    let base = s2_base();
    let ops = vec![num("F7", 4.0), c1("A3", CellCall::String("s".into())), copy(0, "Copy", 2)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    for a1 in ["F7", "A3"] {
        let c = j.ts_carried()[&j.cell_key(2, at(a1))];
        assert_eq!((c.ts_content_seq(), c.ts_style_seq(), c.ts_base_formula(), c.ts_base_s()), (Some(3), None, false, None), "{a1}");
    }
    let out = check(&base, &ops);
    assert!(sheet_xml(&out, "Copy").contains(r#"<dimension ref="A1:F7"/>"#), "{}", sheet_xml(&out, "Copy"));
    let bad = save(&base, &ops, Some(SheetMutant::CopyNoInheritance));
    assert!(sheet_xml(&bad, "Copy").contains(r#"<dimension ref="A1:D1"/>"#), "the mutant leaves the copy's dimension");
    assert!(!holds_with(&base, &ops, SheetMutant::CopyNoInheritance), "oracle 1's dimension predicate kills it");
}

/// m6: a source cell changed only in style gives the copy a style mark, no content mark.
#[test]
fn a_style_only_change_gives_the_copy_a_style_mark_only() {
    let base = super::normalized::sensitive_workbook();
    let ops = vec![c1("A1", CellCall::Font(bold())), copy(0, "Copy", 2)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    let c = j.ts_carried()[&j.cell_key(2, at("A1"))];
    assert_eq!((c.ts_content_seq(), c.ts_style_seq().is_some()), (None, true), "{c:?}");
    check(&base, &ops);
    assert!(replays(&base, &ops, None));
}

/// #660 (ADR-0031 §6.2): C7 canonicalizes the copy's inherited cells as it does the source's,
/// so the copy's cell has the source's bytes: with the copy saved in the same session, saved
/// after a save of the edits; and on the sequential `Workbook` the copy's cell is its source's.
/// Before the fix the copy kept `s="0"` (case 1) and the order `t="b" s="4"` (case 2).
#[test]
fn a_copys_inherited_cells_are_canonicalized_as_the_sources() {
    let base = super::fixtures::oracle_workbook("A1:C5");
    let cases: [(&str, Vec<OpInput>); 2] = [
        ("C1", vec![num("C1", 7.0), c1("C1", CellCall::Font(bold())), c1("C1", CellCall::StyleIndex(0))]),
        ("A4", vec![c1("A4", CellCall::Font(italic()))]),
    ];
    for (a1, edits) in cases {
        let both = |out: &[u8]| (cell_xml(&sheet_xml(out, "Sheet1"), a1).unwrap(), cell_xml(&sheet_xml(out, "Cp0"), a1).unwrap());
        let mut ops = edits.clone();
        ops.push(copy(0, "Cp0", 2));
        // copy, then save
        let (src, cp) = both(&save(&base, &ops, None));
        assert_eq!(cp, src, "{a1}: copy then save");
        // save, copy, save
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &edits);
        j.save().unwrap();
        run_ops(&mut j, &[copy(0, "Cp0", 2)]);
        assert_eq!(both(&j.save().unwrap()), (src, cp), "{a1}: save, copy, save");
        // the sequential API
        let mut wb = Workbook::from_bytes(base.clone()).unwrap();
        for op in &ops {
            crate::lib_journal::op::apply_seq(&mut wb, op).unwrap();
        }
        // (the sequential side has no C7, so its cell may differ from the Journal's: `s="0"` in
        // case 1, on the source as on the copy)
        let (seq_src, seq_cp) = both(&wb.to_bytes().unwrap());
        assert_eq!(seq_cp, seq_src, "{a1}: sequential");
    }
}

/// PR #664 round 1 m2: a carried cell with a Base cell (`base_s: Some`) is not "no Base": the
/// source's `<c r="A1" t="b" s="0">`, written and carried by the copy, keeps `s="0"` and the
/// Base attribute order.
#[test]
fn a_carried_base_cell_keeps_its_base_s0_and_order() {
    let s1 = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1" t="b" s="0"><v>1</v></c></row></sheetData>"#.to_owned();
    let base = package(&[("Sheet1", s1)], &[plain("x")], None, &custom_styles(false));
    let ops = vec![c1("A1", CellCall::Bool(false)), copy(0, "Cp0", 1)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    assert!(j.ts_carried()[&j.cell_key(0, at("A1"))].ts_base_s().is_some());
    let out = save(&base, &ops, None);
    assert_eq!(cell_xml(&sheet_xml(&out, "Sheet1"), "A1").as_deref(), Some(r#"<c r="A1" t="b" s="0"><v>0</v></c>"#));
}

/// A source cell cleared by the session (the `c` stays, emptied) gives the copy's cell a
/// content mark: its dependents on the copy are seeds (R3), as sequentially.
#[test]
fn a_cleared_source_cell_gives_the_copy_a_content_mark() {
    let base = s2_base();
    let ops = vec![write_cells(&[("A1", WriteValue::Clear)]), copy(0, "Copy", 2)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    assert_eq!(j.ts_carried()[&j.cell_key(2, at("A1"))].ts_content_seq(), Some(2));
    let out = check(&base, &ops);
    assert!(!cell_xml(&sheet_xml(&out, "Copy"), "B1").unwrap().contains("<v>"), "`A1*2` on the copy is stripped");
}

// ---------------------------------------------------------------- the source's recorded strips (B1, M1)

/// Round 1 B1's spike: `Sheet1!C4 = SUM(MyRange)` (cache 9), `MyRange` redefined, the copy:
/// the copy's `C2` and `C4` hold no cache, as sequentially, and `read_range` masks them first.
#[test]
fn round_1_b1_the_copy_keeps_the_sources_recorded_strips() {
    let base = position_workbook_flat();
    let ops = vec![super::names::set("MyRange", "Sheet1!$A$1:$A$2", None), copy(0, "Copy", 2)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    for a1 in ["C2", "C4"] {
        assert!(j.ts_calcs()[&2].ts_strips().contains(&j.cell_key(2, at(a1))), "{a1} mapped into the copy's record");
        let read = j.read_range(2, crate::CellRange::parse(a1).unwrap(), &crate::ReadOptions::default()).unwrap();
        assert_eq!(read.cells[0].value, crate::ReadValue::Blank, "{a1} masked before the save");
    }
    let out = check(&base, &ops);
    let xml = sheet_xml(&out, "Copy");
    for a1 in ["C2", "C4"] {
        assert!(!cell_xml(&xml, a1).unwrap().contains("<v>"), "{a1}: {xml}");
    }
    let bad = save(&base, &ops, Some(SheetMutant::CopyDropsPendingRecords));
    assert!(cell_xml(&sheet_xml(&bad, "Copy"), "C4").unwrap().contains("<v>9</v>"), "the mutant keeps the stale cache");
    assert!(!holds_with(&base, &ops, SheetMutant::CopyDropsPendingRecords), "oracle 1 kills CopyDropsPendingRecords");
}

/// Round 2 M1: `B1`'s array formula `MyR*2` (ref `B1:B3`, caches 2/4/6), `MyR` redefined, the
/// copy: the copy's `B1:B3` all hold no value, and `read_range` masks them before the save.
#[test]
fn round_2_m1_the_copy_strips_array_result_cells() {
    let mut base = std::fs::read(format!("{}/../../reference/fixtures/xlsx/synthetic/o1_arrays.xlsx", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let xml = part(&base, "xl/worksheets/sheet1.xml");
    let b1 = cell_xml(&xml, "B1").unwrap();
    assert!(b1.contains("A1:A3*2"), "{b1}");
    base = rezip_replace(&base, "xl/worksheets/sheet1.xml", "A1:A3*2", "MyR*2");
    let book = part(&base, "xl/workbook.xml");
    base = if book.contains("<definedNames>") {
        rezip_replace(&base, "xl/workbook.xml", "<definedNames>", r#"<definedNames><definedName name="MyR">Sheet1!$A$1:$A$3</definedName>"#)
    } else {
        rezip_replace(&base, "xl/workbook.xml", "<calcPr", r#"<definedNames><definedName name="MyR">Sheet1!$A$1:$A$3</definedName></definedNames><calcPr"#)
    };
    let ops = vec![super::names::set("MyR", "Sheet1!$A$9:$A$11", None), copy(0, "Copy", 1)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    for a1 in ["B1", "B2", "B3"] {
        let read = j.read_range(1, crate::CellRange::parse(a1).unwrap(), &crate::ReadOptions::default()).unwrap();
        assert_eq!(read.cells[0].value, crate::ReadValue::Blank, "{a1} masked before the save");
    }
    let out = check(&base, &ops);
    let xml = sheet_xml(&out, "Copy");
    for a1 in ["B1", "B2", "B3"] {
        assert!(!cell_xml(&xml, a1).is_some_and(|c| c.contains("<v>")), "{a1}: {xml}");
    }
    assert!(!holds_with(&base, &ops, SheetMutant::CopySkipsResultCells), "oracle 1 kills CopySkipsResultCells");
}

/// A copy after a `move_sheet` that changed a 3-D span's membership (`Sa!A1 = SUM(Sb:Sd!A1)`,
/// `Sc` moved out of the span): the move's record names `Sa!A1`, and the copy of `Sa` takes it.
#[test]
fn a_copy_after_a_move_that_changed_a_3d_span_takes_the_moves_strip() {
    let base = super::sheets::book();
    let ops = vec![super::sheets::mv(2, 0), copy(1, "SaCopy", 4)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    assert!(j.ts_calcs()[&1].ts_strips().contains(&j.cell_key(1, at("A1"))), "the move strips `Sa!A1`");
    assert!(j.ts_calcs()[&2].ts_strips().contains(&j.cell_key(4, at("A1"))), "mapped to the copy");
    let out = check(&base, &ops);
    assert!(!cell_xml(&sheet_xml(&out, "SaCopy"), "A1").unwrap().contains("<v>"));
    assert!(replays(&base, &ops, None));
}

/// Round 2 m1: the records of ops **after** the copy are not mapped. A row insert on the source
/// after the copy records `OFFSET`'s strip; mapping it (`calc_inputs()`) makes the replay's
/// `calcs` differ from the live ones.
#[test]
fn mutant_copy_maps_future_strips_is_killed_by_replay() {
    let base = position_workbook_flat();
    let insert = OpInput::ts_new(0, OpKind::Structural { axis: crate::lib_journal::ids::Axis::Row, kind: crate::lib_journal::ids::StepKind::Insert, at: 1, count: 1 });
    let ops = vec![copy(0, "Copy", 2), insert];
    assert!(replays(&base, &ops, None));
    let mut p = Pair::new(&base);
    p.step(ops[0].clone()).unwrap();
    p.step_structural(super::model::StructOp { sheet: 0, axis: super::model::Axis::Row, insert: true, at: 1, count: 1 }).unwrap();
    p.finish_live();
    assert!(!replays(&base, &ops, Some(SheetMutant::CopyMapsFutureStrips)), "CopyMapsFutureStrips");
}

// ---------------------------------------------------------------- GUIDs (§6.3)

/// A copy of a sheet with a thread: the GUIDs the call drew are logged, a replay takes them
/// back (the shadow and its `comment_guids` are the same), the source is `Draw` again, and a
/// truncate before the copy replays without it.
#[test]
fn a_copy_of_a_sheet_with_a_thread_logs_its_guids_and_replays_them() {
    let base = super::barrier2::thread_base();
    let ops = vec![num("A1", 3.0), copy(0, "Copy", 2), num("A2", 4.0)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    let guids = guids_of(&j, 2);
    assert!(!guids.is_empty(), "the thread's id is redrawn");
    assert_eq!(*j.ts_shadow().ts_guid_source(), crate::workbook::GuidSource::Draw);
    let (bytes, known) = (j.shadow().to_bytes().unwrap(), j.ts_shadow().ts_comment_guids().clone());
    j.rebuild().unwrap();
    assert!(j.shadow().to_bytes().unwrap() == bytes, "the replayed shadow is the live one");
    assert_eq!(*j.ts_shadow().ts_comment_guids(), known);
    assert_eq!(guids_of(&j, 2), guids, "logged as it was");
    assert!(replays(&base, &ops, None));
    check(&base, &ops);
    // truncate before the copy, and after it
    for cut in 0..=3u64 {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &ops);
        let live = guids_of(&j, 2);
        j.truncate(cut).unwrap();
        let mut t = Journal::open(base.clone()).unwrap();
        for (n, op) in ops[..cut as usize].iter().enumerate() {
            *t.ts_replay_guids_mut() = (n == 1).then(|| live.clone());
            t.append(Api::Native, op.clone()).unwrap();
        }
        assert!(j.shadow().to_bytes().unwrap() == t.shadow().to_bytes().unwrap(), "cut {cut}");
        assert_eq!((j.ts_calcs().clone(), j.ts_epoch(), j.ts_carried().clone()), (t.ts_calcs().clone(), t.ts_epoch(), t.ts_carried().clone()), "cut {cut}");
        if cut >= 2 {
            assert_eq!(guids_of(&j, 2), live, "cut {cut}: the copy keeps its GUIDs");
        }
        assert!(j.save().unwrap() == t.save().unwrap(), "cut {cut}");
    }
}

#[test]
fn mutant_copy_redraws_guids_is_killed_by_replay() {
    let base = super::barrier2::thread_base();
    let ops = vec![copy(0, "Copy", 2)];
    assert!(replays(&base, &ops, None));
    assert!(!replays(&base, &ops, Some(SheetMutant::CopyRedrawsGuids)), "CopyRedrawsGuids");
}

/// PR #639 M1: with GUIDs from the OS (no state-derived GUIDs), a rebuild takes the logged
/// GUIDs: the same bytes and `comment_guids` (a replay that redraws, R3, fails here).
#[test]
fn a_rebuild_with_os_guids_takes_the_logged_ones() {
    let base = super::barrier2::thread_base();
    let ops = vec![num("A1", 2.0), copy(0, "Copy", 2), copy(2, "Copy2", 3)];
    let mut j = Journal::open(base).unwrap();
    run_ops(&mut j, &ops);
    let (bytes, known, logged) = (j.shadow().to_bytes().unwrap(), j.ts_shadow().ts_comment_guids().clone(), (guids_of(&j, 2), guids_of(&j, 3)));
    assert!(!logged.0.is_empty() && !logged.1.is_empty());
    j.rebuild().unwrap();
    assert!(j.shadow().to_bytes().unwrap() == bytes, "the replay took the logged GUIDs");
    assert_eq!(*j.ts_shadow().ts_comment_guids(), known);
    assert_eq!((guids_of(&j, 2), guids_of(&j, 3)), logged);
}

/// PR #639 m1: a replayed copy given one GUID too many or too few fails with `Internal`; the
/// Journal undoes it (not broken, the GUID source `Draw`, its save the never-failed twin's:
/// Err => byte-identical) and takes the op again. A log edited the same way fails its rebuild
/// with `Internal` (the Journal broken, as any failed rebuild).
#[test]
fn a_replayed_copy_with_guids_left_over_or_short_is_internal() {
    use crate::journal::replay::{same, twin};
    let base = super::barrier2::thread_base();
    let (prefix, op) = (vec![num("A1", 2.0)], copy(0, "Copy", 2));
    let mut live = twin(&base, &prefix);
    live.append(Api::Native, op.clone()).unwrap();
    let logged = guids_of(&live, 2);
    assert!(!logged.is_empty());
    let more = [logged.clone(), vec!["{00000000-0000-4000-8000-000000000001}".into()]].concat();
    let fewer = logged[..logged.len() - 1].to_vec();
    for (what, guids) in [("left over", more), ("short", fewer)] {
        let mut j = twin(&base, &prefix);
        *j.ts_replay_guids_mut() = Some(guids.clone());
        let e = j.append(Api::Native, op.clone()).expect_err(what);
        assert!(matches!(e, JournalError::Internal { seq: 2, .. }), "{what}: {e:?}");
        assert!(!j.ts_broken(), "{what}");
        assert_eq!(*j.ts_shadow().ts_guid_source(), crate::workbook::GuidSource::Draw, "{what}");
        let mut t = twin(&base, &prefix);
        same(&mut j, &mut t);
        assert!(j.save().unwrap() == t.save().unwrap(), "{what}: Err => byte-identical");
        *j.ts_replay_guids_mut() = Some(logged.clone());
        assert_eq!(j.append(Api::Native, op.clone()).unwrap(), 2, "{what}");
        // the same GUIDs in the log: the rebuild fails
        let mut r = twin(&base, &prefix);
        *r.ts_replay_guids_mut() = Some(logged.clone());
        r.append(Api::Native, op.clone()).unwrap();
        let Some(Op::Sheet { call: SheetLogged::Copy { guids: g, .. }, .. }) = r.ts_log_mut().last_mut().map(|l| l.ts_op_mut()) else { panic!() };
        *g = guids;
        assert!(matches!(r.rebuild(), Err(JournalError::Internal { .. })), "{what}");
        assert!(r.ts_broken(), "{what}");
        assert_eq!(*r.ts_shadow().ts_guid_source(), crate::workbook::GuidSource::Draw, "{what}");
    }
}

/// PR #639 round 2 m1: GUIDs a failed replay left behind (set by `replay_log`, not yet taken by
/// the copy) are dropped by `truncate` and by the next replay, so a later live copy to a taken
/// name is the user's `Op`, not `Internal`, and a good copy draws (and logs) its own GUIDs.
#[test]
fn guids_a_failed_replay_left_are_dropped() {
    use crate::journal::replay::twin;
    let base = super::barrier2::thread_base();
    let taken = crate::Workbook::from_bytes(base.clone()).unwrap().worksheet_by_index(0).unwrap().name().to_owned();
    let prefix = vec![num("A1", 2.0), num("A2", 3.0)];
    let stale = vec!["{00000000-0000-4000-8000-000000000001}".to_owned()];
    for how in ["truncate", "rebuild"] {
        let mut j = twin(&base, &prefix);
        *j.ts_replay_guids_mut() = Some(stale.clone());
        match how {
            "truncate" => j.truncate(1).unwrap(),
            _ => j.rebuild().unwrap(),
        }
        let e = j.append(Api::Native, copy(0, &taken, 1)).expect_err(how);
        assert!(matches!(e, JournalError::Op(_)), "{how}: {e:?}");
        let seq = j.append(Api::Native, copy(0, "Copy", 1)).unwrap();
        assert!(!guids_of(&j, seq).contains(&stale[0]), "{how}: the copy drew its own GUIDs");
    }
}

/// Two copies that draw GUIDs in one replay: each takes its own logged GUIDs, and the live
/// source is `Draw` again after each. `CopyForkConsumesQueue` (the queue copied into the fork
/// and not moved back) breaks the replay.
#[test]
fn two_copies_take_their_own_guids_in_one_replay() {
    let base = super::barrier2::thread_base();
    let ops = vec![copy(0, "C1", 2), copy(0, "C2", 3)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    let (g1, g2) = (guids_of(&j, 1), guids_of(&j, 2));
    assert!(!g1.is_empty() && !g2.is_empty() && g1 != g2);
    assert!(replays(&base, &ops, None));
    check(&base, &ops);
    let killed = std::panic::catch_unwind(|| {
        let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::CopyForkConsumesQueue);
        replays(&base, &ops, None)
    });
    assert!(!killed.unwrap_or(false), "CopyForkConsumesQueue");
}

/// The GUID source of a plain `Workbook` (ADR-0031 §6.3, round 2 n1): `Draw` before and after a
/// copy; recording or replaying changes no byte of the copy; a replay short of GUIDs and one
/// with GUIDs left over fail.
#[test]
fn the_guid_source_changes_no_byte_of_a_workbook_copy() {
    use crate::workbook::GuidSource;
    let base = super::barrier2::thread_base();
    let draw = |wb: &mut Workbook| *wb.ts_comment_random_mut() = Some(|| [0x5a; 16]);
    let copy_with = |source: GuidSource| {
        let mut wb = Workbook::from_bytes(base.clone()).unwrap();
        draw(&mut wb);
        *wb.ts_guid_source_mut() = source;
        let r = wb.copy_sheet(crate::SheetRef::Index(0), "Copy", 2).map(drop);
        (r, std::mem::take(wb.ts_guid_source_mut()), wb.to_bytes().ok())
    };
    let (r, left, plain) = copy_with(GuidSource::Draw);
    r.unwrap();
    assert_eq!(left, GuidSource::Draw);
    let (r, recorded, out) = copy_with(GuidSource::Record(Vec::new()));
    r.unwrap();
    assert!(out == plain, "recording changes nothing");
    let GuidSource::Record(guids) = recorded else { panic!("{recorded:?}") };
    assert!(!guids.is_empty());
    let (r, left, out) = copy_with(GuidSource::Replay(guids.iter().cloned().collect()));
    r.unwrap();
    assert_eq!(left, GuidSource::Replay(Default::default()));
    assert!(out == plain, "a replay of the same GUIDs is the same copy");
    let (r, _, _) = copy_with(GuidSource::Replay(guids[..guids.len() - 1].iter().cloned().collect()));
    assert!(r.is_err(), "short of GUIDs");
}

// ---------------------------------------------------------------- the record on a `Workbook` (Consequences)

/// The product change does not change a `Workbook`'s output: under the default policy the copy
/// plan strips the copy's own caches (as before), and the record names them apart only.
#[test]
fn the_product_change_keeps_the_default_output() {
    let mut wb = Workbook::from_bytes(s2_base()).unwrap();
    wb.copy_sheet(crate::SheetRef::Index(0), "Copy", 1).unwrap();
    let calc = wb.take_structural_calc().unwrap();
    assert!(calc.ts_copy_strips().contains(&at("B1")) && calc.ts_copy_strips().contains(&at("D1")), "{:?}", calc.ts_copy_strips());
    assert!(calc.ts_strips().iter().all(|&(s, _)| s == 0), "the old sheets only, in pre-copy coordinates");
    let out = wb.to_bytes().unwrap();
    let xml = sheet_xml(&out, "Copy");
    assert!(!cell_xml(&xml, "B1").unwrap().contains("<v>") && !cell_xml(&xml, "D1").unwrap().contains("<v>"));
    assert!(cell_xml(&xml, "C1").unwrap().contains("<v>6</v>"), "a cache the copy does not touch stays");
}

// ---------------------------------------------------------------- interactions (§7)

/// `rename_table` then `copy_sheet` of the table's sheet: the copy's table is derived from the
/// renamed one (`Sales2` -> `Sales3`); then `rename_table` of the source's table leaves the copy's
/// retargeted references alone.
#[test]
fn table_renames_around_a_copy() {
    let base = super::tables::sales_base();
    let ops = vec![super::tables::rename("Sales", "Sales2"), copy(0, "Copy", 2), super::tables::rename("Sales2", "Revenue")];
    let out = check(&base, &ops);
    let xml = sheet_xml(&out, "Copy");
    assert!(cell_xml(&xml, "G3").unwrap().contains("SUM(Sales3[h1])"), "{xml}");
    assert!(cell_xml(&sheet_xml(&out, "Sheet1"), "G3").unwrap().contains("SUM(Revenue[h1])"));
    assert!(replays(&base, &ops, None));
}

/// `copy_sheet` then `delete_sheet` of the source: the copy's references to the source become
/// `#REF!` (ADR-0009 §5) and are stripped; the copy's carried marks stay.
#[test]
fn a_copy_then_the_source_deleted() {
    let base = s2_base();
    let ops = vec![cell(1, "A1", CellCall::Number(9.0)), num("A1", 3.0), copy(1, "S2Copy", 2), formula("E1", "S2Copy!A1"), super::sheets::del("Sheet2")];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    let k = j.cell_key(1, at("A1"));
    assert!(j.ts_carried().contains_key(&k), "the copy's inherited mark stays");
    let out = check(&base, &ops);
    assert!(cell_xml(&sheet_xml(&out, "Sheet1"), "C1").unwrap().contains("#REF!"));
    assert!(replays(&base, &ops, None));
}

/// A name `N`, then a copy of a sheet whose formulas use it: the copy's formulas see the shadow's
/// `N`, and a local `N` is duplicated with the copy's position.
#[test]
fn a_name_then_a_copy() {
    let base = position_workbook_flat();
    let ops = vec![super::names::set("Loc", "Sheet1!$A$1", Some(0)), formula("D1", "Loc+1"), copy(0, "Copy", 1)];
    let out = check(&base, &ops);
    let book = part(&out, "xl/workbook.xml");
    assert!(book.contains(r#"localSheetId="0""#) && book.contains(r#"localSheetId="1""#), "{book}");
    assert!(replays(&base, &ops, None));
}

// ---------------------------------------------------------------- truncate, faults

#[test]
fn a_copy_then_truncate_before_it_replays_without_it() {
    let base = position_workbook_flat();
    let ops = vec![num("A1", 5.0), super::names::set("MyRange", "Sheet1!$A$1:$A$2", None), copy(0, "Copy", 1), cell(1, "A3", CellCall::Number(1.0))];
    assert!(replays(&base, &ops, None));
    check(&base, &ops);
    for cut in 0..=ops.len() as u64 {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &ops);
        let fast = j.ts_fast_stats().ts_ineligible();
        j.truncate(cut).unwrap();
        if cut < 3 {
            assert!(j.ts_fast_stats().ts_ineligible() > fast, "cut {cut}: a copy is never fast");
        }
        let mut t = Journal::open(base.clone()).unwrap();
        run_ops(&mut t, &ops[..cut as usize]);
        assert!(j.shadow().to_bytes().unwrap() == t.shadow().to_bytes().unwrap(), "cut {cut}");
        assert_eq!((j.ts_calcs().clone(), j.ts_epoch(), j.ts_carried().clone()), (t.ts_calcs().clone(), t.ts_epoch(), t.ts_carried().clone()), "cut {cut}");
        assert!(j.save().unwrap() == t.save().unwrap(), "cut {cut}");
    }
}

/// A fault inside a copy is undone by replay: `Internal` at seq n+1, the Journal not broken and
/// equal to its never-failed twin, the GUID source `Draw`, and the same op appended again takes
/// the same seq (with the thread fixture, the twin takes the GUIDs the retry drew).
#[cfg(feature = "fault-injection")]
#[test]
fn a_fault_in_a_copy_is_undone_by_replay() {
    use crate::journal::replay::{feed, same, twin};
    use crate::workbook::ApplyStep;
    let mut reached = Vec::new();
    let steps = [ApplyStep::StructuralApply, ApplyStep::StructuralRebuild, ApplyStep::Registry, ApplyStep::Strip, ApplyStep::Registries, ApplyStep::Index];
    for base in [position_workbook_flat(), super::barrier2::thread_base()] {
        let prefix = vec![num("A1", 2.0), super::names::set("MyRange", "Sheet1!$A$1:$A$2", None)];
        for step in steps {
            let op = copy(0, "Copy", 1);
            let mut j = Journal::open(base.clone()).unwrap();
            let ok = feed(&mut j, &prefix);
            let n = ok.len() as u64;
            j.shadow_mut().inject_apply_failure(step);
            let Err(JournalError::Internal { seq, .. }) = j.append(Api::Native, op.clone()) else { continue };
            reached.push(step);
            assert_eq!(seq, n + 1, "{step:?}");
            assert!(!j.ts_broken(), "{step:?}");
            assert_eq!(*j.ts_shadow().ts_guid_source(), crate::workbook::GuidSource::Draw, "{step:?}");
            let mut t = twin(&base, &ok);
            same(&mut j, &mut t);
            assert_eq!(j.append(Api::Native, op.clone()).unwrap(), n + 1, "{step:?}");
            *t.ts_replay_guids_mut() = Some(guids_of(&j, n + 1));
            t.append(Api::Native, op.clone()).unwrap();
            same(&mut j, &mut t);
        }
    }
    println!("faults reached: {reached:?}");
    assert!(reached.contains(&ApplyStep::StructuralApply) && reached.contains(&ApplyStep::StructuralRebuild), "{reached:?}");
}

// ---------------------------------------------------------------- refusals (Err => byte-identical)

fn fingerprint(j: &mut Journal) -> String {
    format!(
        "{:?} {} {} {:?} {} {:?} {:?} {:?} {:?} {:?}",
        j.shadow().to_bytes().unwrap(),
        j.log().len(),
        j.next_seq(),
        j.keys().iter().map(|(k, v)| format!("{k:?}{v:?}")).collect::<std::collections::BTreeSet<_>>(),
        j.open_snapshots(),
        j.ts_epoch(),
        j.ts_carried(),
        j.ts_calcs(),
        j.ts_sheets(),
        j.ts_shadow().ts_guid_source(),
    )
}

/// Every refusal of ADR-0018 §4.1 (and the name and position checks) is the call's, through the
/// Journal: `Err(Op)`, nothing changed (bytes, seq, keys, marks, records, ids), no rebuild ran,
/// and the sequential call refuses the same way.
#[test]
fn a_refused_copy_changes_nothing() {
    let pivot = {
        let mut pkg = ooxml_core::Package::from_bytes(s2_base()).unwrap();
        let name = pkg
            .add_part(ooxml_core::PartNameRequest::Exact("xl/pivotTables/pivotTable1.xml".into()), "application/xml", b"<pivotTableDefinition/>".as_slice())
            .unwrap();
        pkg.add_relationship(
            Some("xl/worksheets/sheet1.xml"),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotTable",
            ooxml_core::Target::Part(name),
        )
        .unwrap();
        pkg.to_bytes().unwrap()
    };
    let protected = rezip_replace(&s2_base(), "xl/workbook.xml", "<sheets>", r#"<workbookProtection lockStructure="1"/><sheets>"#);
    let scenarios = rezip_replace(&s2_base(), "xl/worksheets/sheet1.xml", "</sheetData>", r#"</sheetData><scenarios><scenario name="s" count="1"><inputCells r="A1" val="1"/></scenario></scenarios>"#);
    let cases: Vec<(&str, Vec<u8>, OpInput)> = vec![
        ("a pivot table (unsupported part)", pivot, copy(0, "Copy", 1)),
        ("a structure-locked workbook", protected, copy(0, "Copy", 1)),
        ("unsupported markup (scenarios)", scenarios, copy(0, "Copy", 1)),
        ("a taken name", s2_base(), copy(0, "sheet2", 1)),
        ("an invalid name", s2_base(), copy(0, "a[b", 1)),
        ("a position past the end", s2_base(), copy(0, "Copy", 3)),
        ("an unknown source", s2_base(), copy(5, "Copy", 1)),
    ];
    for (what, base, op) in cases {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &[num("A1", 2.0)]);
        let before = fingerprint(&mut j);
        let taken = (crate::workbook::NARROWED.with(std::cell::Cell::get), crate::read_counts::get()[crate::read_counts::Read::WholeLoad as usize]);
        let e = j.append(Api::Native, op.clone()).expect_err(what);
        assert!(matches!(e, JournalError::Op(_)), "{what}: {e:?}");
        assert_eq!(fingerprint(&mut j), before, "{what}: the Journal changed");
        let after = (crate::workbook::NARROWED.with(std::cell::Cell::get), crate::read_counts::get()[crate::read_counts::Read::WholeLoad as usize]);
        assert_eq!(after, taken, "{what}: no rebuild ran");
        let mut p = Pair::new(&base);
        p.step(num("A1", 2.0)).unwrap();
        assert!(p.step(op).is_err(), "{what}");
    }
}

// ---------------------------------------------------------------- `t="s"` outside `sheetData/row` (#721)

/// `Sheet1`: `A1` and `A2` shared strings in its rows, and three more `t="s"` cells Excel does not
/// read as cells: in an `extLst`, and in both branches of an `mc:AlternateContent` inside it (a
/// worksheet-level `mc:AlternateContent` blocks `copy_sheet`).
fn stray_shared_base() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.add_sheet("Sheet2", 1).unwrap();
    {
        let mut ws = wb.worksheet_by_name("Sheet1").unwrap();
        ws.cell_mut(0, 0).unwrap().set_string("h").unwrap();
        ws.cell_mut(1, 0).unwrap().set_string("k").unwrap();
    }
    // no `r` attributes: `copy_sheet` refuses references it cannot rewrite in an unknown `ext`
    let stray = r#"<row><c t="s"><v>0</v></c></row>"#;
    let tail = format!(
        r#"<extLst><ext uri="{{00000000-0000-0000-0000-000000000721}}"><c t="s"><v>1</v></c><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" Requires="x14">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent></ext></extLst></worksheet>"#,
        stray, stray
    );
    rezip_replace(&wb.to_bytes().unwrap(), "xl/worksheets/sheet1.xml", "</worksheet>", &tail)
}

fn sst_count(bytes: &[u8]) -> u64 {
    let xml = part(bytes, "xl/sharedStrings.xml");
    let doc = ooxml_core::XmlDocument::parse(xml.as_bytes()).unwrap();
    doc.root().attr(ooxml_core::QName::new("", "count")).unwrap().parse().unwrap()
}

/// #721: the running `t="s"` count (the text scan and the tree walk) and the sst compaction's
/// recount both take `sheetData/row/c` only; a copy then a string write on `Sheet2` saves (the Journal and
/// the sequential `Workbook`, `check`) with `sst/@count` 5 (2 + the copy's 2 + 1), the stray
/// cells left out; the export to inline strings still refuses the stray cells.
#[test]
fn shared_cells_outside_rows_are_not_counted() {
    let base = stray_shared_base();
    let xml = part(&base, "xl/worksheets/sheet1.xml");
    let scan = crate::registry::scan_sheet(xml.as_bytes()).unwrap();
    assert_eq!((scan.ts_shared(), scan.ts_shared_elsewhere()), (2, 3));
    assert_eq!(crate::registry::shared_in_tree(&ooxml_core::XmlDocument::parse(xml.as_bytes()).unwrap()).unwrap(), 2);
    // on `Sheet2` (index 2 after the copy): a cell write on `Sheet1` refuses its `extLst` rows
    let string = OpInput::ts_new(2, OpKind::Cell { at: at("B1"), call: CellCall::String("new".into()) });
    let out = check(&base, &[copy(0, "Copy", 1), string.clone()]);
    assert_eq!(sst_count(&out), 5, "{}", part(&out, "xl/sharedStrings.xml"));
    let mut j = Journal::open(base.clone()).unwrap();
    j.append(Api::Native, copy(0, "Copy", 1)).unwrap();
    assert_eq!(sst_count(&j.save().unwrap()), 4);
    let mut wb = Workbook::from_bytes(base.clone()).unwrap();
    wb.copy_sheet(crate::SheetRef::Index(0), "Copy", 1).unwrap();
    assert_eq!(sst_count(&wb.to_bytes().unwrap()), 4);
    let e = wb.to_bytes_with_string_storage(false, false, None, None).unwrap_err();
    assert!(e.to_string().contains("outside sheetData/row"), "{e}");
}

/// #721 M1 (PR #733 round 1): removing a validation that holds a stray `t="s"` cell, then a
/// string write on `Sheet2`: the sst activation's count from the edits (the memo) is the scan's
/// (`VERIFY_SST_SCAN`), and `sst/@count` is 3 (the rows' 2 and the new one).
#[test]
fn removing_a_stray_shared_cell_keeps_the_count() {
    let base = rezip_replace(
        &stray_shared_base(),
        "xl/worksheets/sheet1.xml",
        "<extLst>",
        r#"<dataValidations count="1"><dataValidation type="whole" sqref="C1"><formula1>1</formula1><c t="s"><v>0</v></c></dataValidation></dataValidations><extLst>"#,
    );
    let string = OpInput::ts_new(1, OpKind::Cell { at: at("B1"), call: CellCall::String("new".into()) });
    let out = check(&base, &[super::barrier::barrier(0, Some("C1"), crate::lib_journal::op::BarrierCall::RemoveValidation), string]);
    assert_eq!(sst_count(&out), 3);
    assert!(!part(&out, "xl/worksheets/sheet1.xml").contains("dataValidation"));
}

/// #734 m1: the string registry active before the copy (a string on `Sheet2`), then a copy of a
/// source with `t="s"` cells off `sheetData/row`: the copy keeps the registry, its `refs` raised
/// by the copy's row cells only, and `VERIFY_COPY_KEEP` compares it with a fresh activation. The
/// next string write and the save follow: `sst/@count` 6 (the rows' 2, `B2`, the copy's 2, `B3`).
#[test]
fn a_copy_with_the_registry_active_keeps_the_row_refs() {
    let base = stray_shared_base();
    let string = |a1: &str| OpInput::ts_new(1, OpKind::Cell { at: at(a1), call: CellCall::String(a1.into()) });
    let mut wb = Workbook::from_bytes(base.clone()).unwrap();
    wb.worksheet_by_name("Sheet2").unwrap().cell_mut(1, 1).unwrap().set_string("B2").unwrap();
    assert!(wb.ts_registries().ts_strings().is_some(), "the write activated the string registry");
    wb.copy_sheet(crate::SheetRef::Index(0), "Copy", 2).unwrap();
    let refs = wb.ts_registries().ts_strings().as_ref().expect("the copy keeps the string registry").ts_refs();
    assert_eq!(refs, 5);
    wb.worksheet_by_name("Sheet2").unwrap().cell_mut(2, 1).unwrap().set_string("B3").unwrap();
    assert_eq!(sst_count(&wb.to_bytes().unwrap()), 6);
    let out = check(&base, &[string("B2"), copy(0, "Copy", 2), string("B3")]);
    assert_eq!(sst_count(&out), 6);
}

/// #735: a copy of `Sheet1` with its thread on `B2`, the thread's removal from `Sheet1`, then
/// a delete of column A on `Sheet1`. The Journal accepts the delete (the thread is gone); the
/// probe replays no barrier, so it refuses it, and there is no Base for the copy's cells: the
/// case is held to P (`Pair::finish` skips the cell-level predicates and counts it) instead of
/// judging the copy's kept `A5` cache against a Base without the copy.
#[test]
fn a_copy_whose_probe_refuses_a_later_structural_op_is_held_to_p() {
    let mut p = Pair::new(&super::barrier2::thread_base());
    p.step(copy(0, "Cp", 2)).unwrap();
    p.step(super::barrier2::cell_call("B2", crate::lib_journal::op::BarrierCall::RemoveCommentThread)).unwrap();
    p.step_structural(super::model::StructOp { sheet: 0, axis: super::model::Axis::Col, insert: false, at: 0, count: 1 }).unwrap();
    assert!(p.probe().1, "the probe refuses the delete");
    let held = super::held_to_p();
    p.finish();
    assert_eq!(super::held_to_p(), held + 1);
}

/// #792: a Base with a copy of formula cells meets the calcChain and flag clauses against itself,
/// so oracle 1 compares them on such a case instead of waiving them.
#[test]
fn a_base_with_copied_formulas_waives_no_clause() {
    let mut p = Pair::new(&super::fixtures::oracle_workbook("A1:C5"));
    p.step(copy(1, "Cp", 2)).expect("the copy is accepted");
    let base = p.base_doc().expect("the probe accepts the copy");
    assert_eq!(predicates::check_docs(&base, &base, &SideRecord::new(Who::Journal)), Ok(Vec::new()));
    assert!(base.formula_cells(true).len() > base.formula_set().len(), "the copy holds formulas");
    p.finish();
}

/// PR #816 M1: a calcChain kept after a copy of formula cells is caught by the formula set
/// alone (no structural record), as on main: the Base's side leaves the copies out.
#[test]
fn a_calc_chain_kept_after_a_copy_of_formulas_is_caught() {
    let mut p = Pair::new(&super::fixtures::oracle_workbook("A1:C5"));
    p.step(copy(1, "Cp", 2)).expect("the copy is accepted");
    let mut out = Doc::of_model(&p.finish().seq, &p.model);
    assert!(out.calc_chain.is_none(), "the copy removes calcChain");
    out.calc_chain = Doc::of(&p.base).calc_chain;
    assert!(out.calc_chain.is_some(), "the fixture has a calcChain");
    let base = p.base_doc().expect("the probe accepts the copy");
    let e = predicates::p_calc_chain(&base, &out, &SideRecord::new(Who::Sequential)).unwrap_err();
    assert!(e.contains("formula-cell set changed"), "{e}");
}

/// PR #816 m1: oracle 1 judges `cache/flag` on a case with a copy, apart from what the product
/// does: the copy's `A1` with its `<v>` taken out by hand is an unwritten strip without the flag.
/// A write on the source after the copy does not make the copy's cell written.
#[test]
fn the_flag_clause_is_judged_on_a_copy() {
    let source_a1 = OpInput::ts_new(1, OpKind::Cell { at: CellIndex { row: 0, col: 0 }, call: CellCall::Formula("1+1".into()) });
    for after in [None, Some(source_a1)] {
        let mut p = Pair::new(&super::fixtures::oracle_workbook("A1:C5"));
        p.step(copy(1, "Cp", 2)).expect("the copy is accepted");
        if let Some(op) = after.clone() {
            p.step(op).expect("the write is accepted");
        }
        let seq = p.finish().seq;
        let wb = Workbook::from_bytes(seq.clone()).unwrap();
        let part = wb.ts_sheets()[wb.sheet_index("Cp").unwrap()].ts_part().clone().unwrap();
        let edited = rezip_replace(&seq, part.trim_start_matches('/'), "<f>Sheet1!A1+1</f><v>2</v>", "<f>Sheet1!A1+1</f>");
        let base = p.base_doc().expect("the probe accepts the copy");
        let e = predicates::check_side_with(&base, &edited, &p.seq_rec, &p.model).unwrap_err();
        assert!(e.starts_with("[cache/flag]") && e.contains("unwritten strip true"), "{after:?}: {e}");
    }
}
