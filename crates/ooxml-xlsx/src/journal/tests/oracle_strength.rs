//! J3e-a: fixed cases for the strength of oracles 1, 11 and 13 (PR #270 round 1
//! m3, n2; the chart-sheet prefix comparison of PR #278).

use super::fixtures::oracle_workbook;
use super::model::{Axis, StructOp};
use super::predicates::Doc;
use super::sheets::ren;
use super::*;

/// PR #270 round 1 m3: a sheet op (a rename, even a no-op one) does not loosen
/// the formula-text and dimension predicates of the whole case; a row or column
/// op still does.
#[test]
fn a_sheet_op_loosens_no_predicate_of_the_case() {
    let mut p = Pair::new(&oracle_workbook("A1:C5"));
    p.step(ren("Sheet2", "Zed")).unwrap();
    p.step(ren("Zed", "Zed")).unwrap();
    p.step(num("A1", 2.0)).unwrap();
    assert!(!p.seq_rec.structural_ops, "the sequential record");
    assert!(!p.journal_side_record(&p.j).structural_ops, "the Journal's record");
    // only the sheet the op affected is loosened
    assert_eq!(p.seq_rec.loosened_sheets, [1].into(), "Sheet2 was renamed");
    assert_eq!(p.journal_side_record(&p.j).loosened_sheets, [1].into());
    p.step_structural(StructOp { sheet: 0, axis: Axis::Row, insert: true, at: 0, count: 1 }).unwrap();
    assert!(p.seq_rec.structural_ops && p.journal_side_record(&p.j).structural_ops);
    p.finish();
}

/// PR #270 round 1 n2: `unrenamed` puts a sheet name back where a sheet prefix
/// starts, not inside a longer name or a string literal.
#[test]
fn unrenamed_swaps_sheet_names_by_token() {
    let base = Doc::of(&oracle_workbook("A1:C5"));
    let mut wb = crate::Workbook::from_bytes(oracle_workbook("A1:C5")).unwrap();
    wb.rename_sheet("Sheet2", "Name").unwrap();
    let out = Doc::of(&wb.to_bytes().unwrap());
    let back = |t: &str| out.unrenamed(Some(t), &base).unwrap();
    assert_eq!(back("Name!A1+1"), "Sheet2!A1+1");
    // a longer name ending in the new one, and a string literal, stay
    assert_eq!(back("xName!A1+Name!A1+\"Name!\""), "xName!A1+Sheet2!A1+\"Name!\"");
    assert_eq!(back("Name!A1+Name!B1"), "Sheet2!A1+Sheet2!B1");
}

/// PR #302 round 1 question 3 (item 5 of J3e-a): the minimal case. The
/// sequential refusal is `ArrayResultCell`, the Journal's `TableRange`: the
/// harness tolerates exactly this pair, and both sides stay as they were
/// (`Err` => byte-identical).
#[test]
fn add_table_over_a_stripped_array_result_cell_is_the_known_difference() {
    use super::barrier2::table;
    use super::fixtures::group_workbook;
    let mut p = Pair::new(&group_workbook("A1:H6"));
    p.step(num("A2", 99.0)).unwrap();
    let before = (p.seq.to_bytes().unwrap(), p.j.shadow().to_bytes().unwrap());
    let op = table("G1:G3", |t| t.columns([crate::Col::new("Amount").total(crate::Total::Sum)]).totals_row(true));
    let e = p.step(op.clone()).unwrap_err();
    assert!(matches!(e, Error::ArrayResultCell { .. }), "{e:?}");
    assert_eq!((p.seq.to_bytes().unwrap(), p.j.shadow().to_bytes().unwrap()), before, "Err => byte-identical on both sides");
    // without the earlier write both refuse alike; the tolerance is only for the pair
    assert!(known_table_refusal_difference(&op, &e, &Error::TableRange { reason: "cell not empty" }));
    assert!(!known_table_refusal_difference(&op, &e, &Error::TableRange { reason: "x" }));
    assert!(!known_table_refusal_difference(&num("A1", 1.0), &e, &Error::TableRange { reason: "cell not empty" }));
    p.finish();
}

/// PR #278 round 6 m7: the strict comparison at the `AddChart` step sees the stale-cache
/// mutant (a write to a chart source's input, then the chart), before `finish` does.
#[test]
fn the_prefix_comparison_at_the_step_sees_the_stale_cache_mutant() {
    use super::fixtures::group_workbook;
    let run = |mutant: bool| {
        std::panic::catch_unwind(|| {
            let mut p = Pair::new(&group_workbook("A1:H6"));
            p.prefix_check_under_mutant = true;
            if mutant {
                p.j.sheet_mutant = Some(crate::journal::sheets::SheetMutant::ChartReadsStaleCache);
            }
            p.step(num("A2", 9.0)).unwrap();
            let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$G$2:$G$3"));
            let add = crate::journal::op::SheetCall::AddChart { name: "Plot".into(), chart: Box::new(chart), position: 2 };
            p.step(OpInput { sheet: 0, kind: OpKind::Sheet(add) }).unwrap();
        })
    };
    assert!(run(false).is_ok());
    let e = run(true).unwrap_err();
    assert!(e.downcast_ref::<String>().is_some_and(|m| m.contains("differs from the plain chart over save(prefix)")));
}

/// Open finding of J3e-a (seed 5f82b6dd in `proptest-regressions/.../oracle1.txt`): a chart
/// sheet over formula cells, then a structural op that strips them. The sequential run
/// refreshes the chart's points, the Journal's shadow keeps them, and only the chart part
/// differs in P. `Pair::finish` tolerates exactly that (chart parts only) and this test
/// pins the difference, so the tolerance can be removed when the product is fixed.
#[test]
fn a_structural_op_after_a_chart_sheet_differs_in_the_chart_part_only() {
    use super::fixtures::position_workbook_flat;
    let mut p = Pair::new(&position_workbook_flat());
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$C$1:$C$3"));
    let add = crate::journal::op::SheetCall::AddChart { name: "Plot".into(), chart: Box::new(chart), position: 2 };
    p.step(OpInput { sheet: 0, kind: OpKind::Sheet(add) }).unwrap();
    p.step_structural(StructOp { sheet: 0, axis: Axis::Col, insert: false, at: 0, count: 1 }).unwrap();
    let keys = crate::journal::project::diff_keys(&project(&p.seq.to_bytes().unwrap()), &project(&p.j.shadow().to_bytes().unwrap()));
    println!("{keys:?}");
    assert!(keys.iter().all(|k| k.starts_with("xl/charts/chart")), "{keys:?}");
    p.finish();
}
