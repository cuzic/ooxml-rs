//! J3e-b's ledger of the J3 mutants (ADR-0024 oracle 9, J3a-J3d): every mutant
//! switch has a row with the test that kills it. The kill itself is asserted
//! by the named test (it passes unmutated and fails with the switch on); this
//! file checks that the table is complete (`TruncMutant` is matched without a
//! wildcard) and that each named test exists in the named file. A **synthetic**
//! switch does not remove a line of the product: it puts back what the
//! product's own cleanup would have removed anyway, to pin a property that
//! another line also establishes (so deleting the real line is equivalent).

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
    // replay clears and rebuilds `echo_ends`, so deleting the `retain` is equivalent
    row("KeepsEndsAboveT", TRUNCATE, "a_cut_op_leaves_no_echo_end", true),
    row("RollsBackIdCounter", TRUNCATE, "ids_are_never_reissued_after_a_truncate", false),
    // J3b: the cache key that ignores truncation (`NormMutant::OldCacheKey`), through the real call
    row("OldCacheKey", NORMALIZED, "the_calc_cache_does_not_survive_a_cut_log", false),
    // J3c: the comparison's own mutants
    row("NoReopen (oracle 13)", BISIM, "a_kept_shadow_is_not_a_fresh_open", false),
    row("L2 op dropped on J2 (oracle 13 harness)", BISIM, "a_dropped_l2_op_on_one_side_is_seen", true),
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

/// Not applicable until a flush exists (`call_end(seq) = seq`): no switch.
pub(super) const NOT_APPLICABLE: &[&str] = &["truncate inside a call (TruncateInsideCall)"];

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
    }
    let synthetic: Vec<_> = ROWS.iter().filter(|r| r.synthetic).map(|r| r.mutant).collect();
    assert_eq!(
        synthetic,
        ["KeepsEndsAboveT", "L2 op dropped on J2 (oracle 13 harness)", "ForceKeptStyleGrowth"],
        "the synthetic switches"
    );
    assert!(!NOT_APPLICABLE.is_empty());
}
