//! C6a (ADR-0024 §7.4 C6, the fallback): the rebase after a save under
//! [`SavePolicy::Rebase`]. Oracle 13 (a fresh open of the output is the
//! reference of the shadow) and oracle 12 are run under it as generated
//! tests (`bisim.rs`, `oracle1.rs`); this file holds the guard, the fixed
//! cases, the fallbacks and the mutants of the rebase.

use super::bisim::{bisimulate, compare, saved_with, steps};
use super::commit::{open, parts, run_ops, text};
use super::fixtures::oracle_workbook;
use super::*;
use crate::journal::DEFAULT_POLICY;
use crate::journal::SavePolicy;
use crate::journal::commit::SaveMutant;
use crate::journal::rebase::OUTCOMES;

/// Journals opened on this thread while it lives start under `policy`.
pub(super) struct PolicyGuard(Option<SavePolicy>);

pub(super) fn policy(p: SavePolicy) -> PolicyGuard {
    PolicyGuard(DEFAULT_POLICY.with(|c| c.replace(Some(p))))
}

impl Drop for PolicyGuard {
    fn drop(&mut self) {
        DEFAULT_POLICY.with(|c| c.set(self.0));
    }
}

/// `(rebased, fell back)` saves of this thread so far.
pub(super) fn outcomes() -> (u32, u32) {
    OUTCOMES.with(std::cell::Cell::get)
}

fn oracle() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

/// A first session that touches both sheets: values, a string, a style, a formula.
fn first_session() -> Vec<OpInput> {
    vec![
        num("A1", 6.0),
        c1("B3", CellCall::String("new".into())),
        c1("C3", CellCall::Fill(red())),
        formula("A3", "A1+1"),
        cell(1, "A1", CellCall::Number(5.0)),
    ]
}

/// Runs `l1`, saves, runs `l2`, saves, once per policy; the outputs and the
/// shadows (against a fresh open of each output) agree.
fn two_sessions(l1: &[OpInput], l2: &[OpInput]) -> (Vec<u8>, Vec<u8>) {
    let mut outs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for p in [SavePolicy::Reopen, SavePolicy::Rebase] {
        let mut j = open(&oracle(), None);
        j.set_save_policy(p);
        run_ops(&mut j, l1);
        let a = j.save().unwrap();
        let mut fresh = open(&a, None);
        compare(&mut j, &mut fresh, "after the first save").unwrap();
        run_ops(&mut j, l2);
        let b = j.save().unwrap();
        let mut fresh = open(&b, None);
        compare(&mut j, &mut fresh, "after the second save").unwrap();
        outs.push((a, b));
    }
    assert!(outs[0] == outs[1], "Rebase writes what Reopen writes");
    outs.remove(1)
}

#[test]
fn a_rebased_save_is_taken_and_equals_the_reopen() {
    let before = outcomes();
    let (_, second) = two_sessions(
        &first_session(),
        &[num("A5", 8.0), num("A1", 7.0), formula("C1", "A1+3")],
    );
    let after = outcomes();
    assert_eq!(
        after.0 - before.0,
        2,
        "both saves of the Rebase run were rebased"
    );
    assert_eq!(after.1, before.1, "none fell back");
    assert!(!second.is_empty());
}

/// What a rebase rebuilds and what it keeps, white-box: the sheet no session
/// op touched keeps its context and index (and is parsed again), the touched
/// one is rebuilt, the package is the output's and nothing is dirty.
#[test]
fn a_rebase_keeps_the_untouched_sheet_and_rebuilds_the_touched_one() {
    let mut j = open(&oracle(), None);
    j.set_save_policy(SavePolicy::Rebase);
    // parse both sheets in the session: a read of Sheet2, a write on Sheet1
    j.read_normalized(1, at("A1")).unwrap();
    // B3 is read by no formula of Sheet2, so the save leaves Sheet2's part alone
    run_ops(&mut j, &[c1("B3", CellCall::String("new".into()))]);
    j.shadow_mut().load_context(1).unwrap();
    j.shadow_mut().ensure_index(1).unwrap();
    assert!(j.shadow().contexts.contains_key(&1) && j.shadow().indexes.contains_key(&1));
    let out = j.save().unwrap();
    let sh = j.shadow();
    assert!(
        sh.rerendered_parts().is_empty(),
        "no part differs from the output's entry"
    );
    assert!(
        sh.to_bytes().unwrap() == out,
        "the package's original is the output"
    );
    assert!(
        sh.contexts.contains_key(&1) && sh.indexes.contains_key(&1),
        "the untouched sheet's state is kept"
    );
    assert!(
        sh.pkg.parsed_part("xl/worksheets/sheet2.xml").is_some(),
        "a context implies a parsed tree"
    );
    assert!(
        sh.contexts.contains_key(&0),
        "the first visible sheet is loaded as at open"
    );
}

/// The stale-span probe: the first save moves later clean nodes (a longer
/// value, a new cell), and the second session restores a cell from a snapshot
/// taken after the rebase. The next output is the first output byte for byte
/// and the shadow's package is the output (a kept shadow keeps the old
/// original and old spans).
#[test]
fn a_restore_in_the_second_session_reads_the_new_base() {
    for p in [SavePolicy::Reopen, SavePolicy::Rebase] {
        let mut j = open(&oracle(), None);
        j.set_save_policy(p);
        run_ops(
            &mut j,
            &[
                num("A1", 123456.789),
                c1("B2", CellCall::String("a longer text".into())),
                num("A3", 4.5),
            ],
        );
        let out1 = j.save().unwrap();
        assert!(
            j.shadow().rerendered_parts().is_empty(),
            "{p:?}: the output is the original"
        );
        assert!(
            j.shadow().to_bytes().unwrap() == out1,
            "{p:?}: the shadow serializes to the output"
        );
        run_ops(
            &mut j,
            &[
                num("A5", 8.0),
                formula("A5", "1+1"),
                num("A1", 1.0),
                num("A1", 123456.789),
            ],
        );
        let out2 = j.save().unwrap();
        assert!(
            out2 == out1,
            "{p:?}: a net no-op second session saves the first output"
        );
        // the part the second session never changed is the first output's entry
        assert_eq!(
            text(&parts(&out2), "xl/worksheets/sheet2.xml"),
            text(&parts(&out1), "xl/worksheets/sheet2.xml")
        );
    }
    // with no rebase the shadow keeps the old original: the probe sees it
    let mut j = open(&oracle(), Some(SaveMutant::NoReopen));
    j.set_save_policy(SavePolicy::Rebase);
    run_ops(
        &mut j,
        &[
            num("A1", 123456.789),
            c1("B2", CellCall::String("a longer text".into())),
        ],
    );
    let out = j.save().unwrap();
    assert!(
        !j.shadow().rerendered_parts().is_empty(),
        "the kept shadow still has re-rendered parts"
    );
    let _ = out;
}

/// A save a rebase cannot vouch for reopens the output, and says so in the
/// counters: an external hyperlink adds a relationships part for the sheet
/// (the part list changes).
#[test]
fn a_part_outside_the_whitelist_falls_back_to_the_reopen() {
    let link = || {
        super::barrier::link(
            "D3",
            crate::hyperlink::Link::Url("https://example.com/".into()),
            None,
        )
    };
    let before = outcomes();
    let mut j = open(&oracle(), None);
    j.set_save_policy(SavePolicy::Rebase);
    run_ops(&mut j, &[num("B3", 6.0), link()]);
    let out = j.save().unwrap();
    let after = outcomes();
    assert_eq!(
        (after.0 - before.0, after.1 - before.1),
        (0, 1),
        "a new part: reopened"
    );
    let mut fresh = open(&out, None);
    compare(&mut j, &mut fresh, "after the fallback").unwrap();
    let mut r = open(&oracle(), None);
    run_ops(&mut r, &[num("B3", 6.0), link()]);
    assert!(r.save().unwrap() == out, "the same bytes as the reopen");
}

/// A rebuild that fails falls back to the reopen: the save succeeds with the
/// same bytes and the Journal goes on (Err of the rebase is never the save's Err).
#[test]
fn a_failed_rebase_is_a_reopen() {
    let before = outcomes();
    let mut j = open(&oracle(), Some(SaveMutant::RebaseFails));
    j.set_save_policy(SavePolicy::Rebase);
    run_ops(&mut j, &first_session());
    let out = j.save().unwrap();
    let after = outcomes();
    assert_eq!((after.0 - before.0, after.1 - before.1), (0, 1));
    let mut r = open(&oracle(), None);
    run_ops(&mut r, &first_session());
    assert!(r.save().unwrap() == out, "the reopen's bytes");
    let mut fresh = open(&out, None);
    compare(&mut j, &mut fresh, "after the failed rebase").unwrap();
    // and the Journal is usable
    run_ops(&mut j, &[num("A2", 3.0)]);
    j.save().unwrap();
}

// ---- the mutants of the rebase (ADR-0024 oracle 9, C6): each is seen by oracle 13's comparison ----

fn seen(m: SaveMutant, needle: &str) {
    let _g = policy(SavePolicy::Rebase);
    let before = outcomes();
    let r = saved_with(m, &[]);
    assert!(
        r.as_ref().is_err_and(|e| e.contains(needle)),
        "{m:?}: {:?}",
        r.map(drop)
    );
    if m != SaveMutant::NoReopen {
        assert!(outcomes().0 > before.0, "{m:?}: the save was rebased");
    }
}

/// No rebase (the shadow is kept with its old spans, dirty flags and package).
#[test]
fn mutant_no_rebase_is_killed() {
    seen(SaveMutant::NoReopen, "dirty parts");
}

/// A re-rendered sheet the rebase skips: its formulas are missing from the census.
#[test]
fn mutant_rebase_skips_a_rerendered_part_is_killed() {
    seen(SaveMutant::RebaseSkipsPart, "derived state");
}

/// A stale census entry survives the rebase.
#[test]
fn mutant_rebase_keeps_a_stale_census_entry_is_killed() {
    seen(SaveMutant::RebaseStaleCensusEntry, "derived state");
}

/// A dirty flag survives the rebase.
#[test]
fn mutant_rebase_keeps_a_dirty_flag_is_killed() {
    seen(SaveMutant::RebaseKeepsDirty, "dirty parts");
}

/// The old package stays the shadow's original.
#[test]
fn mutant_rebase_keeps_the_old_package_is_killed() {
    seen(SaveMutant::RebaseKeepsOldPackage, "dirty parts");
}

/// The unmutated Rebase passes the same fixture and a second session (`NoR2`
/// is no save mutant: the fixture's first session has nothing to restore).
#[test]
fn the_mutants_fixture_passes_unmutated() {
    let _g = policy(SavePolicy::Rebase);
    let before = outcomes();
    saved_with(SaveMutant::NoR2, &[num("A2", 9.0), formula("C3", "A1+A2")]).unwrap();
    assert!(outcomes().0 > before.0);
}

/// A second session on a sheet the first never touched, and one a rebase
/// kept: reads, a refusal and a write go the same on a rebased and a reopened Journal.
#[test]
fn the_second_session_goes_the_same_after_a_rebase() {
    let _g = policy(SavePolicy::Rebase);
    let mut live = open(&oracle(), None);
    run_ops(&mut live, &first_session());
    let bad = c1("A1", CellCall::Formula(String::new()));
    bisimulate(
        &mut live,
        &steps(&[
            bad,
            num("A2", 1.0),
            cell(1, "A1", CellCall::Number(2.0)),
            formula("C2", "A2+A1"),
        ]),
        None,
    )
    .unwrap();
}

// ---- generated: coverage of the policy (the oracles themselves are in bisim.rs and oracle1.rs) ----

/// The generators reach saves that are rebased and saves that fall back.
#[test]
fn the_generators_reach_rebased_and_reopened_saves() {
    use super::oracle1::{FaultQueue, Tally, drive, paired_case_s};
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;
    let _g = policy(SavePolicy::Rebase);
    let before = outcomes();
    let mut runner = TestRunner::deterministic();
    for structural in [false, true] {
        let s = paired_case_s(structural);
        for _ in 0..40 {
            let (l1, l2) = s.new_tree(&mut runner).unwrap().current();
            let mut p = drive(&l1, &mut Tally::default(), &mut FaultQueue::new());
            bisimulate(&mut p.j, &super::oracle1::steps_of(&l2), None).unwrap();
        }
    }
    let after = outcomes();
    assert!(
        after.0 - before.0 > 30,
        "rebased saves: {}",
        after.0 - before.0
    );
    assert!(after.1 - before.1 > 0, "fallbacks: {}", after.1 - before.1);
}

// ---- the guards of `rebase_build`, one by one (each refuses; the plain case does not) ----

/// A shadow after a first session and its save, with the output, plus
/// the parts that save re-rendered (computed on a twin before the save).
fn guard_fixture() -> (Journal, Vec<u8>, std::collections::HashSet<String>) {
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &first_session());
    let out = j.save().unwrap();
    let rerendered: std::collections::HashSet<String> = [
        "xl/worksheets/sheet1.xml",
        "xl/worksheets/sheet2.xml",
        "xl/workbook.xml",
    ]
    .map(str::to_owned)
    .into();
    (j, out, rerendered)
}

#[test]
fn the_rebase_refuses_what_it_cannot_vouch_for() {
    use crate::journal::rebase::RebaseHooks;
    let build = |j: &Journal, out: &[u8], set: &std::collections::HashSet<String>| {
        j.shadow()
            .rebase_build(&std::sync::Arc::from(out), set, &RebaseHooks::default())
    };
    let (j, out, set) = guard_fixture();
    assert!(
        matches!(build(&j, &out, &set), Ok(Some(_))),
        "the plain case is rebased"
    );
    // a re-rendered part outside the sheets, the workbook, its rels, styles and sharedStrings
    let mut other = set.clone();
    other.insert("xl/theme/theme1.xml".to_owned());
    assert!(
        matches!(build(&j, &out, &other), Ok(None)),
        "a re-rendered theme"
    );
    // an output whose part list is not the shadow's
    let mut extra = open(&oracle(), None);
    run_ops(
        &mut extra,
        &[super::barrier::link(
            "D3",
            crate::hyperlink::Link::Url("https://example.com/".into()),
            None,
        )],
    );
    let longer = extra.save().unwrap();
    assert!(
        matches!(build(&j, &longer, &set), Ok(None) | Err(_)),
        "another part list"
    );
    // a census with a block or a `bx` formula was not copied from a plain open
    let (mut j, out, set) = guard_fixture();
    j.shadow_mut().census.bx_any = true;
    assert!(matches!(build(&j, &out, &set), Ok(None)), "bx");
    j.shadow_mut().census.bx_any = false;
    j.shadow_mut().census.block =
        Some(crate::census::EditBlock::MissingReference { part: "x".into() });
    assert!(matches!(build(&j, &out, &set), Ok(None)), "block");
    // a changed sheet list
    let (mut j, out, set) = guard_fixture();
    j.shadow_mut().sheets.swap(0, 1);
    assert!(
        matches!(build(&j, &out, &set), Ok(None) | Err(_)),
        "the sheet list"
    );
}
