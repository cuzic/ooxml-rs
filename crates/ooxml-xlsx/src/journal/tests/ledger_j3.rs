//! J3e-b's ledger of the J3 mutants (ADR-0024 oracle 9, J3a-J3d): every mutant
//! switch has a row with the test that kills it. The kill itself is asserted
//! by the named test (it passes unmutated and fails with the switch on); this
//! file checks that the table is complete (`TruncMutant` is matched without a
//! wildcard), that each named test exists in the named file and that its body
//! names the mutant (a row cannot be paired with an unrelated test; whether the
//! test fails with the switch on is asserted by the test itself, which this file
//! does not run: the limit of the check). A **synthetic** switch does not remove
//! a line of the product: it puts back what a line of the product removes, to pin
//! a property. Whether deleting the real line is equivalent is a separate fact,
//! recorded in [`LINES`] (PR #439 round 1 m1, m2).

use crate::journal::truncate::TruncMutant as T;

/// One row: the mutant, the file and the test that kills it, and whether the
/// switch is synthetic.
pub(super) struct Row {
    pub(super) mutant: &'static str,
    pub(super) file: &'static str,
    pub(super) test: &'static str,
    pub(super) synthetic: bool,
}

const FAST: &str = "fast.rs";
const COMPACTION: &str = "compaction.rs";
const TRUNCATE: &str = "truncate.rs";
const NORMALIZED: &str = "normalized.rs";
const BISIM: &str = "bisim.rs";

const fn row(mutant: &'static str, file: &'static str, test: &'static str, synthetic: bool) -> Row {
    Row { mutant, file, test, synthetic }
}

/// The J3 rows, in the order of the slices.
pub(super) const ROWS: &[Row] = &[
    // J3a: echo records (`SaveMutant`)
    row("FoldOriginsAtCompaction", COMPACTION, "mutant_fold_origins_at_compaction_is_killed", false),
    row("SaveKeepsEndedRecord", COMPACTION, "an_ended_record_is_dropped_at_the_next_save", false),
    row("ReplayDropsRecords", COMPACTION, "a_replay_after_a_save_rebuilds_the_keys_and_the_ends", false),
    row("DropRecordsAtCompaction", COMPACTION, "a_session_one_record_survives_an_unrelated_write_and_a_save", false),
    // J3b: truncate (`TruncMutant`)
    row("BelowMark", TRUNCATE, "below_the_commit_mark_is_refused_and_changes_nothing", false),
    // a synthetic switch (it puts the ends back after the cut); the line it stands for,
    // `echo_ends.retain`, is real on the fast path, see `LINES`
    row("KeepsEndsAboveT", TRUNCATE, "a_cut_op_leaves_no_echo_end", true),
    row("RollsBackIdCounter", TRUNCATE, "ids_are_never_reissued_after_a_truncate", false),
    // J3b: the cache key that ignores truncation (`NormMutant::OldCacheKey`), through the real call
    row("OldCacheKey", NORMALIZED, "the_calc_cache_does_not_survive_a_cut_log", false),
    // J3c: the comparison's own mutants
    row("RebaseKeepsOldPackage (oracle 13)", BISIM, "a_kept_shadow_is_not_a_fresh_open", false),
    row("L2 op dropped on J2 (oracle 13 harness)", BISIM, "a_dropped_l2_op_on_one_side_is_seen", true),
    // J3e-a: oracle 13's comparison (`SaveMutant`; PR #513 round 1 m2)
    row("DirtyNonSheetParts", BISIM, "a_dirty_styles_part_after_a_save_is_seen", false),
    row("StaleCensusPosition", BISIM, "stale_derived_state_outside_the_grid_is_seen", false),
    row("StaleGraphEdge", BISIM, "stale_derived_state_outside_the_grid_is_seen", false),
    row("StaleSstLookup", BISIM, "stale_derived_state_outside_the_grid_is_seen", false),
    row("StaleRemovedSheetIds", BISIM, "stale_removed_sheet_ids_after_a_save_are_seen", false),
    row("ReversedSheetIds", BISIM, "a_reversed_sheet_id_vector_after_a_save_is_seen", false),
    // J3d: `truncate_fast`
    row("FastKeepsKeys", FAST, "the_fast_path_mutants_are_killed", false),
    row("FastKeepsEnds", FAST, "the_fast_path_mutants_are_killed", false),
    row("FastSkipsOneRestore", FAST, "the_fast_path_mutants_are_killed", false),
    row("FastSkipsReapply", FAST, "the_fast_path_mutants_are_killed", false),
    row("FastKeepsTracked", FAST, "the_fast_path_mutants_are_killed", false),
    row("FastNoGenerationBump", FAST, "the_fast_path_mutants_are_killed", false),
    row("FastTakesIneligible", FAST, "the_fast_path_mutants_are_killed", false),
    row("FastNoFallback", FAST, "the_fast_path_mutants_are_killed", false),
    row("FastRestoresOldestFirst", FAST, "oracle14_kills_the_m1_and_m2_mutants", false),
    row("Hook::DropSeenRow", FAST, "m2_a_row_a_snapshot_saw_stays", false),
    row("FastNoGrowthMark", FAST, "the_growth_mark_mutants_are_killed", false),
    row("Hook::OnlyCellXfsMark", FAST, "a_cell_xfs_only_mark_misses_reserved_fill_growth", false),
    // forces the kept-op growth report that no normal input reaches
    row("ForceKeptStyleGrowth", FAST, "fast_reapply_reports_growth_and_falls_back", true),
];

/// One deletion of a product line, and whether it is an equivalent mutant (PR #439 round 1).
pub(super) struct Line {
    pub(super) line: &'static str,
    /// `None`: equivalent, nothing tells the deletion from the product.
    pub(super) killed_by: Option<(&'static str, &'static str)>,
    pub(super) why: &'static str,
}

/// The line deletions of J3b/J3d that are not switches. Not a mutant switch each: the
/// row is checked for the existence of the named test (and the file's source for
/// the test body) like [`ROWS`].
pub(super) const LINES: &[Line] = &[
    Line {
        line: "truncate: `echo_ends.retain(|_, by| *by <= seq)`",
        killed_by: Some((TRUNCATE, "a_cut_op_leaves_no_echo_end")),
        why: "equivalent only on the replay path, which rebuilds `echo_ends`; the fast path does \
              not replay, so this line alone removes the ends a cut op made (deleting it fails \
              four tests: that one, the_fast_path_mutants_are_killed and two of oracle 14). \
              `KeepsEndsAboveT` is a synthetic switch for it, not an equivalent mutant",
    },
    Line {
        line: "truncate: `calcs.split_off(&(seq + 1))`",
        killed_by: None,
        why: "equivalent: only structural and sheet ops have calc records, they are never \
              eligible for the fast path, and a replay rebuilds the records",
    },
    Line {
        line: "replay(): `mem::replace(&mut self.broken, true)`",
        killed_by: Some(("../replay.rs", "a_panic_during_replay_leaves_the_journal_broken")),
        why: "the only line that marks a Journal broken when the replay panics (a panic does \
              not reach the `Err` arms of `rebuild` or `recover`)",
    },
    Line {
        line: "rebuild() and recover(): `self.broken = true` in the `Err` arm",
        killed_by: None,
        why: "equivalent, each alone and both together: `replay()` leaves `broken` set on an `Err`",
    },
];

/// Nothing is left not applicable: `TruncateInsideCall` arises since multi-op public calls
/// record their extent (PR #746 M1); `truncate_inside_a_multi_op_call_is_refused` in
/// `tests/truncate.rs` checks it, and a `call_end` that is `Some(seq)` again fails it.
pub(super) const NOT_APPLICABLE: &[&str] = &[];

/// The `TruncMutant` variants and the row that names each: an added variant
/// does not compile until it has one.
fn row_of(m: T) -> &'static str {
    match m {
        T::BelowMark => "BelowMark",
        T::KeepsEndsAboveT => "KeepsEndsAboveT",
        T::RollsBackIdCounter => "RollsBackIdCounter",
        T::FastKeepsKeys => "FastKeepsKeys",
        T::FastKeepsEnds => "FastKeepsEnds",
        T::FastSkipsOneRestore => "FastSkipsOneRestore",
        T::FastSkipsReapply => "FastSkipsReapply",
        T::FastKeepsTracked => "FastKeepsTracked",
        T::FastNoGenerationBump => "FastNoGenerationBump",
        T::FastTakesIneligible => "FastTakesIneligible",
        T::FastRestoresOldestFirst => "FastRestoresOldestFirst",
        T::FastNoGrowthMark => "FastNoGrowthMark",
        T::ForceKeptStyleGrowth => "ForceKeptStyleGrowth",
        T::FastNoFallback => "FastNoFallback",
    }
}

const ALL_TRUNC: [T; 14] = [
    T::BelowMark,
    T::KeepsEndsAboveT,
    T::RollsBackIdCounter,
    T::FastKeepsKeys,
    T::FastKeepsEnds,
    T::FastSkipsOneRestore,
    T::FastSkipsReapply,
    T::FastKeepsTracked,
    T::FastNoGenerationBump,
    T::FastTakesIneligible,
    T::FastRestoresOldestFirst,
    T::FastNoGrowthMark,
    T::ForceKeptStyleGrowth,
    T::FastNoFallback,
];

fn source_of(file: &str) -> &'static str {
    match file {
        "fast.rs" => include_str!("fast.rs"),
        "compaction.rs" => include_str!("compaction.rs"),
        "truncate.rs" => include_str!("truncate.rs"),
        "normalized.rs" => include_str!("normalized.rs"),
        "bisim.rs" => include_str!("bisim.rs"),
        "../replay.rs" => include_str!("../replay.rs"),
        other => panic!("no source for {other}"),
    }
}

/// Every `TruncMutant` has a row, every row names a test that exists, and the
/// synthetic switches are the ones marked.
#[test]
fn every_j3_mutant_has_a_row_with_an_existing_killing_test() {
    for m in ALL_TRUNC {
        let name = row_of(m);
        assert!(ROWS.iter().any(|r| r.mutant == name), "{name} has no row");
    }
    for r in ROWS {
        let src = source_of(r.file);
        assert!(src.contains(&format!("fn {}(", r.test)), "{}: {} has no fn {}", r.mutant, r.file, r.test);
        // the body of the test names the mutant (a synthetic harness switch of the generator excepted)
        if !r.mutant.starts_with("L2 op dropped") {
            let body = body_of(src, r.test);
            let ident = mutant_ident(r.mutant);
            assert!(body.contains(ident), "{}: the body of {} does not name {ident}", r.mutant, r.test);
        }
    }
    for l in LINES {
        if let Some((file, test)) = l.killed_by {
            assert!(source_of(file).contains(&format!("fn {test}(")), "{}: {file} has no fn {test}", l.line);
        }
        assert!(!l.why.is_empty());
    }
    let synthetic: Vec<_> = ROWS.iter().filter(|r| r.synthetic).map(|r| r.mutant).collect();
    assert_eq!(
        synthetic,
        ["KeepsEndsAboveT", "L2 op dropped on J2 (oracle 13 harness)", "ForceKeptStyleGrowth"],
        "the synthetic switches"
    );
    assert!(NOT_APPLICABLE.is_empty());
}

/// The source of `fn name` up to the closing brace at column 0 (or the end of the file).
fn body_of(src: &str, name: &str) -> String {
    let start = src.find(&format!("fn {name}(")).expect("the fn exists");
    let rest = &src[start..];
    let end = rest.find("\n}\n").map_or(rest.len(), |i| i + 3);
    rest[..end].to_owned()
}

/// `Hook::DropSeenRow` -> `DropSeenRow`; `RebaseKeepsOldPackage (oracle 13)` -> `RebaseKeepsOldPackage`.
fn mutant_ident(row: &str) -> &str {
    let name = row.split(' ').next().unwrap_or(row);
    name.rsplit("::").next().unwrap_or(name)
}
