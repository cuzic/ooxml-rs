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
                crate::mutant_env::own();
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

#[test]
fn dimension_still_rejects_growth_on_an_unaffected_sheet() {
    use super::fixed::rezip_replace;
    use super::fixtures::position_workbook_flat;
    use super::predicates::p_dimension;

    let source = position_workbook_flat();
    let mut pair = Pair::new(&source);
    pair.step(ren("Sheet2", "Zed")).unwrap();
    let record = pair.journal_side_record(&pair.j);
    assert_eq!(record.loosened_sheets, [1].into());
    let saved = pair.j.save().unwrap();
    let base = Doc::of(&source);
    p_dimension(&base, &Doc::of_model(&saved, &pair.model), &record).unwrap();
    let damaged = rezip_replace(
        &saved,
        "xl/worksheets/sheet1.xml",
        r#"<dimension ref="A1:C8"/>"#,
        r#"<dimension ref="A1:J8"/>"#,
    );
    let outcome = p_dimension(&base, &Doc::of_model(&damaged, &pair.model), &record);
    assert!(
        matches!(&outcome, Err(reason) if reason.contains("sheet 0: no cell differs")),
        "unaffected sheet growth was missed: {outcome:?}"
    );
    let affected = rezip_replace(
        &saved,
        "xl/worksheets/sheet2.xml",
        r#"<dimension ref="A1:A2"/>"#,
        r#"<dimension ref="A1:D9"/>"#,
    );
    p_dimension(&base, &Doc::of_model(&affected, &pair.model), &record).unwrap();
}

#[test]
fn dimension_keeps_real_table_writes_across_sheet_epoch() {
    use super::fixed::rezip_replace;
    use super::fixtures::position_workbook_flat;
    use super::predicates::p_dimension;

    let source = position_workbook_flat();
    let mut pair = Pair::new(&source);
    let base = Doc::of(&source);
    pair.step(super::barrier2::table("H7:J9", |table| table)).unwrap();
    let post_table = Doc::of_model(&pair.j.shadow().to_bytes().unwrap(), &pair.model);
    let observed: BTreeSet<_> = ["H7", "I7", "J7"]
        .into_iter()
        .map(|address| pair.model.id_of((0, at(address))))
        .filter(|&cell| post_table.content_differs(&base, cell, true))
        .collect();
    assert_eq!(observed.len(), 3);
    assert!(observed.is_subset(&pair.journal_side_record(&pair.j).targets));
    pair.step(ren("Sheet2", "Zed")).unwrap();
    let after = pair.journal_side_record(&pair.j);
    assert_eq!(after.loosened_sheets, [1].into());
    assert!(observed.is_disjoint(&after.targets));
    assert_eq!(after.dimension_barrier_cells, observed);
    assert!(observed.is_subset(&after.changed));

    let saved = pair.finish().journal.unwrap();
    let output = Doc::of_model(&saved, &pair.model);
    p_dimension(&base, &output, &after).unwrap();
    let mut missing_mark = after.clone();
    missing_mark.changed.remove(&(0, at("H7")));
    let outcome = p_dimension(&base, &output, &missing_mark);
    assert!(
        matches!(&outcome, Err(reason) if reason.contains("H7 differs from the Base but is not in the changed set")),
        "the observation must not replace the Journal's changed evidence: {outcome:?}"
    );
    let damaged = rezip_replace(
        &saved,
        "xl/worksheets/sheet1.xml",
        r#"<dimension ref="A1:J8"/>"#,
        r#"<dimension ref="A1:G8"/>"#,
    );
    let outcome = p_dimension(&base, &Doc::of_model(&damaged, &pair.model), &after);
    assert!(
        matches!(&outcome, Err(reason) if reason.contains("H7 is outside")),
        "the dimension missed an observed write: {outcome:?}"
    );
}

#[test]
fn dimension_barrier_observation_ignores_unchanged_headers_and_refusals() {
    use super::fixed::rezip_replace;
    use super::fixtures::position_workbook_flat;
    use super::predicates::p_dimension;

    let mut fixture = Workbook::from_bytes(position_workbook_flat()).unwrap();
    for (address, header) in [("H7", "Name"), ("I7", "Quantity"), ("J7", "Price")] {
        let at = at(address);
        fixture.worksheet().unwrap().cell_mut(at.row, at.col).unwrap().set_string(header).unwrap();
    }
    let source = fixture.to_bytes().unwrap();
    let mut pair = Pair::new(&source);
    let input = super::barrier2::table("H7:J9", |table| {
        table.columns([crate::Col::new("Name"), crate::Col::new("Quantity"), crate::Col::new("Price")])
    });
    pair.step(input.clone()).unwrap();
    assert!(pair.dimension_barrier_cells.is_empty());
    assert!(pair.step(input).is_err());
    assert!(pair.dimension_barrier_cells.is_empty());
    pair.step(ren("Sheet2", "Zed")).unwrap();
    let record = pair.journal_side_record(&pair.j);
    let saved = pair.j.save().unwrap();
    let damaged = rezip_replace(
        &saved,
        "xl/worksheets/sheet1.xml",
        r#"<dimension ref="A1:J8"/>"#,
        r#"<dimension ref="A1:K8"/>"#,
    );
    let outcome = p_dimension(&Doc::of(&source), &Doc::of_model(&damaged, &pair.model), &record);
    assert!(
        matches!(&outcome, Err(reason) if reason.contains("sheet 0: no cell differs")),
        "a no-op header must not excuse growth: {outcome:?}"
    );
}

#[test]
fn dimension_tracks_sheet_identity_after_moves() {
    use super::fixed::rezip_replace;
    use super::predicates::p_dimension;

    let source = super::sheets::book();
    let mut pair = Pair::new(&source);
    pair.step(super::sheets::mv(0, 3)).unwrap();
    let mut table = super::barrier2::table("H7:J9", |table| table);
    table.sheet = 3;
    pair.step(table).unwrap();
    pair.step(ren("Sc", "Zed")).unwrap();
    let record = pair.journal_side_record(&pair.j);
    assert_eq!(record.loosened_sheets, [0, 2, 3].into());
    let saved = pair.j.save().unwrap();
    let base = Doc::of(&source);
    p_dimension(&base, &Doc::of_model(&saved, &pair.model), &record).unwrap();
    let lost_header = rezip_replace(
        &saved,
        "xl/worksheets/sheet1.xml",
        r#"<dimension ref="A1:J7"/>"#,
        r#"<dimension ref="A1:G7"/>"#,
    );
    let outcome = p_dimension(&base, &Doc::of_model(&lost_header, &pair.model), &record);
    assert!(
        matches!(&outcome, Err(reason) if reason.contains("H7 is outside")),
        "coverage must follow a moved sheet's logical identity: {outcome:?}"
    );
    assert_eq!(
        record.dimension_barrier_cells,
        ["H7", "I7", "J7"].into_iter().map(|address| (0, at(address))).collect()
    );
    let damaged = rezip_replace(
        &saved,
        "xl/worksheets/sheet2.xml",
        r#"<dimension ref="A1:A3"/>"#,
        r#"<dimension ref="A1:D9"/>"#,
    );
    let outcome = p_dimension(&base, &Doc::of_model(&damaged, &pair.model), &record);
    assert!(
        matches!(&outcome, Err(reason) if reason.contains("sheet 1: no cell differs")),
        "the untouched logical Sb sheet must stay strict: {outcome:?}"
    );
}

#[test]
fn dimension_bounds_a_restored_cell_carried_across_a_chart_epoch() {
    use super::fixed::rezip_replace;
    use crate::journal::op::{ColCall, SheetCall};
    use super::predicates::p_dimension;

    let source = oracle_workbook("A1:C5");
    let base = Doc::of(&source);
    let mut pair = Pair::new(&source);
    pair.step(num("D2", 1.0)).unwrap();
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
    pair.step(OpInput {
        sheet: 0,
        kind: OpKind::Sheet(SheetCall::AddChart { name: "Extra2".into(), chart: Box::new(chart), position: 2 }),
    }).unwrap();
    pair.step(OpInput {
        sheet: 1,
        kind: OpKind::Cols { first: 0, last: 0, call: ColCall::Width(10.0) },
    }).unwrap();
    pair.step(c1("D2", CellCall::StringInline("il".into()))).unwrap();

    let record = pair.journal_side_record(&pair.j);
    assert!(!record.loosened_sheets.contains(&0));
    let saved = pair.finish_live().journal.unwrap();
    let doc = |bytes: &[u8]| Doc::of_model(bytes, &pair.model);
    assert_eq!(doc(&saved).dimension(0).as_deref(), Some("A1:D5"));
    p_dimension(&base, &doc(&saved), &record).unwrap();

    for changed in [r#"<dimension ref="A1:C5"/>"#, r#"<dimension ref="A1:E5"/>"#] {
        let damaged = rezip_replace(
            &saved, "xl/worksheets/sheet1.xml", r#"<dimension ref="A1:D5"/>"#, changed,
        );
        let error = p_dimension(&base, &doc(&damaged), &record).unwrap_err();
        assert!(error.contains("outside carry bounds A1:D5 through A1:D5"), "{error}");
    }
    let damaged = rezip_replace(
        &saved, "xl/worksheets/sheet1.xml", r#"<dimension ref="A1:D5"/>"#,
        r#"<dimension ref="A1:D5" extra="changed"/>"#,
    );
    let error = p_dimension(&base, &doc(&damaged), &record).unwrap_err();
    assert!(error.contains("content besides ref changed"), "{error}");
}

#[test]
fn dimension_carry_follows_an_unaffected_sheet_id_across_a_move() {
    use super::fixed::rezip_replace;
    use super::fixtures::{custom_styles, package};
    use super::predicates::p_dimension;
    use super::sheets::mv;

    let source = package(
        &[
            ("Sheet1", "<sheetData/>".into()),
            ("Sheet2", r#"<dimension ref="A1:C5"/><sheetData><row r="2"><c r="D2"><v>7</v></c></row></sheetData>"#.into()),
            ("Sheet3", "<sheetData/>".into()),
        ],
        &[],
        None,
        &custom_styles(false),
    );
    let base = Doc::of(&source);
    let mut pair = Pair::new(&source);
    pair.step(cell(1, "D2", CellCall::Number(1.0))).unwrap();
    pair.step(mv(0, 2)).unwrap();
    assert_eq!(pair.model.id_of((0, at("D2"))), (1, at("D2")));
    pair.step(cell(0, "D2", CellCall::Number(7.0))).unwrap();
    let record = pair.journal_side_record(&pair.j);
    assert_eq!(record.loosened_sheets, [0, 2].into());
    let saved = pair.finish().journal.unwrap();
    let doc = |bytes: &[u8]| Doc::of_model(bytes, &pair.model);
    assert_eq!(doc(&saved).dimension(0).as_deref(), Some("A1:D5"));
    p_dimension(&base, &doc(&saved), &record).unwrap();

    for changed in [r#"<dimension ref="A1:C5"/>"#, r#"<dimension ref="A1:E5"/>"#] {
        let damaged = rezip_replace(
            &saved, "xl/worksheets/sheet2.xml", r#"<dimension ref="A1:D5"/>"#, changed,
        );
        let error = p_dimension(&base, &doc(&damaged), &record).unwrap_err();
        assert!(error.contains("sheet 1: A1:") && error.contains("outside carry bounds"), "{error}");
    }
}

#[test]
fn dimension_carry_does_not_expand_for_unclosed_or_inside_edits() {
    for boundary in [None, Some(ren("Sheet2", "Sheet2")), Some(ren("Missing", "Lost"))] {
        let source = oracle_workbook("A1:C5");
        let mut pair = Pair::new(&source);
        pair.step(num("D2", 1.0)).unwrap();
        if let Some(step) = boundary {
            let _ = pair.step(step);
        }
        pair.step(c1("D2", CellCall::StringInline("il".into()))).unwrap();
        let saved = pair.finish().journal.unwrap();
        assert_eq!(Doc::of(&saved).dimension(0).as_deref(), Some("A1:C5"));
    }
    let source = oracle_workbook("A1:D5");
    let mut pair = Pair::new(&source);
    pair.step(num("D2", 1.0)).unwrap();
    pair.step(ren("Sheet2", "Zed")).unwrap();
    pair.step(c1("D2", CellCall::StringInline("il".into()))).unwrap();
    let saved = pair.finish().journal.unwrap();
    assert_eq!(Doc::of(&saved).dimension(0).as_deref(), Some("A1:D5"));
}

#[test]
fn dimension_raw_only_carry_is_possible_without_requiring_growth() {
    use super::fixed::rezip_replace;
    use super::fixtures::{custom_styles, package};
    use super::predicates::p_dimension;

    let source = package(
        &[
            ("Sheet1", r#"<dimension ref="A1:C5"/><sheetData><row r="2"><c r="D2" s="1"><v>1</v></c></row></sheetData>"#.into()),
            ("Sheet2", "<sheetData/>".into()),
        ],
        &[],
        None,
        &custom_styles(true),
    );
    let base = Doc::of(&source);
    let mut pair = Pair::new(&source);
    pair.step(c1("D2", CellCall::StyleIndex(4))).unwrap();
    pair.step(ren("Sheet2", "Zed")).unwrap();
    pair.step(c1("D2", CellCall::StyleIndex(1))).unwrap();
    let record = pair.journal_side_record(&pair.j);
    let saved = pair.finish().journal.unwrap();
    let out = Doc::of_model(&saved, &pair.model);
    assert_eq!(out.dimension(0).as_deref(), Some("A1:D5"));
    assert!(!out.content_differs(&base, (0, at("D2")), true));

    // The independent observation knows the lexical style index changed,
    // without knowing that the product's snapshot treats it as a difference.
    let smaller = rezip_replace(
        &saved, "xl/worksheets/sheet1.xml", r#"<dimension ref="A1:D5"/>"#,
        r#"<dimension ref="A1:C5"/>"#,
    );
    p_dimension(&base, &Doc::of_model(&smaller, &pair.model), &record).unwrap();
}

/// Issue #536: a hyperlink whose text is the cell's own string (D2's inline "il",
/// now rewritten as a shared string, #540) rewrites the node. P cannot tell the cell from the Base's, yet it is in the changed
/// set, so the save grows `dimension` by it (ADR-0024 §4.4, §7.2 step 4); the
/// predicate requires that growth and no more.
#[test]
fn dimension_may_grow_by_a_barrier_written_cell_p_cannot_tell_from_the_base() {
    use super::fixed::rezip_replace;
    use super::predicates::p_dimension;

    let source = oracle_workbook("A1:A2");
    let mut pair = Pair::new(&source);
    let base = Doc::of(&source);
    pair.step(super::barrier::link("D2", crate::Link::Url("https://example.com/a".into()), Some("il")))
        .unwrap();
    let record = pair.journal_side_record(&pair.j);
    let saved = pair.finish().journal.unwrap();
    let output = Doc::of_model(&saved, &pair.model);
    p_dimension(&base, &output, &record).unwrap();
    let damaged = rezip_replace(
        &saved,
        "xl/worksheets/sheet1.xml",
        r#"<dimension ref="A1:D2"/>"#,
        r#"<dimension ref="A1:E2"/>"#,
    );
    let outcome = p_dimension(&base, &Doc::of_model(&damaged, &pair.model), &record);
    assert!(outcome.is_err(), "the dimension grew past the changed cell: {outcome:?}");
    // growth is required, not only allowed (PR #538 m1): the Base's ref is refused
    let skipped = rezip_replace(
        &saved,
        "xl/worksheets/sheet1.xml",
        r#"<dimension ref="A1:D2"/>"#,
        r#"<dimension ref="A1:A2"/>"#,
    );
    let outcome = p_dimension(&base, &Doc::of_model(&skipped, &pair.model), &record);
    assert!(outcome.is_err(), "the growth by the changed cell was skipped: {outcome:?}");
}
