//! Tab colour as a Journal barrier op (ADR-0031 §4, unit T): the sheet by id, no epoch, the
//! no-op rule, the narrowed rebuild with the tab-only sheet not touched (views-only), the save's
//! outcome, the style registry, refusals, faults, and the mutants `TabColorByIndex`,
//! `TabColorNoOpLogged` and `TAB_COLOR_TOUCHED`.

use super::barrier2::on;
use super::commit::run_ops;
use super::fixtures::oracle_workbook;
use super::sheets::{chart_over, mv};
use super::*;
use crate::lib_journal::ids::Epoch;
use crate::lib_journal::op::BarrierCall;
use crate::lib_journal::sheets::SheetMutant;
use crate::rebase::VIEWS_REBASED;
use crate::workbook::NARROWED;

const GREEN: &[(&str, &str)] = &[("rgb", "FF00FF00")];
const RED: &[(&str, &str)] = &[("rgb", "FFFF0000")];

pub(super) fn tab(sheet: usize, attributes: &[(&str, &str)]) -> OpInput {
    on(sheet, BarrierCall::SetTabColor(attributes.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect()))
}

/// The rebuilds run so far: the narrowed ones (reused, not) and the whole ones.
fn rebuilds() -> ((u32, u32), u32) {
    (NARROWED.with(std::cell::Cell::get), crate::read_counts::get()[crate::read_counts::Read::WholeLoad as usize])
}

fn part(bytes: &[u8], name: &str) -> String {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pkg.read_part(name).unwrap().to_vec()).unwrap()
}

/// The Journal over `base` after `ops` (with `m`), saved: the output; asserts outcome 1 of
/// ADR-0029 (no full rebuild) and how many views-only sheets the rebase took as edited.
fn save_with(base: &[u8], ops: &[OpInput], m: Option<SheetMutant>, views: u32) -> Vec<u8> {
    let mut j = Journal::open(base.to_vec()).unwrap();
    *j.ts_sheet_mutant_mut() = m;
    run_ops(&mut j, ops);
    let (full, taken) = (super::rebase::full_outcomes(), VIEWS_REBASED.get());
    let out = j.save().unwrap();
    assert_eq!(super::rebase::full_outcomes(), full, "outcome 1: no full rebuild");
    assert_eq!(VIEWS_REBASED.get() - taken, views, "views-only sheets the save took as edited");
    out
}

/// Oracle 1 (P, the cache and changed-set predicates) and the live save.
fn check(base: &[u8], ops: &[OpInput], views: u32) -> Vec<u8> {
    run(base, ops.to_vec()).finish_live();
    save_with(base, ops, None, views)
}

/// Replay rebuilds the shadow byte for byte (oracle 12).
fn replays(base: &[u8], ops: &[OpInput], m: Option<SheetMutant>) -> bool {
    let mut j = Journal::open(base.to_vec()).unwrap();
    *j.ts_sheet_mutant_mut() = m;
    run_ops(&mut j, ops);
    let before = j.shadow().to_bytes().unwrap();
    j.rebuild().unwrap();
    before == j.shadow().to_bytes().unwrap()
}

// ---------------------------------------------------------------- the sheet by id (§2.3)

/// `Sheet2` moved before `Sheet1`, then `Sheet1` (now at 1) coloured, then moved back: the
/// replay resolves the logged id, not the position.
fn moved_ops() -> Vec<OpInput> {
    vec![mv(1, 0), tab(1, GREEN), mv(1, 0), num("A1", 5.0)]
}

#[test]
fn a_tab_colour_follows_its_sheet_through_moves_and_replay() {
    let base = oracle_workbook("A1:C5");
    assert!(replays(&base, &moved_ops(), None));
    // the moves after the colour keep `Sheet1`'s tab-only tree, so the save takes it as edited
    // (ADR-0032 G3: a rebuild no longer drops the record; it was 0)
    let out = check(&base, &moved_ops(), 1);
    assert!(part(&out, "xl/worksheets/sheet1.xml").contains(r#"<tabColor rgb="FF00FF00"/>"#));
    assert!(!part(&out, "xl/worksheets/sheet2.xml").contains("tabColor"));
    // a move after the op, and a truncate to before the colour
    let after = vec![tab(1, RED), mv(1, 0), num("A1", 5.0)];
    assert!(replays(&base, &after, None));
    check(&base, &after, 1);
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &after);
    j.truncate(0).unwrap();
    assert!(j.shadow().to_bytes().unwrap() == Journal::open(base).unwrap().shadow().to_bytes().unwrap());
}

#[test]
fn mutant_tab_color_by_index_replays_onto_another_sheet() {
    let r = std::panic::catch_unwind(|| replays(&oracle_workbook("A1:C5"), &moved_ops(), Some(SheetMutant::TabColorByIndex)));
    assert!(!matches!(r, Ok(true)), "the mutant replays the same");
}

// ---------------------------------------------------------------- the save and the rebuild (§4)

/// A colour on `Sheet1` between writes: a barrier (no epoch, the open snapshot stays), keyed by
/// its seq, the narrowed rebuild taken once, `Sheet1` views-only; the save is outcome 1 and takes
/// the sheet as edited.
#[test]
fn a_tab_colour_is_a_barrier_and_its_save_takes_the_views_only_rule() {
    let base = oracle_workbook("A1:C5");
    let ops = vec![num("A2", 4.0), tab(0, GREEN), num("A3", 5.0)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops[..1]);
    let before = NARROWED.with(std::cell::Cell::get);
    run_ops(&mut j, &ops[1..2]);
    let after = NARROWED.with(std::cell::Cell::get);
    assert_eq!((after.0 - before.0, after.1 - before.1), (1, 0), "the narrowed rebuild, taken once");
    assert_eq!((j.open_snapshots(), j.ts_epoch()), (1, Epoch::new(0)), "no epoch: the snapshot stays open");
    assert_eq!(super::barrier::barrier_seqs(&j), vec![2], "keyed `Key::Barrier(seq)`");
    assert!(!j.ts_calcs().contains_key(&2), "no record");
    assert!(j.ts_shadow().views_only_original("xl/worksheets/sheet1.xml"), "the tab-only sheet is views-only");
    let out = check(&base, &ops, 1);
    assert!(part(&out, "xl/worksheets/sheet1.xml").contains(r#"<sheetPr><tabColor rgb="FF00FF00"/></sheetPr>"#));
    // two coloured sheets: the second op's rebuild clears the set, so only its sheet is taken as
    // edited (the first is saved as replaced: correct, slower), with a cell write after it
    check(&base, &[num("A2", 4.0), tab(1, GREEN), tab(0, RED), c1("B2", CellCall::Fill(red()))], 1);
}

// `TAB_COLOR_TOUCHED` (the tab-only sheet counted as touched) is killed by the pinned reads:
// `read_counts::undoing_a_speed_up_exceeds_the_pinned_counts` (phase `tab: set_tab_color`).

// ---------------------------------------------------------------- no-op calls (§4 "No-op")

#[test]
fn the_same_colour_again_is_not_logged() {
    let base = oracle_workbook("A1:C5");
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &[tab(0, GREEN), num("A1", 2.0)]);
    let (seq, len, bytes, epoch) = (j.current_seq(), j.log().len(), j.shadow().to_bytes().unwrap(), j.ts_epoch());
    let taken = rebuilds();
    for op in [
        tab(0, GREEN),
        // the first of a repeated key is the one the call writes
        tab(0, &[("rgb", "FF00FF00"), ("rgb", "FF0000FF")]),
        // no colour to remove
        tab(1, &[]),
    ] {
        assert_eq!(j.append(Api::Native, op.clone()).unwrap(), seq, "{op:?}");
        assert_eq!((j.current_seq(), j.log().len(), j.ts_epoch()), (seq, len, epoch), "{op:?}: not logged");
        assert_eq!(j.open_snapshots(), 1, "{op:?}: no snapshot closed");
    }
    assert!(j.shadow().to_bytes().unwrap() == bytes);
    assert_eq!(rebuilds(), taken, "no rebuild ran");
    // any other call is logged: more keys, fewer keys (the call drops `tint`), the colour removed
    for op in [tab(0, &[("rgb", "FF00FF00"), ("tint", "0.5")]), tab(0, GREEN), tab(0, &[])] {
        let n = j.log().len();
        j.append(Api::Native, op.clone()).unwrap();
        assert_eq!(j.log().len(), n + 1, "{op:?}: logged");
    }
}

#[test]
fn mutant_tab_color_no_op_logged_logs_the_same_colour() {
    let mut j = Journal::open(oracle_workbook("A1:C5")).unwrap();
    *j.ts_sheet_mutant_mut() = Some(SheetMutant::TabColorNoOpLogged);
    crate::mutant_env::own();
    run_ops(&mut j, &[tab(0, GREEN), tab(0, GREEN)]);
    assert_eq!(j.log().len(), 2, "the mutant logs the same colour");
}

/// A colour set and then removed: both ops are logged (§2.5 is about the call, not the Base), and
/// the save equals the Base in P. The Base's `Sheet1` has a `sheetPr` (as files Excel writes do):
/// without one, the sequential call leaves an empty `<sheetPr/>` behind, on both sides.
#[test]
fn a_colour_set_and_removed_logs_both_and_saves_the_base_in_p() {
    let base = super::fixed::rezip_replace(&oracle_workbook("A1:C5"), "xl/worksheets/sheet1.xml", r#"<dimension ref="A1:C5"/>"#, r#"<sheetPr codeName="S1"/><dimension ref="A1:C5"/>"#);
    let ops = vec![tab(0, GREEN), tab(0, &[])];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    assert_eq!(super::barrier::barrier_seqs(&j), vec![1, 2], "both logged and keyed");
    // the second op's sheet was staged by the first (detached): not views-only, saved as replaced
    let out = check(&base, &ops, 0);
    if let Some(d) = first_diff(&project(&base), &project(&out)) {
        panic!("the save differs from the Base in P at {d}");
    }
    // without a `sheetPr`, the empty one is the only difference, as sequentially
    let base = oracle_workbook("A1:C5");
    let out = check(&base, &ops, 0);
    let sheet1 = part(&out, "xl/worksheets/sheet1.xml");
    assert!(sheet1.contains("<sheetPr/>") && !sheet1.contains("tabColor"), "{sheet1}");
}

// ---------------------------------------------------------------- the style registry (§4, round 1 m4)

/// A value holding a style scan name drops the style registry, as on a `Workbook`; the style
/// write after it and the save equal the sequential side's.
#[test]
fn a_style_scan_name_in_the_value_drops_the_style_registry() {
    let base = oracle_workbook("A1:C5");
    let named = tab(0, &[("rgb", "a DxfId='9' b")]);
    let ops = vec![c1("A2", CellCall::Fill(red())), named.clone(), c1("B2", CellCall::Fill(blue()))];
    let mut wb = Workbook::from_bytes(base.clone()).unwrap();
    wb.styles().unwrap();
    crate::lib_journal::op::apply_seq(&mut wb, &named).unwrap();
    assert!(wb.ts_registries().ts_styles().is_none(), "a Workbook drops it");
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops[..1]);
    assert!(j.ts_shadow().ts_registries().ts_styles().is_some());
    run_ops(&mut j, &ops[1..2]);
    assert!(j.ts_shadow().ts_registries().ts_styles().is_none(), "the shadow drops it");
    // a plain colour keeps it (on `Sheet1`, the old value holds the name: dropped again)
    run_ops(&mut j, &[ops[2].clone(), tab(1, GREEN)]);
    assert!(j.ts_shadow().ts_registries().ts_styles().is_some(), "a plain colour keeps the style registry");
    run_ops(&mut j, &[tab(0, GREEN)]);
    assert!(j.ts_shadow().ts_registries().ts_styles().is_none(), "the old value holds the name");
    check(&base, &ops, 1);
}

// ---------------------------------------------------------------- refusals (Err => byte-identical)

#[test]
fn a_refused_tab_colour_changes_nothing() {
    let base = oracle_workbook("A1:C5");
    let prefix = vec![num("A1", 2.0), chart_over("Sheet1!$A$1:$A$3"), tab(0, GREEN)];
    for (what, op) in [
        ("an invalid key", tab(0, &[("bad", "1")])),
        ("an invalid key on a sheet already of that colour", tab(0, &[("rgb", "FF00FF00"), ("bad", "1")])),
        ("a missing sheet", tab(5, GREEN)),
        ("a chart sheet", tab(2, GREEN)),
        ("a chart sheet with no colour to remove", tab(2, &[])),
    ] {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &prefix);
        let fp = (j.shadow().to_bytes().unwrap(), j.current_seq(), j.keys().clone(), j.open_snapshots(), j.ts_epoch(), j.log().len());
        let taken = rebuilds();
        let e = j.append(Api::Native, op.clone()).expect_err(what);
        assert!(matches!(e, JournalError::Op(_)), "{what}: {e:?}");
        let after = (j.shadow().to_bytes().unwrap(), j.current_seq(), j.keys().clone(), j.open_snapshots(), j.ts_epoch(), j.log().len());
        assert!(after == fp, "{what}: the Journal changed");
        assert_eq!(rebuilds(), taken, "{what}: no rebuild ran");
        // and the sequential call refuses the same way (oracle 1)
        let mut p = Pair::new(&base);
        for o in &prefix {
            p.step(o.clone()).unwrap();
        }
        assert!(p.step(op).is_err(), "{what}");
    }
}

// ---------------------------------------------------------------- faults (§7)

/// A fault inside a tab colour op is undone by replay: `Internal` at seq n+1, the Journal not
/// broken and equal to its never-failed twin, and the same op appended again takes the same seq.
#[cfg(feature = "fault-injection")]
#[test]
fn a_fault_in_a_tab_colour_op_is_undone_by_replay() {
    use crate::journal::replay::{feed, same, twin};
    use crate::workbook::ApplyStep;
    let base = super::fixtures::position_workbook_flat();
    let prefix = vec![num("A1", 2.0), tab(1, RED)];
    let mut reached = Vec::new();
    for (which, op) in [tab(0, GREEN), tab(1, &[])].into_iter().enumerate() {
        for step in [ApplyStep::StructuralApply, ApplyStep::StructuralRebuild, ApplyStep::Strip, ApplyStep::Registry] {
            let mut j = Journal::open(base.clone()).unwrap();
            let ok = feed(&mut j, &prefix);
            let n = ok.len() as u64;
            j.shadow_mut().inject_apply_failure(step);
            let Err(JournalError::Internal { seq, .. }) = j.append(Api::Native, op.clone()) else { continue };
            reached.push((which, step));
            assert_eq!(seq, n + 1, "{op:?} at {step:?}");
            assert!(!j.ts_broken(), "{op:?} at {step:?}");
            let mut t = twin(&base, &ok);
            same(&mut j, &mut t);
            assert_eq!(j.append(Api::Native, op.clone()).unwrap(), n + 1, "{op:?} at {step:?}");
            t.append(Api::Native, op.clone()).unwrap();
            same(&mut j, &mut t);
            assert!(j.shadow().to_bytes().unwrap() == t.shadow().to_bytes().unwrap(), "{op:?} at {step:?}");
        }
    }
    // `Strip` and `Registry` are fault points of the cell path only: a tab colour passes neither
    let on_path = [ApplyStep::StructuralApply, ApplyStep::StructuralRebuild];
    assert_eq!(reached, (0..2).flat_map(|w| on_path.map(|s| (w, s))).collect::<Vec<_>>());
}
