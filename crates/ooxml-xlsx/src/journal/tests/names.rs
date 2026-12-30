//! Defined names and print references as Journal ops (ADR-0031 §3, unit N): the epoch, the
//! scope by sheet id, the record, the no-op rule, the narrowed rebuild, the save's outcome,
//! refusals, and the mutants `NameNoEpoch`, `NameScopeByIndex`, `NameCalcDropped`.

use super::commit::run_ops;
use super::fixed::rezip_replace;
use super::fixtures::{oracle_workbook, position_workbook_flat};
use super::sheets::{mv, ren};
use super::*;
use crate::journal::ids::Epoch;
use crate::journal::op::{BarrierCall, NameCall, NameEdit};
use crate::journal::sheets::SheetMutant;
use crate::workbook::NARROWED;

/// The rebuilds run so far: the narrowed ones (reused, not) and the whole ones.
fn rebuilds() -> ((u32, u32), u32) {
    (NARROWED.with(std::cell::Cell::get), crate::read_counts::get()[crate::read_counts::Read::WholeLoad as usize])
}

pub(super) fn set(name: &str, formula: &str, scope: Option<usize>) -> OpInput {
    OpInput {
        sheet: 0,
        kind: OpKind::Names(NameCall::Set {
            edits: vec![NameEdit { name: name.into(), formula: formula.into(), scope, comment: None, hidden: None, clear_comment: false }],
        }),
    }
}

pub(super) fn prints(sheet: usize, titles: bool, formulas: &[&str]) -> OpInput {
    OpInput {
        sheet,
        kind: OpKind::Names(NameCall::PrintRefs { titles, formulas: formulas.iter().map(|&f| f.to_owned()).collect() }),
    }
}

fn part(bytes: &[u8], name: &str) -> String {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pkg.read_part(name).unwrap().to_vec()).unwrap()
}

fn sheet1(bytes: &[u8]) -> String {
    part(bytes, "xl/worksheets/sheet1.xml")
}

/// The `<c>` element of `a1` in `xml`.
fn cell_xml(xml: &str, a1: &str) -> String {
    let start = xml.find(&format!(r#"<c r="{a1}""#)).unwrap_or_else(|| panic!("no {a1}"));
    let end = start + xml[start..].find("</c>").map_or_else(|| xml[start..].find("/>").unwrap() + 2, |e| e + 4);
    xml[start..end].to_owned()
}

/// The Journal over `base` after `ops` (with `m`), saved: the output, and asserts that the
/// save took outcome 1 (rebased, not the full rebuild; ADR-0029).
fn save_with(base: &[u8], ops: &[OpInput], m: Option<SheetMutant>) -> Vec<u8> {
    let mut j = Journal::open(base.to_vec()).unwrap();
    j.sheet_mutant = m;
    run_ops(&mut j, ops);
    let (rebased, full) = (super::rebase::outcomes(), super::rebase::full_outcomes());
    let out = j.save().unwrap();
    assert_eq!(super::rebase::outcomes(), rebased + 1, "the save is rebased");
    assert_eq!(super::rebase::full_outcomes(), full, "outcome 1: no full rebuild");
    out
}

/// Oracle 1 (P, the cache and changed-set predicates) and the live save's outcome.
fn check(base: &[u8], ops: &[OpInput]) -> Vec<u8> {
    run(base, ops.to_vec()).finish_live();
    save_with(base, ops, None)
}

/// Replay rebuilds the shadow byte for byte, and its `calcs` (oracle 12).
fn replays(base: &[u8], ops: &[OpInput], m: Option<SheetMutant>) -> bool {
    let mut j = Journal::open(base.to_vec()).unwrap();
    j.sheet_mutant = m;
    run_ops(&mut j, ops);
    let before = (j.shadow().to_bytes().unwrap(), j.calcs.clone());
    j.rebuild().unwrap();
    before == (j.shadow().to_bytes().unwrap(), j.calcs.clone())
}

// ---------------------------------------------------------------- round 9 M1 (§3 "Class and epoch")

/// `C4 = SUM(MyRange)` (cache 9), written to 9, `MyRange` redefined, written back: the name op
/// closes the epoch, so the write-back is a formula written without a cache, as sequentially.
fn m1_ops() -> Vec<OpInput> {
    vec![num("C4", 9.0), set("MyRange", "Sheet1!$A$1:$A$2", None), formula("C4", "SUM(MyRange)")]
}

#[test]
fn round_9_m1_a_name_edit_closes_the_epoch() {
    let base = position_workbook_flat();
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &m1_ops()[..1]);
    assert_eq!(j.open_snapshots(), 1);
    run_ops(&mut j, &m1_ops()[1..2]);
    assert_eq!((j.open_snapshots(), j.epoch), (0, Epoch(1)), "every snapshot closed, the epoch bumped");
    assert_eq!(super::barrier::barrier_seqs(&j), vec![2], "the name op is keyed `Key::Barrier(seq)` (§2.2)");
    assert!(j.carried.contains_key(&j.cell_key(0, at("C4"))), "the changed cell is carried");
    let out = check(&base, &m1_ops());
    assert_eq!(cell_xml(&sheet1(&out), "C4"), r#"<c r="C4"><f>SUM(MyRange)</f></c>"#);
}

#[test]
fn mutant_name_no_epoch_restores_a_stale_cache() {
    let out = save_with(&position_workbook_flat(), &m1_ops(), Some(SheetMutant::NameNoEpoch));
    assert!(cell_xml(&sheet1(&out), "C4").contains("<v>9</v>"), "the mutant keeps the Base cache");
}

/// The `_FilterDatabase` variant (ADR-0031 Q5): `set_autofilter` (a barrier, no epoch) redefines
/// `_xlnm._FilterDatabase`, which `C4` reads; `C4` is overwritten and written back across it.
#[test]
fn round_9_m1_filter_database_variant() {
    let base = filter_database_base();
    let ops = vec![
        num("C4", 9.0),
        super::barrier::barrier(0, Some("A1:A5"), BarrierCall::SetAutofilter),
        formula("C4", "ROWS(_xlnm._FilterDatabase)"),
    ];
    let out = check(&base, &ops);
    assert!(!cell_xml(&sheet1(&out), "C4").contains("<v>"), "{}", cell_xml(&sheet1(&out), "C4"));
    // the barrier closes the epoch now; before N it did not, and R2 restored the Base cache
    let out = save_with(&base, &ops, Some(SheetMutant::AutofilterNoEpoch));
    assert!(cell_xml(&sheet1(&out), "C4").contains("<v>3</v>"), "the mutant keeps the stale cache");
}

/// A `set_autofilter` that stages nothing (the same range again) keeps the epoch, as a name
/// no-op does (§2.5): `C4` written back across it restores the Base cache, and oracle 1 holds.
#[test]
fn a_set_autofilter_that_stages_nothing_keeps_the_epoch() {
    let base = position_workbook_flat();
    let filter = || super::barrier::barrier(0, Some("A1:A5"), BarrierCall::SetAutofilter);
    let ops = vec![filter(), num("C4", 9.0), filter(), formula("C4", "SUM(MyRange)")];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops[..1]);
    assert_eq!(j.epoch, Epoch(1), "a staged call closes the epoch");
    run_ops(&mut j, &ops[1..3]);
    assert_eq!((j.open_snapshots(), j.epoch), (1, Epoch(1)), "the no-op closes nothing");
    let out = check(&base, &ops);
    assert_eq!(cell_xml(&sheet1(&out), "C4"), r#"<c r="C4"><f>SUM(MyRange)</f><v>9</v></c>"#);
    assert!(replays(&base, &ops, None));
}

fn filter_database_base() -> Vec<u8> {
    let base = rezip_replace(
        &position_workbook_flat(),
        "xl/worksheets/sheet1.xml",
        "<f>SUM(MyRange)</f><v>9</v>",
        "<f>ROWS(_xlnm._FilterDatabase)</f><v>3</v>",
    );
    rezip_replace(
        &base,
        "xl/workbook.xml",
        "<definedNames>",
        r#"<definedNames><definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Sheet1!$A$1:$A$3</definedName>"#,
    )
}

// ---------------------------------------------------------------- the scope by id (§2.3)

/// `Loc` local to `Sheet1` after `Sheet2` moved before it, then `Sheet1` moved back: the replay
/// resolves the logged id, not the position.
fn moved_ops() -> Vec<OpInput> {
    vec![mv(1, 0), set("Loc", "Sheet1!$A$1", Some(1)), prints(1, false, &["Sheet1!$A$1:$B$2"]), mv(1, 0), num("A1", 5.0)]
}

#[test]
fn a_local_name_and_a_print_reference_follow_their_sheet_through_moves_and_replay() {
    let base = oracle_workbook("A1:C5");
    assert!(replays(&base, &moved_ops(), None));
    let out = check(&base, &moved_ops());
    let wb = part(&out, "xl/workbook.xml");
    assert!(wb.contains(r#"<definedName name="Loc" localSheetId="0">Sheet1!$A$1</definedName>"#), "{wb}");
    assert!(wb.contains(r#"<definedName name="_xlnm.Print_Area" localSheetId="0">Sheet1!$A$1:$B$2</definedName>"#), "{wb}");
    // a move after the op, too
    let after = vec![set("Loc", "Sheet2!$A$1", Some(1)), mv(1, 0), num("A1", 5.0)];
    assert!(replays(&base, &after, None));
    check(&base, &after);
}

#[test]
fn mutant_name_scope_by_index_replays_onto_another_sheet() {
    // killed by the replay's own check (the op is not logged as it was) or by the bytes
    let r = std::panic::catch_unwind(|| replays(&oracle_workbook("A1:C5"), &moved_ops(), Some(SheetMutant::NameScopeByIndex)));
    assert!(!matches!(r, Ok(true)), "the mutant replays the same");
}

/// A print reference on a sheet that is then renamed: the shadow rewrites the text, replay and
/// truncation reproduce it.
#[test]
fn a_print_reference_on_a_renamed_sheet() {
    let base = oracle_workbook("A1:C5");
    let ops = vec![prints(1, true, &["Sheet2!$1:$1"]), ren("Sheet2", "Data"), num("A1", 4.0)];
    assert!(replays(&base, &ops, None));
    let out = check(&base, &ops);
    let wb = part(&out, "xl/workbook.xml");
    assert!(wb.contains(r#"<definedName name="_xlnm.Print_Titles" localSheetId="1">Data!$1:$1</definedName>"#), "{wb}");
    // truncate to before the print reference: replayed without it
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    j.truncate(0).unwrap();
    assert_eq!(j.shadow().to_bytes().unwrap(), Journal::open(base).unwrap().shadow().to_bytes().unwrap());
}

// ---------------------------------------------------------------- the record (§2.4)

/// `C3 = SUM(NewN)` with a cache, `NewN` undefined; the session creates `NewN`: the setter's
/// `invalidate` strips `C3`, and only the op's record carries that strip to the save.
fn new_name_base() -> Vec<u8> {
    rezip_replace(&position_workbook_flat(), "xl/worksheets/sheet1.xml", "<f>SUM(8:8)</f><v>4</v>", "<f>SUM(NewN)</f><v>4</v>")
}

#[test]
fn a_name_created_that_a_formula_already_uses_strips_it() {
    let ops = vec![set("NewN", "Sheet1!$A$1:$A$2", None)];
    let mut j = Journal::open(new_name_base()).unwrap();
    run_ops(&mut j, &ops);
    assert!(j.calcs.contains_key(&1), "the op's record is kept by seq");
    let out = check(&new_name_base(), &ops);
    assert_eq!(cell_xml(&sheet1(&out), "C3"), r#"<c r="C3"><f>SUM(NewN)</f></c>"#);
}

#[test]
fn mutant_name_calc_dropped_keeps_the_stale_cache() {
    let ops = vec![set("NewN", "Sheet1!$A$1:$A$2", None)];
    let out = save_with(&new_name_base(), &ops, Some(SheetMutant::NameCalcDropped));
    assert!(cell_xml(&sheet1(&out), "C3").contains("<v>4</v>"), "the mutant keeps the cache");
}

/// #628: `C3 = ROWS(Print_Area)` with a cache. A print-reference op strips it as a name edit
/// does; the record carries the strip to the read mask and the save.
fn print_area_base() -> Vec<u8> {
    rezip_replace(&position_workbook_flat(), "xl/worksheets/sheet1.xml", "<f>SUM(8:8)</f><v>4</v>", "<f>ROWS(Print_Area)</f><v>4</v>")
}

#[test]
fn a_print_reference_op_strips_a_formula_that_reads_it() {
    for ops in [
        vec![prints(0, false, &["Sheet1!$A$1:$A$2"])],
        vec![num("C3", 9.0), prints(0, true, &["Sheet1!$1:$1"]), formula("C3", "ROWS(Print_Area)")],
    ] {
        let mut j = Journal::open(print_area_base()).unwrap();
        run_ops(&mut j, &ops);
        let seq = if ops.len() == 1 { 1 } else { 2 };
        assert!(j.calcs.contains_key(&seq), "{ops:?}: the op's record is kept by seq");
        let read = j.read_range(0, crate::CellRange::parse("C3").unwrap(), &crate::ReadOptions::default()).unwrap();
        assert_eq!(read.cells[0].value, crate::ReadValue::Blank, "{ops:?}: the pending strip is masked");
        let out = check(&print_area_base(), &ops);
        assert_eq!(cell_xml(&sheet1(&out), "C3"), r#"<c r="C3"><f>ROWS(Print_Area)</f></c>"#, "{ops:?}");
        assert!(replays(&print_area_base(), &ops, None), "{ops:?}");
    }
}

/// #628 M2: under iterative calculation the strip would refuse, so the op keeps the reader's
/// cache and leaves no record, as the sequential call does (oracle 1, oracle 12).
#[test]
fn a_print_reference_op_under_iteration_changes_only_the_definition() {
    let base = rezip_replace(&print_area_base(), "xl/workbook.xml", r#"<calcPr calcId="191029"/>"#, r#"<calcPr calcId="191029" iterate="1"/>"#);
    for ops in [vec![prints(0, false, &["Sheet1!$A$1:$A$2"])], vec![prints(0, false, &["Sheet1!$A$1:$A$2"]), prints(0, true, &["Sheet1!$1:$1"])]] {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &ops);
        assert!(j.calcs.is_empty(), "{ops:?}: no record");
        let out = check(&base, &ops);
        assert!(cell_xml(&sheet1(&out), "C3").contains("<v>4</v>"), "{ops:?}: the cache stays");
        assert!(!part(&out, "xl/workbook.xml").contains("fullCalcOnLoad"), "{ops:?}");
        assert!(replays(&base, &ops, None), "{ops:?}");
    }
}

/// #628 review round 2, m2: an `Everything` formula that names no print reference
/// (`INDIRECT`) keeps the call off the no-reader shortcut once the graph is built: its record
/// asks for `fullCalcOnLoad`. (A formula written after the graph is built has no cache to
/// strip, so the record is what tells the shortcut's check apart.)
#[test]
fn a_print_reference_op_with_an_everything_formula_records_a_full_calc() {
    let base = position_workbook_flat();
    let ops = vec![num("C5", 9.0), formula("C3", r#"INDIRECT("A1")"#), prints(0, false, &["Sheet1!$A$1:$A$2"])];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    assert!(j.calcs[&3].needs_full_calc, "{:?}", j.calcs);
    let out = check(&base, &ops);
    assert!(part(&out, "xl/workbook.xml").contains("fullCalcOnLoad"));
    assert!(replays(&base, &ops, None));
}

#[test]
fn mutant_name_calc_dropped_keeps_a_print_area_readers_cache() {
    let ops = vec![prints(0, false, &["Sheet1!$A$1:$A$2"])];
    let out = save_with(&print_area_base(), &ops, Some(SheetMutant::NameCalcDropped));
    assert!(cell_xml(&sheet1(&out), "C3").contains("<v>4</v>"), "the mutant keeps the cache");
}

/// A redefinition strips `ROWS(MyRange)` and `SUM(MyRange)`; a batch, a removal of an unused
/// name, a local name shadowing a global one, and print references, each against oracle 1.
#[test]
fn name_ops_equal_the_sequential_calls() {
    let base = position_workbook_flat();
    let batch = OpInput {
        sheet: 0,
        kind: OpKind::Names(NameCall::Set {
            edits: vec![
                NameEdit { name: "Nn".into(), formula: "7".into(), scope: None, comment: Some("c".into()), hidden: None, clear_comment: false },
                NameEdit { name: "MyRange".into(), formula: "Sheet1!$A$1:$A$5".into(), scope: Some(0), comment: None, hidden: None, clear_comment: false },
            ],
        }),
    };
    for ops in [
        vec![set("MyRange", "Sheet1!$A$1:$A$2", None)],
        vec![num("A2", 7.0), set("MyRange", "Sheet1!$A$1:$A$2", None), num("A1", 3.0)],
        vec![batch],
        vec![set("Nn", "1", None), set("Nn", "", None)],
        vec![prints(0, false, &["Sheet1!$A$1:$C$4"]), prints(0, false, &[])],
        vec![prints(1, true, &["Sheet2!$1:$1"]), set("MyRange", "Sheet2!$A$1:$A$2", None), num("A2", 1.0)],
    ] {
        assert!(replays(&base, &ops, None), "{ops:?}");
        check(&base, &ops);
    }
}

// ---------------------------------------------------------------- no-op calls (§2.5)

#[test]
fn an_identical_edit_is_not_logged() {
    let base = position_workbook_flat();
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &[prints(0, false, &["Sheet1!$A$1:$B$2"]), num("A1", 2.0)]);
    let (seq, len, bytes, epoch) = (j.current_seq(), j.log().len(), j.shadow().to_bytes().unwrap(), j.epoch);
    let taken = rebuilds();
    for op in [
        set("MyRange", "Sheet1!$A$2:$A$4", None),
        set("myrange", "Sheet1!$A$2:$A$4", None),
        set("Gone", "", None),
        prints(0, false, &["Sheet1!$A$1:$B$2"]),
        prints(1, true, &[]),
    ] {
        assert_eq!(j.append(Api::Native, op.clone()).unwrap(), seq, "{op:?}");
        assert_eq!((j.current_seq(), j.log().len(), j.epoch), (seq, len, epoch), "{op:?}: not logged");
        assert_eq!(j.open_snapshots(), 1, "{op:?}: no snapshot closed");
    }
    assert!(j.shadow().to_bytes().unwrap() == bytes);
    assert_eq!(rebuilds(), taken, "no rebuild ran");
}

// ---------------------------------------------------------------- the narrowed rebuild (§3 "Rebuild")

#[test]
fn a_name_op_takes_the_narrowed_rebuild_once() {
    for op in [set("MyRange", "Sheet1!$A$1:$A$2", None), set("Nn", "Sheet2!$A$1", Some(1)), prints(0, true, &["Sheet1!$1:$2"])] {
        let mut j = Journal::open(position_workbook_flat()).unwrap();
        let before = NARROWED.with(std::cell::Cell::get);
        run_ops(&mut j, std::slice::from_ref(&op));
        let after = NARROWED.with(std::cell::Cell::get);
        assert_eq!(super::barrier::barrier_seqs(&j), vec![1], "{op:?}: keyed `Key::Barrier(seq)`");
        assert_eq!((after.0 - before.0, after.1 - before.1), (1, 0), "{op:?}: the narrowed rebuild, taken once");
    }
}

// ---------------------------------------------------------------- refusals (Err => byte-identical)

#[test]
fn a_refused_name_op_changes_nothing() {
    let base = position_workbook_flat();
    let validated = OpInput {
        sheet: 0,
        kind: OpKind::Barrier { range: Some("E1".into()), call: BarrierCall::AddValidation(crate::Validation::custom("SUM(MyRange)>0")) },
    };
    for (what, op) in [
        ("an invalid new name", set("1bad", "1", None)),
        ("a scope outside the workbook", set("Nn", "1", Some(2))),
        ("a name used outside the census", set("MyRange", "Sheet1!$A$1", None)),
        ("print references on a missing sheet", prints(5, false, &["Sheet1!$A$1"])),
    ] {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &[num("A1", 2.0), validated.clone()]);
        let fp = (j.shadow().to_bytes().unwrap(), j.current_seq(), j.keys().clone(), j.open_snapshots(), j.epoch, j.calcs.clone());
        let taken = rebuilds();
        let e = j.append(Api::Native, op.clone()).expect_err(what);
        assert!(matches!(e, JournalError::Op(_)), "{what}: {e:?}");
        // the Python binding tells a scope past the sheets by this kind alone (#643): it is the
        // only batch-level `InvalidArgument` the call returns
        let batch_level = matches!(e, JournalError::Op(crate::Error::InvalidArgument { cell: None, .. }));
        assert_eq!(batch_level, what == "a scope outside the workbook", "{what}: {e:?}");
        let after = (j.shadow().to_bytes().unwrap(), j.current_seq(), j.keys().clone(), j.open_snapshots(), j.epoch, j.calcs.clone());
        assert!(after == fp, "{what}: the Journal changed");
        assert_eq!(rebuilds(), taken, "{what}: no rebuild ran");
        // and the sequential call refuses the same way (oracle 1)
        let mut p = Pair::new(&base);
        p.step(num("A1", 2.0)).unwrap();
        p.step(validated.clone()).unwrap();
        assert!(p.step(op).is_err(), "{what}");
    }
}

// ---------------------------------------------------------------- faults (§3 "Replay")

/// A fault inside a name op (a global name, a local one, print references; at each of the four
/// steps of the review's probe) is undone by replay:
/// `Internal` at seq n+1, the Journal not broken and equal to its never-failed twin, and the
/// same op appended again takes the same seq.
#[cfg(feature = "fault-injection")]
#[test]
fn a_fault_in_a_name_op_is_undone_by_replay() {
    use crate::journal::replay::tests::{feed, same, twin};
    use crate::workbook::ApplyStep;
    let base = position_workbook_flat();
    let prefix = vec![num("A1", 2.0), set("Nn", "1", None)];
    let mut reached = Vec::new();
    for (which, op) in [set("MyRange", "Sheet1!$A$1:$A$2", None), set("Loc", "Sheet2!$A$1", Some(1)), prints(1, true, &["Sheet2!$1:$1"])].into_iter().enumerate() {
        for step in [ApplyStep::StructuralApply, ApplyStep::StructuralRebuild, ApplyStep::Strip, ApplyStep::Registry] {
            let mut j = Journal::open(base.clone()).unwrap();
            let ok = feed(&mut j, &prefix);
            let n = ok.len() as u64;
            j.shadow_mut().inject_apply_failure(step);
            let Err(JournalError::Internal { seq, .. }) = j.append(Api::Native, op.clone()) else { continue };
            reached.push((which, step));
            assert_eq!(seq, n + 1, "{op:?} at {step:?}");
            assert!(!j.broken, "{op:?} at {step:?}");
            let mut t = twin(&base, &ok);
            same(&mut j, &mut t);
            assert_eq!(j.append(Api::Native, op.clone()).unwrap(), n + 1, "{op:?} at {step:?}");
            t.append(Api::Native, op.clone()).unwrap();
            same(&mut j, &mut t);
            assert!(j.shadow().to_bytes().unwrap() == t.shadow().to_bytes().unwrap(), "{op:?} at {step:?}");
        }
    }
    // `Strip` and `Registry` are fault points of the cell path only: a name op passes neither
    let on_path = [ApplyStep::StructuralApply, ApplyStep::StructuralRebuild];
    assert_eq!(reached, (0..3).flat_map(|w| on_path.map(|s| (w, s))).collect::<Vec<_>>());
}
