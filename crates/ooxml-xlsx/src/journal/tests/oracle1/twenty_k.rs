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
