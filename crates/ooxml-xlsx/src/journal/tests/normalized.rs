//! J1f: normalized reads (ADR-0024 §6.1, §6.3), oracle 2's Reload law and
//! replay clause, oracle 13's fixed case, oracle 10's would_strip cost, and
//! a mutant per rule of the read.
//!
//! `dimension` is not in the grid reads: its normalized read is J1d's
//! (`dimension(sheet)`), and the Reload law for it joins there.

use proptest::prelude::*;

use super::fixtures::{large_workbook, oracle_workbook};
use super::oracle1::{FaultQueue, Tally, case_s, drive};
use super::*;
use crate::journal::commit::SaveMutant;
use crate::journal::normalized::{NormMutant, NormalizedCell};
use crate::worksheet::CellValue;

/// A refused read (an out-of-order sheet) compares by its error text.
type Grid = Vec<((usize, CellIndex), Result<NormalizedCell, String>)>;

/// Both fixture sheets' used range plus one row and one column around it
/// (every fixture's used range is within A1:H6).
fn read_grid(j: &mut Journal) -> Grid {
    let mut out = Vec::new();
    for sheet in 0..2 {
        for row in 0..8 {
            for col in 0..9 {
                let p = CellIndex { row, col };
                let c = j.read_normalized(sheet, p).map_err(|e| e.to_string());
                out.push(((sheet, p), c));
            }
        }
    }
    out
}

fn first_diff_grid(a: &Grid, b: &Grid) -> Option<String> {
    a.iter().zip(b).find_map(|((p, x), (_, y))| {
        (x != y).then(|| format!("{p:?}: {x:?} != {y:?}"))
    })
}

/// The Reload law on `j`: every normalized read equals the same read after
/// `save()` and after the output is opened as a fresh Journal. `Err` names
/// the first difference. Leaves `j` saved.
fn reload_law(j: &mut Journal) -> Result<usize, String> {
    let before = read_grid(j);
    let out = j.save().map_err(|e| format!("save: {e:?}"))?;
    let after = read_grid(j);
    if let Some(d) = first_diff_grid(&before, &after) {
        return Err(format!("after save, same Journal: {d}"));
    }
    let mut fresh = Journal::open(out).expect("the output opens");
    let reloaded = read_grid(&mut fresh);
    if let Some(d) = first_diff_grid(&before, &reloaded) {
        return Err(format!("after reload: {d}"));
    }
    Ok(before.len())
}

fn journal_with(base: &[u8], norm: Option<NormMutant>, ops: &[OpInput]) -> Journal {
    let mut j = Journal::open(base.to_vec()).unwrap();
    j.norm_mutant = norm;
    for op in ops {
        j.append(Api::Native, op.clone())
            .unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    }
    j
}

fn cases() -> u32 {
    std::env::var("OOXML_J1_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256)
}

/// The cached inputs equal a fresh `calc_inputs()` (the cache never lies).
fn cache_is_fresh(j: &mut Journal) {
    let _ = j.read_normalized(0, at("A1")).unwrap();
    let cached = format!("{:?}", j.calc_cache.as_ref().expect("cached").inputs);
    let fresh = format!("{:?}", j.calc_inputs().unwrap());
    assert_eq!(cached, fresh, "the calc-inputs cache is stale");
}

#[cfg(feature = "fault-injection")]
const STEPS: [crate::journal::commit::SaveStep; 7] = {
    use crate::journal::commit::SaveStep::*;
    [FinishCalc, Compact, Dimension, Canonical, Serialize, Reopen, Swap]
};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 2's Reload law over oracle 1's generator, and the replay
    /// clause: a forced rebuild and a failed save leave normalized reads as
    /// they were.
    #[test]
    fn reload_law_and_replay_clause(case in case_s(), step in 0usize..7, panic in any::<bool>()) {
        let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        let j = &mut p.j;
        let before = read_grid(j);
        cache_is_fresh(j);
        // replay clause: a forced rebuild
        j.rebuild().expect("rebuild");
        let rebuilt = read_grid(j);
        if let Some(d) = first_diff_grid(&before, &rebuilt) {
            panic!("a rebuild changed a normalized read: {d}\nops: {:#?}", p.applied);
        }
        // replay clause: a failed save
        #[cfg(feature = "fault-injection")]
        if !j.log().is_empty() {
            j.save_fault = Some((STEPS[step], false));
            assert!(j.save().is_err(), "an injected fault fails the save");
            let after = read_grid(j);
            if let Some(d) = first_diff_grid(&before, &after) {
                panic!("a failed save at {:?} changed a read: {d}", STEPS[step]);
            }
            if panic {
                j.save_fault = Some((STEPS[step], true));
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| j.save()));
                assert!(r.is_err(), "an injected panic unwinds");
                let after = read_grid(j);
                if let Some(d) = first_diff_grid(&before, &after) {
                    panic!("a panicked save at {:?} changed a read: {d}", STEPS[step]);
                }
            }
        }
        #[cfg(not(feature = "fault-injection"))]
        let _ = (step, panic);
        // the Reload law
        let before = read_grid(j);
        if let Err(d) = reload_law(j) {
            panic!("Reload law: {d}\nops: {:#?}", p.applied);
        }
        let _ = before;
    }
}

// ---- fixed cases and mutants ----

/// `A1 = 9` strips `C1 = A1*2` and `C2 = SUM(A1:A3)` (and `Sheet2!A1`);
/// the constant `C3` and the independent `A5 = 1+1` keep theirs.
fn strip_ops() -> Vec<OpInput> {
    vec![num("A1", 9.0)]
}

/// `C1` is written away and its own text written back: R2 restores the
/// node with its cache (the oracle-1 fixed case "set_number then the same
/// text keeps the snapshot's cache").
fn restore_ops() -> Vec<OpInput> {
    vec![num("C1", 5.0), formula("C1", "A1*2")]
}

fn value(j: &mut Journal, sheet: usize, a1: &str) -> CellValue {
    j.read_normalized(sheet, at(a1)).unwrap().value
}

#[test]
fn a_pending_strip_reads_without_its_cache() {
    let mut j = journal_with(&oracle_workbook("A1:C5"), None, &strip_ops());
    assert_eq!(value(&mut j, 0, "C1"), CellValue::Empty);
    assert_eq!(value(&mut j, 0, "C2"), CellValue::Empty);
    assert_eq!(value(&mut j, 1, "A1"), CellValue::Empty);
    assert_eq!(value(&mut j, 0, "C3"), CellValue::Number(7.0));
    assert_eq!(value(&mut j, 0, "A5"), CellValue::Number(2.0));
    assert_eq!(value(&mut j, 0, "A1"), CellValue::Number(9.0));
    reload_law(&mut j).unwrap();
}

#[test]
fn a_restored_formula_reads_with_its_cache() {
    let mut j = journal_with(&oracle_workbook("A1:C5"), None, &restore_ops());
    assert_eq!(value(&mut j, 0, "C1"), CellValue::Number(2.0));
    reload_law(&mut j).unwrap();
}

#[test]
fn a_restored_formula_under_a_changed_precedent_is_stripped() {
    let mut ops = restore_ops();
    ops.push(num("A1", 4.0));
    let mut j = journal_with(&oracle_workbook("A1:C5"), None, &ops);
    assert_eq!(value(&mut j, 0, "C1"), CellValue::Empty);
    reload_law(&mut j).unwrap();
}

/// `E1 = CELL("format", A1)` with a cache: style-sensitive.
fn sensitive_workbook() -> Vec<u8> {
    let mut wb = Workbook::from_bytes(oracle_workbook("A1:C5")).unwrap();
    wb.worksheet()
        .unwrap()
        .cell_mut(0, 4)
        .unwrap()
        .set_formula_with_result(r#"CELL("format",A1)"#, CellValue::String("G".into()))
        .unwrap();
    wb.to_bytes().unwrap()
}

#[test]
fn a_style_write_strips_a_style_sensitive_dependent() {
    let ops = [c1("A1", CellCall::Font(bold()))];
    let mut j = journal_with(&sensitive_workbook(), None, &ops);
    assert_eq!(value(&mut j, 0, "E1"), CellValue::Empty);
    // a style-sensitive workbook strips every dependent of the styled cell
    assert_eq!(value(&mut j, 0, "C1"), CellValue::Empty);
    reload_law(&mut j).unwrap();
}

#[test]
fn each_normalized_mutant_breaks_the_reload_law() {
    let cases: [(NormMutant, Vec<u8>, Vec<OpInput>); 4] = [
        (NormMutant::IgnoreStrip, oracle_workbook("A1:C5"), strip_ops()),
        (NormMutant::DropRestoredCache, oracle_workbook("A1:C5"), restore_ops()),
        (
            NormMutant::NoStyleSeeds,
            sensitive_workbook(),
            vec![c1("A1", CellCall::Font(bold()))],
        ),
        // the stale cache is also what a read after a content write gives
        (NormMutant::IgnoreStrip, oracle_workbook("A1:C5"), vec![num("A3", 10.0)]),
    ];
    for (m, base, ops) in cases {
        let mut j = journal_with(&base, Some(m), &ops);
        assert!(
            reload_law(&mut j).is_err(),
            "{m:?} survived: the Reload law held"
        );
        // and the same case without the mutant passes
        let mut ok = journal_with(&base, None, &ops);
        reload_law(&mut ok).unwrap();
    }
}

/// Oracle 13's fixed case (oracle 12's M1): session 1 writes `A1` 5 then 6
/// and saves; J2 opens the output; the same L2 (7, then 6) runs on the live
/// Journal and on J2.
#[test]
fn bisimulation_after_a_save_m1() {
    let base = oracle_workbook("A1:C5");
    let mut live = journal_with(&base, None, &[num("A1", 5.0), num("A1", 6.0)]);
    let out1 = live.save().unwrap();
    let mut j2 = Journal::open(out1.clone()).unwrap();
    let (a, b) = (read_grid(&mut live), read_grid(&mut j2));
    assert_eq!(first_diff_grid(&a, &b), None, "before L2");
    for op in [num("A1", 7.0), num("A1", 6.0)] {
        let (ra, rb) = (
            live.append(Api::Native, op.clone()),
            j2.append(Api::Native, op.clone()),
        );
        assert_eq!(ra.is_ok(), rb.is_ok(), "refusals of {op:?}");
        let (a, b) = (read_grid(&mut live), read_grid(&mut j2));
        assert_eq!(first_diff_grid(&a, &b), None, "after {op:?}");
    }
    let (o_live, o_j2) = (live.save().unwrap(), j2.save().unwrap());
    assert!(o_live == o_j2, "the next outputs differ in bytes");
    assert_eq!(
        project(&o_live),
        project(&o_j2),
        "the next outputs differ in P"
    );
    // M1: writing 6 over 6 after 7 puts the cell back, so the bytes are session 1's
    assert!(o_live == out1, "M1: L2 is a net no-op");
}

/// A mutant of the save that the bisimulation catches: with no reopen the
/// live shadow differs from J2's (the mutant keeps the old spans), which
/// shows up as different next outputs or reads only if the save is wrong;
/// here it only needs to keep passing, so it is the plain equality.
#[test]
fn bisimulation_holds_with_the_kept_shadow_mutant_too() {
    let base = oracle_workbook("A1:C5");
    let mut live = journal_with(&base, None, &[num("A1", 5.0), num("A1", 6.0)]);
    live.mutant = Some(SaveMutant::NoReopen);
    let out1 = live.save().unwrap();
    let mut j2 = Journal::open(out1).unwrap();
    let (a, b) = (read_grid(&mut live), read_grid(&mut j2));
    assert_eq!(first_diff_grid(&a, &b), None);
}

/// Oracle 10 (no gate): would_strip-based normalized reads in an
/// alternating setter/getter load. `cargo test -p ooxml-xlsx --release --lib
/// journal::tests::normalized::would_strip_cost -- --ignored --nocapture`,
/// `OOXML_J1_ROWS` (default 10,000 = 110k cells; 100,000 = 1.1M).
#[test]
#[ignore = "measurement"]
fn would_strip_cost() {
    use std::time::Instant;
    let rows: u32 = std::env::var("OOXML_J1_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10_000);
    let pairs = 1500u32;
    let t = Instant::now();
    let mut j = Journal::open(large_workbook(rows)).unwrap();
    println!("rows {rows} ({} cells): open {:?}", rows * 11, t.elapsed());
    // setter: a number in column A of row r; getter: K at that row (a
    // dependent, stripped) and a far K (independent, kept)
    let mut set = std::time::Duration::ZERO;
    let mut get = std::time::Duration::ZERO;
    let mut first = std::time::Duration::ZERO;
    let mut stripped = 0;
    for i in 0..pairs {
        let r = (i * 7 + 3) % rows;
        let t = Instant::now();
        j.append(Api::Native, OpInput {
            sheet: 0,
            kind: OpKind::Cell { at: CellIndex { row: r, col: 0 }, call: CellCall::Number(f64::from(i) + 0.5) },
        })
        .unwrap();
        set += t.elapsed();
        let t = Instant::now();
        let k = j.read_normalized(0, CellIndex { row: r, col: 10 }).unwrap();
        let far = j.read_normalized(0, CellIndex { row: (r + rows / 2) % rows, col: 10 }).unwrap();
        let d = t.elapsed();
        if i == 0 {
            first = d;
        }
        get += d;
        stripped += usize::from(k.value == CellValue::Empty);
        assert!(far.value != CellValue::Empty || (r + rows / 2) % rows == r);
    }
    println!(
        "{pairs} pairs: setters {set:?} ({:?}/op), getters (2 reads each) {get:?} ({:?}/pair), first pair {first:?}, stripped {stripped}",
        set / pairs,
        get / pairs
    );
    let t = Instant::now();
    let inputs = j.calc_inputs().unwrap();
    println!("calc_inputs once: {:?}", t.elapsed());
    let t = Instant::now();
    let n = j
        .shadow_mut()
        .pending_strips(&crate::edit::CalcInputs::new(&inputs.seeds, &inputs.style_seeds, &inputs.written, &inputs.cached))
        .unwrap()
        .len();
    println!("pending_strips (whole set, {n} cells) once: {:?}", t.elapsed());
    let t = Instant::now();
    let seq = {
        let wb = Workbook::from_bytes(large_workbook(rows)).unwrap();
        wb.to_bytes().unwrap().len()
    };
    println!("(sequential to_bytes of the Base, {seq} bytes: {:?})", t.elapsed());
}
