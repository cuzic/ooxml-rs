//! The 20,000-case runs of oracle 1 with the save (ADR-0024 Delivery, J1
//! acceptance), by hand:
//! `OOXML_J1_CASES=20000 cargo test --release -p ooxml-xlsx --all-features --lib oracle1_20k -- --ignored`.
//! Their own regression file keeps the seeds of differences that are still
//! open, so the default 256-case run in CI does not replay them.

use super::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("OOXML_J1_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000)
    ))]

    /// Sequential application equals the Journal (shadow, then the saved
    /// output of the live Journal and of a replay), P and every predicate.
    #[test]
    #[ignore = "20,000 cases: run by hand (OOXML_J1_CASES)"]
    fn oracle1_20k(case in case_s()) {
        let mut tally = Tally::default();
        drive(&case, &mut tally, &mut FaultQueue::new()).finish_live();
    }

    /// The same over style-sensitive workbooks (R3 (c)).
    #[test]
    #[ignore = "20,000 cases: run by hand (OOXML_J1_CASES)"]
    fn oracle1_sensitive_20k(case in sensitive_case_s()) {
        let mut tally = Tally::default();
        drive(&case, &mut tally, &mut FaultQueue::new()).finish_live();
    }
}

/// J1g blocker (20,000-case run of oracle 1 over the style-sensitive
/// workbook, `cc 4d9f914f...`), by hand-minimizing the shrunk case: `A1` gets
/// a font while `E1 = CELL("format",A1)` is there (the sequential side
/// strips `C1 = A1*2` and records `A1` as a style seed), `E1` is then
/// overwritten (the workbook is no longer style-sensitive), `A1`'s style is
/// reverted (R2 clears the Journal's seed) and a font is written again (no
/// seed: the workbook is not sensitive). The Journal keeps `C1`'s cache, which
/// is right (nothing reads a style any more); the oracle's Journal side
/// takes the sequential side's per-call record and still demands the strip.
/// An oracle-versus-R3 (c) question, not a Journal defect: see the PR body.
#[test]
#[ignore = "J1g blocker: oracle 1's Journal-side style seeds ignore a revert (PR body, Open questions)"]
fn a_style_seed_the_journal_cleared_by_a_revert_is_still_demanded_by_the_oracle() {
    let case = Case {
        fx: Fx::Sensitive,
        ops: vec![
            GenOp::Style(Where::Earlier(0), StyleK::Font(false)),
            GenOp::TwoHalf(Where::Hot(2), 0),
            GenOp::Style(Where::Earlier(0), StyleK::Index(0)),
            GenOp::Style(Where::Earlier(0), StyleK::Font(false)),
        ],
        fault: None,
    };
    drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
}

/// J1g (20,000-case run of oracle 1 over the style-sensitive workbook): a style
/// write on `E1 = CELL("format", A1)` itself strips nothing sequentially (a
/// style seed never strips its own cell), but `finish_calc`'s empty content
/// walk still returned the `Everything` formulas, `E1` among them. Fixed in
/// `calc_strip_deps`; the mutant (the walk back) is caught by this case.
#[test]
fn a_style_write_on_a_style_reading_formula_keeps_its_cache() {
    let mut p = Pair::new(&super::super::normalized::sensitive_workbook());
    p.step(cell(0, "E1", CellCall::Font(italic()))).unwrap();
    p.finish_live();
}
