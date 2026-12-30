//! J2e's additions to the mutant ledger (ADR-0024 oracle 9): the J2 rows. Every
//! mutant has a fixed case that kills it (named in the ADR's "J2 acceptance"
//! note); this file adds the **generated** direction, over oracle 1's structural
//! generator (`structural_case_s`, which draws row and column ops and sheet ops)
//! and the splice and sheet generators of oracle 11, and records which mutants
//! the generated cases kill and which only fixed cases do.

use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::TestRunner;

use super::oracle1::{Case, FaultQueue, Tally, carried_case_s, drive, structural_case_s};
use crate::lib_journal::structural::StructuralMutant as SM;
use crate::lib_journal::commit::SaveMutant as M;

/// Cases of the structural generator that fail with the mutant on, out of `n`.
fn generated(save: Option<M>, structural: Option<SM>, n: u32) -> u32 {
    generated_from(structural_case_s(), save, structural, n)
}

fn generated_from(strat: impl Strategy<Value = Case>, save: Option<M>, structural: Option<SM>, n: u32) -> u32 {
    let mut runner = TestRunner::deterministic();
    let mut killed = 0;
    for _ in 0..n {
        let case = strat.new_tree(&mut runner).unwrap().current();
        let r = std::panic::catch_unwind(|| {
            let mut tally = Tally::default();
            tally.mutant = save;
            tally.struct_mutant = structural;
            drive(&case, &mut tally, &mut FaultQueue::new()).finish();
        });
        killed += u32::from(r.is_err());
    }
    killed
}

/// Which mutants the generated structural cases kill. The generator runs
/// `OOXML_J2E_LEDGER_CASES` cases per mutant (default 400, deterministic).
#[test]
#[ignore = "a measurement (about a minute in release): OOXML_J2E_LEDGER_CASES"]
fn the_generated_structural_cases_kill_these_mutants() {
    let n = std::env::var("OOXML_J2E_LEDGER_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    let save = [M::ChainKept, M::StructuralStripsDropped, M::DeadMarkDropsFx, M::C7SkipsCarried, M::NothingWrittenIgnoresStructural];
    let structural = [SM::StepMapOnText, SM::OwnSheetOnly, SM::RestoreClearsCarried, SM::DropCarriedStyleSeeds, SM::CalcDropped, SM::ReplayDraws];
    let mut report = Vec::new();
    for m in save {
        report.push((format!("{m:?}"), generated(Some(m), None, n)));
    }
    for m in structural {
        report.push((format!("{m:?}"), generated(None, Some(m), n)));
    }
    // the write-then-structural generator, for the two marks the general one misses
    for m in [M::DeadMarkDropsFx, M::C7SkipsCarried] {
        report.push((format!("{m:?} (carried)"), generated_from(carried_case_s(), Some(m), None, n * 4)));
    }
    eprintln!("generated structural kills out of {n}: {report:?}");
    let get = |name: &str| report.iter().find(|(k, _)| k == name).map(|(_, v)| *v).unwrap();
    for name in EXPECTED_GENERATED {
        assert!(get(name) > 0, "{name} survives {n} generated structural cases: {report:?}");
    }
}

/// The mutants the generated cases are expected to kill (the others are
/// killed by fixed cases only; see the ADR's J2 acceptance note).
const EXPECTED_GENERATED: &[&str] =
    &["ChainKept", "StructuralStripsDropped", "NothingWrittenIgnoresStructural", "CalcDropped"];

/// The mutants with a high kill rate (30 to 80 percent of generated cases in the
/// 400-case measurement) die within 40 cases: a CI-sized check that the
/// generator keeps reaching them. `DeadMarkDropsFx` and `C7SkipsCarried` are
/// killed by fixed cases only (0 of 1,600 cases of the write-then-structural
/// generator): a Base formula cell must be overwritten and have exactly its row or
/// column deleted, or a cell restored in a later epoch must differ in `dimension`.
#[test]
fn the_generated_structural_cases_kill_the_common_mutants() {
    if crate::journal::skip_in_pr("the_generated_structural_cases_kill_the_common_mutants") {
        return;
    }
    assert!(generated(Some(M::ChainKept), None, 40) > 0, "ChainKept");
    assert!(generated(Some(M::StructuralStripsDropped), None, 40) > 0, "StructuralStripsDropped");
    assert!(generated(None, Some(SM::CalcDropped), 40) > 0, "CalcDropped");
}

