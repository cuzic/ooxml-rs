//! The 20,000-case run of oracle 11, by hand:
//! `OOXML_J1_CASES=20000 cargo test --release -p ooxml-xlsx --lib history_independence_20k -- --ignored`.
//! Its own regression file (`proptest-regressions/journal/tests/history/twenty_k.txt`)
//! keeps the seeds of differences that are still open, so the default 256-case
//! run in CI does not replay them.

use super::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("OOXML_J1_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000)
    ))]

    #[test]
    #[ignore = "20,000 cases: run by hand (OOXML_J1_CASES)"]
    fn history_independence_20k(case in case_s()) {
        check_case(&case, None).map_err(TestCaseError::fail)?;
    }
}

/// Open question (J1e-1): the shrunk case of a 20,000-case difference. F
/// bolds nothing and writes a fill (E1) and two dates (F4, E1); L adds a
/// style round trip on F4 (a red fill, then back), which creates the
/// `xf` {numFmt 14, red fill} first, with `applyNumberFormat applyFill` in
/// that order. F's own date on E1 (red fill) then finds that `xf` by
/// content, while F alone creates it as `applyFill applyNumberFormat`. The
/// parts are equal in P and differ in the attribute order of one `xf`.
#[test]
#[ignore = "open question J1e-1: an xf's attribute order depends on which op created it first"]
fn xf_attribute_order_does_not_depend_on_history() {
    let case = Case {
        fx: Fx::Group,
        variant: 3,
        f: vec![
            FOp::Single { pos: 142, call: FCall::Style(2, 2), pre: false, rt: None },
            FOp::Single { pos: 16, call: FCall::Date, pre: false, rt: Some(2) },
            FOp::Single { pos: 202, call: FCall::Date, pre: false, rt: Some(0) },
        ],
        noise: vec![],
    };
    check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
}

/// Open question (J1e-2): `D2` (a shared master) is written with a number,
/// then a string, then `set_font`; L adds a style round trip on `D2` after
/// the first write. The cell's attributes come out `s="1" t="s"` in L and
/// `t="s" s="1"` in F: the order in which `s` and `t` are set follows the
/// history. Equal in P.
#[test]
#[ignore = "open question J1e-2: a cell's s/t attribute order depends on history"]
fn cell_attribute_order_does_not_depend_on_history() {
    let case = Case {
        fx: Fx::Group,
        variant: 3,
        f: vec![
            FOp::Single { pos: 9, call: FCall::Num(0), pre: false, rt: Some(0) },
            FOp::Single { pos: 229, call: FCall::Str(0), pre: false, rt: None },
            FOp::Single { pos: 149, call: FCall::Style(0, 0), pre: false, rt: None },
        ],
        noise: vec![],
    };
    check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
}
