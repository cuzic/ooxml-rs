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
