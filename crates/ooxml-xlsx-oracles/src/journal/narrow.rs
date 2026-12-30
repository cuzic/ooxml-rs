//! ADR-0024 C6f follow-up 5: a structural op that changes only the sheet list
//! (`add_sheet`, `add_chart_sheet`, `move_sheet`, `rename_sheet`, since follow-up 6
//! `delete_sheet`, and since follow-up 7 `set_sheet_state`) updates the derived
//! state in place instead of calling the whole `Workbook::rebuild` (a scan of every
//! worksheet and a parse and index of the first visible one): the census slices, the
//! contexts and the row indexes of the sheets the op left alone move to their new
//! positions; a sheet the op staged is read again.
//!
//! What must hold, and the test that holds it:
//! - the state after the op equals a fresh open of the output, on fixed cases (several
//!   sheets, names with a `localSheetId`, tables, an image, chart sheets, sheet-scoped print
//!   areas, a strip of 3D-reference caches), sequentially (`fresh_diff`) and through the
//!   Journal, against a fresh Journal on the previous output (the strict white box of oracles 12
//!   and 13);
//! - every refusal leaves the bytes and the derived state alone;
//! - what the old state cannot vouch for does the whole rebuild;
//! - the mutants (a skipped piece of the update, a stale index after a move) are seen.
//!
//! Every narrowed rebuild of every other test also compares itself with a whole one
//! (`Workbook::verify_narrow`, on by default in tests).

use super::bisim::compare;
use super::commit::{open, run_ops};
use super::rebase::{chart_at, check_shadow, rich_base};
use super::sheets::{add, del, mv, ren};
use super::*;
use crate::workbook::{NARROW_MUTANT, NARROWED, NarrowMutant, VERIFY_NARROW};
use crate::{CellValue, Workbook};

/// `rich_base` (Sheet1 with a table and an image, Sheet2, Sheet3, a name local to each),
/// plus: formulas on Sheet1 with caches (`G1` over the 3D range `Sheet2:Sheet3`, `G2` over
/// `Sheet2`, so an add or a rename strips or rewrites in the big sheet), a print area on
/// Sheet2 and print titles on Sheet3 (sheet-scoped names), and a chart sheet `Plot0` at the end.
fn narrow_base() -> Vec<u8> {
    let mut wb = Workbook::from_bytes(rich_base()).unwrap();
    {
        let mut ws = wb.worksheet_by_name("Sheet1").unwrap();
        ws.cell_mut(0, 6).unwrap().set_formula_with_result("INDEX(Sheet2:Sheet3!A1,1)", CellValue::Number(1.0)).unwrap();
        ws.cell_mut(1, 6).unwrap().set_formula_with_result("Sheet2!A1+1", CellValue::Number(3.0)).unwrap();
    }
    wb.worksheet_by_name("Sheet2").unwrap().set_print_references(false, &["Sheet2!$A$1:$B$2".to_owned()]).unwrap();
    wb.worksheet_by_name("Sheet3").unwrap().set_print_references(true, &["Sheet3!$1:$1".to_owned()]).unwrap();
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
    let end = wb.ts_sheets().len();
    wb.add_chart_sheet("Plot0", &chart, end).unwrap();
    wb.to_bytes().unwrap()
}

/// `narrow_base` after edits of the session: a formula written beyond the sheet's last
/// one (an entry out of document order: the sheet is rescanned) and a string.
fn edited_base() -> Workbook {
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    let mut ws = wb.worksheet_by_name("Sheet1").unwrap();
    ws.cell_mut(0, 8).unwrap().set_formula("A1+1").unwrap();
    ws.cell_mut(7, 0).unwrap().set_string("kept").unwrap();
    wb
}

/// Loads the context and index of every worksheet (a session that touched them all).
fn load_all(wb: &mut Workbook) {
    for i in 0..wb.ts_sheets().len() {
        if wb.ts_sheets()[i].ts_kind() == crate::census::SheetKind::Worksheet {
            wb.load_context(i).unwrap();
        }
    }
}

/// `live` against a fresh open of its own output: the sheet list, the names, the calculation
/// state, the shared-string cache, the census (ids and all), and every context and row index
/// `live` holds against the one a fresh open reads (a fresh open also holds the first
/// visible sheet's).
fn fresh_diff(live: &mut Workbook) -> Result<(), String> {
    let mut fresh = Workbook::from_bytes(live.to_bytes().map_err(|e| format!("{e:?}"))?).map_err(|e| format!("{e:?}"))?;
    let (ctxs, idxs): (Vec<usize>, Vec<usize>) = (live.ts_contexts().keys().copied().collect(), live.ts_indexes().keys().copied().collect());
    for k in ctxs {
        fresh.load_context(k).map_err(|e| format!("fresh context {k}: {e:?}"))?;
    }
    for k in idxs {
        fresh.ensure_index(k).map_err(|e| format!("fresh index {k}: {e:?}"))?;
    }
    macro_rules! same {
        ($name:literal, $a:expr, $b:expr) => {
            let (a, b) = (format!("{:?}", $a), format!("{:?}", $b));
            if a != b {
                return Err(format!("{}: {a} != {b}", $name));
            }
        };
    }
    same!("sheet list", live.ts_sheets(), fresh.ts_sheets());
    same!("first visible", live.ts_first_visible(), fresh.ts_first_visible());
    same!("names", live.ts_env(), fresh.ts_env());
    same!("calc state", live.ts_calc(), fresh.ts_calc());
    same!("calcChain", live.ts_calc_chain(), fresh.ts_calc_chain());
    same!("shared-string cache", live.ts_shared_strings(), fresh.ts_shared_strings());
    same!("census cells", live.ts_census().ts_cells(), fresh.ts_census().ts_cells());
    let sorted = |c: &crate::census::Census| {
        let mut pos: Vec<_> = c.ts_by_pos().iter().map(|(&(s, at), &fid)| format!("{s}!{at}->{fid}")).collect();
        pos.sort();
        let mut vm: Vec<_> = c.ts_vm_cells().iter().map(|(s, at)| format!("{s}!{at}")).collect();
        vm.sort();
        let mut imp: Vec<_> = c.ts_implicit_references().iter().copied().collect();
        imp.sort();
        let mut cms: Vec<_> = c.ts_dynamic_cms().iter().copied().collect();
        cms.sort_unstable();
        let mut dist: Vec<_> = c.ts_disturbed().iter().copied().collect();
        dist.sort_unstable();
        format!("{pos:?} {vm:?} {imp:?} {:?} {} {cms:?} {dist:?}", c.ts_block(), c.ts_bx_any())
    };
    same!("census index", sorted(&live.ts_census()), sorted(&fresh.ts_census()));
    for (k, c) in live.ts_contexts() {
        same!("context", Some(c), fresh.ts_contexts().get(k));
    }
    for k in fresh.ts_contexts().keys() {
        if !live.ts_contexts().contains_key(k) {
            return Err(format!("the fresh open loaded sheet {k}'s context and the live workbook did not"));
        }
    }
    for (k, x) in live.ts_indexes() {
        same!("row index", Some(x.dump()), fresh.ts_indexes().get(k).map(|x| x.dump()));
    }
    Ok(())
}

type SheetOp = fn(&mut Workbook) -> crate::Result<()>;

fn plot(name: &str, at: usize, wb: &mut Workbook) -> crate::Result<()> {
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
    wb.add_chart_sheet(name, &chart, at)
}

/// Sheets of `narrow_base`: Sheet1, Sheet2, Sheet3, Plot0 (positions 0..=3).
const OPS: &[(&str, SheetOp)] = &[
    ("add_sheet in front", |wb| wb.add_sheet("A0", 0)),
    ("add_sheet inside the 3D range", |wb| wb.add_sheet("Mid", 3)),
    ("add_sheet at the end", |wb| {
        let end = wb.ts_sheets().len();
        wb.add_sheet("Last", end)
    }),
    ("add_chart_sheet in front", |wb| plot("Plot1", 0, wb)),
    ("add_chart_sheet in the middle", |wb| plot("Plot2", 2, wb)),
    ("add_chart_sheet at the end", |wb| {
        let end = wb.ts_sheets().len();
        plot("Plot3", end, wb)
    }),
    ("move_sheet to the front", |wb| {
        let last = wb.ts_sheets().len() - 1;
        wb.move_sheet(last, 0)
    }),
    ("move_sheet to the end", |wb| {
        let last = wb.ts_sheets().len() - 1;
        wb.move_sheet(0, last)
    }),
    ("move_sheet one step", |wb| wb.move_sheet(1, 2)),
    ("move_sheet back", |wb| wb.move_sheet(2, 1)),
    ("rename_sheet that formulas name", |wb| wb.rename_sheet("Sheet2", "Two").map(drop)),
    ("rename_sheet that nothing names", |wb| wb.rename_sheet("Plot0", "Plot00").map(drop)),
    ("rename_sheet of a worksheet no formula names", |wb| wb.rename_sheet("Mid", "Mid2").map(drop)),
];

fn narrowed() -> u32 {
    NARROWED.with(|c| c.get().0)
}

fn fell_back() -> u32 {
    NARROWED.with(|c| c.get().1)
}

/// Runs `OPS` on `wb`, comparing it with a fresh open of its output after each op (contexts
/// and indexes of every worksheet loaded before it). Each op takes the narrowed rebuild.
fn run_ops_against_fresh(wb: &mut Workbook, label: &str) -> Result<(), String> {
    for (name, op) in OPS {
        load_all(wb);
        let before = (narrowed(), fell_back());
        op(wb).map_err(|e| format!("{label}: {name}: {e:?}"))?;
        if (narrowed() - before.0, fell_back() - before.1) != (1, 0) {
            return Err(format!("{label}: {name}: the narrowed rebuild was not taken once"));
        }
        fresh_diff(wb).map_err(|e| format!("{label}: after {name}: {e}"))?;
    }
    Ok(())
}

#[test]
fn narrowed_ops_equal_a_fresh_open() {
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    run_ops_against_fresh(&mut wb, "the narrow base").unwrap();
    let mut wb = edited_base();
    run_ops_against_fresh(&mut wb, "the base after session edits").unwrap();
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    wb.set_calc_policy(crate::workbook::CalcPolicy::Deferred);
    run_ops_against_fresh(&mut wb, "the narrow base under Deferred").unwrap();
}

/// The ops on a workbook of the strip case: the default policy strips the cached results of
/// the 3D-reference formula, so the big sheet is staged (and read again) by the add.
#[test]
fn an_op_that_strips_a_sheet_reads_that_sheet_again() {
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    load_all(&mut wb);
    wb.add_sheet("A0", 0).unwrap();
    let g1 = wb.ts_census().alive().find(|(_, c)| c.ts_text() == "INDEX(Sheet2:Sheet3!A1,1)").map(|(_, c)| (c.ts_sheet(), c.ts_has_cache()));
    assert_eq!(g1, Some((1, false)), "Sheet1 is at position 1 now, its 3D cache stripped");
    fresh_diff(&mut wb).unwrap();
}

/// The sessions through the Journal: adds, a chart sheet, a move and a rename between
/// writes, each save checked against a fresh open, white box and by `compare`, and against a
/// fresh Journal on the previous output running the same ops (ADR-0029 §5).
fn journal_sessions(base: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    let mut outs = Vec::new();
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str| -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        let prev = outs.last().map_or(base, Vec::as_slice);
        super::rebase::same_as_fresh(prev, ops, &out, when)?;
        let mut fresh = open(&out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)?;
        outs.push(out);
        Ok(())
    };
    let ws = |a1: &str, s: &str| c1(a1, CellCall::String(s.into()));
    step(&mut j, &[ws("A8", "kept"), add("A0", 0), c1("C3", CellCall::Fill(red()))], "an add in front")?;
    step(&mut j, &[chart_at("PlotJ", 2, "Sheet1!$A$1:$A$3"), num("A1", 4.0)], "a chart sheet in the middle")?;
    step(&mut j, &[mv(0, 3), ws("A9", "kept2"), ren("A0", "Zero")], "a move and a rename")?;
    step(&mut j, &[mv(3, 0), ren("Sheet2", "Two"), add("End", 3)], "a move back, a rename of a named sheet, an add")?;
    Ok(outs)
}

#[test]
fn journal_sessions_with_narrowed_ops_equal_a_fresh_open() {
    for (name, base) in [("oracle", super::fixtures::oracle_workbook("A1:C5")), ("tables, an image, names, print areas, chart sheets", narrow_base())] {
        journal_sessions(&base).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// Err => byte-identical, and the derived state is not touched either.
#[test]
fn a_refused_sheet_op_changes_nothing() {
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    load_all(&mut wb);
    let refusals: Vec<(&str, SheetOp)> = vec![
        ("add_sheet with a taken name", |wb| wb.add_sheet("Sheet1", 0)),
        ("add_sheet out of range", |wb| wb.add_sheet("Far", 99)),
        ("add_chart_sheet with a taken name", |wb| plot("sheet2", 0, wb)),
        ("add_chart_sheet out of range", |wb| plot("Far", 99, wb)),
        ("move_sheet out of range", |wb| wb.move_sheet(0, 99)),
        ("move_sheet that reverses the 3D range", |wb| wb.move_sheet(2, 1)),
        ("rename_sheet to a taken name", |wb| wb.rename_sheet("Sheet1", "Sheet2").map(drop)),
        ("rename_sheet of a missing sheet", |wb| wb.rename_sheet("Nope", "Other").map(drop)),
    ];
    let before_bytes = wb.to_bytes().unwrap();
    let keys = |wb: &Workbook| {
        let (mut c, mut i): (Vec<_>, Vec<_>) = (wb.ts_contexts().keys().copied().collect(), wb.ts_indexes().keys().copied().collect());
        c.sort_unstable();
        i.sort_unstable();
        (c, i)
    };
    let before_keys = keys(&wb);
    let taken = (narrowed(), fell_back());
    for (name, op) in refusals {
        assert!(op(&mut wb).is_err(), "{name} is refused");
        assert!(wb.to_bytes().unwrap() == before_bytes, "{name}: the bytes are unchanged");
        assert_eq!(keys(&wb), before_keys, "{name}: the derived state is unchanged");
        assert_eq!((narrowed(), fell_back()), taken, "{name}: no rebuild ran");
    }
    fresh_diff(&mut wb).unwrap();
}

/// The old state cannot vouch for the census of a workbook with a `bx` formula (an edit block
/// refuses the op before the rebuild): the whole rebuild runs, and what it gives equals a fresh open's.
#[test]
fn a_census_the_old_state_cannot_vouch_for_does_the_whole_rebuild() {
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    load_all(&mut wb);
    *wb.ts_census_mut().ts_bx_any_mut() = true;
    let taken = (narrowed(), fell_back());
    wb.add_sheet("A0", 0).unwrap();
    assert_eq!((narrowed(), fell_back()), taken, "no narrowed rebuild was counted");
    fresh_diff(&mut wb).unwrap();
    // a census read against a `cm` block the metadata part no longer has: the slices are not
    // copied (a fall back, counted), the shared-string cache is still the part's
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    wb.ts_census_mut().ts_dynamic_cms_mut().insert(99);
    let taken = (narrowed(), fell_back());
    wb.add_sheet("A0", 0).unwrap();
    assert_eq!((narrowed(), fell_back()), (taken.0, taken.1 + 1), "the narrowed rebuild fell back to the scan");
    fresh_diff(&mut wb).unwrap();
    assert!(wb.ts_shared_strings().is_some(), "the cache of the untouched sst part is kept");
}

/// A sheet's row index and context move with it: after a move they are still there (the
/// next write does not build them again) under the sheet's new position.
#[test]
fn move_sheet_keeps_the_index_of_the_moved_sheet() {
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    load_all(&mut wb);
    let dump = |wb: &Workbook, name: &str| {
        let i = wb.ts_sheets().iter().position(|s| s.ts_name() == name).unwrap();
        wb.ts_indexes().get(&i).map(|x| x.dump())
    };
    let before: Vec<Option<String>> = ["Sheet1", "Sheet2", "Sheet3"].iter().map(|n| dump(&wb, n)).collect();
    assert!(before.iter().all(Option::is_some));
    wb.move_sheet(0, 2).unwrap();
    let after: Vec<Option<String>> = ["Sheet1", "Sheet2", "Sheet3"].iter().map(|n| dump(&wb, n)).collect();
    assert_eq!(before, after, "each sheet's index followed it to its new position");
    assert_eq!(wb.ts_sheets()[2].ts_name(), "Sheet1");
    assert!(wb.ts_contexts().contains_key(&2), "and its context");
    fresh_diff(&mut wb).unwrap();
}

/// Runs `f` with a mutant switched on and the built-in comparison off (the mutant is seen by
/// `fresh_diff`, the strict comparison with a fresh open, not by the self-check).
fn with_mutant<T>(m: NarrowMutant, f: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            NARROW_MUTANT.with(|c| c.set(crate::mutant_env::default().unwrap_or_default()));
            VERIFY_NARROW.with(|c| c.set(true));
        }
    }
    let _reset = Reset;
    if m != NarrowMutant::None {
        crate::mutant_env::own();
    }
    NARROW_MUTANT.with(|c| c.set(m));
    VERIFY_NARROW.with(|c| c.set(false));
    f()
}

/// `op` on `narrow_base` (every context and index loaded) under `m`: `fresh_diff` fails.
fn seen(m: NarrowMutant, op: SheetOp) -> Result<(), String> {
    with_mutant(m, || {
        let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
        load_all(&mut wb);
        op(&mut wb).map_err(|e| format!("{e:?}"))?;
        fresh_diff(&mut wb)
    })
}

#[test]
fn the_ops_pass_without_a_mutant_in_the_same_harness() {
    for (name, op) in [("add", OPS[0].1), ("move", OPS[6].1), ("rename", OPS[10].1)] {
        seen(NarrowMutant::None, op).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// Mutant: the census slices are copied under their old sheet index.
#[test]
fn mutant_census_keeps_the_old_index_is_killed() {
    let e = seen(NarrowMutant::CensusKeepsOldIndex, OPS[0].1).expect_err("the mutant is seen");
    assert!(e.contains("census"), "{e}");
}

/// Mutant: the row indexes and contexts keep their old keys (stale after a move).
#[test]
fn mutant_stale_index_after_a_move_is_killed() {
    let e = seen(NarrowMutant::StaleIndexKeys, OPS[6].1).expect_err("the mutant is seen");
    assert!(e.contains("context") || e.contains("row index"), "{e}");
}

/// Mutant: the census slice of a sheet the op staged is copied, not scanned again (a rename
/// rewrote the formula text the slice still holds).
#[test]
fn mutant_copying_the_census_of_a_staged_sheet_is_killed() {
    let e = seen(NarrowMutant::CopyTouchedCensus, OPS[10].1).expect_err("the mutant is seen");
    assert!(e.contains("census"), "{e}");
}

/// Mutant: the first visible sheet's context is not loaded (a fresh open has it).
#[test]
fn mutant_not_loading_the_first_visible_sheet_is_killed() {
    let e = with_mutant(NarrowMutant::NoFirstVisibleLoad, || {
        let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
        wb.add_sheet("A0", 0).unwrap();
        fresh_diff(&mut wb)
    })
    .expect_err("the mutant is seen");
    assert!(e.contains("context"), "{e}");
}

/// The built-in comparison sees a mutant too (a narrowed rebuild that differs from the whole
/// one panics), so a wrong update cannot pass any structural test of the crate.
#[test]
fn the_built_in_comparison_sees_a_mutant() {
    NARROW_MUTANT.with(|c| c.set(NarrowMutant::CensusKeepsOldIndex));
    crate::mutant_env::own();
    let r = std::panic::catch_unwind(|| {
        let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
        let _ = wb.add_sheet("A0", 0);
    });
    NARROW_MUTANT.with(|c| c.set(NarrowMutant::None));
    assert!(r.is_err());
}

/// `narrow_base` with Sheet1!G2's cache replaced by `#SPILL!` (a third-party writer's file).
fn spill_base() -> Vec<u8> {
    patched_base(r#"<c r="G2" t="e"><f>Sheet2!A1+1</f><v>#SPILL!</v></c>"#)
}

/// `narrow_base` with Sheet1!G2 replaced by `to`.
fn patched_base(to: &str) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let from = r#"<c r="G2" t="n"><f>Sheet2!A1+1</f><v>3</v></c>"#;
    let mut z = zip::ZipArchive::new(Cursor::new(narrow_base())).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut body = Vec::new();
        f.read_to_end(&mut body).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            let text = String::from_utf8(body).unwrap();
            assert_eq!(text.matches(from).count(), 1);
            body = text.replace(from, to).into_bytes();
        }
        out.start_file(name, opts).unwrap();
        out.write_all(&body).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// PR #575 round 1 M1: a strip lowers `has_cache` and a scan then reads `spill_error` false;
/// the census slice a narrowed rebuild copies must say the same, so that (1) it equals a fresh
/// open and (2) later writes behave as they do after a reopen (no stale spill area).
fn spill_session(op: SheetOp) -> Result<(), String> {
    patched_session(spill_base(), op)
}

/// `spill_session` over any base.
fn patched_session(base: Vec<u8>, op: SheetOp) -> Result<(), String> {
    let mut live = Workbook::from_bytes(base).unwrap();
    load_all(&mut live);
    live.worksheet_by_name("Sheet2").unwrap().cell_mut(0, 0).unwrap().set_number(5.0).unwrap();
    op(&mut live).map_err(|e| format!("{e:?}"))?;
    fresh_diff(&mut live)?;
    let mut reopened = Workbook::from_bytes(live.to_bytes().unwrap()).unwrap();
    for wb in [&mut live, &mut reopened] {
        wb.worksheet_by_name("Sheet3").unwrap().cell_mut(1, 0).unwrap().set_formula_with_result("Sheet2!D9", CellValue::Number(7.0)).unwrap();
        wb.worksheet_by_name("Sheet1").unwrap().cell_mut(0, 0).unwrap().set_number(6.0).unwrap();
    }
    if live.to_bytes().unwrap() != reopened.to_bytes().unwrap() {
        return Err("a later write differs from the same write after a reopen".into());
    }
    Ok(())
}

#[test]
fn a_stripped_spill_cache_does_not_survive_a_narrowed_rebuild() {
    for (name, op) in [("add", OPS[0].1), ("move", OPS[6].1), ("rename", OPS[10].1)] {
        with_mutant(NarrowMutant::None, || spill_session(op)).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// PR #575 round 2 m1: a formula cell inside another anchor's result rect (an overlap Excel
/// does not write) is stripped by position, not as a dependent; its census `has_cache` must
/// fall as a scan reads it, or the narrowed copy keeps it true.
#[test]
fn a_formula_stripped_by_position_loses_its_cache_in_the_census() {
    let base = || patched_base(r#"<c r="G2"><f t="array" ref="G2:H2">Sheet2!A1+1</f><v>3</v></c><c r="H2"><f>1+1</f><v>2</v></c>"#);
    for (name, op) in [("add", OPS[0].1), ("move", OPS[6].1), ("rename", OPS[10].1)] {
        with_mutant(NarrowMutant::None, || patched_session(base(), op)).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// Mutant: the copied slice keeps `spill_error` after its cache was stripped.
#[test]
fn mutant_stale_spill_error_is_killed() {
    let e = with_mutant(NarrowMutant::CensusKeepsSpill, || spill_session(OPS[0].1)).expect_err("the mutant is seen");
    assert!(e.contains("spill_error") || e.contains("later write"), "{e}");
}

/// Deletes on `narrow_base` (Sheet1, Sheet2, Sheet3, Plot0), between adds: in front, the chart
/// sheet at the end, a sheet inside the 3D range (strips Sheet1's 3D cache, so Sheet1 is
/// staged), a 3D endpoint, a sheet with a local name that a formula names (ADR-0024 C6f
/// follow-up 6). Every op takes the narrowed rebuild.
const DELETES: &[(&str, SheetOp)] = &[
    ("add_sheet in front", |wb| wb.add_sheet("A0", 0)),
    ("delete_sheet in front", |wb| wb.delete_sheet("A0").map(drop)),
    ("delete_sheet of the chart sheet at the end", |wb| wb.delete_sheet("Plot0").map(drop)),
    ("add_sheet inside the 3D range", |wb| wb.add_sheet("Mid", 2)),
    ("delete_sheet inside the 3D range", |wb| wb.delete_sheet("Mid").map(drop)),
    ("delete_sheet of a 3D endpoint", |wb| wb.delete_sheet("Sheet3").map(drop)),
    ("delete_sheet with a local name that a formula names", |wb| wb.delete_sheet("Sheet2").map(drop)),
];

fn run_deletes_against_fresh(wb: &mut Workbook, label: &str) -> Result<(), String> {
    for (name, op) in DELETES {
        load_all(wb);
        let before = (narrowed(), fell_back());
        op(wb).map_err(|e| format!("{label}: {name}: {e:?}"))?;
        if (narrowed() - before.0, fell_back() - before.1) != (1, 0) {
            return Err(format!("{label}: {name}: the narrowed rebuild was not taken once"));
        }
        fresh_diff(wb).map_err(|e| format!("{label}: after {name}: {e}"))?;
    }
    Ok(())
}

#[test]
fn narrowed_deletes_equal_a_fresh_open() {
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    run_deletes_against_fresh(&mut wb, "the narrow base").unwrap();
    let mut wb = edited_base();
    run_deletes_against_fresh(&mut wb, "the base after session edits").unwrap();
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    wb.set_calc_policy(crate::workbook::CalcPolicy::Deferred);
    run_deletes_against_fresh(&mut wb, "the narrow base under Deferred").unwrap();
    // the last sheet, with `allow_empty`: nothing is left to carry
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    for name in ["Plot0", "Sheet3", "Sheet2"] {
        wb.delete_sheet(name).unwrap();
    }
    wb.delete_sheet_allow_empty("Sheet1").unwrap();
    assert!(wb.ts_sheets().is_empty() && wb.ts_contexts().is_empty() && wb.ts_indexes().is_empty());
}

/// Deletes through the Journal, between writes, each save checked against a fresh open and a fresh
/// Journal on the previous output; every save after a delete stays on the vouched rebase.
fn journal_delete_sessions(base: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    let mut outs = Vec::new();
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str| -> Result<(), String> {
        run_ops(j, ops);
        let full = super::rebase::full_outcomes();
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        if super::rebase::full_outcomes() != full {
            return Err(format!("{when}: the save took the full rebuild"));
        }
        let prev = outs.last().map_or(base, Vec::as_slice);
        super::rebase::same_as_fresh(prev, ops, &out, when)?;
        let mut fresh = open(&out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)?;
        outs.push(out);
        Ok(())
    };
    let ws = |a1: &str, s: &str| c1(a1, CellCall::String(s.into()));
    step(&mut j, &[ws("A8", "kept"), add("A0", 0), c1("C3", CellCall::Fill(red()))], "an add in front")?;
    step(&mut j, &[del("A0"), num("A1", 4.0), ws("A9", "after")], "a delete in front, then writes")?;
    step(&mut j, &[add("Mid", 2), ws("A10", "x"), del("Mid"), c1("C4", CellCall::Fill(blue()))], "a delete inside the 3D range")?;
    step(&mut j, &[del("Sheet3"), ws("A11", "y")], "a delete of a 3D endpoint")?;
    Ok(outs)
}

#[test]
fn journal_sessions_with_narrowed_deletes_equal_a_fresh_open() {
    journal_delete_sessions(&narrow_base()).unwrap();
}

/// Err => byte-identical for the delete, and the derived state is not touched either.
#[test]
fn a_refused_delete_changes_nothing() {
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    load_all(&mut wb);
    let refusals: Vec<(&str, SheetOp)> = vec![
        ("delete_sheet of a missing sheet", |wb| wb.delete_sheet("Nope").map(drop)),
        ("delete_sheet_strict of a sheet a formula names", |wb| wb.delete_sheet_strict("Sheet2").map(drop)),
        ("delete_sheet_strict of a 3D endpoint", |wb| wb.delete_sheet_strict("Sheet3").map(drop)),
    ];
    let keys = |wb: &Workbook| {
        let (mut c, mut i): (Vec<_>, Vec<_>) = (wb.ts_contexts().keys().copied().collect(), wb.ts_indexes().keys().copied().collect());
        c.sort_unstable();
        i.sort_unstable();
        (c, i)
    };
    for (name, op) in refusals {
        let before_bytes = wb.to_bytes().unwrap();
        let before_keys = keys(&wb);
        let taken = (narrowed(), fell_back());
        assert!(op(&mut wb).is_err(), "{name} is refused");
        assert!(wb.to_bytes().unwrap() == before_bytes, "{name}: the bytes are unchanged");
        assert_eq!(keys(&wb), before_keys, "{name}: the derived state is unchanged");
        assert_eq!((narrowed(), fell_back()), taken, "{name}: no rebuild ran");
    }
    fresh_diff(&mut wb).unwrap();
}

/// Mutant: the row indexes and contexts keep their old keys after a delete in front (each names
/// the next sheet then).
#[test]
fn mutant_stale_index_after_a_delete_is_killed() {
    let e = seen(NarrowMutant::StaleIndexKeys, |wb| {
        wb.add_sheet("A0", 0)?;
        load_all(wb);
        wb.delete_sheet("A0").map(drop)
    })
    .expect_err("the mutant is seen");
    assert!(e.contains("context") || e.contains("row index"), "{e}");
}

/// The sheet map of a delete: the deleted sheet has no new index and its part left the list. A
/// map that drops a sheet whose part is still listed is not a delete (the census is scanned).
#[test]
fn a_map_that_drops_a_listed_sheet_is_not_vouched_for() {
    let wb = Workbook::from_bytes(narrow_base()).unwrap();
    let old = wb.ts_sheets().clone();
    let touched = std::collections::HashSet::new();
    let reuse = |map: &[Option<usize>], new: &[crate::census::SheetEntry]| {
        crate::rebase::CensusReuse::ts_new(&wb.ts_census(), &old, &touched, false, false, false, None, None, Some(map), None)
        .maps_sheets(new)
    };
    let without_1: Vec<_> = old.iter().enumerate().filter(|(i, _)| *i != 1).map(|(_, s)| s.clone()).collect();
    assert!(reuse(&[Some(0), Some(2), Some(3)], &without_1), "a delete of sheet 1");
    // sheet 1's part is still listed (under a sheet the map calls new): not a delete
    let mut relisted = without_1.clone();
    relisted.push(old[1].clone());
    assert!(!reuse(&[Some(0), Some(2), Some(3), None], &relisted));
    // the map misses a sheet that is still there
    assert!(!reuse(&[Some(0), Some(2), None], &without_1));
}

/// A delete that changes the big sheet only by `select_tab` (it gains `tabSelected`, the active
/// sheet's mark) keeps that sheet's census slice, row index and context: none reads the attribute.
fn tab_only_delete(views_only_off: bool) -> Result<(), String> {
    tab_only(views_only_off, |wb| wb.delete_sheet("Extra").map(drop))
}

/// `op` on `large_workbook` with `Front` at 0 and `Extra` at 2 (the active tab on Sheet1, which has
/// no `tabSelected`): `op` must stage Sheet1 through `select_tab` alone, and Sheet1's row index stays.
fn tab_only(views_only_off: bool, op: SheetOp) -> Result<(), String> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            crate::sheet_ops::VIEWS_ONLY_OFF.with(|c| c.set(false));
        }
    }
    let _reset = Reset;
    crate::sheet_ops::VIEWS_ONLY_OFF.with(|c| c.set(views_only_off));
    let mut wb = Workbook::from_bytes(super::fixtures::large_workbook(30)).unwrap();
    // `Front` is the first visible sheet (its context and index are loaded as at open), the
    // active tab stays on Sheet1
    wb.add_sheet("Front", 0).unwrap();
    wb.add_sheet("Extra", 2).unwrap();
    load_all(&mut wb);
    let before = wb.to_bytes().unwrap();
    op(&mut wb).map_err(|e| format!("{e:?}"))?;
    fresh_diff(&mut wb)?;
    let sheet1 = |b: &[u8]| String::from_utf8(ooxml_core::Package::from_bytes(b.to_vec()).unwrap().read_part("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    let after = wb.to_bytes().unwrap();
    if sheet1(&before).contains("tabSelected") || !sheet1(&after).contains("tabSelected=\"1\"") {
        return Err("the case does not stage Sheet1 through select_tab".into());
    }
    if !wb.ts_indexes().contains_key(&1) {
        return Err("Sheet1's row index was dropped (read again on the next write)".into());
    }
    Ok(())
}

#[test]
fn a_sheet_staged_only_for_tab_selected_keeps_its_state() {
    tab_only_delete(false).unwrap();
}

/// Mutant: a sheet `select_tab` alone staged counts as touched.
#[test]
fn mutant_tab_staging_counts_as_touched_is_killed() {
    let e = tab_only_delete(true).expect_err("the mutant is seen");
    assert!(e.contains("row index"), "{e}");
}

// ---------------------------------------------------------------- set_sheet_state (follow-up 7)

/// Sheets of `narrow_base`: Sheet1 (first visible, active), Sheet2, Sheet3, Plot0. Run in order: the
/// first visible sheet moves to Sheet2 and back, and a very hidden sheet is shown again.
const STATES: &[(&str, SheetOp)] = &[
    ("hide a sheet after the first visible one", |wb| wb.set_sheet_state("Sheet2", crate::SheetState::Hidden)),
    ("very hide a sheet", |wb| wb.set_sheet_state("Sheet3", crate::SheetState::VeryHidden)),
    ("hide a chart sheet", |wb| wb.set_sheet_state("Plot0", crate::SheetState::Hidden)),
    ("show a very hidden sheet", |wb| wb.set_sheet_state("Sheet3", crate::SheetState::Visible)),
    ("show a hidden sheet", |wb| wb.set_sheet_state("Sheet2", crate::SheetState::Visible)),
    ("hide the first visible, active sheet", |wb| wb.set_sheet_state("Sheet1", crate::SheetState::Hidden)),
    ("show it again", |wb| wb.set_sheet_state("Sheet1", crate::SheetState::Visible)),
    ("very hide the first visible sheet", |wb| wb.set_sheet_state("Sheet1", crate::SheetState::VeryHidden)),
    ("set a hidden sheet's state again", |wb| wb.set_sheet_state("Sheet1", crate::SheetState::VeryHidden)),
    ("show the first sheet", |wb| wb.set_sheet_state("Sheet1", crate::SheetState::Visible)),
];

/// Each state change takes the narrowed rebuild once and equals a fresh open of its output, with
/// every context loaded before it (`load_all`) or only what the session loaded.
fn run_states_against_fresh(wb: &mut Workbook, label: &str, all: bool) -> Result<(), String> {
    for (name, op) in STATES {
        if all {
            load_all(wb);
        }
        let before = (narrowed(), fell_back());
        op(wb).map_err(|e| format!("{label}: {name}: {e:?}"))?;
        if (narrowed() - before.0, fell_back() - before.1) != (1, 0) {
            return Err(format!("{label}: {name}: the narrowed rebuild was not taken once"));
        }
        fresh_diff(wb).map_err(|e| format!("{label}: after {name}: {e}"))?;
    }
    Ok(())
}

#[test]
fn narrowed_sheet_states_equal_a_fresh_open() {
    for all in [true, false] {
        let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
        run_states_against_fresh(&mut wb, "the narrow base", all).unwrap();
        let mut wb = edited_base();
        run_states_against_fresh(&mut wb, "the base after session edits", all).unwrap();
        let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
        wb.set_calc_policy(crate::workbook::CalcPolicy::Deferred);
        run_states_against_fresh(&mut wb, "the narrow base under Deferred", all).unwrap();
    }
}

/// Err => byte-identical for `set_sheet_state`, and the derived state is not touched either.
#[test]
fn a_refused_sheet_state_changes_nothing() {
    let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
    wb.set_sheet_state("Sheet2", crate::SheetState::Hidden).unwrap();
    wb.set_sheet_state("Sheet3", crate::SheetState::VeryHidden).unwrap();
    load_all(&mut wb);
    let refusals: Vec<(&str, SheetOp)> = vec![
        ("hide the last visible worksheet", |wb| wb.set_sheet_state("Sheet1", crate::SheetState::Hidden)),
        ("very hide the last visible worksheet", |wb| wb.set_sheet_state("Sheet1", crate::SheetState::VeryHidden)),
        ("a missing sheet", |wb| wb.set_sheet_state("Nope", crate::SheetState::Hidden)),
    ];
    let keys = |wb: &Workbook| {
        let (mut c, mut i): (Vec<_>, Vec<_>) = (wb.ts_contexts().keys().copied().collect(), wb.ts_indexes().keys().copied().collect());
        c.sort_unstable();
        i.sort_unstable();
        (c, i)
    };
    for (name, op) in refusals {
        let before_bytes = wb.to_bytes().unwrap();
        let before_keys = keys(&wb);
        let taken = (narrowed(), fell_back());
        assert!(op(&mut wb).is_err(), "{name} is refused");
        assert!(wb.to_bytes().unwrap() == before_bytes, "{name}: the bytes are unchanged");
        assert_eq!(keys(&wb), before_keys, "{name}: the derived state is unchanged");
        assert_eq!((narrowed(), fell_back()), taken, "{name}: no rebuild ran");
    }
    fresh_diff(&mut wb).unwrap();
}

/// State changes through the Journal between writes, each save checked against a fresh open and a
/// fresh Journal on the previous output.
fn journal_state_sessions(base: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    use super::barrier2::on;
    use crate::SheetState::{Hidden, VeryHidden, Visible};
    use crate::lib_journal::op::BarrierCall::{SetActiveSheet, SetSheetState};
    let mut j = open(base, None);
    let mut outs = Vec::new();
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str| -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        let prev = outs.last().map_or(base, Vec::as_slice);
        super::rebase::same_as_fresh(prev, ops, &out, when)?;
        let mut fresh = open(&out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)?;
        outs.push(out);
        Ok(())
    };
    let ws = |a1: &str, s: &str| c1(a1, CellCall::String(s.into()));
    step(&mut j, &[ws("A8", "kept"), on(1, SetSheetState(Hidden)), c1("C3", CellCall::Fill(red()))], "a hidden sheet")?;
    step(&mut j, &[on(1, SetSheetState(Visible)), on(0, SetSheetState(Hidden)), num("A1", 4.0)], "the first visible sheet hidden")?;
    step(&mut j, &[on(0, SetSheetState(Visible)), ws("A9", "x"), on(1, SetSheetState(VeryHidden))], "shown again, another very hidden")?;
    step(&mut j, &[on(1, SetSheetState(Visible)), on(0, SetSheetState(VeryHidden)), on(0, SetSheetState(Visible)), ws("A10", "y")], "very hidden and shown")?;
    step(&mut j, &[on(1, SetActiveSheet), ws("A11", "z"), on(1, SetSheetState(Hidden))], "active sheet, then hidden")?;
    step(&mut j, &[on(1, SetSheetState(Visible)), on(1, SetActiveSheet), on(0, SetActiveSheet), num("A2", 5.0)], "active sheet moved back")?;
    Ok(outs)
}

#[test]
fn journal_sessions_with_narrowed_sheet_states_equal_a_fresh_open() {
    for (name, base) in [("oracle", super::fixtures::oracle_workbook("A1:C5")), ("tables, an image, names, print areas, chart sheets", narrow_base())] {
        journal_state_sessions(&base).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// Mutant: the first visible sheet's context is not loaded after a hide moved it to Sheet2.
#[test]
fn mutant_not_loading_the_new_first_visible_sheet_is_killed() {
    let e = with_mutant(NarrowMutant::NoFirstVisibleLoad, || {
        let mut wb = Workbook::from_bytes(narrow_base()).unwrap();
        wb.set_sheet_state("Sheet1", crate::SheetState::Hidden).unwrap();
        fresh_diff(&mut wb)
    })
    .expect_err("the mutant is seen");
    assert!(e.contains("context"), "{e}");
}

/// Hiding `Extra` gives the active Sheet1 `tabSelected` (`select_tab` alone stages it): its census
/// slice, row index and context are kept. (A hide of `Front` would make Sheet1 the first visible
/// sheet, whose index the rebuild loads anyway, so the mutant below would not be seen.)
#[test]
fn a_hide_that_only_selects_the_big_sheet_keeps_its_state() {
    tab_only(false, |wb| wb.set_sheet_state("Extra", crate::SheetState::Hidden)).unwrap();
}

/// Mutant: a sheet `select_tab` alone staged counts as touched (after a hide).
#[test]
fn mutant_tab_staging_counts_as_touched_after_a_hide_is_killed() {
    let e = tab_only(true, |wb| wb.set_sheet_state("Extra", crate::SheetState::Hidden)).expect_err("the mutant is seen");
    assert!(e.contains("row index"), "{e}");
}
