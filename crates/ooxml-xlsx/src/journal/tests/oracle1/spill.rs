//! Oracle 1: a dynamic-array spill over a cell a cache depends on (issue #464).

use super::*;

/// The shrunk case of issue #464 (`keyed_case_s`, no chart sheet needed for the failure).
fn case464() -> Case {
    Case {
        fx: Fx::Group,
        ops: vec![
            GenOp::SheetOp(SheetG { kind: 3, which: 0, name: 0 }),
            GenOp::Bait(0),
            GenOp::Content(Where::Grid(0, 0), Value::Revert),
            GenOp::Content(Where::Grid(0, 0), Value::Revert),
            GenOp::Write(vec![(Where::Hot(2), WVal::Number(1.0))], true),
            GenOp::Style(Where::Hot(0), StyleK::Font(false)),
            GenOp::Bait(0),
            GenOp::Content(Where::Grid(2, 0), Value::Lit(Lit::Dynamic("_xlfn.SEQUENCE(3)"))),
            GenOp::TwoHalf(Where::Hot(1), 0),
        ],
        fault: None,
    }
}

#[test]
fn a_spill_over_a_dependency_leaves_no_stale_cache_issue_464() {
    let mut tally = Tally::default();
    drive(&case464(), &mut tally, &mut FaultQueue::new()).finish_live();
}

/// The shrunk case of issue #582 (`chart_case_s`): a `SEQUENCE` spill, a chart
/// sheet, a column op on `Sheet2` and a revert of a shared group's input.
fn case582() -> Case {
    use GenOp::{Content, SharedBait, Style};
    let c_rev = || Content(Where::Hot(0), Value::Revert);
    let font = || Style(Where::Hot(0), StyleK::Font(false));
    Case {
        fx: Fx::Group,
        ops: vec![
            GenOp::Bait(0),
            c_rev(),
            font(),
            font(),
            Style(Where::Hot(6), StyleK::Format),
            GenOp::SheetOp(SheetG { kind: 3, which: 0, name: 4 }),
            Content(Where::Grid(0, 1), Value::Lit(Lit::Dynamic("_xlfn.SEQUENCE(3)"))),
            c_rev(),
            c_rev(),
            font(),
            font(),
            c_rev(),
            font(),
            c_rev(),
            c_rev(),
            GenOp::RowCol(Rc { sheet2: true, row: false, first: 0, len: 1, shape: 0, prop: 0, val: 0 }),
            c_rev(),
            c_rev(),
            font(),
            font(),
            font(),
            GenOp::TwoHalf(Where::Earlier(23), 0),
            font(),
            c_rev(),
            c_rev(),
            c_rev(),
            font(),
            SharedBait,
            c_rev(),
            SharedBait,
        ],
        fault: None,
    }
}

#[test]
fn a_spill_then_a_reverted_shared_input_leaves_no_stale_cache_issue_582() {
    let mut tally = Tally::default();
    drive(&case582(), &mut tally, &mut FaultQueue::new()).finish_live();
}

/// The same, then one more sheet op: the epoch that restored `A2` closes, and its
/// sensitive style write must reach the carried mark (`close_epoch`).
#[test]
fn a_restored_carried_cell_keeps_its_style_seed_across_the_next_epoch_issue_582() {
    let mut case = case582();
    case.ops.push(GenOp::SheetOp(SheetG { kind: 3, which: 0, name: 5 }));
    let mut tally = Tally::default();
    drive(&case, &mut tally, &mut FaultQueue::new()).finish_live();
    assert_eq!(tally.charts_ok, 2, "both chart sheets are accepted");
}

/// #583 m1: a carried cell whose style differs from the Base with no style seed
/// (`A1` made italic, then bold too, while the workbook was not style-sensitive;
/// a sheet op between them closes the epoch), then, sensitive, one style write
/// back to the epoch's snapshot (the italic `xf`). That call takes
/// `write_back`'s restore branch, and its own seq must stay a style seed:
/// `C1 = A1*2` loses its `<v>`.
#[test]
fn a_carried_cell_restored_by_a_sensitive_style_write_keeps_its_seed() {
    use GenOp::{Content, SheetOp, Style};
    let a1 = |k| Style(Where::Grid(0, 0), k);
    let case = Case {
        fx: Fx::Oracle("A1:C5"),
        ops: vec![
            a1(StyleK::Font(false)),
            SheetOp(SheetG { kind: 0, which: 0, name: 0 }),
            a1(StyleK::Font(true)),
            Content(Where::Grid(6, 4), Value::Lit(Lit::Dynamic("_xlfn.SEQUENCE(3)"))),
            a1(StyleK::Session(0)),
        ],
        fault: None,
    };
    drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
}
