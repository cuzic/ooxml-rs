//! J1f: normalized reads (ADR-0024 §6.1, §6.3), oracle 2's Reload law and
//! replay clause, oracle 13's fixed case, oracle 10's would_strip cost, and
//! a mutant per rule of the read.
//!
//! `dimension` is not in the grid reads: its normalized read is J1d's
//! (`dimension(sheet)`), and the Reload law for it joins there.

use proptest::prelude::*;

use super::fixtures::{large_workbook, oracle_workbook};
use super::oracle1::{FaultQueue, Hooks, Tally, case_s, drive, sensitive_case_s};
use super::*;
use crate::lib_journal::normalized::{NormMutant, NormalizedCell};
use crate::lib_journal::JournalError;
#[cfg(feature = "fault-injection")]
use crate::lib_journal::op::WriteValue;
use crate::worksheet::CellValue;

/// A refused read (an out-of-order sheet) compares by its error text.
pub(super) type Grid = Vec<((usize, CellIndex), Result<NormalizedCell, String>)>;

/// Both fixture sheets' used range plus one row and one column around it
/// (every fixture's used range is within A1:H6).
fn read_grid(j: &mut Journal) -> Grid {
    let mut out = Vec::new();
    for sheet in 0..2 {
        for row in 0..8 {
            for col in 0..9 {
                let p = CellIndex { row, col };
                let c = j.read_normalized(sheet, p).map_err(|e| format!("{e:?}"));
                out.push(((sheet, p), c));
            }
        }
    }
    out
}

pub(super) fn first_diff_grid(a: &Grid, b: &Grid) -> Option<String> {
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
    *j.ts_norm_mutant_mut() = norm;
    for op in ops {
        j.append(Api::Native, op.clone())
            .unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    }
    j
}

fn cases() -> u32 {
    crate::journal::case_count("OOXML_J1_CASES", 256)
}

/// The cached inputs equal a fresh `calc_inputs()` (the cache never lies).
fn cache_is_fresh(j: &mut Journal) {
    j.refresh_inputs().unwrap();
    let cached = format!("{:?}", j.ts_calc_cache().as_ref().expect("cached").ts_inputs());
    let fresh = format!("{:?}", j.calc_inputs().unwrap());
    assert_eq!(cached, fresh, "the calc-inputs cache is stale");
}

#[cfg(feature = "fault-injection")]
const STEPS: [crate::lib_journal::commit::SaveStep; 7] = {
    use crate::lib_journal::commit::SaveStep::*;
    [FinishCalc, Compact, Dimension, Canonical, Serialize, Rebase, Swap]
};

thread_local! {
    /// The grid read just before a recovery, for the hook after it.
    static PRE: std::cell::RefCell<Option<Grid>> = const { std::cell::RefCell::new(None) };
}

/// Reads between writes: the reads change nothing the next read or the save
/// sees (m2).
fn read_after_op(j: &mut Journal) {
    let _ = read_grid(j);
}

/// A read of the Journal exactly as a panic left it, then after recovery:
/// both are the pre-panic state (M1).
fn read_before_settle(j: &mut Journal) {
    PRE.with(|p| *p.borrow_mut() = Some(read_grid(j)));
}

fn read_after_settle(j: &mut Journal) {
    let pre = PRE.with(|p| p.borrow_mut().take()).expect("a read before");
    let post = read_grid(j);
    if let Some(d) = first_diff_grid(&pre, &post) {
        panic!("a read before the recovery differs from one after it: {d}");
    }
}

pub(super) fn law_case(case: &super::oracle1::Case, step: usize, panic: bool) {
    law_case_with(case, step, panic, None, None);
}

/// [`law_case`] with a save mutant and a normalized-read mutant on the Journal from its first op.
pub(super) fn law_case_with(case: &super::oracle1::Case, step: usize, panic: bool, mutant: Option<crate::lib_journal::commit::SaveMutant>, norm: Option<NormMutant>) {
    let mut tally = Tally::default();
    tally.mutant = mutant;
    tally.norm_mutant = norm;
    tally.hooks = Hooks {
        after_op: Some(read_after_op),
        before_settle: Some(read_before_settle),
        after_settle: Some(read_after_settle),
    };
    let mut p = drive(case, &mut tally, &mut FaultQueue::new());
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
        *j.ts_save_fault_mut() = Some((STEPS[step], false));
        assert!(j.save().is_err(), "an injected fault fails the save");
        let after = read_grid(j);
        if let Some(d) = first_diff_grid(&before, &after) {
            panic!("a failed save at {:?} changed a read: {d}", STEPS[step]);
        }
        if panic {
            *j.ts_save_fault_mut() = Some((STEPS[step], true));
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| j.save()));
            assert!(r.is_err(), "an injected panic unwinds");
            // read first: the read settles the stale shadow itself
            let after = read_grid(j);
            if let Some(d) = first_diff_grid(&before, &after) {
                panic!("a panicked save at {:?} changed a read: {d}", STEPS[step]);
            }
        }
    }
    #[cfg(not(feature = "fault-injection"))]
    let _ = (step, panic);
    // the Reload law
    if let Err(d) = reload_law(j) {
        panic!("Reload law: {d}\nops: {:#?}", p.applied);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 2's Reload law over oracle 1's generator, with reads between
    /// the writes, before a recovery and after it, and the replay clause: a
    /// forced rebuild and a failed save leave normalized reads as they were.
    #[test]
    fn reload_law_and_replay_clause(case in case_s(), step in 0usize..7, panic in any::<bool>()) {
        law_case(&case, step, panic);
    }

    /// The same over a style-sensitive workbook (`CELL`), where style writes
    /// are seeds (m2).
    #[test]
    fn reload_law_on_a_style_sensitive_workbook(case in sensitive_case_s(), step in 0usize..7, panic in any::<bool>()) {
        law_case(&case, step, panic);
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
    j.read_normalized(sheet, at(a1)).unwrap().ts_value().clone()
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
pub(super) fn sensitive_workbook() -> Vec<u8> {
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
fn range_read_masks_style_sensitive_caches() {
    let mut journal = journal_with(
        &sensitive_workbook(),
        None,
        &[c1("A1", CellCall::Font(bold()))],
    );
    let range = crate::CellRange::parse("A1:E1").unwrap();
    let read = journal.read_range(0, range, &crate::ReadOptions::default()).unwrap();
    for cell in [&read.cells[2], &read.cells[4]] {
        assert!(cell.has_formula);
        assert_eq!(cell.value, crate::ReadValue::Blank);
    }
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
        j.append(Api::Native, OpInput::ts_new(0, OpKind::Cell { at: CellIndex { row: r, col: 0 }, call: CellCall::Number(f64::from(i) + 0.5) }))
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
        stripped += usize::from(*k.ts_value() == CellValue::Empty);
        assert!(*far.ts_value() != CellValue::Empty || (r + rows / 2) % rows == r);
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
        .pending_strips(&crate::edit::CalcInputs::new(&inputs.ts_seeds(), &inputs.ts_style_seeds(), &inputs.ts_written(), &inputs.ts_cached()))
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

/// M1: a panic part-way through a write, then a read with nothing between:
/// the read settles the stale, poisoned shadow and returns the pre-panic
/// value; with the settle removed it does not.
#[cfg(feature = "fault-injection")]
fn panic_probe(norm: Option<NormMutant>) -> Result<NormalizedCell, JournalError> {
    use crate::workbook::ApplyStep;
    let mut j = journal_with(&oracle_workbook("A1:C5"), norm, &[num("A3", 30.0)]);
    j.shadow_mut().inject_apply_panic(ApplyStep::LaterTarget);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        j.append(
            Api::Native,
            write_cells(&[("A1", WriteValue::Number(100.0)), ("A2", WriteValue::Number(200.0))]),
        )
    }));
    assert!(r.is_err(), "the injected panic unwinds");
    j.read_normalized(0, at("A1"))
}

#[cfg(feature = "fault-injection")]
#[test]
fn a_read_after_a_panicked_write_is_the_pre_panic_read() {
    let a1 = panic_probe(None).expect("the read settles");
    assert_eq!(*a1.ts_value(), CellValue::Number(1.0));
    // the mutant (no settle) reads the poisoned shadow
    let m = panic_probe(Some(NormMutant::NoSettle));
    assert!(
        !matches!(&m, Ok(c) if *c.ts_value() == CellValue::Number(1.0)),
        "NoSettle survived: {m:?}"
    );
}

/// A broken Journal refuses a read like every other call.
#[test]
fn a_broken_journal_refuses_a_normalized_read() {
    let mut j = journal_with(&oracle_workbook("A1:C5"), None, &[num("A1", 2.0)]);
    *j.ts_broken_mut() = true;
    assert!(matches!(j.read_normalized(0, at("A1")), Err(JournalError::Broken { .. })));
}

/// m1: after the log is cut and a different op appended, the log has the
/// old length and the old commit mark, and the cache must not be reused.
#[test]
fn the_calc_cache_does_not_survive_a_cut_log() {
    for (m, stale) in [(None, false), (Some(NormMutant::OldCacheKey), true)] {
        let mut j = journal_with(&oracle_workbook("A1:C5"), m, &[num("A1", 9.0)]);
        let _ = j.read_normalized(0, at("C1")).unwrap();
        // the log emptied and the shadow replayed, by the real call
        j.truncate(0).unwrap();
        j.append(Api::Native, num("A3", 10.0)).unwrap();
        let _ = j.read_normalized(0, at("C1")).unwrap();
        let cached = format!("{:?}", j.ts_calc_cache().as_ref().unwrap().ts_inputs());
        let fresh = format!("{:?}", j.calc_inputs().unwrap());
        assert_eq!(cached != fresh, stale, "mutant {m:?}: cache {cached} vs fresh {fresh}");
        if m.is_none() {
            // C1 = A1*2 is not under A3's change, and reads its cache
            assert_eq!(value(&mut j, 0, "C1"), CellValue::Number(2.0));
        }
    }
}

/// Serial range reads can be compared directly with the scalar value.
fn check_range_scalar_reads(j: &mut Journal, sheet: usize, read: &crate::RangeRead) {
    use crate::ReadValue;

    for row in read.range.first.row..=read.range.last.row {
        for col in read.range.first.col..=read.range.last.col {
            let at = CellIndex { row, col };
            let offset = (row - read.range.first.row) * read.width + col - read.range.first.col;
            let cell = &read.cells[offset as usize];
            let scalar = j.read_normalized(sheet, at).unwrap();
            // In these fixtures and generated writes, dates are stored as
            // styled numbers, so Serial preserves the scalar value directly.
            let value = match scalar.ts_value().clone() {
                CellValue::Empty => ReadValue::Blank,
                CellValue::Number(value) => ReadValue::Number(value),
                CellValue::String(value) => ReadValue::Text(value),
                CellValue::Bool(value) => ReadValue::Bool(value),
                CellValue::Error(value) => ReadValue::Error(value),
                // `t="d"` (a generated `IsoDate` write, U4b-2) is non-scalar under
                // both date options (U5): only its formula role is compared
                CellValue::Date(_) => {
                    assert_eq!(cell.has_formula, scalar.ts_content().is_formula(), "sheet {sheet} {at}");
                    continue;
                }
            };
            assert_eq!(
                cell.has_formula,
                scalar.ts_content().is_formula(),
                "sheet {sheet} {at}"
            );
            assert_eq!(cell.value, value, "sheet {sheet} {at}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    #[test]
    fn range_reads_follow_reload_law(case in case_s()) {
        use crate::{DateRead, FormulaRead, ReadOptions, UsedRange};

        let mut pair = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        let sheet_count = pair.j.shadow().sheet_names().count();
        let mut before = Vec::new();
        let mut extents = Vec::new();
        for sheet in 0..sheet_count {
            let extent = pair.j.used_range(sheet, UsedRange::Stored).map_err(|e| format!("{e:?}"));
            if let Ok(Some(range)) = extent {
                for dates in [DateRead::Typed, DateRead::Serial] {
                    for formulas in [FormulaRead::Omit, FormulaRead::Text] {
                        let opts = ReadOptions { dates, formulas, ..ReadOptions::default() };
                        let read = pair.j.read_range(sheet, range, &opts).map_err(|e| format!("{e:?}"));
                        if dates == DateRead::Serial
                            && formulas == FormulaRead::Omit
                            && let Ok(read) = &read
                        {
                            check_range_scalar_reads(&mut pair.j, sheet, read);
                        }
                        before.push((sheet, range, opts, read));
                    }
                }
            }
            extents.push(extent);
        }
        let mut reopened = Workbook::from_bytes(pair.j.save().unwrap()).unwrap();
        assert_eq!(reopened.sheet_names().count(), sheet_count);
        for (sheet, extent) in extents.into_iter().enumerate() {
            // As in read_grid, compare refusals on out-of-order sheets by
            // their error text. A non-worksheet has no stored extent.
            let after = reopened.worksheet_by_index(sheet)
                .and_then(|ws| ws.used_range(UsedRange::Stored))
                .map_err(|e| format!("{:?}", JournalError::Op(e)));
            assert_eq!(extent, after, "{case:?}, sheet {sheet}");
        }
        for (sheet, range, opts, read) in before {
            let mut after = reopened.worksheet_by_index(sheet).unwrap().read_range(range, &opts)
                .map_err(|e| format!("{:?}", JournalError::Op(e)));
            let mut read = read;
            // ADR-0024 §6.1 excludes session style indices from the Reload law.
            for result in [&mut read, &mut after].into_iter().filter_map(|result| result.as_mut().ok()) {
                for cell in &mut result.cells {
                    cell.style = 0;
                }
            }
            assert_eq!(read, after, "{case:?}, sheet {sheet}, {range}, {opts:?}");
        }
    }
}

/// PR 779 M1: a declared-only font's `xf` reads by resolved content, so the
/// Reload law holds when a save drops unused `xf`s and renumbers.
#[test]
fn an_xf_outside_format_reads_by_content() {
    let case = super::oracle1::declared_font_reload_case();
    law_case(&case, 0, false);
    crate::mutant_env::own();
    let caught = std::panic::catch_unwind(|| law_case_with(&case, 0, false, None, Some(NormMutant::KeepIndex)));
    assert!(caught.is_err(), "reading the index must fail the Reload law");
}

/// #745: a range read with no formula cache in it costs no calc-inputs
/// rebuild (which is O(session-written cells)), however many writes precede.
#[test]
fn a_read_after_a_write_rebuilds_no_calc_inputs_unless_a_cache_is_in_range() {
    let opts = crate::ReadOptions::default();
    let cell = |a1: &str| crate::CellRange { first: at(a1), last: at(a1) };
    for (m, rebuilds) in [(None, false), (Some(NormMutant::ReadAlwaysInputs), true)] {
        let mut j = journal_with(&oracle_workbook("A1:C5"), m, &[]);
        for i in 0..5 {
            j.append(Api::Native, num("E1", f64::from(i))).unwrap();
            // A2 holds a plain number
            j.read_range(0, cell("A2"), &opts).unwrap();
        }
        assert_eq!(j.ts_calc_inputs_built() > 0, rebuilds, "mutant {m:?}");
        if m.is_none() {
            // C1 holds a formula with a cache: the mask is asked, the inputs built
            j.append(Api::Native, num("A1", 9.0)).unwrap();
            let r = j.read_range(0, cell("C1"), &opts).unwrap();
            assert_eq!(j.ts_calc_inputs_built(), 1);
            assert_eq!(r.cells[0].value, crate::ReadValue::Blank);
        }
    }
}
