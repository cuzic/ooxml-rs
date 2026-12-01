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

/// J1e-1 (fixed by PR #217, canonical attribute order): the shrunk case of a 20,000-case difference. F
/// bolds nothing and writes a fill (E1) and two dates (F4, E1); L adds a
/// style round trip on F4 (a red fill, then back), which creates the
/// `xf` {numFmt 14, red fill} first, with `applyNumberFormat applyFill` in
/// that order. F's own date on E1 (red fill) then finds that `xf` by
/// content, while F alone creates it as `applyFill applyNumberFormat`. The
/// parts are equal in P and differ in the attribute order of one `xf`.
#[test]
fn xf_attribute_order_does_not_depend_on_history() {
    let case = Case {
        fx: Fx::Group,
        variant: 3,
        f: vec![
            FOp::Single { pos: 142, call: FCall::Style(2, 2), rt: None },
            FOp::Single { pos: 16, call: FCall::Date, rt: Some(2) },
            FOp::Single { pos: 202, call: FCall::Date, rt: Some(0) },
        ],
        noise: vec![],
    };
    check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
}

/// J1e-2 (fixed by PR #217): `D2` (a shared master) is written with a number,
/// then a string, then `set_font`; L adds a style round trip on `D2` after
/// the first write. The cell's attributes come out `s="1" t="s"` in L and
/// `t="s" s="1"` in F: the order in which `s` and `t` are set follows the
/// history. Equal in P.
#[test]
fn cell_attribute_order_does_not_depend_on_history() {
    let case = Case {
        fx: Fx::Group,
        variant: 3,
        f: vec![
            FOp::Single { pos: 9, call: FCall::Num(0), rt: Some(0) },
            FOp::Single { pos: 229, call: FCall::Str(0), rt: None },
            FOp::Single { pos: 149, call: FCall::Style(0, 0), rt: None },
        ],
        noise: vec![],
    };
    check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
}

/// Open question (J1e-3), from PR #217's review: noise on a cell the Base
/// lacks. A value written and then cleared leaves an empty `<c r="D3"/>`
/// (`<c r="B2" s="1"/>` under `B`'s column style) where F has no cell, so
/// the outputs differ in bytes and in P (a missing cell and an empty `c` are
/// different). ADR-0024 §4.4 says exactly this ("the created `c` still
/// differs from `None` in presence, so it is in the changed set and R2 does
/// not remove it"), and oracle 11's noise is limited to cells R2 can restore,
/// so the generator has no such block; this fixed case shows the behaviour.
/// If the ADR wants R2 to remove such a `c` (restore to a `None` snapshot),
/// `write_back`'s `cur == t.state` must compare content only for a missing
/// snapshot, and this test becomes the check.
#[test]
#[ignore = "open question J1e-3: a cell the Base lacks keeps an empty c after a write and a clear (ADR §4.4)"]
fn a_cell_the_base_lacks_is_not_restored_to_missing() {
    for a1 in ["D3", "B2"] {
        for ops in [
            vec![c1(a1, CellCall::Number(5.5)), c1(a1, CellCall::ClearValue)],
            vec![c1(a1, s("n1")), c1(a1, CellCall::ClearValue)],
        ] {
            let p = item_ops(&oracle_base(), vec![], noise(ops.clone()), 1);
            run_plan(&p, None).unwrap_or_else(|e| panic!("{a1} {ops:?}: {e}"));
        }
    }
}

/// J1g (20,000-case run of oracle 11): a generator bug, fixed. Variant 4's
/// noise (excluded cells, compared in P only) ran after F's hyperlink with
/// text had written the anchor `E2` (a shared member of `C2:E3`); the "write
/// back" of the Base formula then changed the cell, so F and L differed in P.
/// Noise on a cell F writes now goes before F's first op there, as in variant 2.
#[test]
fn noise_on_a_shared_member_before_a_hyperlink_text_anchor() {
    let case = Case {
        fx: Fx::Group,
        variant: 4,
        f: vec![
            FOp::Single { pos: 0, call: FCall::Num(0), rt: None },
            FOp::Barrier(27, 89, 84),
        ],
        noise: vec![NoiseG { cell: 210, block: 0, a: 0, slot: 53 }],
    };
    check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
}

/// J1g (20,000-case run of oracle 11, `cc 2a8ba8ae...`): variant 4's noise
/// writes the Base text back on `C2`, a shared member, which splits the group;
/// F's `merge_clearing("C1:C2")` is then refused in L and accepted in F. The
/// sequential API refuses by group storage, so the two histories are not
/// comparable and the case is skipped, not failed.
#[test]
fn variant_4_cases_with_different_refusals_are_skipped() {
    let case = Case {
        fx: Fx::Group,
        variant: 4,
        f: vec![
            FOp::Single { pos: 0, call: FCall::Num(0), rt: None },
            FOp::Single { pos: 0, call: FCall::Num(0), rt: None },
            FOp::Barrier(25, 172, 0),
        ],
        noise: vec![NoiseG { cell: 153, block: 0, a: 0, slot: 12 }],
    };
    check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
}

/// J1g (20,000-case run of oracle 11, `cc 33695a7a...`): oracle 4 on F alone
/// (no noise). F writes `C2` (a shared member), then the master `D2` (the
/// group hands off to `E2`), then a hyperlink with text on `E2` (it hands off
/// again, to `C3`). A barrier op's targets were its named cells only, so the
/// new master `C3` was rewritten outside the changed set. Fixed: a targeted
/// master's whole group is a target (`Journal::barrier_targets`).
#[test]
fn a_barrier_write_over_a_hand_off_master_tracks_the_new_master() {
    let case = Case {
        fx: Fx::Group,
        variant: 1,
        f: vec![
            FOp::Write(vec![(219, WLit::Num(0))]),
            FOp::Single { pos: 199, call: FCall::Num(0), rt: None },
            FOp::Barrier(27, 17, 104),
        ],
        noise: vec![],
    };
    check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
    // and the mutant that names no group member is caught by it
    let r = std::panic::catch_unwind(|| check_case(&case, Some(SaveMutant::NoHandOffTargets)));
    assert!(r.map_or(true, |r| r.is_err()), "NoHandOffTargets survives");
}
