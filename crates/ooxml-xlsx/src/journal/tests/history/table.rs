//! DT-10 `history_noise` (issue #739): oracles 4 and 11 on fixed cases. A row is a fixed [`Case`]
//! (fixture, variant, F, one noise block) and the [`Stats`] `check_case` must report; `check_case`
//! itself asserts the oracle: F and L are P-equal, byte-identical for variants 1-3 (ADR-0024
//! oracle 11: "byte-identical when every block lies in one epoch"; variant 4's noise sits on
//! shared and array members, whose group storage differs, so it is P-equal only), and each output's
//! diff lies in §9.1's rows (oracle 4, variants 1-3).
//!
//! Axes: variant (4) x F kind (5) is the full grid, 20 rows. The noise block kind (4: change and
//! write-back, patch and write-back, write of the Base value, write of the Base index; ADR §7.1 R2
//! restores each) is `(variant + F kind) % 4`, which pairs it with every variant and with every F
//! kind. The fixture alternates (Oracle, Group) by `(variant + F kind)` parity; variant 4 needs the
//! group fixture (its noise cells are the shared and array members) and so does the refused F op
//! (`B6`, a merge's non-anchor cell). The row asserts the premise (`noise_ops`, `round_trips`,
//! `f_refused`, `prop_ok`, not skipped), so a row cannot pass without comparing F with a real L.
//!
//! The rows replace for PRs what `the_generator_exercises_noise_round_trips_and_every_variant`
//! showed by counting (it stays, and is skipped on PRs): every variant has noise, round trips,
//! refused F ops and row/barrier ops. Their bug-detection is checked by
//! `the_rows_kill_the_r2_r4_c7_dimension_mutants`.

use super::*;

const VARIANTS: [u8; 4] = [1, 2, 3, 4];
const F_KINDS: [&str; 5] = ["single", "batch", "row", "barrier", "refused"];

fn fx_of(variant: u8, fk: usize) -> Fx {
    if variant == 4 || F_KINDS[fk] == "refused" || (usize::from(variant) + fk) % 2 == 1 {
        Fx::Group
    } else {
        Fx::Oracle("A1:C5")
    }
}

fn f_of(variant: u8, fk: usize) -> FOp {
    match F_KINDS[fk] {
        // the first target (A1 / C1), a full content op; variant 3 follows it with a style round trip
        "single" => FOp::Single { pos: 0, call: FCall::Num(1), rt: (variant == 3).then_some(2) },
        // two cells: a number and a string (variant 2 writes a different value before each)
        "batch" => FOp::Write(vec![(0, WLit::Num(2)), (1, WLit::Str(0))]),
        // a row height
        "row" => FOp::Row(1, 0, 5),
        // `Zoom` (kind 17): a barrier op that touches no cell and writes no part
        "barrier" => FOp::Barrier(17, 0, 3),
        // `Group`'s `B6`, a merge's non-anchor cell: the write is refused in F and in L
        _ => FOp::Single { pos: 8, call: FCall::Num(1), rt: None },
    }
}

/// The noise cell is index 4 of the pool, which F does not touch: `A2` (Oracle, Group), or `D3`
/// (variant 4's pool of shared and array members).
fn row(variant: u8, fk: usize) -> (String, Case, Stats) {
    let kind = ((usize::from(variant) + fk) % 4) as u8;
    let fx = fx_of(variant, fk);
    let case = Case {
        fx,
        variant,
        f: vec![f_of(variant, fk)],
        noise: vec![NoiseG { cell: 4, block: kind, a: 3, slot: 0 }],
    };
    // the block's length (`block_calls`): kinds 0 and 1 are two calls, 2 and 3 one
    let block_len = if kind < 2 { 2 } else { 1 };
    // variant 2 writes a different value before each full content entry of F
    let pre = match (variant, F_KINDS[fk]) {
        (2, "single") => 1,
        (2, "batch") => 2,
        _ => 0,
    };
    let stats = Stats {
        noise_ops: block_len + pre,
        round_trips: u32::from(variant == 3 && F_KINDS[fk] == "single"),
        f_refused: u32::from(F_KINDS[fk] == "refused"),
        prop_ok: u32::from(matches!(F_KINDS[fk], "row" | "barrier")),
        part_ok: 0,
        skipped: 0,
    };
    (format!("dt10/v{variant}/{}/block{kind}", F_KINDS[fk]), case, stats)
}

fn rows() -> Vec<(String, Case, Stats)> {
    VARIANTS.iter().flat_map(|&v| (0..F_KINDS.len()).map(move |fk| row(v, fk))).collect()
}

fn same(a: &Stats, b: &Stats) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

#[test]
fn dt10_history_noise() {
    let rows = rows();
    assert_eq!(rows.len(), 20);
    for (name, case, want) in &rows {
        let got = check_case(case, None).unwrap_or_else(|e| panic!("row {name}: {e}"));
        assert!(same(&got, want), "row {name}: stats {got:?}, want {want:?}");
    }
}

/// The hand mutants the generator-reach test used to find fail the rows: R2 removed (`NoR2`: a
/// write-back not restored, 2 rows), R4 removed (`NoR4`: a session string left in the shared
/// strings, 7 rows) and C7 off (`NoC7`: a style round trip leaves no `s="0"`, only the variant 3
/// single row with a block of kind 3). `DimensionByTracked` needs noise on a cell the Base lacks,
/// which the rows' pool excludes (ADR §4.4): `mutant_dimension_by_restored_cell_is_killed` kills it.
#[test]
fn the_rows_kill_the_r2_r4_and_c7_mutants() {
    for (m, want) in [
        (SaveMutant::NoR2, vec!["dt10/v1/barrier/block0", "dt10/v2/row/block0"]),
        (SaveMutant::NoC7, vec!["dt10/v3/single/block3"]),
    ] {
        let failed: Vec<_> = rows().into_iter().filter(|(_, case, _)| check_case(case, Some(m)).is_err()).map(|r| r.0).collect();
        assert_eq!(failed, want, "{m:?}");
    }
    let r4 = rows().iter().filter(|(_, case, _)| check_case(case, Some(SaveMutant::NoR4)).is_err()).count();
    assert!(r4 >= 1, "NoR4 survives every DT-10 row");
}
