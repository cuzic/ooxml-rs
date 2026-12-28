//! DT-10 `history_noise` (issue #739): oracles 4 and 11 on fixed cases. A row is a fixed [`Case`]
//! (fixture, variant, F, one noise block) and the [`Stats`] `check_case` must report; `check_case`
//! itself asserts the oracle: F and L are P-equal, byte-identical for variants 1-3 (ADR-0024
//! oracle 11: "byte-identical when every block lies in one epoch"; variant 4's noise sits on
//! shared and array members, whose group storage differs, so it is P-equal only), and each output's
//! diff lies in §9.1's rows (oracle 4, variants 1-3).
//!
//! Axes: variant (4) x F kind (7: single cell, batch, row, barrier(Zoom), refused write (Group B6),
//! note and table, the part-writing ops: `part_ok` 1, ADR-0024 oracle 11 "noise stays out of F's
//! parts") is the full grid, 28 rows, plus 4 variant 2 rows below. The noise block kind (4: change
//! and write-back, patch and write-back, write of the Base value, write of the Base index; ADR §7.1
//! R2 restores each) is `(variant + F kind) % 4`. The fixture is Group when `(variant + F kind / 2)`
//! is odd, so each block kind runs on both fixtures (variants 1-3, not the refused row); variant 4
//! needs the group fixture (its noise cells are the shared and array members) and so does the
//! refused F op (`B6`, a merge's non-anchor cell). The row asserts the premise (`noise_ops`,
//! `round_trips`, `f_refused`, `prop_ok`, `part_ok`, not skipped), so a row cannot pass without
//! comparing F with a real L.
//!
//! Variant 2's "noise also on cells F writes later (before F's first op there)" (oracle 11) is the
//! 4 `on_f_cell` rows: the noise cell is F's own target, so `plan` limits the block to before F's
//! first op there (`(2 | 4, Some(i)) => i`); a block after it leaves L's cell at the Base value.
//!
//! The rows replace for PRs what `the_generator_exercises_noise_round_trips_and_every_variant`
//! showed by counting (it stays, and is skipped on PRs): every variant has noise, round trips,
//! refused F ops, row/barrier ops and part-writing ops. Their bug-detection is checked by
//! `the_rows_kill_the_r2_r4_and_c7_mutants`.

use super::*;

const VARIANTS: [u8; 4] = [1, 2, 3, 4];
const F_KINDS: [&str; 7] = ["single", "batch", "row", "barrier", "refused", "note", "table"];

fn fx_of(variant: u8, fk: usize) -> Fx {
    if variant == 4 || F_KINDS[fk] == "refused" || (usize::from(variant) + fk / 2) % 2 == 1 {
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
        "refused" => FOp::Single { pos: 8, call: FCall::Num(1), rt: None },
        // `AddNote` (kind 25, drawn as 151) at `C3`/`E2`/`D10`/`A8`: writes the comments and VML parts
        "note" => FOp::Barrier(151, 0, 0),
        // `AddTable` (kind 29, drawn as 155) on `H1:I4` / `G7:H9`: writes a table part and a relationship
        _ => FOp::Barrier(155, 0, 1),
    }
}

/// The noise cell is index 4 of the pool, which F does not touch: `A2` (Oracle, Group), or `D3`
/// (variant 4's pool of shared and array members).
fn row(variant: u8, fk: usize) -> (String, Case, Stats) {
    let kind = ((usize::from(variant) + fk) % 4) as u8;
    let (name, case, stats) = build(variant, fk, fx_of(variant, fk), NoiseG { cell: 4, block: kind, a: 3, slot: 0 });
    (format!("dt10/v{variant}/{name}/block{kind}"), case, stats)
}

/// Variant 2's noise on a cell F writes later (ADR-0024 oracle 11 variant 2: "before F's first op
/// there"): pool index 0 is `A1`, F's `single` target and the batch's first; index 1 is `B1`, the
/// batch's second. `slot` 1 and 3 would put the block after F's op (`slot % (limit + 1)` with the
/// limit `n` = 1) unless `plan` limits it to before the first op on the cell: the limiting branch
/// `(2 | 4, Some(i)) => i`. Then the row compares F with an L whose `A1` is written back before F's
/// write; a block after F's op would leave `A1` at the Base value in L only (P differs).
fn on_f_cell_rows() -> Vec<(String, Case, Stats)> {
    [("single", 0, 0, 1), ("single", 0, 1, 3), ("batch", 1, 2, 1), ("batch", 0, 3, 3)]
        .into_iter()
        .map(|(fk, cell, kind, slot)| {
            let fk = F_KINDS.iter().position(|k| *k == fk).expect("an F kind");
            let (name, case, stats) = build(2, fk, Fx::Oracle("A1:C5"), NoiseG { cell, block: kind, a: 3, slot });
            (format!("dt10/v2/{name}_on_f_cell{cell}/block{kind}"), case, stats)
        })
        .collect()
}

fn build(variant: u8, fk: usize, fx: Fx, noise: NoiseG) -> (String, Case, Stats) {
    let kind = noise.block;
    let case = Case { fx, variant, f: vec![f_of(variant, fk)], noise: vec![noise] };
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
        prop_ok: u32::from(matches!(F_KINDS[fk], "row" | "barrier" | "note" | "table")),
        // a part-writing op of F (ADR-0024 oracle 11: the noise stays out of F's parts)
        part_ok: u32::from(matches!(F_KINDS[fk], "note" | "table")),
        skipped: 0,
    };
    (F_KINDS[fk].to_owned(), case, stats)
}

fn rows() -> Vec<(String, Case, Stats)> {
    VARIANTS.iter().flat_map(|&v| (0..F_KINDS.len()).map(move |fk| row(v, fk))).chain(on_f_cell_rows()).collect()
}

fn same(a: &Stats, b: &Stats) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

#[test]
fn dt10_history_noise() {
    let rows = rows();
    assert_eq!(rows.len(), 32);
    for (name, case, want) in &rows {
        let got = check_case(case, None).unwrap_or_else(|e| panic!("row {name}: {e}"));
        assert!(same(&got, want), "row {name}: stats {got:?}, want {want:?}");
    }
}

/// The hand mutants the generator-reach test used to find fail the rows: R2 removed (`NoR2`: a
/// write-back not restored, 5 rows), R4 removed (`NoR4`: a session string left in the shared
/// strings, 12 rows) and C7 off (`NoC7`: a style round trip leaves no `s="0"`, only the variant 3
/// single row with a block of kind 3). `DimensionByTracked` needs noise on a cell the Base lacks,
/// which the rows' pool excludes (ADR §4.4): `mutant_dimension_by_restored_cell_is_killed` kills it.
#[test]
fn the_rows_kill_the_r2_r4_and_c7_mutants() {
    for (m, want) in [
        (SaveMutant::NoR2, vec!["dt10/v1/barrier/block0", "dt10/v2/row/block0", "dt10/v2/table/block0", "dt10/v3/batch/block0", "dt10/v3/note/block0"]),
        (SaveMutant::NoC7, vec!["dt10/v3/single/block3"]),
        (
            SaveMutant::NoR4,
            vec![
                "dt10/v1/single/block1",
                "dt10/v1/refused/block1",
                "dt10/v2/single/block2",
                "dt10/v2/batch/block3",
                "dt10/v2/barrier/block1",
                "dt10/v3/single/block3",
                "dt10/v3/row/block1",
                "dt10/v3/table/block1",
                "dt10/v2/single_on_f_cell0/block0",
                "dt10/v2/single_on_f_cell0/block1",
                "dt10/v2/batch_on_f_cell1/block2",
                "dt10/v2/batch_on_f_cell0/block3",
            ],
        ),
    ] {
        let failed: Vec<_> = rows().into_iter().filter(|(_, case, _)| check_case(case, Some(m)).is_err()).map(|r| r.0).collect();
        assert_eq!(failed, want, "{m:?}");
    }
}
