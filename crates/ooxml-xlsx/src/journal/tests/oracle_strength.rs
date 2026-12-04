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

/// PR #336 M1 (round 1: seed 5f82b6dd; round 2: the range's start moves). The Base value is
/// written back to `A1` (the sequential side strips `C1 = SUM(A:A)`'s cache, the Journal's
/// net rule keeps it), a chart sheet is added over `C1:C3`, then rows or columns are deleted
/// or inserted. Neither side refreshes the chart's points afterwards and the points keep the
/// numbering of the range as it was at the AddChart step; the Journal's extra point is owner
/// decision 4's allowance and must be the Base cache of the cell it came from (recorded at
/// the AddChart step, `Pair::chart_origins`), never of the cell at that position of the
/// output's range. Returns the pair and the sequential and Journal outputs.
fn chart_then(ops: &[StructOp]) -> (Pair, Vec<u8>, Vec<u8>) {
    use super::fixtures::position_workbook_flat;
    let mut p = Pair::new(&position_workbook_flat());
    p.step(num("A1", 1.0)).unwrap();
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$C$1:$C$3"));
    let add = crate::journal::op::SheetCall::AddChart { name: "Plot".into(), chart: Box::new(chart), position: 2 };
    p.step(OpInput { sheet: 0, kind: OpKind::Sheet(add) }).unwrap();
    for op in ops {
        p.step_structural(*op).unwrap();
    }
    let (seq, journal) = (p.seq.to_bytes().unwrap(), p.j.shadow().to_bytes().unwrap());
    (p, seq, journal)
}

fn chart_xml(bytes: &[u8]) -> String {
    String::from_utf8(Workbook::from_bytes(bytes.to_vec()).unwrap().pkg.read_part("xl/charts/chart1.xml").unwrap().to_vec()).unwrap()
}

const POINT_19: &str = "<c:pt idx=\"0\"><c:v>19</c:v></c:pt>";

/// The Journal's output with idx 0 (the Base cache of C1, 19) replaced.
fn with_point_0(journal: &[u8], value: &str) -> Vec<u8> {
    super::fixed::rezip_replace(journal, "xl/charts/chart1.xml", POINT_19, &format!("<c:pt idx=\"0\"><c:v>{value}</c:v></c:pt>"))
}

fn row_op(at: u32, count: u32, insert: bool) -> StructOp {
    StructOp { sheet: 0, axis: Axis::Row, insert, at, count }
}

/// The correct output is accepted; the same output with `wrong` as point 0 is refused, both
/// by the allowance and by `Pair::finish`'s comparison (a "chart, then structural op"
/// tolerance, or a lookup by the position in the output's range, would accept it).
fn assert_allowance(ops: &[StructOp], range_now: &str, wrong: &[&str]) {
    use super::sheets::chart_output_allowance;
    let (mut p, seq, journal) = chart_then(ops);
    let base = super::fixtures::position_workbook_flat();
    let chart = chart_xml(&journal);
    assert!(chart.contains(&format!("<c:f>{range_now}</c:f>")), "{chart}");
    assert!(chart.contains(POINT_19), "{chart}");
    assert_eq!(chart_output_allowance(&seq, &journal, &base, &p.chart_origins), Ok(1));
    assert_eq!(p_equal_allowing_chart_caches(&seq, &journal, &base, &p.chart_origins, true), Ok(()));
    for w in wrong {
        let bad = with_point_0(&journal, w);
        assert!(chart_output_allowance(&seq, &bad, &base, &p.chart_origins).is_err(), "{w}");
        assert!(p_equal_allowing_chart_caches(&seq, &bad, &base, &p.chart_origins, true).is_err(), "{w}");
    }
    p.finish();
}

#[test]
fn a_column_delete_after_a_chart_sheet_keeps_the_strict_chart_allowance() {
    use super::sheets::chart_output_allowance;
    let col = StructOp { sheet: 0, axis: Axis::Col, insert: false, at: 0, count: 1 };
    let (mut p, seq, journal) = chart_then(&[col]);
    let base = super::fixtures::position_workbook_flat();
    let chart = chart_xml(&journal);
    assert!(chart.contains("<c:f>Sheet1!$B$1:$B$3</c:f>") && chart.contains(POINT_19), "{chart}");
    assert_eq!(chart_output_allowance(&seq, &journal, &base, &p.chart_origins), Ok(1));
    // a changed value, an invented point and a changed ptCount are refused, and so are they by
    // `Pair::finish`'s comparison
    let broken = |from: &str, to: &str| super::fixed::rezip_replace(&journal, "xl/charts/chart1.xml", from, to);
    for bad in [
        with_point_0(&journal, "20"),
        broken("<c:ptCount val=\"3\"/>", "<c:ptCount val=\"4\"/>"),
        broken("</c:numCache>", "<c:pt idx=\"3\"><c:v>9</c:v></c:pt></c:numCache>"),
    ] {
        assert!(chart_output_allowance(&seq, &bad, &base, &p.chart_origins).is_err());
        assert!(p_equal_allowing_chart_caches(&seq, &bad, &base, &p.chart_origins, true).is_err());
    }
    // an empty record (no origin) refuses the extra point
    assert!(chart_output_allowance(&seq, &journal, &base, &Default::default()).is_err());
    p.finish();
}

/// Round 2 M1: the first row of the range is deleted, so the output's range starts at C2 and
/// point 0 is still C1's: 19 is right, 3 (C2's Base cache) is wrong.
#[test]
fn deleting_the_first_row_of_the_chart_range_keeps_point_numbers() {
    assert_allowance(&[row_op(0, 1, false)], "Sheet1!$C$1:$C$2", &["3", "4"]);
}

/// A row in the middle of the range is deleted: point 0 is untouched.
#[test]
fn deleting_a_middle_row_of_the_chart_range() {
    assert_allowance(&[row_op(1, 1, false)], "Sheet1!$C$1:$C$2", &["3", "4"]);
}

/// A row is inserted inside the range: point 0 is untouched, and the new row has no Base cache.
#[test]
fn inserting_a_row_inside_the_chart_range() {
    assert_allowance(&[row_op(1, 1, true)], "Sheet1!$C$1:$C$4", &["3", "4"]);
}

/// A row is inserted above the range: the output's range starts at C2, point 0 is the old C1.
#[test]
fn inserting_a_row_above_the_chart_range() {
    assert_allowance(&[row_op(0, 1, true)], "Sheet1!$C$2:$C$4", &["3", "4"]);
}

/// Most of the range is deleted (two of three rows): the output's range is `C1:C1`.
#[test]
fn deleting_most_of_the_chart_range() {
    assert_allowance(&[row_op(0, 2, false)], "Sheet1!$C$1:$C$1", &["3", "4"]);
}

/// The whole range is deleted: both sides refuse (`ReferenceDeleted`) and change nothing
/// (`Pair::step_structural` asserts the refused op left the sequential workbook byte-equal).
#[test]
fn deleting_the_whole_chart_range_is_refused_and_changes_nothing() {
    use super::fixtures::position_workbook_flat;
    let mut p = Pair::new(&position_workbook_flat());
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$C$1:$C$3"));
    let add = crate::journal::op::SheetCall::AddChart { name: "Plot".into(), chart: Box::new(chart), position: 2 };
    p.step(OpInput { sheet: 0, kind: OpKind::Sheet(add) }).unwrap();
    let before = p.seq.to_bytes().unwrap();
    let e = p.step_structural(row_op(0, 3, false)).unwrap_err();
    assert!(matches!(e, Error::ReferenceDeleted { .. }), "{e:?}");
    assert_eq!(p.seq.to_bytes().unwrap(), before);
    p.finish();
}
