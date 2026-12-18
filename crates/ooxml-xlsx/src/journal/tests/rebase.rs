//! C6c (ADR-0024 §7.4 C6): the rebase after a save under
//! [`SavePolicy::Rebase`]. Oracle 13 (a fresh open of the output is the
//! reference of the shadow) and oracle 12 are run under it as generated
//! tests (`bisim.rs`, `oracle1.rs`); this file holds the white-box comparison
//! of a rebased workbook with a fresh open, the fixed cases, the fallbacks and
//! the mutants of the rebase.

use super::bisim::{bisimulate, compare, saved_with, steps};
use super::commit::{open, parts, run_ops, saved, text};
use super::fixtures::{group_workbook, meta_workbook, oracle_workbook};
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

/// The saves of this thread so far that took the full rebuild (ADR-0029 §1,
/// outcome 2); each is also in `outcomes().0`.
pub(super) fn full_outcomes() -> u32 {
    crate::journal::rebase::FULL_OUTCOMES.get()
}

/// While it lives, every save on this thread that the core rebases takes the full
/// rebuild (ADR-0029 §5: the test switch the forced-full oracles run under).
pub(super) struct ForceFull(bool);

pub(super) fn force_full() -> ForceFull {
    ForceFull(crate::rebase::FORCE_FULL.replace(true))
}

impl Drop for ForceFull {
    fn drop(&mut self) {
        crate::rebase::FORCE_FULL.set(self.0);
    }
}

/// With `OOXML_REBASE_TALLY` set, prints this thread's cumulative saves so far:
/// rebased, fell back, and the reasons (the last line of a run is its total).
pub(super) fn print_tally(label: &str) {
    if std::env::var_os("OOXML_REBASE_TALLY").is_none() {
        return;
    }
    let (rebased, fell_back) = outcomes();
    let reasons = crate::journal::rebase::REASONS.with(std::cell::Cell::get);
    let by: Vec<String> = crate::journal::rebase::REASON_NAMES.iter().zip(reasons).map(|(n, c)| format!("{n}: {c}")).collect();
    let metadata = crate::journal::rebase::unvouched_count("metadata");
    let chartsheets = crate::journal::rebase::unvouched_count("chartsheets/sheet");
    let parts = crate::journal::rebase::UNVOUCHED.with(|m| format!("{:?}", m.borrow()));
    let full = full_outcomes();
    eprintln!("REBASE_TALLY {label}: rebased {rebased} (full rebuild {full}), fell back {fell_back} ({}), unvouched metadata parts: {metadata}", by.join(", "));
    let sets = crate::journal::rebase::UNVOUCHED_SETS.with(|m| format!("{:?}", m.borrow()));
    eprintln!("REBASE_SETS {label}: {sets}");
    let rels_alone = crate::journal::rebase::unvouched_count("sheet rels alone");
    eprintln!("REBASE_PARTS {label}: chartsheet saves {chartsheets}, saves a sheet rels part alone kept from the rebase {rels_alone}: {parts}");
}

/// The state check of oracle 12/13's white box: `live`'s shadow against a fresh
/// open of the same output, on the Journals' shadows.
pub(super) fn check_shadow(live: &mut Journal, fresh: &mut Journal, when: &str) -> Result<(), String> {
    crate::workbook::state_diff::workbook_diff(live.shadow_mut(), fresh.shadow_mut()).map_err(|e| format!("{when}: the shadow differs from a fresh open: {e}"))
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
        check_shadow(&mut j, &mut fresh, "after the first save").unwrap();
        compare(&mut j, &mut fresh, "after the first save").unwrap();
        run_ops(&mut j, l2);
        let b = j.save().unwrap();
        let mut fresh = open(&b, None);
        check_shadow(&mut j, &mut fresh, "after the second save").unwrap();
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

/// A save a rebase cannot vouch for takes the full rebuild (ADR-0029 R1; it reopened
/// the output before), and says so in the counters: a sheet rename rewrites the
/// formulas of a worksheet's chart (a hyperlink's relationships part is vouched for
/// since C6g, an image's drawing since C6j, a worksheet's chart is not).
#[test]
fn a_part_outside_the_whitelist_falls_back_to_the_reopen() {
    let link = || super::sheets::ren("Sheet1", "Data");
    let (before, full_before) = (outcomes(), full_outcomes());
    let mut j = open(&chart_drawing_base(), None);
    j.set_save_policy(SavePolicy::Rebase);
    run_ops(&mut j, &[num("B3", 6.0), link()]);
    let out = j.save().unwrap();
    let after = outcomes();
    assert_eq!(
        (after.0 - before.0, after.1 - before.1, full_outcomes() - full_before),
        (1, 0, 1),
        "a new part: the full rebuild, no reopen"
    );
    let mut fresh = open(&out, None);
    compare(&mut j, &mut fresh, "after the fallback").unwrap();
    let mut r = open(&chart_drawing_base(), None);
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
    seen(SaveMutant::NoReopen, "differs from a fresh open");
}

/// A re-rendered sheet the rebase skips: its formulas are missing from the census.
#[test]
fn mutant_rebase_skips_a_rerendered_part_is_killed() {
    seen(SaveMutant::RebaseSkipsPart, "census cells");
}

/// A stale census entry survives the rebase.
#[test]
fn mutant_rebase_keeps_a_stale_census_entry_is_killed() {
    seen(SaveMutant::RebaseStaleCensusEntry, "census cells");
}

/// A dirty flag survives the rebase.
#[test]
fn mutant_rebase_keeps_a_dirty_flag_is_killed() {
    seen(SaveMutant::RebaseKeepsDirty, "dirty node");
}

/// The old package stays the shadow's original.
#[test]
fn mutant_rebase_keeps_the_old_package_is_killed() {
    seen(SaveMutant::RebaseKeepsOldPackage, "dirty node");
}

/// A save of `ops` on `base` under `Rebase` (with `m`, if any), and the shadow's
/// comparison with a fresh open of the output.
fn rebased_diff(base: &[u8], ops: &[OpInput], m: Option<SaveMutant>) -> Result<(), String> {
    let _g = policy(SavePolicy::Rebase);
    let mut j = open(base, m);
    run_ops(&mut j, ops);
    let out = j.save().unwrap();
    let mut fresh = open(&out, None);
    check_shadow(&mut j, &mut fresh, "after the save")
}

/// A strip leaves `results_stripped` on the array anchor; a fresh open reads
/// false (the spike's finding, ADR-0024 C6 spike report 2 (v)).
#[test]
fn mutant_rebase_keeps_results_stripped_is_killed() {
    let m = Some(SaveMutant::RebaseKeepsResultsStripped);
    let r = rebased_diff(&group_workbook("A1:H6"), &[num("A2", 99.0)], m);
    assert!(r.as_ref().is_err_and(|e| e.contains("census cells") && e.contains("results_stripped: true")), "{r:?}");
    rebased_diff(&group_workbook("A1:H6"), &[num("A2", 99.0)], None).unwrap();
}

/// A sheet whose census entries an edit removed or added is scanned again.
#[test]
fn mutant_rebase_ignores_a_disturbed_sheet_is_killed() {
    let m = Some(SaveMutant::RebaseIgnoresDisturbed);
    let ops = [num("C1", 5.0), formula("C1", "A1*2")];
    assert!(rebased_diff(&oracle(), &ops, m).is_err_and(|e| e.contains("census cells")));
    rebased_diff(&oracle(), &ops, None).unwrap();
}

/// The dependency graph is kept only while the census ids are the scan's.
#[test]
fn mutant_rebase_keeps_a_stale_graph_is_killed() {
    let m = Some(SaveMutant::RebaseKeepsStaleGraph);
    // the first session builds the graph (a formula write), then disturbs the census
    let ops = [formula("A3", "A1+1"), num("A5", 5.0), formula("A5", "1+1")];
    let r = rebased_diff(&oracle(), &ops, m);
    assert!(r.is_err(), "{r:?}");
    rebased_diff(&oracle(), &ops, None).unwrap();
}

/// A formula removed and written back (R2's restore) has a later census id than
/// the cells after it; a fresh open numbers them in document order. The sheet is
/// scanned again, not copied (`Census::disturbed`).
#[test]
fn a_restored_formula_has_the_census_ids_of_a_scan() {
    rebased_diff(&oracle(), &[num("A5", 5.0), formula("A5", "1+1"), num("C1", 3.0), formula("C1", "A1*2")], None).unwrap();
    rebased_diff(&group_workbook("A1:H6"), &[num("D2", 1.0), num("A2", 99.0)], None).unwrap();
    rebased_diff(&group_workbook("A1:H6"), &[formula("E3", "$A3+E$1"), c1("E3", CellCall::ClearValue)], None).unwrap();
}

/// The registries stay active with the session's lookups.
#[test]
fn mutant_rebase_keeps_the_registries_is_killed() {
    seen(SaveMutant::RebaseKeepsRegistries, "shared-string registry");
}

/// The Base counts of the new Base are R4's, not re-read: one off is seen by
/// oracle 13's comparison of the counts.
#[test]
fn mutant_rebase_stale_sst_count_is_killed() {
    seen(SaveMutant::RebaseStaleSstCount, "Base counts");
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
    // (what still falls back is rare since C6j, and may not occur in these cases: the loop
    // stops at the first one, the fixed cases cover the fallbacks)
    'cases: for structural in [false, true] {
        let s = paired_case_s(structural);
        for _ in 0..150 {
            let (l1, l2) = s.new_tree(&mut runner).unwrap().current();
            let mut p = drive(&l1, &mut Tally::default(), &mut FaultQueue::new());
            bisimulate(&mut p.j, &super::oracle1::steps_of(&l2), None).unwrap();
            let seen = outcomes();
            if seen.0 - before.0 > 30 && seen.1 - before.1 > 0 {
                break 'cases;
            }
        }
    }
    let after = outcomes();
    assert!(
        after.0 - before.0 > 30,
        "rebased saves: {}",
        after.0 - before.0
    );
    println!("generated saves rebased {}, fell back {}", after.0 - before.0, after.1 - before.1);
}

// ---- the guards of `to_bytes_rebasable`, one by one (each makes the plan `full`; the plain case does not) ----

/// ADR-0029 R1: whether the plan of a package the core rebases is vouched for
/// (`false`: it is `full`, the save takes the full rebuild). Before R1 these rule
/// tests read "declined" as "no plan"; now an unvouched save still has a plan.
pub(super) fn vouched(plan: Option<crate::rebase::WorkbookRebase>) -> bool {
    !plan.expect("the core rebases: the plan is vouched or full").full
}

/// A shadow with a session's edits (both sheets, a string, a style, a formula),
/// not yet saved.
fn session_shadow() -> Journal {
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &first_session());
    j.shadow_mut();
    j
}

/// The rebase a plain session prepares, from a shadow brought to the state a
/// save leaves it in (R3 to C7 are the Journal's; here the edits are enough).
fn rebasable(j: &Journal) -> bool {
    vouched(j.shadow().to_bytes_rebasable().unwrap().1)
}

/// [`rebasable`] given the Journal's Base (as the save does).
fn rebasable_against_base(j: &Journal) -> bool {
    vouched(j.shadow().to_bytes_rebasable_against(Some(&j.base.clone())).unwrap().1)
}

#[test]
fn the_rebase_declines_what_it_cannot_vouch_for() {
    // the plain case is rebased
    let j = session_shadow();
    assert!(rebasable(&j), "the plain case");
    // a re-rendered part outside the sheets, the workbook, its rels, styles and sharedStrings
    let mut j = session_shadow();
    j.shadow_mut().pkg.xml_part_mut("xl/calcChain.xml").unwrap().force_rerender();
    assert!(!rebasable(&j), "a re-rendered calcChain");
    // a part replaced by bytes the rebase has not looked at
    let mut j = session_shadow();
    j.shadow_mut().pkg.set_part("xl/calcChain.xml", b"<calcChain/>".to_vec()).unwrap();
    assert!(!rebasable(&j), "a replaced calcChain");
    // a census with a block or a `bx` formula was not copied from a plain open
    let mut j = session_shadow();
    j.shadow_mut().census.bx_any = true;
    assert!(!rebasable(&j), "bx");
    j.shadow_mut().census.bx_any = false;
    j.shadow_mut().census.block = Some(crate::census::EditBlock::MissingReference { part: "x".into() });
    assert!(!rebasable(&j), "block");
    // a poisoned workbook is refused like `to_bytes` refuses it
    let mut j = session_shadow();
    j.shadow_mut().poisoned = Some("test".into());
    assert!(j.shadow().to_bytes_rebasable().is_err());
}

// ---- Strict package: the core declines, the save reopens, which refuses (#532 round 2 m1) ----

/// A package relationship of a Strict namespace is something a reopen refuses
/// (`StrictNotSupported`), so the core declines the rebase (`StrictPackage`).
/// The Workbook has no plan; the Journal's save then fails like the reopen
/// policy's does, leaves the Base and the log alone, and is usable.
#[test]
fn a_strict_package_relationship_declines_the_rebase_and_the_reopen_refuses() {
    let strict = |j: &mut Journal| {
        let rels = String::from_utf8(j.shadow().pkg.read_part("_rels/.rels").unwrap()).unwrap();
        let strict = rels.replace(
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument",
            "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument",
        );
        assert_ne!(rels, strict);
        j.shadow_mut().pkg.set_part("_rels/.rels", strict).unwrap();
    };
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &[num("A1", 6.0)]);
    strict(&mut j);
    assert!(j.shadow().to_bytes_rebasable().unwrap().1.is_none(), "declined");
    for p in [SavePolicy::Reopen, SavePolicy::Rebase] {
        let mut j = open(&oracle(), None);
        j.set_save_policy(p);
        run_ops(&mut j, &[num("A1", 6.0)]);
        let mut reference = open(&oracle(), None);
        run_ops(&mut reference, &[num("A1", 6.0)]);
        let expected = reference.save().unwrap();
        let log = j.log().len();
        strict(&mut j);
        assert!(j.save().is_err(), "{p:?}: the reopen refuses a Strict output");
        assert_eq!(j.log().len(), log);
        // Err => the Base is untouched: the retry (a replay from the Base) saves what the reference saves
        assert!(j.save().unwrap() == expected, "{p:?}: a retry gives the reference bytes");
    }
}

// ---- every committed fixture: the rebased shadow is a fresh open of the output ----

fn fixture_paths(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            fixture_paths(&p, out);
        } else if p.extension().is_some_and(|x| x == "xlsx" || x == "xlsm") {
            out.push(p);
        }
    }
}

/// Two sessions of a few writes on every editable xlsx of `reference/fixtures`,
/// saved under `Rebase`: after each save the shadow equals a fresh open of the
/// output field by field, and the saves equal the reopen policy's.
#[test]
fn a_rebased_shadow_equals_a_fresh_open_on_every_fixture() {
    let mut paths = Vec::new();
    fixture_paths(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures/xlsx"), &mut paths);
    paths.sort();
    let (mut checked, before) = (0, outcomes());
    for path in paths {
        let bytes = std::fs::read(&path).unwrap();
        if !crate::Workbook::from_bytes(bytes.clone()).is_ok_and(|wb| wb.edit_refusal().is_none()) {
            continue;
        }
        let sessions: [Vec<OpInput>; 2] = [
            vec![num("Z90", 6.0), c1("Z91", CellCall::String("new text".into())), c1("Z90", CellCall::Fill(red())), formula("Z92", "Z90+1")],
            vec![num("Z90", 7.0), num("Z93", 1.0), c1("A1", CellCall::String("again".into()))],
        ];
        let mut outs: Vec<Vec<Vec<u8>>> = Vec::new();
        for p in [SavePolicy::Reopen, SavePolicy::Rebase] {
            let Ok(mut j) = Journal::open(bytes.clone()) else { break };
            j.set_save_policy(p);
            let mut saved = Vec::new();
            for ops in &sessions {
                for op in ops {
                    let _ = j.append(Api::Native, op.clone());
                }
                let Ok(out) = j.save() else { break };
                let mut fresh = Journal::open(out.clone()).unwrap();
                check_shadow(&mut j, &mut fresh, "after a save").unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                saved.push(out);
            }
            outs.push(saved);
        }
        if outs.len() == 2 {
            assert!(outs[0] == outs[1], "{}: Rebase writes what Reopen writes", path.display());
            checked += 1;
        }
    }
    let after = outcomes();
    assert!(checked > 30, "fixtures checked: {checked}");
    assert!(after.0 - before.0 > 30, "rebased saves: {}", after.0 - before.0);
}

/// PR #535 round 1 M2 (upgraded from m2). A truncate back to the commit mark
/// leaves an empty log, and the save of an empty log is the Base (§7.2, §10.3);
/// the shadow it keeps must be what a fresh open of that Base is: no dirty
/// node, no registry item or `@count` of a cut op. Every combination of
/// policy, a prior save, the fast and the replay truncate; the cut ops are
/// the reviewer's case (a string overwritten by numbers, so the fast
/// restore rewrites `sst/@count`) and a structural/sheet-free mix.
#[test]
fn an_empty_log_save_after_a_truncate_to_the_mark_is_a_clean_base() {
    empty_log_cases(None).unwrap();
}

/// The mutant keeps the restored shadow on an empty-log save: the test fails.
#[test]
fn mutant_empty_log_keeps_the_restored_shadow_is_killed() {
    let e = empty_log_cases(Some(SaveMutant::EmptyLogKeepsRestoredShadow)).unwrap_err();
    assert!(e.contains("differs from a fresh open") || e.contains("shared-string"), "{e}");
}

fn empty_log_cases(m: Option<SaveMutant>) -> Result<(), String> {
    use crate::journal::ids::{Axis, StepKind};
    let cut: [(&str, Vec<OpInput>); 2] = [
        ("strings", vec![c1("B3", CellCall::String("new".into())), num("B3", 2.0), c1("A5", CellCall::String("more".into())), num("A1", 9.0)]),
        (
            "structural",
            vec![
                num("A1", 100.0),
                c1("A5", CellCall::String("t".into())),
                formula("A3", "A1+1"),
                OpInput { sheet: 0, kind: OpKind::Structural { axis: Axis::Row, kind: StepKind::Insert, at: 1, count: 2 } },
                num("A2", 3.0),
            ],
        ),
    ];
    for p in [SavePolicy::Reopen, SavePolicy::Rebase] {
        for prior in [false, true] {
            for fast in [true, false] {
                for (name, ops) in &cut {
                    let when = format!("{p:?} prior {prior} fast {fast} {name}");
                    let mut j = open(&oracle(), m);
                    j.set_save_policy(p);
                    if prior {
                        run_ops(&mut j, &first_session());
                        j.save().unwrap();
                    }
                    let base = j.save().unwrap();
                    let mark = j.commit_mark();
                    j.fast_off = !fast;
                    run_ops(&mut j, ops);
                    j.truncate(mark).unwrap();
                    let out = j.save().unwrap();
                    assert!(out == base, "{when}: the empty-log save is the Base bytes");
                    let mut fresh = open(&out, None);
                    check_shadow(&mut j, &mut fresh, &when)?;
                    compare(&mut j, &mut fresh, &when)?;
                    // the next session goes as on a fresh open
                    let next = [num("D6", 8.0), c1("B3", CellCall::String("after".into()))];
                    run_ops(&mut j, &next);
                    run_ops(&mut fresh, &next);
                    if j.save().unwrap() != fresh.save().unwrap() {
                        return Err(format!("{when}: the session after the truncate differs"));
                    }
                }
            }
        }
    }
    Ok(())
}

// ---- ADR-0024 C6: `xl/metadata.xml` (dynamic-array formulas) is rebased, not reopened ----

fn dynamic(a1: &str, t: &str) -> OpInput {
    c1(a1, CellCall::DynamicFormula(t.into()))
}

fn insert_rows(at: u32, count: u32) -> OpInput {
    use crate::journal::ids::{Axis, StepKind};
    OpInput { sheet: 0, kind: OpKind::Structural { axis: Axis::Row, kind: StepKind::Insert, at, count } }
}

/// Four saves over `base` under `p`: a SEQUENCE spill; a second spill and a
/// structural op; a session cut back to the commit mark (empty-log save); a
/// last session. After each the shadow is a fresh open of the output
/// (white box, `state_diff`, and oracle 13's comparison). The outputs.
fn dynamic_sessions(base: &[u8], p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    let check = |j: &mut Journal, out: &[u8], when: &str| -> Result<(), String> {
        let mut fresh = open(out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)
    };
    run_ops(&mut j, &[dynamic("A6", "_xlfn.SEQUENCE(3)"), num("A1", 6.0)]);
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    check(&mut j, &out, "after the first save")?;
    outs.push(out);
    run_ops(&mut j, &[dynamic("D8", "_xlfn.SEQUENCE(2)"), insert_rows(1, 2), num("A2", 3.0)]);
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    check(&mut j, &out, "after the structural save")?;
    outs.push(out);
    let mark = j.commit_mark();
    run_ops(&mut j, &[dynamic("B12", "_xlfn.SEQUENCE(4)"), num("A3", 9.0)]);
    j.truncate(mark).map_err(|e| format!("{e:?}"))?;
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    if out != outs[1] {
        return Err("the empty-log save is not the Base".into());
    }
    check(&mut j, &out, "after the truncate")?;
    outs.push(out);
    run_ops(&mut j, &[dynamic("A20", "_xlfn.SEQUENCE(3)"), formula("C2", "A1+1"), num("A1", 2.0)]);
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    check(&mut j, &out, "after the last save")?;
    outs.push(out);
    Ok(outs)
}

/// Dynamic arrays across two saves, a truncate after a save and a structural
/// op, over a workbook with no metadata part (the first write creates it) and
/// one with a block: every save is rebased (none reopens), the outputs are the
/// reopen's, and the shadow equals a fresh open throughout.
#[test]
fn dynamic_arrays_across_saves_are_rebased() {
    for (name, base) in [("no metadata part", oracle()), ("a dynamic block", meta_workbook())] {
        let reopen = dynamic_sessions(&base, SavePolicy::Reopen).unwrap_or_else(|e| panic!("{name}, Reopen: {e}"));
        let before = outcomes();
        let unvouched = crate::journal::rebase::unvouched_count("metadata");
        let rebase = dynamic_sessions(&base, SavePolicy::Rebase).unwrap_or_else(|e| panic!("{name}, Rebase: {e}"));
        assert!(rebase == reopen, "{name}: Rebase writes what Reopen writes");
        let after = outcomes();
        assert_eq!(after.1, before.1, "{name}: no save fell back to the reopen");
        assert!(after.0 - before.0 >= 3, "{name}: the saves were rebased: {}", after.0 - before.0);
        assert_eq!(crate::journal::rebase::unvouched_count("metadata"), unvouched, "{name}: metadata.xml is no longer unvouched");
    }
}

/// The save that creates the part really re-renders it (the fixture exercises
/// the allowed set, not a save that never touches metadata).
#[test]
fn a_dynamic_write_rerenders_the_metadata_part_and_the_save_is_rebased() {
    let _g = policy(SavePolicy::Rebase);
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &[dynamic("A6", "_xlfn.SEQUENCE(3)")]);
    assert!(j.shadow().rerendered_parts().contains("xl/metadata.xml"));
    let before = outcomes();
    let out = j.save().unwrap();
    assert_eq!(outcomes(), (before.0 + 1, before.1));
    assert!(j.shadow().census.dynamic_cms.contains(&1));
    let mut fresh = open(&out, None);
    check_shadow(&mut j, &mut fresh, "after the save").unwrap();
}

/// The `cm` blocks the census was read against must still be dynamic-array
/// blocks of the output; the part, or the relationship naming it, changing
/// otherwise declines (the save reopens).
fn metadata_guard_cases() -> Result<(), String> {
    let session = |base: &[u8], ops: &[OpInput]| {
        let mut j = open(base, None);
        run_ops(&mut j, ops);
        j.shadow_mut();
        j
    };
    let rebasable = |j: &Journal| vouched(j.shadow().to_bytes_rebasable().unwrap().1);
    // plain cases are taken
    let j = session(&oracle(), &[dynamic("A6", "_xlfn.SEQUENCE(3)")]);
    if !rebasable(&j) {
        return Err("a new metadata part is declined".into());
    }
    let j = session(&meta_workbook(), &[dynamic("A6", "_xlfn.SEQUENCE(3)")]);
    if !rebasable(&j) {
        return Err("a dynamic write over a metadata part is declined".into());
    }
    // a block that was dynamic is not any more
    let mut j = session(&meta_workbook(), &[num("A1", 6.0)]);
    let md = String::from_utf8(j.shadow().pkg.read_part("xl/metadata.xml").unwrap()).unwrap();
    let changed = md.replace("fDynamic=\"1\"", "fDynamic=\"0\"");
    assert_ne!(md, changed);
    j.shadow_mut().pkg.set_part("xl/metadata.xml", changed.into_bytes()).unwrap();
    if rebasable(&j) {
        return Err("a metadata part whose dynamic block is gone is taken".into());
    }
    // the relationship that names the part is gone
    let mut j = session(&meta_workbook(), &[num("A1", 6.0)]);
    let rels_name = ooxml_core::opc::rels_part_name(Some(&j.shadow().workbook_part));
    let rels = String::from_utf8(j.shadow().pkg.read_part(&rels_name).unwrap()).unwrap();
    let kept: String = rels
        .split_inclusive("/>")
        .filter(|piece| !piece.contains("sheetMetadata"))
        .collect();
    assert_ne!(rels, kept);
    j.shadow_mut().pkg.set_part(&rels_name, kept.into_bytes()).unwrap();
    if rebasable(&j) {
        return Err("a workbook without the metadata relationship is taken".into());
    }
    Ok(())
}

#[test]
fn the_rebase_declines_a_metadata_part_that_drops_a_block_the_census_read() {
    metadata_guard_cases().unwrap();
}

/// Mutant: the metadata check is skipped.
#[test]
fn mutant_rebase_skips_the_metadata_check_is_killed() {
    use crate::journal::rebase::SKIP_METADATA_CHECK;
    SKIP_METADATA_CHECK.with(|c| c.set(true));
    let r = metadata_guard_cases();
    SKIP_METADATA_CHECK.with(|c| c.set(false));
    assert!(r.is_err_and(|e| e.contains("is taken")));
}

/// Mutant: the census keeps the old shadow's `cm` blocks (a stale cm index).
#[test]
fn mutant_rebase_keeps_a_stale_cm_index_is_killed() {
    let ops = [dynamic("A6", "_xlfn.SEQUENCE(3)")];
    let r = rebased_diff(&oracle(), &ops, Some(SaveMutant::RebaseKeepsStaleCmSet));
    assert!(r.is_err_and(|e| e.contains("census dynamic-array cm blocks")));
    rebased_diff(&oracle(), &ops, None).unwrap();
}

/// Mutant: the metadata part is not read again, so a sheet scanned afresh
/// reads its `cm` against the old blocks.
#[test]
fn mutant_rebase_skips_the_metadata_rebuild_is_killed() {
    let ops = [dynamic("A6", "_xlfn.SEQUENCE(3)")];
    let r = rebased_diff(&oracle(), &ops, Some(SaveMutant::RebaseSkipsMetadataRebuild));
    assert!(r.is_err_and(|e| e.contains("census")), "the stale blocks are seen");
}

// ---- ADR-0024 C6f: the chart-sheet bundle is rebased, not reopened ----

use super::sheets::{add, chart_over, del};

/// Seven saves over `base` under `p`: a chart sheet is added and saved twice; a
/// worksheet and a structural op (which rewrites the chart's formulas) beside it;
/// a session cut back to the commit mark after a save; the chart sheet removed;
/// a new chart sheet in the freed names. After each the shadow is a fresh open
/// of the output (white box and oracle 13's comparison). The outputs.
fn chart_sessions(base: &[u8], p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    fn check(j: &mut Journal, out: &[u8], when: &str) -> Result<(), String> {
        let mut fresh = open(out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)
    }
    fn step(j: &mut Journal, outs: &mut Vec<Vec<u8>>, ops: &[OpInput], when: &str) -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        check(j, &out, when)?;
        outs.push(out);
        Ok(())
    }
    step(&mut j, &mut outs, &[chart_over("Sheet1!$A$1:$A$3"), num("A1", 6.0)], "chart sheet added")?;
    step(&mut j, &mut outs, &[num("A2", 7.0)], "second save")?;
    step(&mut j, &mut outs, &[add("Mid", 1), insert_rows(1, 2), num("A3", 9.0)], "worksheet and structural op beside the chart sheet")?;
    let mark = j.commit_mark();
    run_ops(&mut j, &[del("Plot"), num("A1", 1.0)]);
    j.truncate(mark).map_err(|e| format!("{e:?}"))?;
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    if out != outs[2] {
        return Err("the empty-log save is not the Base".into());
    }
    check(&mut j, &out, "after the truncate")?;
    outs.push(out);
    step(&mut j, &mut outs, &[del("Plot"), num("A1", 2.0)], "chart sheet removed")?;
    step(&mut j, &mut outs, &[chart_over("Sheet1!$A$1:$A$2"), num("A2", 5.0)], "chart sheet added again")?;
    step(&mut j, &mut outs, &[num("A1", 3.0)], "last save")?;
    Ok(outs)
}

/// Fixed cases of the bundle: every save is rebased, the outputs are `Reopen`'s
/// and the shadow equals a fresh open throughout; on a Base without a chart
/// sheet and on one that has it.
#[test]
fn chart_sheets_across_saves_are_rebased() {
    let with_chart = {
        let mut j = open(&oracle(), None);
        run_ops(&mut j, &[chart_over("Sheet1!$A$1:$A$3"), super::sheets::ren("Plot", "Old")]);
        j.save().unwrap()
    };
    for (name, base) in [("no chart sheet", oracle()), ("a chart sheet", with_chart)] {
        let reopen = chart_sessions(&base, SavePolicy::Reopen);
        let before = outcomes();
        let unvouched = crate::journal::rebase::unvouched_count("chartsheets/");
        let rebase = chart_sessions(&base, SavePolicy::Rebase);
        match (&reopen, &rebase) {
            (Ok(a), Ok(b)) => assert!(a == b, "{name}: Rebase writes what Reopen writes"),
            (a, b) => panic!("{name}: Reopen {:?}, Rebase {:?}", a.as_ref().err(), b.as_ref().err()),
        }
        let after = outcomes();
        assert_eq!(after.1, before.1, "{name}: no save fell back to the reopen");
        assert!(after.0 - before.0 >= 6, "{name}: the saves were rebased: {}", after.0 - before.0);
        assert_eq!(crate::journal::rebase::unvouched_count("chartsheets/"), unvouched, "{name}: the chart sheet is no longer unvouched");
    }
}

/// The saves of the case above really re-render the bundle (the fixture
/// exercises the allowed set, not saves that never touch it), and the second
/// session's structural op re-renders a chart sheet's chart from a Base that
/// already has it.
#[test]
fn a_chart_sheet_save_rerenders_the_bundle_and_is_rebased() {
    let _g = policy(SavePolicy::Rebase);
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &[chart_over("Sheet1!$A$2:$A$4")]);
    let parts = j.shadow().rerendered_parts();
    for n in ["xl/chartsheets/sheet1.xml", "xl/drawings/drawing1.xml", "xl/charts/chart1.xml", "xl/chartsheets/_rels/sheet1.xml.rels", "xl/drawings/_rels/drawing1.xml.rels"] {
        assert!(parts.contains(n), "{n} is re-rendered: {parts:?}");
    }
    let before = outcomes();
    let out = j.save().unwrap();
    assert_eq!(outcomes(), (before.0 + 1, before.1));
    let mut fresh = open(&out, None);
    check_shadow(&mut j, &mut fresh, "after the save").unwrap();
    // the chart's formulas are rewritten by a row insert: only the chart part
    run_ops(&mut j, &[insert_rows(0, 1)]);
    let parts = j.shadow().rerendered_parts();
    assert!(parts.contains("xl/charts/chart1.xml") && !parts.contains("xl/chartsheets/sheet1.xml"), "{parts:?}");
    let before = outcomes();
    let out = j.save().unwrap();
    assert_eq!(outcomes(), (before.0 + 1, before.1), "a chart re-rendered alone is rebased");
    let mut fresh = open(&out, None);
    check_shadow(&mut j, &mut fresh, "after the second save").unwrap();
}

/// Whether the rebase declines a save that re-renders the chart of a worksheet
/// (not of a chart sheet): a structural op rewrites its formulas.
fn a_worksheets_chart_is_declined() -> bool {
    use crate::{Anchor, Chart, ChartType, Series};
    let base = {
        let mut wb = crate::Workbook::from_bytes(oracle()).unwrap();
        let chart = Chart::new(ChartType::Column).series(Series::values("Sheet1!$A$2:$A$4"));
        wb.worksheet_by_index(0).unwrap().insert_chart(Anchor::two_cell(at("E2"), at("J12")), &chart).unwrap();
        wb.to_bytes().unwrap()
    };
    let mut j = open(&base, None);
    run_ops(&mut j, &[super::sheets::ren("Sheet1", "Data")]);
    let parts = j.shadow().rerendered_parts();
    assert!(parts.iter().any(|n| n.starts_with("xl/charts/")), "the chart is re-rendered: {parts:?}");
    !rebasable(&j)
}

/// A chart on a worksheet is not part of a chart sheet's bundle: a sheet
/// rename that rewrites its formulas still reopens (the C6f rule is the bundle only).
#[test]
fn a_worksheets_chart_is_not_in_the_bundle() {
    assert!(a_worksheets_chart_is_declined());
}

/// Mutant: the drawings and charts are vouched for by name (not by what a chart
/// sheet reaches); killed by the worksheet chart that must reopen.
#[test]
fn mutant_rebase_vouches_every_drawing_is_killed() {
    crate::journal::rebase::VOUCH_EVERY_DRAWING.with(|c| c.set(true));
    let r = std::panic::catch_unwind(|| assert!(a_worksheets_chart_is_declined(), "declined"));
    crate::journal::rebase::VOUCH_EVERY_DRAWING.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// Mutant: the deleted sheet ids survive the rebase, so the next sheet id
/// skips them (a stale sheet-id counter); the white-box comparison and the
/// output both differ from a fresh open's.
#[test]
fn mutant_rebase_keeps_the_removed_sheet_ids_is_killed() {
    let ops = [chart_over("Sheet1!$A$1:$A$3"), del("Plot")];
    let r = rebased_diff(&oracle(), &ops, Some(SaveMutant::RebaseKeepsRemovedSheetIds));
    assert!(r.is_err_and(|e| e.contains("deleted sheet ids")));
    rebased_diff(&oracle(), &ops, None).unwrap();
}

/// Mutant: the bundle is not vouched for (every chart-sheet save reopens, as
/// before C6f); killed by the fixed cases, which expect every save rebased.
#[test]
fn mutant_rebase_without_the_bundle_is_killed() {
    crate::journal::rebase::NO_CHARTSHEET_BUNDLE.with(|c| c.set(true));
    let r = std::panic::catch_unwind(chart_sheets_across_saves_are_rebased);
    crate::journal::rebase::NO_CHARTSHEET_BUNDLE.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

// ---- ADR-0024 C6g: a worksheet's relationships part re-rendered by hyperlinks ----

use super::barrier::{link, remove_link};
use super::barrier2::{cell_call, image};
use crate::journal::op::BarrierCall;
use crate::{Link, Note};

fn url(u: &str) -> Link {
    Link::Url(u.to_owned())
}

const SHEET1_RELS: &str = "xl/worksheets/_rels/sheet1.xml.rels";

/// After a save, the shadow is a fresh open of the output (white box and
/// oracle 13's comparison).
fn check_out(j: &mut Journal, out: &[u8], when: &str) -> Result<(), String> {
    let mut fresh = open(out, None);
    check_shadow(j, &mut fresh, when)?;
    compare(j, &mut fresh, when)
}

/// Saves over `base` under `p`: an external link added (saved twice); a second
/// link and a structural op; a session cut back to the commit mark after a
/// save; a link removed and the same cell linked elsewhere (replace); a
/// last link. Then the same sheet gets an image and a note (a drawing, a
/// comments part, their relationships: those saves reopen), and a link after
/// them (the Base's other relationships are unchanged: rebased). Each save's
/// shadow is a fresh open of its output. The outputs.
fn link_sessions(base: &[u8], p: SavePolicy, structural: bool) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    fn step(j: &mut Journal, outs: &mut Vec<Vec<u8>>, ops: &[OpInput], when: &str) -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        check_out(j, &out, when)?;
        outs.push(out);
        Ok(())
    }
    step(&mut j, &mut outs, &[link("B2", url("https://example.com/a"), None), num("A1", 6.0)], "a link added")?;
    step(&mut j, &mut outs, &[num("A2", 7.0)], "second save")?;
    // (an image in the Base blocks a row insert above it, and the later links name shifted cells)
    let (rows, gap) = if structural { (vec![insert_rows(1, 2)], 2) } else { (vec![], 0) };
    let mut ops = vec![link("B3", url("https://example.com/b"), Some("b"))];
    ops.extend(rows);
    step(&mut j, &mut outs, &ops, "second link and a structural op")?;
    let mark = j.commit_mark();
    run_ops(&mut j, &[link("C1", url("https://example.com/c"), None), remove_link(&format!("B{}", 2 + gap))]);
    j.truncate(mark).map_err(|e| format!("{e:?}"))?;
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    if out != outs[2] {
        return Err("the empty-log save is not the Base".into());
    }
    check_out(&mut j, &out, "after the truncate")?;
    outs.push(out);
    step(&mut j, &mut outs, &[remove_link(&format!("B{}", 3 + gap)), link(&format!("B{}", 3 + gap), url("https://example.com/d"), None)], "link replaced")?;
    step(&mut j, &mut outs, &[link("D1", url("https://example.com/e"), None)], "a last link")?;
    let note = cell_call("D4", BarrierCall::AddNote(Note::new("n").author("Ana")));
    step(&mut j, &mut outs, &[image("E22"), note], "an image and a note")?;
    step(&mut j, &mut outs, &[link("F1", url("https://example.com/f"), None)], "a link after the image and the note")?;
    step(&mut j, &mut outs, &[image("H22"), link("F2", url("https://example.com/g"), None)], "another image and a link")?;
    Ok(outs)
}

/// Fixed cases: every save that re-renders only hyperlink relationships is
/// rebased (the saves with an image or a note reopen, and are counted), the
/// outputs are `Reopen`'s byte for byte (the Ids of the relationships a later
/// image, note or link gets are a reopen's), the shadow equals a fresh open
/// throughout. On a Base with no relationships part, and on one whose sheet has
/// a note, an image and a link already.
#[test]
fn hyperlink_sheet_rels_across_saves_are_rebased() {
    let rich = {
        let mut j = open(&oracle(), None);
        let note = cell_call("C3", BarrierCall::AddNote(Note::new("n").author("Ana")));
        run_ops(&mut j, &[image("E20"), note, link("A5", url("https://example.com/old"), None)]);
        j.save().unwrap()
    };
    for (name, base, rels_unvouched, structural) in [("plain", oracle(), 0, true), ("rich", rich, 0, false)] {
        let reopen = link_sessions(&base, SavePolicy::Reopen, structural);
        let before = outcomes();
        let unvouched = crate::journal::rebase::unvouched_count(SHEET1_RELS);
        let rebase = link_sessions(&base, SavePolicy::Rebase, structural);
        match (&reopen, &rebase) {
            (Ok(a), Ok(b)) => assert!(a == b, "{name}: Rebase writes what Reopen writes"),
            (a, b) => panic!("{name}: Reopen {:?}, Rebase {:?}", a.as_ref().err(), b.as_ref().err()),
        }
        let after = outcomes();
        // 8 saves with a log: the two that add an image or a note were reopened before C6h/C6j, all are rebased now
        assert_eq!((after.0 - before.0, after.1 - before.1), (8, 0), "{name}: rebased and reopened saves");
        assert_eq!(crate::journal::rebase::unvouched_count(SHEET1_RELS) - unvouched, rels_unvouched, "{name}: no sheet rels part is unvouched");
    }
}

/// A Base whose sheet has a table (and a note, and an image): a link added is
/// rebased, the sheet's context (its tables) is kept and equals a fresh open's,
/// and a later link is rebased again.
fn table_base() -> Vec<u8> {
    let mut j = open(&oracle(), None);
    let note = cell_call("C3", BarrierCall::AddNote(Note::new("n").author("Ana")));
    run_ops(&mut j, &[super::barrier2::table("J1:K3", |t| t), image("E20"), note]);
    j.save().unwrap()
}

fn table_sessions(base: &[u8], p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    for (ops, when) in [
        (vec![link("A1", url("https://example.com/t"), None)], "a link on a sheet with a table"),
        (vec![link("A2", url("https://example.com/u"), None), num("J2", 4.0)], "another link and a write in the table"),
    ] {
        run_ops(&mut j, &ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        check_out(&mut j, &out, when)?;
        outs.push(out);
    }
    Ok(outs)
}

const OLE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject";

/// [`table_base`] whose sheet also has a relationship of a type no rule knows
/// (the Base's own, so a save that leaves it alone is rebased).
fn table_base_with_another_rel() -> Vec<u8> {
    let mut j = open(&table_base(), None);
    add_rel(&mut j, OLE_REL, "file:///x.bin");
    j.shadow_mut().to_bytes().unwrap()
}

#[test]
fn a_link_on_a_sheet_with_a_table_is_rebased() {
    for base in [table_base(), table_base_with_another_rel()] {
        let reopen = table_sessions(&base, SavePolicy::Reopen).unwrap();
        let (before, full_before) = (outcomes(), full_outcomes());
        let rebase = table_sessions(&base, SavePolicy::Rebase).unwrap();
        assert!(reopen == rebase, "Rebase writes what Reopen writes");
        let after = outcomes();
        assert_eq!((after.0 - before.0, after.1 - before.1), (2, 0), "both saves are rebased");
        assert_eq!(full_outcomes(), full_before, "on the vouched path (ADR-0029 R1)");
    }
}

/// The rule itself, on a shadow not yet saved: a worksheet's relationships
/// part that gains a hyperlink relationship alone is vouched for (given the
/// Base); one that also gains, or loses, or changes another relationship is
/// not; without the Base nothing is.
fn sheet_rels_plan(extra: impl FnOnce(&mut Journal), with_base: bool) -> bool {
    use ooxml_core::{RegistryPlan, Target};
    let mut j = open(&table_base_with_another_rel(), None);
    run_ops(&mut j, &[link("A1", url("https://example.com/t"), None)]);
    extra(&mut j);
    let _ = RegistryPlan::new; // (the plans below are made by the extras)
    let _ = Target::External;
    let base = j.base.clone();
    assert!(j.shadow().rerendered_parts().contains(SHEET1_RELS), "the sheet's rels are re-rendered");
    vouched(j.shadow().to_bytes_rebasable_against(with_base.then_some(&base)).unwrap().1)
}

fn add_rel(j: &mut Journal, ty: &str, target: &str) {
    use ooxml_core::{RegistryPlan, Target};
    let pkg = &mut j.shadow_mut().pkg;
    let mut plan = RegistryPlan::new(pkg);
    plan.add_relationship(pkg, Some("xl/worksheets/sheet1.xml"), ty, Target::External(target.to_owned())).unwrap();
    pkg.apply(plan).unwrap();
}

#[test]
fn the_rebase_vouches_a_sheet_rels_part_only_for_hyperlink_relationships() {
    assert!(sheet_rels_plan(|_| {}, true), "hyperlink relationships alone");
    assert!(!sheet_rels_plan(|_| {}, false), "without the Base nothing is vouched");
    let ole = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject";
    assert!(!sheet_rels_plan(|j| add_rel(j, ole, "file:///x.bin"), true), "another relationship gained");
    let link_ty = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
    assert!(sheet_rels_plan(|j| add_rel(j, link_ty, "https://example.com/z"), true), "a second hyperlink relationship");
    // a relationship of the Base lost
    assert!(
        !sheet_rels_plan(
            |j| {
                let pkg = &mut j.shadow_mut().pkg;
                let rels = String::from_utf8(pkg.read_part(SHEET1_RELS).unwrap()).unwrap();
                // the Base's relationship of a type outside the family (hyperlink, notes, tables, drawings)
                let at = rels[..rels.find("/relationships/oleObject\"").unwrap()].rfind("<Relationship ").unwrap();
                let end = at + rels[at..].find("/>").unwrap() + 2;
                pkg.set_part(SHEET1_RELS, format!("{}{}", &rels[..at], &rels[end..])).unwrap();
            },
            true
        ),
        "a Base relationship lost"
    );
}

/// Mutant: any change to a worksheet's relationships part is vouched for;
/// killed by the rule test (a relationship gained or lost is declined).
#[test]
fn mutant_rebase_vouches_any_sheet_rels_is_killed() {
    crate::journal::rebase::VOUCH_ANY_SHEET_RELS.with(|c| c.set(true));
    let r = std::panic::catch_unwind(the_rebase_vouches_a_sheet_rels_part_only_for_hyperlink_relationships);
    crate::journal::rebase::VOUCH_ANY_SHEET_RELS.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// Mutant: the Base's relationships are read as empty, so a sheet that has
/// other relationships in the Base (a table, a note, an image) looks as if the
/// save added them; killed by the cases that expect those saves rebased.
#[test]
fn mutant_rebase_reads_the_base_rels_as_empty_is_killed() {
    crate::journal::rebase::BASE_RELS_EMPTY.with(|c| c.set(true));
    let r = std::panic::catch_unwind(a_link_on_a_sheet_with_a_table_is_rebased);
    crate::journal::rebase::BASE_RELS_EMPTY.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// Mutant: the old package is kept after a save that re-rendered a sheet's
/// relationships part (its rels stay a dirty tree and the removal history and
/// the Id counter are the session's, not a fresh open's); killed by the white
/// box on a save of a new link.
#[test]
fn mutant_rebase_keeps_the_old_package_is_killed_by_a_hyperlink_save() {
    let ops = [link("B2", url("https://example.com/a"), None)];
    let r = rebased_diff(&oracle(), &ops, Some(SaveMutant::RebaseKeepsOldPackage));
    assert!(r.is_err(), "the stale package is seen: {r:?}");
    rebased_diff(&oracle(), &ops, None).unwrap();
}

// ---- ADR-0024 C6h: the comment parts (notes, the VML drawing, threads, persons) ----

fn add_note(a1: &str, text: &str) -> OpInput {
    cell_call(a1, BarrierCall::AddNote(Note::new(text).author("Ana")))
}

fn set_note(a1: &str, text: &str) -> OpInput {
    cell_call(a1, BarrierCall::SetNoteText(text.to_owned()))
}

fn remove_note(a1: &str) -> OpInput {
    cell_call(a1, BarrierCall::RemoveNote)
}

/// A Base whose first sheet has two notes (a comments part, a VML drawing, the
/// sheet's relationships and `legacyDrawing`).
fn note_base() -> Vec<u8> {
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &[add_note("B2", "one"), add_note("C4", "two")]);
    j.save().unwrap()
}

/// Saves over `base` under `p`: a note added (saved twice); a second note and,
/// when `structural`, rows inserted above both (the anchors move); a session
/// cut back to the commit mark after a save; a note's text replaced; a note
/// removed; a new note after the removal (the Ids and part names are the
/// freed ones); a note and a link in one save; every note removed. `first` is
/// the cell of the first note, `extra` ops of the base's own notes. Each
/// save's shadow is a fresh open of its output. The outputs.
fn note_sessions(base: &[u8], p: SavePolicy, structural: bool, first: &str, existing: &[&str]) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    fn step(j: &mut Journal, outs: &mut Vec<Vec<u8>>, ops: &[OpInput], when: &str) -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        check_out(j, &out, when)?;
        outs.push(out);
        Ok(())
    }
    step(&mut j, &mut outs, &[add_note(first, "a"), num("A1", 6.0)], "a note added")?;
    step(&mut j, &mut outs, &[num("A2", 7.0)], "second save")?;
    let (second, gap) = if structural { (vec![insert_rows(1, 2)], 2) } else { (vec![], 0) };
    let mut ops = vec![add_note("D1", "b")];
    ops.extend(second);
    step(&mut j, &mut outs, &ops, "a second note and a structural op")?;
    let shifted = |a1: &str| -> String {
        // a cell that was there before the structural op (rows from the second down move)
        let (col, row) = a1.split_at(1);
        let row: u32 = row.parse().unwrap();
        format!("{col}{}", if row >= 2 { row + gap } else { row })
    };
    let d = shifted("D1");
    let mark = j.commit_mark();
    run_ops(&mut j, &[add_note("E1", "c"), set_note(&d, "changed")]);
    j.truncate(mark).map_err(|e| format!("{e:?}"))?;
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    if out != outs[2] {
        return Err("the empty-log save is not the Base".into());
    }
    check_out(&mut j, &out, "after the truncate")?;
    outs.push(out);
    step(&mut j, &mut outs, &[set_note(&d, "replaced")], "a note's text replaced")?;
    step(&mut j, &mut outs, &[remove_note(&d)], "a note removed")?;
    step(&mut j, &mut outs, &[add_note("E1", "again")], "a note after the removal")?;
    step(&mut j, &mut outs, &[add_note("F1", "d"), link("G1", url("https://example.com/n"), None)], "a note and a link")?;
    let mut gone: Vec<OpInput> = vec![remove_note(&shifted(first)), remove_note("E1"), remove_note("F1")];
    gone.extend(existing.iter().map(|a| remove_note(&shifted(a))));
    step(&mut j, &mut outs, &gone, "every note removed")?;
    Ok(outs)
}

/// Fixed cases: every save that only touches notes (and links) is rebased, the
/// outputs are `Reopen`'s byte for byte (so the Ids and part names a later
/// note gets are a reopen's), the shadow equals a fresh open throughout. On a
/// Base without notes (rows inserted too), on one whose sheet has two notes
/// already, and on one holding a threaded comment.
#[test]
fn note_parts_across_saves_are_rebased() {
    let plain = oracle();
    for (name, base, structural, first, existing) in [
        ("plain", plain, true, "B2", &[][..]),
        ("with notes", note_base(), true, "A5", &["B2", "C4"][..]),
        ("with a thread", super::barrier2::thread_base(), false, "B4", &[][..]),
    ] {
        let reopen = note_sessions(&base, SavePolicy::Reopen, structural, first, existing);
        let before = outcomes();
        let comments = crate::journal::rebase::unvouched_count("comments");
        let vml = crate::journal::rebase::unvouched_count("vml");
        let rebase = note_sessions(&base, SavePolicy::Rebase, structural, first, existing);
        match (&reopen, &rebase) {
            (Ok(a), Ok(b)) => assert!(a == b, "{name}: Rebase writes what Reopen writes"),
            (a, b) => panic!("{name}: Reopen {:?}, Rebase {:?}", a.as_ref().err(), b.as_ref().err()),
        }
        let after = outcomes();
        assert_eq!((after.0 - before.0, after.1 - before.1), (8, 0), "{name}: every save with a log is rebased");
        assert_eq!(crate::journal::rebase::unvouched_count("comments") - comments, 0, "{name}");
        assert_eq!(crate::journal::rebase::unvouched_count("vml") - vml, 0, "{name}");
    }
}

/// The rule itself: the comment parts are vouched for, a drawing edited alone
/// is not (and a save that only edits an existing note re-renders the comments
/// part, which is).
#[test]
fn comment_parts_are_vouched_and_other_object_parts_are_not() {
    // a note edited: the comments part alone is re-rendered, and vouched for
    let mut j = open(&note_base(), None);
    run_ops(&mut j, &[set_note("B2", "edited")]);
    let parts = j.shadow().rerendered_parts();
    assert!(parts.iter().any(|p| p.contains("comments")), "the comments part is re-rendered: {parts:?}");
    assert!(vouched(j.shadow().to_bytes_rebasable_against(Some(&j.base.clone())).unwrap().1), "a note edit is rebased");
    // a drawing's image (the Base has an image): vouched for since C6j (its relationship and content type)
    let mut j = open(&table_base(), None);
    run_ops(&mut j, &[image("E30")]);
    assert!(j.shadow().rerendered_parts().iter().any(|p| p.starts_with("xl/drawings/")), "the drawing is re-rendered");
    assert!(vouched(j.shadow().to_bytes_rebasable_against(Some(&j.base.clone())).unwrap().1), "an image edit is vouched for");
    // a worksheet's chart is not
    assert!(a_worksheets_chart_is_declined());
}

const REL_TY: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const THREADED_REL: &str = "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";

/// Appends a relationship of type `ty` to the first sheet's rels part (a part
/// of the package as `target` says, relative to the sheet's rels).
fn add_part_rel(j: &mut Journal, ty: &str, target: &str) {
    let pkg = &mut j.shadow_mut().pkg;
    let rels = String::from_utf8(pkg.read_part(SHEET1_RELS).unwrap()).unwrap();
    let end = rels.rfind("</Relationships>").unwrap();
    let new = format!("{}<Relationship Id=\"rId90\" Type=\"{ty}\" Target=\"{target}\"/>{}", &rels[..end], &rels[end..]);
    pkg.set_part(SHEET1_RELS, new).unwrap();
}

/// Whether the save of the shadow of [`table_base`] after `ops` (and `edit`) is
/// rebased.
fn table_base_plan(edit: impl FnOnce(&mut Journal), ops: &[OpInput]) -> bool {
    let mut j = open(&table_base(), None);
    run_ops(&mut j, ops);
    edit(&mut j);
    vouched(j.shadow().to_bytes_rebasable_against(Some(&j.base.clone())).unwrap().1)
}

/// PR #546 review m1: a relationship of a comment type vouches the part it
/// names only when that part has the comment content type. A `comments`
/// relationship that names a drawing (or a `threadedComment`, a `vmlDrawing`
/// one) leaves the re-rendered drawing unvouched; the real comment parts of
/// the same sheet are still vouched.
#[test]
fn a_comment_relationship_vouches_only_a_part_of_the_comment_content_type() {
    // the re-rendered chart of a worksheet is unvouched, whatever a comment relationship says
    assert!(!chart_plan(|_| {}), "a worksheet's chart alone is declined");
    for ty in [format!("{REL_TY}comments"), THREADED_REL.to_owned(), format!("{REL_TY}vmlDrawing")] {
        let ok = chart_plan(|j| {
            let target = format!("../charts/{}", chart_part(j).rsplit('/').next().unwrap());
            add_part_rel(j, &ty, &target);
        });
        assert!(!ok, "{ty} naming a chart does not vouch it");
    }
    // the sheet's own note part, edited (the Base has a note), is vouched
    assert!(table_base_plan(|_| {}, &[set_note("C3", "edited")]), "a real comments part");
}

/// Whether the save of the shadow of [`chart_drawing_base`] after a sheet
/// rename (which re-renders the worksheet chart's part, a part nothing vouches
/// for) and `edit` is rebased.
fn chart_plan(edit: impl FnOnce(&mut Journal)) -> bool {
    let mut j = open(&chart_drawing_base(), None);
    run_ops(&mut j, &[super::sheets::ren("Sheet1", "Data")]);
    edit(&mut j);
    vouched(j.shadow().to_bytes_rebasable_against(Some(&j.base.clone())).unwrap().1)
}

fn chart_part(j: &Journal) -> String {
    j.shadow().pkg.part_names().find(|n| n.starts_with("xl/charts/chart")).map(str::to_owned).unwrap()
}

/// The table rule: the part a `table` relationship names is vouched when it
/// has the table content type; a table part no `table` relationship names, a
/// `table` relationship that names another kind of part, and a table part the
/// Base's rels do not reach are not.
#[test]
fn table_parts_are_vouched_by_relationship_and_content_type() {
    let style = [super::barrier2::on(0, BarrierCall::SetTableStyle("Table1".into(), None, [true, false, true, false]))];
    assert!(table_base_plan(|_| {}, &style), "a table edit is rebased");
    assert!(table_base_plan(|_| {}, &[super::barrier2::on(0, BarrierCall::RemoveTable("Table1".into()))]), "a table removed is rebased");
    // a table relationship naming a chart does not vouch the chart
    assert!(
        !chart_plan(|j| {
            let target = format!("../charts/{}", chart_part(j).rsplit('/').next().unwrap());
            add_part_rel(j, &format!("{REL_TY}table"), &target);
        }),
        "a table relationship naming a chart"
    );
    // the table part loses its table relationship (it is now a hyperlink one): nothing names it
    let ok = table_base_plan(
        |j| {
            let pkg = &mut j.shadow_mut().pkg;
            let rels = String::from_utf8(pkg.read_part(SHEET1_RELS).unwrap()).unwrap();
            let marked = format!("{REL_TY}table\"");
            assert!(rels.contains(&marked), "{rels}");
            pkg.set_part(SHEET1_RELS, rels.replace(&marked, &format!("{REL_TY}hyperlink\""))).unwrap();
        },
        &style,
    );
    assert!(!ok, "a table part no table relationship names");
}

/// Mutant: every part under `xl/tables/` is vouched for, whatever names it;
/// killed by the rule test (an unnamed table part is declined).
#[test]
fn mutant_rebase_vouches_every_table_part_is_killed() {
    crate::journal::rebase::VOUCH_EVERY_TABLE_PART.with(|c| c.set(true));
    let r = std::panic::catch_unwind(table_parts_are_vouched_by_relationship_and_content_type);
    crate::journal::rebase::VOUCH_EVERY_TABLE_PART.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// Mutant: every part under `xl/drawings/` is vouched for by name (any drawing
/// change vouched, C6j); killed by the drawing rule test (a drawing no worksheet
/// names is declined; PR #546 n1).
#[test]
fn mutant_rebase_vouches_every_object_part_is_killed() {
    crate::journal::rebase::VOUCH_EVERY_OBJECT_PART.with(|c| c.set(true));
    let r = std::panic::catch_unwind(drawing_parts_are_vouched_by_relationship_and_content_type);
    crate::journal::rebase::VOUCH_EVERY_OBJECT_PART.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// Mutant: the comment parts are not vouched for (every note save reopens);
/// killed by the fixed cases that expect them rebased.
#[test]
fn mutant_rebase_without_the_comment_parts_is_killed() {
    crate::journal::rebase::NO_COMMENT_PARTS.with(|c| c.set(true));
    let r = std::panic::catch_unwind(note_parts_across_saves_are_rebased);
    crate::journal::rebase::NO_COMMENT_PARTS.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

// ---- ADR-0024 C6i: tables ----

fn tbl(sheet: usize, range: &str, name: Option<&str>) -> OpInput {
    let name = name.map(str::to_owned);
    super::barrier2::table_on(sheet, range, move |t| match name {
        Some(n) => t.name(n),
        None => t,
    })
}

fn table_call(name: &str, call: impl FnOnce(String) -> BarrierCall) -> OpInput {
    // "Other" is the table of the second sheet
    super::barrier2::on(usize::from(name == "Other"), call(name.to_owned()))
}

/// Saves over `base` under `p`: a table added (saved twice); its style and a
/// filter button; a structural op on the sheet (rows inserted at or above a table are refused by design, so no resize); a
/// second table on the other sheet (its id and name come after the rebase); a
/// session cut back to the commit mark after a save; the first table removed;
/// a table added after the removal (a freed id and name); a table with a
/// totals row; two tables removed (the totals table is referenced, so it stays). Each save's shadow is a fresh open of its
/// output. `first` is the first table's range. The outputs.
fn table_ops_sessions(base: &[u8], p: SavePolicy, first: &str) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    fn step(j: &mut Journal, outs: &mut Vec<Vec<u8>>, ops: &[OpInput], when: &str) -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        check_out(j, &out, when)?;
        outs.push(out);
        Ok(())
    }
    step(&mut j, &mut outs, &[tbl(0, first, None), num("A1", 6.0)], "a table added")?;
    step(&mut j, &mut outs, &[num("A2", 7.0)], "second save")?;
    let style = table_call("Table1", |n| BarrierCall::SetTableStyle(n, Some(crate::TableStyle::Medium(2)), [true, false, true, false]));
    let filter = table_call("Table1", |n| BarrierCall::SetTableFilterButton(n, 1, false));
    step(&mut j, &mut outs, &[style, filter], "a style and a filter button")?;
    step(&mut j, &mut outs, &[insert_rows(30, 2)], "rows inserted below the table and the image (at or above them is refused)")?;
    step(&mut j, &mut outs, &[tbl(1, "J1:K3", Some("Other"))], "a second table on another sheet")?;
    let mark = j.commit_mark();
    run_ops(&mut j, &[tbl(0, "M1:N3", None), table_call("Other", BarrierCall::RemoveTable)]);
    j.truncate(mark).map_err(|e| format!("{e:?}"))?;
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    if out != outs[4] {
        return Err("the empty-log save is not the Base".into());
    }
    check_out(&mut j, &out, "after the truncate")?;
    outs.push(out);
    step(&mut j, &mut outs, &[table_call("Table1", BarrierCall::RemoveTable)], "the first table removed")?;
    step(&mut j, &mut outs, &[tbl(0, "J1:K3", None)], "a table after the removal")?;
    let totals = super::barrier2::table_on(0, "P1:P4", |t| t.name("Totals").columns([crate::Col::new("Amount").total(crate::Total::Sum)]).totals_row(true));
    step(&mut j, &mut outs, &[totals, num("A3", 8.0)], "a table with a totals row")?;
    let gone: Vec<OpInput> = ["Other", "Table1"].into_iter().map(|n| table_call(n, BarrierCall::RemoveTable)).collect();
    run_ops(&mut j, &gone);
    let out = j.save().map_err(|e| format!("two tables removed (the totals table is referenced, so it stays): {e:?}"))?;
    check_out(&mut j, &out, "two tables removed (the totals table is referenced, so it stays)")?;
    outs.push(out);
    Ok(outs)
}

/// Fixed cases: saves that add, restyle, resize, remove and re-add tables are
/// rebased (all of them), the outputs are `Reopen`'s byte for byte (so the
/// table ids, names and part names a later table gets are a reopen's), the
/// shadow equals a fresh open throughout. On a Base without tables and on one
/// whose sheet has a table (with a note and an image) already.
#[test]
fn table_ops_across_saves_are_rebased() {
    for (name, base, first) in [("plain", oracle(), "J1:K3"), ("with a table", table_base(), "R1:S3")] {
        let reopen = table_ops_sessions(&base, SavePolicy::Reopen, first);
        let before = outcomes();
        let tables = crate::journal::rebase::unvouched_count("xl/tables");
        let rebase = table_ops_sessions(&base, SavePolicy::Rebase, first);
        match (&reopen, &rebase) {
            (Ok(a), Ok(b)) => assert!(a == b, "{name}: Rebase writes what Reopen writes"),
            (a, b) => panic!("{name}: Reopen {:?}, Rebase {:?}", a.as_ref().err(), b.as_ref().err()),
        }
        let after = outcomes();
        assert_eq!(after.1 - before.1, 0, "{name}: every save with a log is rebased");
        assert!(after.0 - before.0 >= 9, "{name}: saves rebased: {}", after.0 - before.0);
        assert_eq!(crate::journal::rebase::unvouched_count("xl/tables") - tables, 0, "{name}");
    }
}

/// Mutant: the table id high-water mark and the name registry of the session
/// survive the rebase (a fresh open reads them from the output's table parts);
/// killed by the white-box comparison after a save that removed the table with
/// the highest id.
#[test]
fn mutant_rebase_keeps_the_table_registry_is_killed() {
    let add = [tbl(0, "J1:K3", None), tbl(0, "M1:N3", None)];
    let r = rebased_diff(&oracle(), &[add[0].clone(), add[1].clone(), table_call("Table2", BarrierCall::RemoveTable)], Some(SaveMutant::RebaseKeepsTableRegistry));
    assert!(r.is_err(), "the stale table registry is seen: {r:?}");
    rebased_diff(&oracle(), &[add[0].clone(), add[1].clone(), table_call("Table2", BarrierCall::RemoveTable)], None).unwrap();
}

/// Mutant: a relationship vouches the part it names whatever its content type;
/// killed by the m1 rule tests (comments and tables).
#[test]
fn mutant_rebase_ignores_content_types_is_killed() {
    for rule in [a_comment_relationship_vouches_only_a_part_of_the_comment_content_type as fn(), table_parts_are_vouched_by_relationship_and_content_type] {
        crate::journal::rebase::IGNORE_CONTENT_TYPES.with(|c| c.set(true));
        let r = std::panic::catch_unwind(rule);
        crate::journal::rebase::IGNORE_CONTENT_TYPES.with(|c| c.set(false));
        assert!(r.is_err(), "the mutant is seen");
    }
}

/// Mutant: the table parts are not vouched for; killed by the fixed cases.
#[test]
fn mutant_rebase_without_the_table_parts_is_killed_by_the_fixed_cases() {
    crate::journal::rebase::NO_TABLE_PARTS.with(|c| c.set(true));
    let r = std::panic::catch_unwind(table_ops_across_saves_are_rebased);
    crate::journal::rebase::NO_TABLE_PARTS.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// M1: a table whose display name differs from its name. A fresh open keys the
/// table by displayName, so the cached key, the registry and the later
/// style/remove calls (by display name) agree with `Reopen` after each save; by
/// name the calls are refused in both. Returns the outputs.
fn display_name_sessions(p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(&oracle(), None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    let add = super::barrier2::table_on(0, "J1:K3", |t| t.name("Alpha").display_name("Beta"));
    let style = table_call("Beta", |n| BarrierCall::SetTableStyle(n, Some(crate::TableStyle::Medium(3)), [true, false, true, false]));
    let by_name = table_call("Alpha", |n| BarrierCall::SetTableStyle(n, None, [true; 4]));
    let remove = table_call("Beta", BarrierCall::RemoveTable);
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str| -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        check_out(j, &out, when)?;
        outs.push(out);
        Ok(())
    };
    step(&mut j, &[add, num("A1", 6.0)], "added with a display name")?;
    if j.append(Api::Native, by_name).is_ok() {
        return Err("a table is not found by its name when its display name differs".into());
    }
    step(&mut j, &[style], "styled by its display name")?;
    step(&mut j, &[remove], "removed by its display name")?;
    Ok(outs)
}

#[test]
fn a_table_is_keyed_by_its_display_name_across_saves() {
    let reopen = display_name_sessions(SavePolicy::Reopen).unwrap();
    let before = outcomes();
    let rebase = display_name_sessions(SavePolicy::Rebase).unwrap();
    assert!(reopen == rebase, "Rebase writes what Reopen writes");
    let after = outcomes();
    assert_eq!((after.0 - before.0, after.1 - before.1), (3, 0), "all three saves are rebased");
    let p = parts(&rebase[1]);
    assert!(text(&p, "xl/tables/table1.xml").contains("Medium3"));
    assert!(!parts(&rebase[2]).iter().any(|(n, _)| n.starts_with("xl/tables/")), "the table is gone");
}

/// Mutant: `add_table` caches `name` (not the display name); killed by the case.
#[test]
fn mutant_table_cached_by_name_is_killed() {
    crate::tables::CACHE_TABLE_NAME_NOT_DISPLAY_NAME.with(|c| c.set(true));
    let r = std::panic::catch_unwind(a_table_is_keyed_by_its_display_name_across_saves);
    crate::tables::CACHE_TABLE_NAME_NOT_DISPLAY_NAME.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// A table's column renamed through the public Journal path: the header cell of
/// a column is written (the column is renamed), the saves are rebased and equal
/// `Reopen`'s. (The formula `SUM(Sales[Column2])` refers to another column, so
/// it does not follow the rename: PR #548 round 2 n1; the cached header and the
/// table part's column name are what the test checks.) (`rename_table` is not a Journal op,
/// so the old shadow-only test of it is gone: it changed the shadow outside the
/// log.)
fn header_rename_sessions(p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(&oracle(), None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    run_ops(&mut j, &[tbl(0, "J1:K3", Some("Sales")), formula("A5", "SUM(Sales[Column2])")]);
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    check_out(&mut j, &out, "a table with a reference")?;
    outs.push(out);
    run_ops(&mut j, &[cell(0, "J1", CellCall::String("Amount".into())), num("A1", 9.0)]);
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    check_out(&mut j, &out, "a header cell rewritten")?;
    outs.push(out);
    run_ops(&mut j, &[tbl(1, "J1:K3", None), num("A2", 3.0)]);
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    check_out(&mut j, &out, "a table after the header write")?;
    outs.push(out);
    Ok(outs)
}

#[test]
fn a_header_cell_write_that_renames_a_column_is_rebased() {
    let reopen = header_rename_sessions(SavePolicy::Reopen).unwrap();
    let before = outcomes();
    let rebase = header_rename_sessions(SavePolicy::Rebase).unwrap();
    assert!(reopen == rebase, "Rebase writes what Reopen writes");
    let after = outcomes();
    assert_eq!((after.0 - before.0, after.1 - before.1), (3, 0), "all three saves are rebased");
    let p = parts(&rebase[1]);
    assert!(text(&p, "xl/tables/table1.xml").contains("Amount"));
}

// ---- ADR-0024 C6f follow-up: `add_chart_sheet` keeps the registries ----

/// A chart sheet at `position` named `name` over `range`.
pub(super) fn chart_at(name: &str, position: usize, range: &str) -> OpInput {
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values(range));
    super::sheets::sheet_op(0, crate::journal::op::SheetCall::AddChart { name: name.into(), chart: Box::new(chart), position })
}

/// Sheet1, Sheet2 and a name local to each, a table and an image on Sheet1.
pub(super) fn rich_base() -> Vec<u8> {
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &[add("Sheet3", 2), tbl(0, "J1:K3", Some("Sales")), image("E8")]);
    let mut wb = crate::Workbook::from_bytes(j.save().unwrap()).unwrap();
    wb.set_defined_name("Glob", "Sheet1!$A$1:$A$3", None, None).unwrap();
    wb.set_defined_name("Loc1", "Sheet2!$A$1", Some(1), None).unwrap();
    wb.set_defined_name("Loc2", "Sheet3!$A$1", Some(2), None).unwrap();
    wb.to_bytes().unwrap()
}

/// The sessions of the follow-up: chart sheets added, a second one in front,
/// one removed, between writes of every registry kind; each save checked against a
/// fresh open, white box and by `compare`.
fn kept_registry_sessions(base: &[u8], p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str| -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        let mut fresh = open(&out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)?;
        outs.push(out);
        Ok(())
    };
    let ws = |name: &str, s: &str| c1(name, CellCall::String(s.into()));
    step(&mut j, &[ws("A8", "kept"), c1("C3", CellCall::Fill(red())), chart_at("Plot", 1, "Sheet1!$A$1:$A$3")], "a chart sheet after a string and a style")?;
    step(&mut j, &[ws("A9", "kept2"), chart_at("Plot2", 1, "Sheet1!$A$1:$A$2"), num("A1", 4.0)], "a second chart sheet, beside the first")?;
    step(&mut j, &[del("Plot"), ws("A10", "kept"), c1("C4", CellCall::Fill(blue())), chart_at("Plot3", 3, "Sheet1!$A$2:$A$3")], "one removed, one added, writes around")?;
    step(&mut j, &[insert_rows(30, 1), formula("C9", "SUM(A1:A3)")], "a row insert and a formula")?;
    Ok(outs)
}

/// The fixed cases: Journal saves under `Rebase` and `Reopen` write the same
/// bytes, and the shadow equals a fresh open after each save.
#[test]
fn chart_sheets_keep_the_registries_across_saves() {
    for (name, base) in [("oracle", oracle()), ("tables, an image, names with a localSheetId", rich_base())] {
        let reopen = kept_registry_sessions(&base, SavePolicy::Reopen).unwrap_or_else(|e| panic!("{name}: {e}"));
        let rebase = kept_registry_sessions(&base, SavePolicy::Rebase).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(reopen == rebase, "{name}: Rebase writes what Reopen writes");
    }
}

/// The sessions of the structural-ops follow-up: worksheet adds, renames, moves, row inserts and
/// a delete between writes of every registry kind; each save checked against a fresh open.
fn structural_kept_sessions(base: &[u8], p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    use super::sheets::{add, del, mv, ren};
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str| -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        let mut fresh = open(&out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)?;
        outs.push(out);
        Ok(())
    };
    let ws = |name: &str, s: &str| c1(name, CellCall::String(s.into()));
    step(&mut j, &[ws("A8", "kept"), c1("C3", CellCall::Fill(red())), add("Extra", 1)], "a worksheet add after a string and a style")?;
    step(&mut j, &[ws("A9", "kept2"), ren("Extra", "Extra2"), c1("C4", CellCall::Fill(blue()))], "a rename between writes")?;
    step(&mut j, &[mv(0, 2), ws("A10", "kept"), insert_rows(2, 1), num("A1", 4.0)], "a move and a row insert")?;
    step(&mut j, &[del("Extra2"), ws("A11", "after-delete"), c1("C5", CellCall::Fill(red()))], "a delete, then writes")?;
    step(&mut j, &[add("Again", 0), ws("A12", "kept"), formula("C9", "SUM(A1:A3)")], "an add in front, then writes")?;
    Ok(outs)
}

fn delete_axis(sheet: usize, axis: crate::journal::ids::Axis, at: u32, count: u32) -> OpInput {
    use crate::journal::ids::StepKind;
    OpInput { sheet, kind: OpKind::Structural { axis, kind: StepKind::Delete, at, count } }
}

/// Sessions of deletes (ADR-0024 C6f follow-up 3: the string registry is kept, its `t="s"` count
/// lowered by the deleted and the stripped cells) between writes of every string kind: a base item
/// reused after its last use went, a new item whose only cells are deleted, an orphan, an item
/// added after. Each save is checked against a fresh open, white box (the registry's lookup and
/// count included) and by `compare`.
fn delete_sessions(base: &[u8], sheet: usize, p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    use crate::journal::ids::Axis;
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str| -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        let mut fresh = open(&out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)?;
        outs.push(out);
        Ok(())
    };
    let ws = |name: &str, s: &str| cell(sheet, name, CellCall::String(s.into()));
    let del = |axis, at, n| delete_axis(sheet, axis, at, n);
    step(&mut j, &[ws("A8", "new1"), ws("A9", "x"), ws("A10", "new2"), del(Axis::Row, 3, 1)], "strings, then the row of a last use")?;
    step(&mut j, &[ws("A12", "m"), ws("A13", "new1"), del(Axis::Col, 1, 1), ws("E14", "after")], "a base item reused after its last use went, a column deleted")?;
    step(&mut j, &[ws("F1", "orphan"), cell(sheet, "F1", CellCall::Number(2.0)), del(Axis::Row, 0, 1), ws("G2", "new2")], "an orphan item, a row deleted")?;
    step(&mut j, &[del(Axis::Row, 6, 4), ws("A20", "x"), num("A1", 1.0)], "rows holding session strings deleted")?;
    Ok(outs)
}

/// m1 (PR #555 round 1): `delete_sheet` between writes (its `lower_kept_refs` is the finish-side
/// path, apart from the grid's). Each save is checked as in `delete_sessions`.
fn delete_sheet_sessions(p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(&super::keep::keep_base(), None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str| -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        let mut fresh = open(&out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)?;
        outs.push(out);
        Ok(())
    };
    let ws = |name: &str, s: &str| cell(0, name, CellCall::String(s.into()));
    let drop_sheet = |name: &str| OpInput { sheet: 0, kind: OpKind::Sheet(crate::journal::op::SheetCall::Delete { name: name.into(), mode: crate::journal::op::DeleteMode::Lenient }) };
    step(&mut j, &[ws("A8", "new1"), ws("A9", "only4"), drop_sheet("Sheet4"), ws("A10", "only4")], "a sheet with a last use deleted between writes")?;
    step(&mut j, &[ws("A12", "new2"), drop_sheet("Sheet2"), ws("A13", "new1"), ws("A14", "only2")], "a sheet under a 3D range deleted")?;
    step(&mut j, &[ws("B20", "x"), drop_sheet("Sheet3"), ws("B21", "h1")], "the table sheet deleted")?;
    Ok(outs)
}

#[test]
fn delete_sheet_keeps_the_string_registry_across_saves() {
    let reopen = delete_sheet_sessions(SavePolicy::Reopen).unwrap();
    let rebase = delete_sheet_sessions(SavePolicy::Rebase).unwrap();
    assert!(reopen == rebase, "Rebase writes what Reopen writes");
}

#[test]
fn deletes_keep_the_string_registry_across_saves() {
    for (name, base, sheet) in [("oracle", oracle(), 0), ("the strip base", super::keep::keep_base(), 0), ("the strip base, Sheet4", super::keep::keep_base(), 3)] {
        let reopen = delete_sessions(&base, sheet, SavePolicy::Reopen).unwrap_or_else(|e| panic!("{name}: {e}"));
        let rebase = delete_sessions(&base, sheet, SavePolicy::Rebase).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(reopen == rebase, "{name}: Rebase writes what Reopen writes");
    }
}

/// Mutant: a delete lowers the kept count twice. Killed by the Journal sessions above (R4 asserts
/// that the cells it counts are the registry's running `refs`). The shadow runs under
/// `KeepStaleCaches`/`Deferred`, which strip nothing: the other mutant (the strips forgotten) is
/// killed by `keep.rs`, under the default policy.
#[test]
fn mutant_subtracting_twice_is_killed_by_the_journal_sessions() {
    crate::sheet_ops::DELETE_SUBTRACTS_TWICE.with(|c| c.set(true));
    let r = std::panic::catch_unwind(|| {
        for (base, sheet) in [(oracle(), 0), (super::keep::keep_base(), 0), (super::keep::keep_base(), 3)] {
            delete_sessions(&base, sheet, SavePolicy::Rebase).unwrap();
        }
        delete_sheet_sessions(SavePolicy::Rebase).unwrap();
    });
    crate::sheet_ops::DELETE_SUBTRACTS_TWICE.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// ADR-0024 C6f follow-up 4: deletes keep the style registry when nothing they remove reaches a
/// maximum it holds, and stripping inserts keep the string registry. Style and string writes
/// between the structural ops (a new number format, a fill reused and a new one, an orphan); each
/// save is checked against a fresh open, white box (the registries' state included) and by `compare`.
fn style_delete_sessions(p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    use crate::journal::ids::{Axis, StepKind};
    let mut j = open(&super::keep::keep_base(), None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str| -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        let mut fresh = open(&out, None);
        check_shadow(j, &mut fresh, when)?;
        compare(j, &mut fresh, when)?;
        outs.push(out);
        Ok(())
    };
    let w = |name: &str, call: CellCall| cell(0, name, call);
    let ws = |name: &str, s: &str| cell(0, name, CellCall::String(s.into()));
    let del = |axis, at, n| delete_axis(0, axis, at, n);
    let ins = |axis, at, n| OpInput { sheet: 0, kind: OpKind::Structural { axis, kind: StepKind::Insert, at, count: n } };
    let drop_sheet = |name: &str| OpInput { sheet: 0, kind: OpKind::Sheet(crate::journal::op::SheetCall::Delete { name: name.into(), mode: crate::journal::op::DeleteMode::Lenient }) };
    step(&mut j, &[w("C6", CellCall::Fill(red())), del(Axis::Row, 3, 1), w("C7", CellCall::Fill(blue())), w("D6", CellCall::NumFormat("0.000".into()))], "a row below the maximum deleted between style writes")?;
    step(&mut j, &[w("E8", CellCall::NumFormat("0.000".into())), del(Axis::Col, 1, 1), w("F8", CellCall::Fill(red())), ws("G8", "new1")], "a column with a styled cell deleted")?;
    step(&mut j, &[ins(Axis::Row, 2, 1), w("C9", CellCall::Font(bold())), ins(Axis::Col, 0, 1), ws("H9", "only4"), w("H10", CellCall::Fill(blue()))], "inserts between writes")?;
    step(&mut j, &[w("A12", CellCall::StyleIndex(1)), drop_sheet("Sheet4"), w("B12", CellCall::Fill(red())), ws("B13", "only4")], "the sheet holding the largest s deleted")?;
    step(&mut j, &[drop_sheet("Sheet2"), w("B14", CellCall::NumFormat("0.00".into())), w("B15", CellCall::Fill(blue()))], "a sheet under a 3D range deleted")?;
    Ok(outs)
}

#[test]
fn style_registry_across_deletes_and_inserts_in_journal_sessions() {
    let reopen = style_delete_sessions(SavePolicy::Reopen).unwrap();
    let rebase = style_delete_sessions(SavePolicy::Rebase).unwrap();
    assert!(reopen == rebase, "Rebase writes what Reopen writes");
}

/// Mutant: a delete keeps the style registry without looking at what it removes. Killed by the
/// sessions above (the shadow's registry differs from a fresh open's after the sheet delete).
#[test]
fn mutant_deleting_ops_keep_styles_is_killed_by_the_journal_sessions() {
    crate::sheet_ops::DELETING_OPS_KEEP.with(|c| c.set(true));
    let r = std::panic::catch_unwind(|| style_delete_sessions(SavePolicy::Rebase).unwrap());
    crate::sheet_ops::DELETING_OPS_KEEP.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// Journal saves under `Rebase` and `Reopen` write the same bytes across structural ops
/// that keep the registries, and the shadow equals a fresh open after each save.
#[test]
fn structural_ops_keep_the_registries_across_saves() {
    for (name, base) in [("oracle", oracle()), ("tables, an image, names with a localSheetId", rich_base()), ("the strip base", super::keep::keep_base())] {
        let reopen = structural_kept_sessions(&base, SavePolicy::Reopen).unwrap_or_else(|e| panic!("{name}: {e}"));
        let rebase = structural_kept_sessions(&base, SavePolicy::Rebase).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(reopen == rebase, "{name}: Rebase writes what Reopen writes");
    }
}

/// The registries a chart sheet's add leaves are what a fresh activation of
/// the package gives (the string lookup, compared directly), and are still
/// active (the point of keeping them). The style registry's `max_ref` memo
/// (the largest reference a scan found, a guard against references that dangle
/// in the original) is not maintained by writes and is not compared; what the
/// style registry decides is checked by writes after the adds, whose bytes
/// equal those of a workbook that rescanned.
fn registries_after_a_chart_sheet(drop_them: bool) -> Result<Vec<u8>, String> {
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(drop_them));
    let r = (|| {
        let mut wb = crate::Workbook::from_bytes(rich_base()).unwrap();
        let apply = |wb: &mut crate::Workbook, ops: &[OpInput]| -> Result<(), String> {
            ops.iter().try_for_each(|op| crate::journal::op::apply_seq(wb, op).map_err(|e| format!("{e:?}")))
        };
        apply(&mut wb, &[c1("A8", CellCall::String("kept".into())), c1("C3", CellCall::Fill(red()))])?;
        if wb.registries.strings.is_none() || wb.registries.styles.is_none() {
            return Err("the writes did not activate the registries".into());
        }
        for (pos, name) in [(1, "Plot"), (1, "Plot2")] {
            let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
            wb.add_chart_sheet(name, &chart, pos).map_err(|e| format!("{e:?}"))?;
            if !drop_them {
                let Some(strings) = wb.registries.strings.take() else {
                    return Err(format!("{name}: the registries are not active after the add"));
                };
                if wb.registries.styles.is_none() {
                    return Err(format!("{name}: the registries are not active after the add"));
                }
                let fresh = crate::registry::strings::SharedStrings::activate(&mut wb).map_err(|e| format!("{e:?}"))?;
                if Some(strings.lookup_dump()) != fresh.as_ref().map(|s| s.lookup_dump()) {
                    return Err(format!("{name}: the string registry differs from a scan"));
                }
                wb.registries.strings = Some(strings);
            } else if wb.registries.strings.is_some() {
                return Err("dropped registries are active".into());
            }
        }
        // writes after the adds: an existing string, a new one, the same fill, a new one
        apply(&mut wb, &[
            c1("A9", CellCall::String("kept".into())),
            c1("A11", CellCall::String("fresh".into())),
            c1("C4", CellCall::Fill(red())),
            c1("C5", CellCall::Fill(blue())),
        ])?;
        Ok(wb.to_bytes().unwrap())
    })();
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(false));
    r
}

#[test]
fn add_chart_sheet_keeps_the_registries_equal_to_a_scan() {
    let kept = registries_after_a_chart_sheet(false).unwrap();
    let rescanned = registries_after_a_chart_sheet(true).unwrap();
    assert!(kept == rescanned, "writes after the adds give the bytes of a workbook that rescanned");
}

/// Mutant: `add_chart_sheet` drops the registries, as `Workbook::rebuild`
/// does; killed by the test above, which pins that they stay active.
#[test]
fn mutant_add_chart_sheet_drops_the_registries_is_killed() {
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(true));
    let r = std::panic::catch_unwind(|| {
        // the kept side of the test above, with the mutant on
        let mut wb = crate::Workbook::from_bytes(rich_base()).unwrap();
        crate::journal::op::apply_seq(&mut wb, &c1("A8", CellCall::String("kept".into()))).unwrap();
        let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
        wb.add_chart_sheet("Plot", &chart, 1).unwrap();
        assert!(wb.registries.strings.is_some(), "the registries are active after the add");
    });
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// Err => byte-identical: a chart sheet the workbook refuses (a name that is
/// taken) leaves the saved bytes as they were, registries kept or not.
#[test]
fn a_refused_chart_sheet_leaves_the_bytes_unchanged() {
    let base = rich_base();
    let mut wb = crate::Workbook::from_bytes(base.clone()).unwrap();
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
    assert!(wb.add_chart_sheet("Sheet1", &chart, 1).is_err());
    assert!(wb.add_chart_sheet("Fresh", &chart, 99).is_err());
    assert!(wb.to_bytes().unwrap() == base);
}

// ---- M1: a strip of `t="s"` caches under the default policy ----

/// Three sheets; `A2` of Sheet1 and Sheet2 are 3D-reference formulas whose cached
/// value is a shared string (`t="s"`), `A1` of Sheet1 is that string.
fn strip_base() -> Vec<u8> {
    let mut wb = crate::Workbook::new().unwrap();
    wb.set_calc_policy(crate::CalcPolicy::Deferred);
    wb.add_sheet("Sheet2", 1).unwrap();
    wb.add_sheet("Sheet3", 2).unwrap();
    wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_string("x").unwrap();
    for i in 0..2 {
        wb.worksheet_by_index(i).unwrap().cell_mut(1, 0).unwrap()
            .set_formula("INDEX(Sheet2:Sheet3!A1,1)").unwrap();
    }
    let bytes = wb.to_bytes().unwrap();
    let pkg = ooxml_core::Package::from_bytes(bytes.clone()).unwrap();
    let mut out = bytes;
    for i in 1..=2 {
        let part = format!("xl/worksheets/sheet{i}.xml");
        let xml = String::from_utf8(pkg.read_part(&part).unwrap()).unwrap();
        let at = xml.find("<c r=\"A2\"").or_else(|| xml.find("<c r=\"B1\"")).expect("the formula cell");
        let end = xml[at..].find("</c>").unwrap() + at + 4;
        let cell = &xml[at..end];
        let r = if cell.contains("r=\"A2\"") { "A2" } else { "B1" };
        let new = format!("<c r=\"{r}\" t=\"s\"><f>INDEX(Sheet2:Sheet3!A1,1)</f><v>0</v></c>");
        out = super::fixed::rezip_replace(&out, &part, cell, &new);
    }
    out
}

/// The post-add write on a workbook that kept (or dropped) its registries, and
/// on one that reopened the add's output.
fn strip_session(policy: crate::CalcPolicy, pos: usize) -> (Vec<u8>, Vec<u8>, bool) {
    // Sheet1 is index 0 before the add and index 1 after a front add
    let write = |wb: &mut crate::Workbook, sheet: usize, cell: &str| {
        crate::journal::op::apply_seq(wb, &super::cell(sheet, cell, CellCall::String("new".into()))).unwrap();
    };
    let after = usize::from(pos == 0);
    let mut wb = crate::Workbook::from_bytes(strip_base()).unwrap();
    wb.set_calc_policy(policy);
    write(&mut wb, 0, "C1"); // activates the registries
    assert!(wb.registries.strings.is_some());
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
    wb.add_chart_sheet("Plot", &chart, pos).unwrap();
    // the registries, when kept, equal a fresh scan of the post-add workbook
    let kept = wb.registries.strings.is_some();
    if let Some(strings) = wb.registries.strings.take() {
        let fresh = crate::registry::strings::SharedStrings::activate(&mut wb).unwrap();
        assert_eq!(Some(strings.lookup_dump()), fresh.map(|s| s.lookup_dump()), "pos {pos}: scan equality");
        wb.registries.strings = Some(strings);
    }
    let reopened_bytes = wb.to_bytes().unwrap();
    write(&mut wb, after, "D1");
    let mut fresh = crate::Workbook::from_bytes(reopened_bytes).unwrap();
    fresh.set_calc_policy(policy);
    write(&mut fresh, after, "D1");
    (wb.to_bytes().unwrap(), fresh.to_bytes().unwrap(), kept)
}

#[test]
fn a_chart_sheet_that_strips_string_caches_leaves_the_counts_of_a_fresh_open() {
    for pos in 0..=3 {
        let (seq, fresh, kept) = strip_session(crate::CalcPolicy::StripDependentCaches, pos);
        assert!(kept, "pos {pos}: the string registry is kept, lowered by the stripped t=\"s\" cells");
        assert!(seq == fresh, "pos {pos}: the next write equals a fresh open's");
        // no strip, nothing to drop: the registries are kept and equal a scan
        let (seq, fresh, kept) = strip_session(crate::CalcPolicy::Deferred, pos);
        assert!(kept, "pos {pos}: kept when nothing was stripped");
        assert!(seq == fresh, "pos {pos}: deferred, the next write equals a fresh open's");
    }
}

/// Mutant: the string registry is restored although the add stripped `t="s"` cells.
#[test]
fn mutant_chart_sheet_restores_a_stale_string_registry_is_killed() {
    crate::sheet_ops::STRUCTURAL_KEEPS_STRIPPED_STRINGS.with(|c| c.set(true));
    let r = std::panic::catch_unwind(|| {
        for pos in 0..=3 {
            strip_session(crate::CalcPolicy::StripDependentCaches, pos);
        }
    });
    crate::sheet_ops::STRUCTURAL_KEEPS_STRIPPED_STRINGS.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

// ---- ADR-0024 C6j: images and worksheet drawings ----

/// An image of the fixture's PNG on `sheet`, anchored to a cell (`to` None) or
/// to two cells (moves with the rows a structural op inserts above it).
pub(super) fn img(sheet: usize, from: &str, to: Option<&str>) -> OpInput {
    let marker = |a1: &str| crate::Marker::from(at(a1));
    let anchor = match to {
        Some(to) => crate::Anchor::TwoCell { from: marker(from), to: marker(to), edit_as: crate::EditAs::TwoCell },
        None => crate::Anchor::one_cell(marker(from), crate::Size::Natural),
    };
    super::barrier2::on(sheet, BarrierCall::InsertImage(anchor, crate::Image::from_bytes(super::barrier2::png()).unwrap()))
}

fn rm_img(sheet: usize, id: u32) -> OpInput {
    super::barrier2::on(sheet, BarrierCall::RemoveImage(id))
}

/// A different image (a one-pixel PNG with another byte), so that it is not
/// the dedupe target of `img`.
fn other_png() -> Vec<u8> {
    let mut b = super::barrier2::png();
    let n = b.len();
    b[n - 9] = 1;
    b
}

pub(super) fn img_other(sheet: usize, from: &str, to: Option<&str>) -> OpInput {
    let marker = |a1: &str| crate::Marker::from(at(a1));
    let anchor = match to {
        Some(to) => crate::Anchor::TwoCell { from: marker(from), to: marker(to), edit_as: crate::EditAs::TwoCell },
        None => crate::Anchor::one_cell(marker(from), crate::Size::Natural),
    };
    super::barrier2::on(sheet, BarrierCall::InsertImage(anchor, crate::Image::from_bytes(other_png()).unwrap()))
}

/// The shape ids of the first sheet's pictures in the shadow.
fn shape_ids(j: &mut Journal, sheet: usize) -> Vec<u32> {
    j.shadow_mut().worksheet_by_index(sheet).unwrap().images().unwrap().iter().filter_map(|i| i.id).collect()
}

/// Saves over `base` under `p`: an image added to the first sheet (saved
/// twice); the same bytes added on the second sheet after the save (the media
/// part is shared: the dedupe table is the output's); a different image on the
/// first sheet; rows inserted above the two-cell images (their anchors move);
/// a session cut back to the commit mark after a save; the first picture
/// removed (the media stays while another drawing uses it); an image added
/// after the removal (the freed shape id); every picture removed (the media
/// and the drawing's relationships go). `first` is where the first image goes.
/// Each save's shadow is a fresh open of its output. The outputs.
fn image_sessions(base: &[u8], p: SavePolicy, first: &str, two_cell: bool) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    fn step(j: &mut Journal, outs: &mut Vec<Vec<u8>>, ops: &[OpInput], when: &str) -> Result<(), String> {
        run_ops(j, ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        check_out(j, &out, when)?;
        outs.push(out);
        Ok(())
    }
    let to = |a1: &'static str| two_cell.then_some(a1);
    step(&mut j, &mut outs, &[img(0, first, to("H12")), num("A1", 6.0)], "an image added")?;
    step(&mut j, &mut outs, &[num("A2", 7.0)], "second save")?;
    step(&mut j, &mut outs, &[img(1, "C2", to("D4"))], "the same image on the second sheet (dedupe)")?;
    step(&mut j, &mut outs, &[img_other(0, "A30", to("D34"))], "a different image on the first sheet")?;
    let ops = if two_cell { vec![insert_rows(1, 2), num("A1", 8.0)] } else { vec![num("A1", 8.0)] };
    step(&mut j, &mut outs, &ops, "rows inserted above the anchors")?;
    let mark = j.commit_mark();
    run_ops(&mut j, &[img(0, "K40", None)]);
    j.truncate(mark).map_err(|e| format!("{e:?}"))?;
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    if out != outs[4] {
        return Err("the empty-log save is not the Base".into());
    }
    check_out(&mut j, &out, "after the truncate")?;
    outs.push(out);
    let ids = shape_ids(&mut j, 0);
    let last = *ids.last().ok_or("no picture on the first sheet")?;
    step(&mut j, &mut outs, &[rm_img(0, ids[ids.len().saturating_sub(2).min(ids.len() - 1)])], "a picture removed")?;
    step(&mut j, &mut outs, &[img(0, "K40", None)], "an image after the removal")?;
    let ids0 = shape_ids(&mut j, 0);
    let ids1 = shape_ids(&mut j, 1);
    let mut gone: Vec<OpInput> = ids0.iter().map(|&i| rm_img(0, i)).collect();
    gone.extend(ids1.iter().map(|&i| rm_img(1, i)));
    if last == 0 {
        return Err("unreachable".into());
    }
    step(&mut j, &mut outs, &gone, "every picture removed")?;
    Ok(outs)
}

/// Fixed cases: the saves that add, share, move and remove images are rebased
/// (all of them), the outputs are `Reopen`'s byte for byte (so the drawing and
/// media part names, the relationship Ids, the shape ids and the dedupe a later
/// image gets are a reopen's), the shadow equals a fresh open throughout (the
/// white box compares the media index, the shape ids and the next part names).
/// On a Base without pictures (one-cell and two-cell anchors) and on one whose
/// sheet has a picture, a table and a note already (`table_base`).
#[test]
fn image_ops_across_saves_are_rebased() {
    for (name, base, first, two_cell, saves) in [
        ("plain", oracle(), "E2", false, 8),
        ("plain, two-cell anchors", oracle(), "E2", true, 8),
        ("with a picture", table_base(), "E30", false, 8),
    ] {
        let reopen = image_sessions(&base, SavePolicy::Reopen, first, two_cell);
        let before = outcomes();
        let drawings = crate::journal::rebase::unvouched_count("xl/drawings");
        let media = crate::journal::rebase::unvouched_count("xl/media");
        let rebase = image_sessions(&base, SavePolicy::Rebase, first, two_cell);
        match (&reopen, &rebase) {
            (Ok(a), Ok(b)) => assert!(a == b, "{name}: Rebase writes what Reopen writes"),
            (a, b) => panic!("{name}: Reopen {:?}, Rebase {:?}", a.as_ref().err(), b.as_ref().err()),
        }
        let after = outcomes();
        assert_eq!((after.0 - before.0, after.1 - before.1), (saves, 0), "{name}: every save with a log is rebased");
        assert_eq!(crate::journal::rebase::unvouched_count("xl/drawings") - drawings, 0, "{name}");
        assert_eq!(crate::journal::rebase::unvouched_count("xl/media") - media, 0, "{name}");
        let outs = rebase.unwrap();
        if two_cell {
            // the rows inserted above moved the two-cell anchors (the drawing is re-rendered and rebased)
            let (x, y) = (parts(&outs[3]), parts(&outs[4]));
            assert!(text(&x, "xl/drawings/drawing1.xml") != text(&y, "xl/drawings/drawing1.xml"), "{name}: the anchors moved");
        }
        // the second sheet's drawing shares the first sheet's media part (dedupe)
        let p = parts(&outs[2]);
        let media: Vec<_> = p.iter().filter(|(n, _)| n.starts_with("xl/media/")).collect();
        assert!(media.len() <= 3, "{name}: {:?}", media.iter().map(|(n, _)| n).collect::<Vec<_>>());
    }
}

/// A Base whose first sheet's drawing holds a chart.
fn chart_drawing_base() -> Vec<u8> {
    use crate::{Anchor, Chart, ChartType, Series};
    let mut wb = crate::Workbook::from_bytes(oracle()).unwrap();
    let chart = Chart::new(ChartType::Column).series(Series::values("Sheet1!$A$2:$A$4"));
    wb.worksheet_by_index(0).unwrap().insert_chart(Anchor::two_cell(at("E2"), at("J12")), &chart).unwrap();
    wb.to_bytes().unwrap()
}

/// An image on a sheet whose drawing already holds a chart: the drawing and its
/// relationships are re-rendered, the chart part is not, and the save is
/// rebased; the chart is still there, and the next ids are a reopen's.
fn chart_drawing_sessions(p: SavePolicy) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(&chart_drawing_base(), None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    for (ops, when) in [
        (vec![img(0, "L2", None)], "an image next to a chart"),
        (vec![num("A1", 6.0)], "second save"),
        (vec![img_other(0, "L20", None)], "a different image"),
    ] {
        run_ops(&mut j, &ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        check_out(&mut j, &out, when)?;
        outs.push(out);
    }
    let ids = shape_ids(&mut j, 0);
    run_ops(&mut j, &[rm_img(0, *ids.last().unwrap())]);
    let out = j.save().map_err(|e| format!("{e:?}"))?;
    check_out(&mut j, &out, "the last picture removed")?;
    outs.push(out);
    Ok(outs)
}

#[test]
fn an_image_beside_a_chart_is_rebased() {
    let reopen = chart_drawing_sessions(SavePolicy::Reopen).unwrap();
    let before = outcomes();
    let rebase = chart_drawing_sessions(SavePolicy::Rebase).unwrap();
    assert!(reopen == rebase, "Rebase writes what Reopen writes");
    let after = outcomes();
    assert_eq!((after.0 - before.0, after.1 - before.1), (4, 0), "the four saves with a log are rebased");
    assert!(parts(&rebase[1]).iter().any(|(n, _)| n.starts_with("xl/charts/chart")), "the chart is kept");
}

/// A rule test: what the rebase vouches for among the drawing parts, by
/// relationship and content type; a stray drawing or media part, a `drawing`
/// relationship that names another kind of part and a worksheet's chart are not.
#[test]
fn drawing_parts_are_vouched_by_relationship_and_content_type() {
    // a picture added to a Base with a drawing: the drawing alone is re-rendered
    let mut j = open(&table_base(), None);
    run_ops(&mut j, &[img_other(0, "E40", None)]);
    let parts = j.shadow().rerendered_parts();
    assert!(parts.iter().any(|p| p.starts_with("xl/drawings/drawing")), "the drawing is re-rendered: {parts:?}");
    assert!(parts.iter().any(|p| p.starts_with("xl/media/")), "a new media part: {parts:?}");
    assert!(rebasable_against_base(&j), "an image on an existing drawing is vouched for");
    // a stray drawing part (no worksheet names it) and a stray media part
    // a drawing part and a media part that no relationship names any more (the relationship
    // is dropped from the rels, the part replaced)
    for (rels_part, ty, stray) in [(SHEET1_RELS, "drawing", "xl/drawings/drawing1.xml"), ("xl/drawings/_rels/drawing1.xml.rels", "image", "xl/media/image1.png")] {
        let mut j = open(&table_base(), None);
        let pkg = &mut j.shadow_mut().pkg;
        let rels = String::from_utf8(pkg.read_part(rels_part).unwrap()).unwrap();
        let at = rels[..rels.find(&format!("/relationships/{ty}\"")).unwrap()].rfind("<Relationship ").unwrap();
        let end = at + rels[at..].find("/>").unwrap() + 2;
        pkg.set_part(rels_part, format!("{}{}", &rels[..at], &rels[end..])).unwrap();
        let bytes = pkg.read_part(stray).unwrap();
        pkg.set_part(stray, bytes).unwrap();
        assert!(!rebasable_against_base(&j), "{stray}: no relationship names it");
    }
    // a `drawing` relationship that names a chart (not a drawing part) does not vouch it
    assert!(
        !chart_plan(|j| {
            let target = format!("../charts/{}", chart_part(j).rsplit('/').next().unwrap());
            add_part_rel(j, &format!("{REL_TY}drawing"), &target);
        }),
        "a drawing relationship naming a chart"
    );
    // a worksheet's chart is not vouched for (a rename rewrites its formulas)
    assert!(a_worksheets_chart_is_declined());
}

/// Mutant: every part under `xl/media/` is vouched for by name; killed by the
/// stray media part of the rule test.
#[test]
fn mutant_rebase_vouches_every_media_part_is_killed() {
    crate::journal::rebase::VOUCH_EVERY_MEDIA_PART.with(|c| c.set(true));
    let r = std::panic::catch_unwind(drawing_parts_are_vouched_by_relationship_and_content_type);
    crate::journal::rebase::VOUCH_EVERY_MEDIA_PART.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// Mutant: the worksheets' drawings and media are not vouched (every image save
/// reopens, as before C6j); killed by the fixed cases.
#[test]
fn mutant_rebase_without_the_drawing_parts_is_killed_by_the_fixed_cases() {
    crate::journal::rebase::NO_DRAWING_PARTS.with(|c| c.set(true));
    let r = std::panic::catch_unwind(image_ops_across_saves_are_rebased);
    crate::journal::rebase::NO_DRAWING_PARTS.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// Saves over [`oracle`] under `p` (with `m`, if any): two pictures added and saved
/// (shape ids 2 and 3), the second removed and saved, a third added and saved, then
/// the other bytes added to the other sheet. A rebase that kept the session's shape-id
/// marks or media index would number the third picture after the removed one, or
/// dedupe against a part that was dropped. Each save is compared with a fresh open.
fn stale_object_sessions(p: SavePolicy, m: Option<SaveMutant>) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(&oracle(), m);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    for (ops, when) in [
        (vec![img(0, "E2", None), img_other(0, "E20", None)], "two pictures"),
        (vec![rm_img(0, 3)], "the second removed"),
        (vec![img_other(0, "E30", None), img(1, "A9", None)], "a picture after the removal, and one on the second sheet"),
    ] {
        run_ops(&mut j, &ops);
        let out = j.save().map_err(|e| format!("{when}: {e:?}"))?;
        check_out(&mut j, &out, when)?;
        outs.push(out);
    }
    Ok(outs)
}

#[test]
fn the_object_state_after_a_rebase_is_a_reopens() {
    let reopen = stale_object_sessions(SavePolicy::Reopen, None).unwrap();
    let before = outcomes();
    let rebase = stale_object_sessions(SavePolicy::Rebase, None).unwrap();
    assert!(reopen == rebase, "Rebase writes what Reopen writes");
    let after = outcomes();
    assert_eq!((after.0 - before.0, after.1 - before.1), (3, 0), "all three saves are rebased");
    // the freed shape id is a fresh open's (2 is kept, 3 was removed, the new picture takes 3)
    let p = parts(&rebase[2]);
    assert!(text(&p, "xl/drawings/drawing1.xml").contains("id=\"3\""), "the freed shape id is reused, as a reopen does");
}

/// Mutant: the media index and the shape-id marks survive the rebase (stale
/// allocator and dedupe table); killed by the white-box comparison after the
/// first save, and by the output (the third picture's id) with that comparison
/// out of the way.
#[test]
fn mutant_rebase_keeps_the_object_state_is_killed() {
    let r = rebased_diff(&oracle(), &[img(0, "E2", None)], Some(SaveMutant::RebaseKeepsObjectState));
    assert!(r.as_ref().is_err_and(|e| e.contains("object bookkeeping")), "{r:?}");
    rebased_diff(&oracle(), &[img(0, "E2", None)], None).unwrap();
    // the behavioural effect, on the output alone
    let _g = policy(SavePolicy::Rebase);
    let mut outs = Vec::new();
    for m in [None, Some(SaveMutant::RebaseKeepsObjectState)] {
        let mut j = open(&oracle(), m);
        let mut last = Vec::new();
        for ops in [vec![img(0, "E2", None), img_other(0, "E20", None)], vec![rm_img(0, 3)], vec![img_other(0, "E30", None)]] {
            run_ops(&mut j, &ops);
            last = j.save().unwrap();
        }
        outs.push(last);
    }
    assert!(outs[0] != outs[1], "the stale shape id numbers the picture differently");
}


// ---- ADR-0029 R1: the full rebuild (outcome 2) on the saves the rebase cannot vouch for ----

/// One session of a fixed full-rebuild case: its ops, an edit of the shadow outside the
/// log for a part no public op re-renders (ADR-0029 R1, round 2 m5), and whether its
/// save takes the full rebuild.
struct FullStep {
    ops: Vec<OpInput>,
    inject: Option<fn(&mut Journal)>,
    full: bool,
    when: &'static str,
}

fn full_step(ops: Vec<OpInput>, inject: Option<fn(&mut Journal)>, full: bool, when: &'static str) -> FullStep {
    FullStep { ops, inject, full, when }
}

/// Runs `steps` on `base` under `p` (with `m`). After each save: the full counter moved
/// as the step says (under `Rebase`; no save reopens), the shadow equals a fresh open of
/// the output (white box and oracle 13's `compare`), and a fresh Journal opened on the
/// previous output (the Base for the first save) that runs the same step saves the same
/// bytes (ADR-0029 §5). The outputs.
fn full_sessions(base: &[u8], p: SavePolicy, m: Option<SaveMutant>, steps: &[FullStep]) -> Result<Vec<Vec<u8>>, String> {
    let mut j = open(base, m);
    j.set_save_policy(p);
    let mut outs: Vec<Vec<u8>> = Vec::new();
    for s in steps {
        let (before, full_before) = (outcomes(), full_outcomes());
        run_ops(&mut j, &s.ops);
        if let Some(f) = s.inject {
            f(&mut j);
        }
        let out = j.save().map_err(|e| format!("{}: {e:?}", s.when))?;
        if p == SavePolicy::Rebase {
            let (after, full) = (outcomes(), full_outcomes() - full_before);
            if full != u32::from(s.full) || after.1 != before.1 || after.0 != before.0 + 1 {
                return Err(format!("{}: {} rebased, {} reopened, {full} full; expected full = {}", s.when, after.0 - before.0, after.1 - before.1, s.full));
            }
        }
        let mut fresh = open(&out, None);
        // PR #623 m1: a full save keeps the caches `open` keeps; dropping one changes no byte, only the reads
        let caches = |j: &Journal| (j.shadow.sst_scan.is_some(), j.style_scan.is_some());
        if p == SavePolicy::Rebase && s.full && caches(&j) != caches(&fresh) {
            return Err(format!("{}: the full save keeps the caches {:?}, a fresh open {:?}", s.when, caches(&j), caches(&fresh)));
        }
        check_shadow(&mut j, &mut fresh, s.when)?;
        compare(&mut j, &mut fresh, s.when)?;
        let mut again = open(outs.last().map_or(base, Vec::as_slice), None);
        again.set_save_policy(p);
        run_ops(&mut again, &s.ops);
        if let Some(f) = s.inject {
            f(&mut again);
        }
        if again.save().map_err(|e| format!("{}: a fresh Journal: {e:?}", s.when))? != out {
            return Err(format!("{}: a fresh Journal on the previous output saves other bytes", s.when));
        }
        outs.push(out);
    }
    Ok(outs)
}

/// [`full_sessions`] under both policies: the full rebuild writes Reopen's bytes.
fn full_case(base: &[u8], steps: &[FullStep]) {
    let reopen = full_sessions(base, SavePolicy::Reopen, None, steps).unwrap();
    let rebase = full_sessions(base, SavePolicy::Rebase, None, steps).unwrap();
    assert!(reopen == rebase, "the full rebuild writes Reopen's bytes");
}

/// A worksheet's chart that a sheet rename rewrites, twice (the second rename rewrites
/// it again), then a save that does not touch it.
#[test]
fn a_worksheets_chart_after_a_rename_takes_the_full_rebuild() {
    full_case(
        &chart_drawing_base(),
        &[
            full_step(vec![num("B3", 6.0), super::sheets::ren("Sheet1", "Data")], None, true, "rename"),
            full_step(vec![super::sheets::ren("Data", "Sheet1")], None, true, "the rename back"),
            full_step(vec![num("B4", 7.0)], None, false, "a cell write"),
        ],
    );
}

/// A worksheet's chart whose series a structural op shifts, twice. The chart is on
/// Sheet2 and reads Sheet1 (a structural op on a sheet whose drawing has an anchor is
/// refused).
#[test]
fn a_worksheets_chart_after_a_structural_op_takes_the_full_rebuild() {
    use crate::journal::ids::Axis;
    use crate::{Anchor, Chart, ChartType, Series};
    let mut wb = crate::Workbook::from_bytes(oracle()).unwrap();
    let chart = Chart::new(ChartType::Column).series(Series::values("Sheet1!$A$2:$A$4"));
    wb.worksheet_by_index(1).unwrap().insert_chart(Anchor::two_cell(at("E2"), at("J12")), &chart).unwrap();
    full_case(
        &wb.to_bytes().unwrap(),
        &[
            full_step(vec![insert_rows(1, 2)], None, true, "rows inserted above the series"),
            full_step(vec![delete_axis(0, Axis::Row, 1, 1)], None, true, "a row deleted above the series"),
        ],
    );
}

const VML_HF: &str = "xl/drawings/vmlDrawingHF1.vml";
const HF_MEDIA: &str = "xl/media/hf1.png";
const BG_MEDIA: &str = "xl/media/bg1.png";

/// `oracle()` with a header picture on Sheet1: a `legacyDrawingHF` VML drawing whose
/// `image` relationship names a PNG (as Excel writes one).
fn hf_base() -> Vec<u8> {
    use ooxml_core::PartNameRequest::Exact;
    let mut wb = crate::Workbook::from_bytes(oracle()).unwrap();
    let vml = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><v:shape id="LH" type="#_x0000_t75" style="position:absolute;width:10pt;height:10pt"><v:imagedata o:relid="rId1" o:title="hf"/><o:lock v:ext="edit" rotation="t"/></v:shape></xml>"##;
    let sheet = "xl/worksheets/sheet1.xml";
    let (_, rid) = wb.pkg.add_related_part(Some(sheet), &format!("{REL_TY}vmlDrawing"), Exact(VML_HF.into()), crate::comments::vml::CONTENT_TYPE, vml.as_bytes().to_vec()).unwrap();
    wb.pkg.add_related_part(Some(VML_HF), &format!("{REL_TY}image"), Exact(HF_MEDIA.into()), "image/png", super::barrier2::png()).unwrap();
    let xml = String::from_utf8(wb.pkg.read_part(sheet).unwrap()).unwrap();
    let xml = xml.replace("</worksheet>", &format!(r#"<headerFooter><oddHeader>&amp;L&amp;G</oddHeader></headerFooter><legacyDrawingHF r:id="{rid}"/></worksheet>"#));
    wb.pkg.set_part(sheet, xml.into_bytes()).unwrap();
    wb.to_bytes().unwrap()
}

/// `oracle()` with a background picture on Sheet1 (`picture`, an `image` relationship).
fn bg_base() -> Vec<u8> {
    use ooxml_core::PartNameRequest::Exact;
    let mut wb = crate::Workbook::from_bytes(oracle()).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    let (_, rid) = wb.pkg.add_related_part(Some(sheet), &format!("{REL_TY}image"), Exact(BG_MEDIA.into()), "image/png", super::barrier2::png()).unwrap();
    let xml = String::from_utf8(wb.pkg.read_part(sheet).unwrap()).unwrap();
    let xml = xml.replace("</worksheet>", &format!(r#"<picture r:id="{rid}"/></worksheet>"#));
    wb.pkg.set_part(sheet, xml.into_bytes()).unwrap();
    wb.to_bytes().unwrap()
}

/// No public op rewrites a header or footer picture or a background picture
/// (ADR-0029 R1, round 2 m5): the session replaces the picture's media part in the
/// shadow, and the save that writes it is full. A second save replaces it again, a
/// third reaches the save through a cell write on the same sheet.
#[test]
fn a_header_picture_takes_the_full_rebuild() {
    let base = hf_base();
    assert!(Journal::open(base.clone()).is_ok_and(|j| j.shadow().pkg.contains(HF_MEDIA)));
    fn replace(j: &mut Journal) {
        j.shadow_mut().pkg.set_part(HF_MEDIA, other_png()).unwrap();
    }
    fn back(j: &mut Journal) {
        j.shadow_mut().pkg.set_part(HF_MEDIA, super::barrier2::png()).unwrap();
    }
    full_case(
        &base,
        &[
            full_step(vec![num("A1", 6.0)], Some(replace), true, "the header picture replaced"),
            full_step(vec![num("A2", 7.0)], Some(back), true, "the header picture replaced again"),
            full_step(vec![num("A3", 8.0)], None, false, "a cell write on the same sheet"),
        ],
    );
}

#[test]
fn a_background_picture_takes_the_full_rebuild() {
    let base = bg_base();
    fn replace(j: &mut Journal) {
        j.shadow_mut().pkg.set_part(BG_MEDIA, other_png()).unwrap();
    }
    fn back(j: &mut Journal) {
        j.shadow_mut().pkg.set_part(BG_MEDIA, super::barrier2::png()).unwrap();
    }
    full_case(
        &base,
        &[
            full_step(vec![num("A1", 6.0)], Some(replace), true, "the background replaced"),
            full_step(vec![num("A2", 7.0)], Some(back), true, "the background replaced again"),
            full_step(vec![num("A3", 8.0)], None, false, "a cell write on the same sheet"),
        ],
    );
}

/// The committed fixture with a `bx="1"` formula (Sheet1!F1).
fn bx_base() -> Vec<u8> {
    std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/xlsx/synthetic/o1_everything_bx_name.xlsx")).unwrap()
}

/// `bx` blocks no edit, so every save of a workbook with one is full; the second
/// session writes the cell next to it, the third the `bx` cell itself.
fn bx_steps() -> Vec<FullStep> {
    vec![
        full_step(vec![num("A2", 7.0)], None, true, "a write beside a bx formula"),
        full_step(vec![num("A3", 8.0), formula("E1", "A1+A2")], None, true, "a second session"),
        full_step(vec![num("F1", 3.0)], None, true, "the bx cell written"),
    ]
}

#[test]
fn a_bx_formula_takes_the_full_rebuild() {
    full_case(&bx_base(), &bx_steps());
}

/// A census `block` refuses every op that reaches a save (probed in ADR-0029 R1: cell
/// writes, rename, move, add and delete sheet, chart sheet, structural ops, row height,
/// view, pane, state, protection and page-break ops), so it is set on the shadow's census
/// after the session's ops; the output holds no block, and the full rebuild reads none.
#[test]
fn a_census_block_takes_the_full_rebuild() {
    fn block(j: &mut Journal) {
        j.shadow_mut().census.block = Some(crate::census::EditBlock::MissingReference { part: "xl/worksheets/sheet2.xml".into() });
    }
    full_case(
        &oracle(),
        &[
            full_step(first_session(), Some(block), true, "a session, then a block"),
            full_step(vec![num("A2", 9.0)], Some(block), true, "a block again"),
            full_step(vec![num("A4", 1.0)], None, false, "no block"),
        ],
    );
}

/// A re-rendered calcChain (no rule vouches it).
#[test]
fn a_rerendered_calc_chain_takes_the_full_rebuild() {
    fn chain(j: &mut Journal) {
        j.shadow_mut().pkg.xml_part_mut("xl/calcChain.xml").unwrap().force_rerender();
    }
    full_case(
        &oracle(),
        &[
            full_step(vec![num("A1", 6.0)], Some(chain), true, "calcChain re-rendered"),
            full_step(vec![num("A2", 7.0)], Some(chain), true, "calcChain re-rendered again"),
        ],
    );
}

/// A metadata part that drops a dynamic-array block the census read.
#[test]
fn a_metadata_part_that_drops_a_block_takes_the_full_rebuild() {
    fn drop_block(j: &mut Journal) {
        let md = String::from_utf8(j.shadow().pkg.read_part("xl/metadata.xml").unwrap()).unwrap();
        j.shadow_mut().pkg.set_part("xl/metadata.xml", md.replace("fDynamic=\"1\"", "fDynamic=\"0\"").into_bytes()).unwrap();
    }
    full_case(
        &meta_workbook(),
        &[
            // the anchor that read the block is deleted first (column F): a fresh open of an output
            // whose cell still names a dropped block is census-blocked, and no op would reach a next save
            full_step(vec![delete_axis(0, crate::journal::ids::Axis::Col, 5, 1)], Some(drop_block), true, "a dynamic block dropped"),
            full_step(vec![dynamic("A6", "_xlfn.SEQUENCE(3)")], None, false, "a new dynamic array"),
            full_step(vec![num("A1", 7.0)], Some(drop_block), true, "the new block dropped"),
        ],
    );
}

/// A sheet's relationships part that gains a relationship outside the family.
#[test]
fn a_sheet_rels_part_outside_the_family_takes_the_full_rebuild() {
    fn ole(j: &mut Journal) {
        add_rel(j, OLE_REL, "file:///x.bin");
    }
    fn ole2(j: &mut Journal) {
        add_rel(j, OLE_REL, "file:///y.bin");
    }
    full_case(
        &table_base(),
        &[
            full_step(vec![num("A1", 6.0)], Some(ole), true, "an oleObject relationship added"),
            full_step(vec![num("A2", 7.0)], Some(ole2), true, "a second one"),
        ],
    );
}

/// ADR-0029 R1 (review m7): the hand mutant that applies a `full` plan as a vouched one
/// (`rebuild_derived` with the census reuse, no `from_package`) is killed by the `bx`
/// session: the copied census of the clean sheet loses the `bx` mark a fresh open reads.
#[test]
fn mutant_full_as_vouched_is_killed() {
    let r = full_sessions(&bx_base(), SavePolicy::Rebase, Some(SaveMutant::FullAsVouched), &bx_steps());
    assert!(r.is_err(), "the mutant is seen: {r:?}");
    full_sessions(&bx_base(), SavePolicy::Rebase, None, &bx_steps()).unwrap();
}

/// The switch of the forced-full oracles takes effect: a plain session's save, vouched
/// without it, takes the full rebuild under it, writes the same bytes, and leaves the
/// shadow a fresh open of the output.
#[test]
fn the_forced_switch_makes_a_vouched_save_full() {
    let plain = saved(&oracle(), &first_session(), None);
    let full_before = full_outcomes();
    let _g = force_full();
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &first_session());
    let out = j.save().unwrap();
    assert_eq!(full_outcomes() - full_before, 1, "the save is full");
    assert!(out == plain, "the same bytes");
    let mut fresh = open(&out, None);
    check_shadow(&mut j, &mut fresh, "after a forced full save").unwrap();
}
