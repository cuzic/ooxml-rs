//! DT-10 (across epochs) and the across half of DT-11, issue #739. A row is a fixed [`ACase`] and
//! the [`Counts`] `check` must report for it. `check` itself asserts oracle 11 across structural
//! ops (ADR-0024 oracle 11, J2e): F and L are P-equal; the outputs are byte-identical when every
//! noise block lies inside one epoch and the variant is 1-3 (`byte_asserted`), and P-equal only
//! when a block spans an epoch-closing op or the variant is 4 (`p_only`, which then also runs
//! oracle 1's predicates on L: `predicates_checked`).
//!
//! Axes: variant (4) x block placement (inside one epoch / spanning an epoch-closing op) x the
//! epoch-closing F op (row insert, splice, `set_autofilter`, `copy_sheet`). The full grid would be
//! 32; the rows below are a pairwise cover (every variant with both placements except variant 3, which
//! has the round trip; a closed block for insert, splice and copy; a spanning block for insert and, in variant 4, filter. A
//! block cannot span a splice under variant 4: F's splice touches the noise cell, which then limits
//! the block to before it), 8 rows. The noise cell
//! is pool index 4 (`A2` of the Oracle fixture, `D3` of variant 4's pool), which no F op writes.
//!
//! The second part is the frozen draws that kill `NoR2` and `CopyNoInheritance`
//! (`the_generated_cases_catch_no_r2_across_structural_ops`,
//! `the_generated_cases_catch_copy_no_inheritance`: draw 0 and draw 14 of `acase_s`'s
//! deterministic stream under `--all-features`, reduced op by op while the kill held). The fixed
//! non-generator tests that also kill them: `splice::mutant_r2_removed_is_killed_across_epochs`
//! (`NoR2`) and `copy::` (`CopyNoInheritance`, the `A1:D1` dimension check at copy.rs "the mutant
//! leaves the copy's dimension").

use super::super::super::ledger::caught;
use super::*;

fn single(pos: u8, rt: Option<u8>) -> AOp {
    AOp::Plain(FOp::Single { pos, call: FCall::Num(1), rt })
}

fn row_insert() -> AOp {
    // `Sheet1`, rows, insert, at 0, count 1: every cell of the noise block moves
    AOp::Struct { sheet2: false, row: true, insert: true, at: 0, count: 0 }
}

fn noise(block: u8, slot: u8, slot2: u8) -> Vec<ANoise> {
    vec![ANoise { g: NoiseG { cell: 4, block, a: 3, slot }, slot2, copy: 0 }]
}

fn counts(f: impl FnOnce(&mut Counts)) -> Counts {
    let mut c = Counts { cases: 1, ..Counts::default() };
    f(&mut c);
    c
}

/// `slot` and `slot2` place a two-call block (kinds 0 and 1) before F op `slot` and its second
/// call before op `slot + slot2 % (limit + 1 - slot)`; a one-call block (kinds 2 and 3) is closed.
fn rows() -> Vec<(&'static str, ACase, Counts)> {
    let oracle = Fx::Oracle("A1:C5");
    let splice = AOp::Splice { row: true, at: 0, delete: 0, lines: vec![vec![(0, 5)]] };
    vec![
        // closed block (one call) after a row insert: byte-identical
        ("dt10x/v1/closed/insert", ACase { fx: oracle, variant: 1, f: vec![single(0, None), row_insert()], noise: noise(2, 2, 0) },
            counts(|c| { c.byte_asserted = 1; c.blocks_closed = 1; c.structural_ok = 1; c.by_variant[1] = 1 })),
        // a block whose two calls straddle the insert: P-equal only, and oracle 1's predicates run
        ("dt10x/v1/spanning/insert", ACase { fx: oracle, variant: 1, f: vec![single(0, None), row_insert(), single(1, None)], noise: noise(0, 0, 2) },
            counts(|c| { c.p_only = 1; c.blocks_spanning = 1; c.structural_ok = 1; c.predicates_checked = 1; c.by_variant[1] = 1 })),
        // variant 2 (a different value before F's op), block closed before a splice
        ("dt10x/v2/closed/splice", ACase { fx: oracle, variant: 2, f: vec![single(0, None), splice], noise: noise(1, 0, 0) },
            counts(|c| { c.byte_asserted = 1; c.blocks_closed = 1; c.structural_ok = 1; c.by_variant[2] = 1 })),
        // variant 2, block spanning `set_autofilter` (epoch-closing since #626)
        ("dt10x/v2/spanning/filter", ACase { fx: oracle, variant: 2, f: vec![single(0, None), AOp::Filter(0), single(1, None)], noise: noise(0, 0, 2) },
            counts(|c| { c.p_only = 1; c.blocks_spanning = 1; c.epoch_ops_ok = 1; c.predicates_checked = 1; c.by_variant[2] = 1 })),
        // variant 3 (a style round trip after F's op), closed
        ("dt10x/v3/closed/insert", ACase { fx: oracle, variant: 3, f: vec![single(0, Some(2)), row_insert()], noise: noise(3, 1, 0) },
            counts(|c| { c.byte_asserted = 1; c.blocks_closed = 1; c.structural_ok = 1; c.by_variant[3] = 1 })),
        // variant 3, closed on a copy's cell (#640): byte-asserted, the copy's inherited cells are C7-canonical (#660)
        ("dt10x/v3/closed/copy", ACase { fx: oracle, variant: 3, f: vec![single(0, Some(2)), AOp::Copy(0)], noise: vec![ANoise { g: NoiseG { cell: 4, block: 2, a: 3, slot: 0 }, slot2: 0, copy: 1 }] },
            counts(|c| { c.byte_asserted = 1; c.blocks_closed = 1; c.copies_ok = 1; c.copy_blocks = 1; c.by_variant[3] = 1 })),
        // variant 4 (noise on shared and array members): P-equal only even when the block is closed
        ("dt10x/v4/closed/insert", ACase { fx: Fx::Group, variant: 4, f: vec![single(0, None), row_insert()], noise: noise(2, 2, 0) },
            counts(|c| { c.p_only = 1; c.blocks_closed = 1; c.structural_ok = 1; c.predicates_checked = 1; c.by_variant[4] = 1 })),
        // variant 4, spanning `set_autofilter` (a structural op rewrites the shared group the noise
        // cell is in, so F touches it and limits the block to before the op)
        ("dt10x/v4/spanning/filter", ACase { fx: Fx::Group, variant: 4, f: vec![single(0, None), AOp::Filter(0), single(1, None)], noise: noise(0, 0, 2) },
            counts(|c| { c.p_only = 1; c.blocks_spanning = 1; c.epoch_ops_ok = 1; c.predicates_checked = 1; c.by_variant[4] = 1 })),
    ]
}

fn same(a: &Counts, b: &Counts) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

#[test]
fn dt10_history_noise_across_epochs() {
    let rows = rows();
    assert_eq!(rows.len(), 8);
    for (name, case, want) in &rows {
        let mut got = Counts::default();
        check(case, &mut got, None).unwrap_or_else(|e| panic!("row {name}: {e}"));
        // whether F's and L's bytes happen to be equal in a P-only case is not promised (oracle 11)
        got.p_only_byte_equal = 0;
        assert!(same(&got, want), "row {name}: counts {got:?}, want {want:?}");
    }
}

// ---- DT-11: the frozen kills of NoR2 and CopyNoInheritance ----

/// A mutant row: its name, case, the mutant, and the counts the unmutated run must report.
type MutantRow = (&'static str, ACase, Option<SaveMutant>, Option<SheetMutant>, Counts);

fn mutant_rows() -> Vec<MutantRow> {
    vec![
        // draw 0 of the NoR2 loop (the Thread fixture, variant 2), reduced while the kill held: a
        // formula removed, a closed block on a cell F does not touch whose write-back R2 must
        // restore. The reduction dropped the structural op (the kill needs no epoch boundary, so
        // this is the plain NoR2 kill; the across-epoch one is `splice::mutant_r2_removed_is_killed_across_epochs`)
        (
            "dt11x/no_r2",
            ACase {
                fx: Fx::Thread,
                variant: 2,
                f: vec![AOp::Plain(FOp::Single { pos: 93, call: FCall::RemoveFormula, rt: Some(12) })],
                noise: vec![ANoise { g: NoiseG { cell: 251, block: 0, a: 19, slot: 28 }, slot2: 181, copy: 180 }],
            },
            Some(SaveMutant::NoR2),
            None,
            counts(|c| { c.byte_asserted = 1; c.blocks_closed = 1; c.by_variant[2] = 1 }),
        ),
        // draw 14 of the CopyNoInheritance loop, reduced: a copy of a sheet whose source cell
        // changed, and a one-call block (kind 3) on the copy's `A2` (the frozen noise cell is moved
        // from `C1`, which F writes, so that it is placed)
        (
            "dt11x/copy_no_inheritance",
            ACase {
                fx: Fx::Oracle("A1:C5"),
                variant: 3,
                f: vec![AOp::Plain(FOp::Single { pos: 242, call: FCall::Num(3), rt: Some(4) }), AOp::Copy(0)],
                noise: vec![ANoise { g: NoiseG { cell: 4, block: 3, a: 0, slot: 212 }, slot2: 14, copy: 1 }],
            },
            None,
            Some(SheetMutant::CopyNoInheritance),
            counts(|c| { c.byte_asserted = 1; c.blocks_closed = 1; c.copies_ok = 1; c.copy_blocks = 1; c.by_variant[3] = 1 }),
        ),
    ]
}

#[test]
fn dt11_across_mutant_kills() {
    let rows = mutant_rows();
    assert_eq!(rows.len(), 2);
    for (name, case, m, sm, want) in rows {
        let mut c = Counts::default();
        check(&case, &mut c, None).unwrap_or_else(|e| panic!("row {name}: unmutated: {e}"));
        // the row compares: F and L ran, and the noise block was placed (a closed block, and on
        // the copy where the row says so), not dropped because F writes its cell
        c.p_only_byte_equal = 0;
        assert!(same(&c, &want), "row {name}: counts {c:?}, want {want:?}");
        let mut c2 = Counts::default();
        let killed = caught(|| check_with(&case, &mut c2, m, sm).unwrap());
        assert!(killed, "row {name}: the mutant survives");
    }
}

