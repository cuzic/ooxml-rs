//! ADR-0039 A-write: the Journal's static array write (ADR-0024, "Three ops for
//! ADR-0039 M2" (c)). Fixed cases of oracle 1 with their hand mutants.

use super::fixtures::{custom_styles, group_workbook, package};
use super::ledger::{kills, kills_hook};
use super::*;
use crate::lib_journal::commit::SaveMutant as M;
use crate::mutant_hooks::Hook;

fn array(a1: &str, text: &str, rows: u32, cols: u32) -> OpInput {
    c1(a1, CellCall::ArrayFormula { text: text.into(), rows, cols })
}

/// `A1 = X1+1` (cached), `A2 = 5`, `C1 = A2*2` (`<v>10</v>`), `A9 = 1` (a later row).
fn base() -> Vec<u8> {
    let s1 = r#"<dimension ref="A1:C2"/><sheetData><row r="1"><c r="A1"><f>X1+1</f><v>1</v></c><c r="C1"><f>A2*2</f><v>10</v></c></row><row r="2"><c r="A2"><v>5</v></c></row></sheetData>"#;
    package(&[("Sheet1", s1.to_owned())], &[], None, &custom_styles(false))
}

fn sheet_xml(wb: &mut Workbook, sheet: usize) -> String {
    let part = wb.ts_sheets()[sheet].ts_part().clone().unwrap();
    wb.ts_pkg_mut().xml_part(&part).unwrap().serialize()
}

/// C1 reads the array's result cell A2: both sides strip it. The mutant seeds
/// `Rect::cell` of the anchor only, so the Journal keeps C1's `<v>`.
fn strip_scenario() {
    let mut p = Pair::new(&base());
    p.step(array("A1", "X1:X2+1", 1, 0)).unwrap();
    assert!(!sheet_xml(&mut p.seq, 0).contains("<v>10</v>"), "the sequential side strips C1");
    p.finish();
}

#[test]
fn array_write_strips_a_reader_of_a_result_cell() {
    strip_scenario();
}

#[test]
fn mutant_array_seed_cell_only_is_killed() {
    kills_hook(Hook::ArraySeedCellOnly, strip_scenario);
}

/// The save's `dimension` reaches the far corner of the array's range.
fn dimension_scenario(m: Option<M>) {
    let mut p = Pair::new(&base());
    p.mutant = m;
    *p.j.ts_mutant_mut() = m;
    p.step(array("A5", "X1:X5+1", 4, 1)).unwrap();
    p.finish();
}

#[test]
fn array_write_grows_the_dimension_over_its_range() {
    dimension_scenario(None);
    let mut p = Pair::new(&base());
    p.step(array("A5", "X1:X5+1", 4, 1)).unwrap();
    assert_eq!(p.j.dimension(0).unwrap().map(|d| d.to_string()).as_deref(), Some("A1:C9"));
}

#[test]
fn mutant_dimension_ignores_array_range_is_killed() {
    kills(M::DimensionIgnoresArrayRange, dimension_scenario);
}

/// Every refusal is the same on both sides and leaves the Journal's bytes alone.
#[test]
fn array_write_refusals_are_byte_identical() {
    let mut p = Pair::new(&group_workbook("A1:H6"));
    // over a merge, over another array, over a shared group's cells, past the grid
    assert!(p.step(array("A6", "1+1", 0, 1)).is_err());
    assert!(p.step(array("G2", "1+1", 1, 0)).is_err());
    assert!(p.step(array("C2", "1+1", 0, 1)).is_err());
    assert!(p.step(array("A1", "1+1", u32::MAX, 0)).is_err());
    assert_eq!(p.j.log().len(), 0);
    p.finish();
}

/// A later write to a result cell is refused, and replay keeps the array.
#[test]
fn array_result_cell_write_is_refused() {
    let mut p = Pair::new(&base());
    p.step(array("E1", "X1:X3+1", 2, 0)).unwrap();
    assert!(matches!(p.step(num("E2", 1.0)), Err(Error::ArrayResultCell { .. })));
    p.step(num("A2", 6.0)).unwrap();
    p.finish();
}

/// An array write elsewhere does not unmask a chart's cache over a stripped array result.
#[test]
fn chart_cache_stays_masked_after_an_array_write() {
    let mut p = Pair::new(&group_workbook("A1:H6"));
    p.step(num("A2", 9.0)).unwrap();
    let _ = p.step(array("C2", "ROW(1:3)*2", 0, 1)); // either side may refuse a group member; they must agree
    let _ = p.step(formula("C2", "A1*2"));
    p.step(cell(1, "B1", CellCall::ArrayFormula { text: "X1:X3+1".into(), rows: 1, cols: 1 })).unwrap();
    let chart = crate::Chart::new(crate::ChartType::Column)
        .series(crate::Series::values("Sheet1!$G$2:$G$3").categories("Sheet1!$A$2:$A$3").name("Sheet1!$G$2"));
    p.step(OpInput::ts_new(0, OpKind::Sheet(crate::lib_journal::op::SheetCall::AddChart { name: "Plot".into(), chart: Box::new(chart), position: 2 })))
    .unwrap();
    p.finish_live();
}

/// #878 (oracle 12's failing case): `C1 = A1*2` is overwritten with a number and then by an array
/// over `C1:D1` (`D1` a plain string). The net formula set is the Base's, but the sequential calls
/// each changed it; the Journal's net rule leaves `fullCalcOnLoad` down (the oracle's Journal
/// side expects that), so its save must not raise it for the strip of the result cell `D1`.
fn full_calc_scenario() {
    let s1 = r#"<dimension ref="A1:D1"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" t="inlineStr"><is><t>b</t></is></c><c r="C1"><f>A1*2</f><v>2</v></c><c r="D1" t="inlineStr"><is><t>d</t></is></c></row></sheetData>"#;
    let mut p = Pair::new(&package(&[("Sheet1", s1.to_owned())], &[], None, &custom_styles(false)));
    p.step(num("C1", 5.0)).unwrap();
    p.step(array("C1", "SUM(B1:C2)", 0, 1)).unwrap();
    assert!(p.seq.full_calc_on_load());
    p.finish();
}

#[test]
fn array_over_a_rewritten_formula_cell_meets_the_flag_predicate() {
    full_calc_scenario();
}

/// The array range holds `C1`, which its formula reads, so `D1` (a result cell) is its dependent and is stripped: counting that as
/// beyond the written cells raises the flag the net rule leaves down.
#[test]
fn mutant_array_results_strip_counts_is_killed() {
    kills_hook(Hook::ArrayResultsStripCounts, full_calc_scenario);
}

/// #878, the minimal case: one array write whose formula reads its own anchor (`A1:A3*2` over
/// `A1:B1` of the second sheet) on the group workbook.
#[test]
fn a_single_self_reading_array_write_meets_the_flag_predicate() {
    let mut p = Pair::new(&group_workbook("A1:H6"));
    p.step(cell(1, "A1", CellCall::ArrayFormula { text: "A1:A3*2".into(), rows: 0, cols: 1 })).unwrap();
    p.finish();
}

/// m1 (PR #884 round 1): `X1` is written, then an array over `A4:B4` reads it. `B4` is a dependent of
/// `X1` inside the array's range, so the Journal's flag stays down (the oracle's net rule); with an
/// outside formula `D4 = SUM(A4:B4)` reading the result range the flag must go up.
fn x1_array(outside_reader: bool) {
    let d4 = if outside_reader { r#"<c r="D4"><f>SUM(A4:B4)</f><v>0</v></c>"# } else { "" };
    let s1 = format!(r#"<dimension ref="A1:D4"/><sheetData><row r="1"><c r="X1"><v>1</v></c></row><row r="4">{d4}</row></sheetData>"#);
    let mut p = Pair::new(&package(&[("Sheet1", s1)], &[], None, &custom_styles(false)));
    p.step(num("X1", 2.0)).unwrap();
    p.step(array("A4", "X1*2", 0, 1)).unwrap();
    p.finish();
}

#[test]
fn array_results_that_depend_on_a_written_cell_keep_the_flag_down() {
    x1_array(false);
}

#[test]
fn an_outside_reader_of_the_array_results_raises_the_flag() {
    x1_array(true);
}
