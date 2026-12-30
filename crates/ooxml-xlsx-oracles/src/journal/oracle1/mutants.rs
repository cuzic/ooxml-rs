//! DT-11 `generated_mutant_kills` (issue #739), oracle 9 (ADR-0024 "Test oracles": a hand mutant
//! of a rule must fail the oracles, and the unmutated Journal must pass them). Each row is a
//! fixed [`Case`] frozen from the first draw of the existing deterministic generator loop that
//! killed the mutant (run with `--all-features`, printed with `{:#?}`, then reduced op by op
//! while the kill held and the unmutated run passed). The generator loops stay (they are skipped
//! on PRs); the rows keep their bug-detection power without the stream.
//!
//! A row passes when (1) the unmutated case's last op is accepted ([`observe`], so the setup is
//! real) and the unmutated run meets the generator's save-side check, (2) the mutated run fails in
//! a test file or the shared judge (`caught`: an internal `assert!` of the code under test is no
//! kill) exactly when the row's `kills` says so (`R1SkipGroup` is the "unreached" row: it is not shown to be reached, so passing it is no kill and no evidence of equivalence). The
//! table lists the fixed non-generator test that kills each mutant too; those are not skipped on PRs.
//!
//! | mutant | frozen from | fixed test that kills it (not skipped) |
//! | --- | --- | --- |
//! | `SheetMutant::ChartReadsStaleCache` | `the_generated_chart_sheets_are_accepted_and_kill_the_stale_cache_mutant`, draw 10 | `keyed_write_then_chart_sheet_masks_array_and_formula_cache_reads` (oracle1.rs), `history::mutant_a_stale_chart_read_is_caught_by_the_straddling_case` |
//! | `CACHE_TABLE_NAME_NOT_DISPLAY_NAME` | `table_display_name_mutant_is_killed_by_generated_cases`, draw 26 | `rebase::mutant_table_cached_by_name_is_killed` |
//! | `SaveMutant::R3HandoffSeeded` | `generated_kills(R3HandoffSeeded, 500)`, draw 52 | `ledger::mutant_r3_hand_off_new_master_seeded_is_killed` |
//! | `SaveMutant::ChainKept` | `the_generated_structural_cases_kill_the_common_mutants`, draw 2 | `structural_calc::mutant_calc_chain_kept_after_a_moved_formula_is_killed` |
//! | `SaveMutant::StructuralStripsDropped` | same, draw 1 | `structural_calc::mutant_structural_strip_records_dropped_is_killed` |
//! | `StructuralMutant::CalcDropped` | same, draw 1 | `structural_calc::mutant_unlogged_calc_is_killed` |
//! | `SaveMutant::R1SkipGroup` | none: 150 draws never killed it; the row `dt11/r1_skip_group_unreached` only shows it survives, not that it is reached (equivalent or unreachable, unconfirmed) | `ledger::mutant_r1_skip_group_is_equivalent_in_j1` (it must keep surviving) |
//!
//! The across-epoch mutants of this table (`NoR2`, `CopyNoInheritance`) are in
//! `history/across/table.rs`.

use super::table::{Row, R2, Want, observe};
use super::*;
use crate::lib_journal::commit::SaveMutant as M;
use crate::lib_journal::sheets::SheetMutant as SH;
use super::super::ledger::caught;
use crate::lib_journal::structural::StructuralMutant as SM;

#[derive(Clone, Copy, Debug)]
enum Mut {
    Save(M),
    Structural(SM),
    Sheet(SH),
    /// `crate::tables::CACHE_TABLE_NAME_NOT_DISPLAY_NAME`
    TableName,
}

struct MRow {
    name: &'static str,
    mutant: Mut,
    fx: Fx,
    ops: Vec<GenOp>,
    /// What the unmutated last op does (the setup is accepted).
    want: Want,
    /// The mutant fails the case.
    kills: bool,
    /// The generator's save-side check: `finish_live` (the table-name loop) or `finish`.
    live: bool,
}

fn mrow(name: &'static str, mutant: Mut, fx: Fx, ops: Vec<GenOp>, kills: bool, live: bool) -> MRow {
    MRow { name, mutant, fx, ops, want: Want::Accepted, kills, live }
}

fn rows() -> Vec<MRow> {
    vec![
        // draw 10 of the chart-sheet loop: a shared-string round trip, then a sheet op (an added
        // chart sheet); the chart reads the Base caches under the mutant, and P shows it
        mrow(
            "dt11/chart_reads_stale_cache",
            Mut::Sheet(SH::ChartReadsStaleCache),
            Fx::Group,
            vec![GenOp::SharedBait, GenOp::SheetOp(SheetG { kind: 3, which: 206, name: 165 })],
            true,
            false,
        ),
        // draw 26 of the display-name loop: `add_table` with a display name differing from the name
        mrow(
            "dt11/table_cached_by_name",
            Mut::TableName,
            Fx::Oracle("A1:C5"),
            vec![GenOp::Barrier(BGen::DispTable { kind: 0, k: 1 })],
            true,
            true,
        ),
        // draw 52 of the keyed stream: a write to a group's master hands the group off
        // (§7.1 R3's new master) and `Sheet2!A1` reads it
        mrow(
            "dt11/r3_handoff_seeded",
            Mut::Save(M::R3HandoffSeeded),
            Fx::Group,
            vec![GenOp::Content(Where::Hot(8), Value::Lit(Lit::Number(0.5)))],
            true,
            false,
        ),
        // draw 2 of the structural stream: deleting a column of the group fixture leaves a calcChain
        mrow(
            "dt11/chain_kept",
            Mut::Save(M::ChainKept),
            Fx::Group,
            vec![GenOp::Structural(SGen { sheet: 0, row: false, insert: false, at: 0, count: 1 })],
            true,
            false,
        ),
        // draw 1: a sheet op (§7.2 strips a dependent's cache across it)
        mrow(
            "dt11/structural_strips_dropped",
            Mut::Save(M::StructuralStripsDropped),
            Fx::Oracle("A1:C5"),
            vec![GenOp::SheetOp(SheetG { kind: 9, which: 106, name: 54 })],
            true,
            false,
        ),
        // draw 1: that sheet op, then a structural op on the other sheet (a record the log must keep)
        mrow(
            "dt11/calc_dropped",
            Mut::Structural(SM::CalcDropped),
            Fx::Oracle("A1:C5"),
            vec![
                GenOp::SheetOp(SheetG { kind: 9, which: 106, name: 54 }),
                GenOp::Structural(SGen { sheet: 1, row: true, insert: false, at: 3, count: 2 }),
            ],
            true,
            false,
        ),
        // the "unreached" row, not a kill (no draw of 150 killed it): a group member (`C3`, Group) rewritten
        // with its own formula is §7.1 R1 (b)'s case: a group cell is never skipped, so the op is
        // applied (DT-1 `own_formula/shared`). `R1SkipGroup` would skip it, which differs from
        // applying it in storage only (the group splits), invisible to P and the predicates (ADR
        // review round 10, n3): the oracles pass. This row does not show the mutant is reached (a
        // probe of eight group cells with `OwnFormula` and a number found no case where its
        // `applied` flag changes: the node differs from a shared member's, so R1 (c) never holds);
        // the row asserts only that the mutant stays unkillable, as the generator test did.
        mrow(
            "dt11/r1_skip_group_unreached",
            Mut::Save(M::R1SkipGroup),
            Fx::Group,
            vec![GenOp::Content(Where::Grid(2, 2), Value::Lit(Lit::OwnFormula))],
            false,
            false,
        ),
    ]
}

fn drive_mut(row: &MRow, on: bool) {
    let case = Case { fx: row.fx, ops: row.ops.clone(), fault: None };
    let mut tally = Tally::default();
    if on {
        match row.mutant {
            Mut::Save(m) => tally.mutant = Some(m),
            Mut::Structural(m) => tally.struct_mutant = Some(m),
            Mut::Sheet(m) => tally.sheet_mutant = Some(m),
            Mut::TableName => crate::tables::CACHE_TABLE_NAME_NOT_DISPLAY_NAME.with(|c| c.set(true)),
        }
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut p = drive(&case, &mut tally, &mut FaultQueue::new());
        if row.live { p.finish_live(); } else { p.finish(); }
    }));
    crate::tables::CACHE_TABLE_NAME_NOT_DISPLAY_NAME.with(|c| c.set(false));
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn dt11_generated_mutant_kills() {
    let rows = rows();
    assert_eq!(rows.len(), 7);
    for row in &rows {
        // (1) the unmutated run: the setup is accepted, the oracles pass
        let r = Row { name: row.name.into(), fx: row.fx, forced: false, ops: row.ops.clone(), want: row.want, r2: R2::Nothing };
        let (_, want, _) = observe(&r);
        drive_mut(row, false);
        assert_eq!(want, row.want, "row {}: the last op's outcome", row.name);
        // (2) the mutated run
        let killed = caught(|| drive_mut(row, true));
        assert_eq!(killed, row.kills, "row {}: {:?} {}", row.name, row.mutant, if row.kills { "survives" } else { "became observable" });
    }
    assert_eq!(rows.iter().filter(|r| r.kills).count(), 6);
}


