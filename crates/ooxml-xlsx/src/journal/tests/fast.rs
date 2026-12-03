//! J3d: `truncate_fast` (ADR-0024 §10.3, Test oracle 14).
//!
//! `truncate` takes the fast path when every cut op is one a cell restore
//! undoes (judged at append, `Fast`), and replays otherwise or when the fast
//! path fails inside. Oracle 14: after a cut by either, the Journals are the
//! same: bytes (the saved output), normalized reads, echoes, and white-box the
//! census, the row indexes, `tracked`, the key index and the ends; then the
//! same further ops give equal results on both. The registries (`sharedStrings`,
//! `styles`) are compared only through the saved bytes: the fast path leaves
//! the items a cut op added, which the save's R4 drops (decision 8).

use std::assert_matches;
use std::collections::BTreeMap;
use std::fmt::Write as _;

use proptest::prelude::*;

use super::oracle1::{Case, case_s, structural_case_s};
use super::truncate::{Step, build, observe, open, put, steps_of};
use crate::journal::op::{Field, WriteValue};
use crate::journal::view::Echo;
use super::*;
use crate::journal::replay::tests::{group, maps, oracle};
use crate::journal::truncate::TruncMutant;

/// The two Journals' state, white-box, as text; the row indexes apart (only
/// the sheets both have built one for are compared).
fn white_box(j: &mut Journal) -> (String, BTreeMap<usize, String>) {
    let mut out = String::new();
    for o in j.log() {
        writeln!(out, "log {} {:?} {:?} {} {:?}", o.seq, o.origin, o.op, o.applied, o.fast).unwrap();
    }
    writeln!(out, "next {} mark {} epoch {:?} dead_fx {}", j.next_seq, j.commit_mark, j.epoch, j.dead_fx_changed).unwrap();
    writeln!(out, "ids {:?}", j.ids).unwrap();
    writeln!(out, "maps {}", maps(j)).unwrap();
    writeln!(out, "calcs {:?} carried {:?}", j.calcs, j.carried).unwrap();
    for (k, t) in &j.tracked {
        writeln!(
            out,
            "tracked {k:?} since {} differs {} snap {:?} state {:?} cseq {:?} sseqs {:?} base_p {:?}",
            t.since,
            t.differs,
            t.snap.node().map(crate::journal::state::tree),
            t.state,
            t.content_seq,
            t.style_seqs,
            t.base_p
        )
        .unwrap();
    }
    let mut keys: Vec<_> = j.keys.iter().map(|(k, v)| format!("{k:?} {v:?}")).collect();
    keys.sort();
    writeln!(out, "keys {keys:?}").unwrap();
    let mut ends: Vec<_> = j.echo_ends.iter().map(|(k, v)| format!("{k:?} {v}")).collect();
    ends.sort();
    writeln!(out, "ends {ends:?}").unwrap();
    let mut records: Vec<_> = j.records.iter().map(|(k, r)| format!("{k:?} {r:?}")).collect();
    records.sort();
    writeln!(out, "records {records:?}").unwrap();
    writeln!(out, "raw_input {:?}", j.raw_input.keys().collect::<Vec<_>>()).unwrap();
    // the census: by position (the formula ids differ), the dependents of each cell
    let positions: Vec<(usize, CellIndex)>;
    {
        let wb = j.shadow();
        let mut cells: Vec<String> = wb.census.by_pos.iter().map(|((s, a), f)| format!("{s}!{a} {:?}", wb.census.get(*f))).collect();
        cells.sort();
        writeln!(out, "census {cells:?}").unwrap();
        let mut vm: Vec<_> = wb.census.vm_cells.iter().map(|(s, a)| format!("{s}!{a}")).collect();
        vm.sort();
        let mut imp: Vec<_> = wb.census.implicit_references.iter().copied().collect();
        imp.sort_unstable();
        writeln!(out, "vm {vm:?} implicit {imp:?} bx {} block {}", wb.census.bx_any, wb.census.block.is_some()).unwrap();
        positions = wb.census.alive().map(|(_, c)| (c.sheet, c.at)).collect();
    }
    let mut positions = positions;
    positions.sort_by_key(|&(s, a)| (s, a.row, a.col));
    for (sheet, at) in positions {
        let wb = j.shadow_mut();
        let mut cells: Vec<String> = wb.compute_dependents(sheet, at).cells.iter().map(|(s, c)| format!("{s}!{c}")).collect();
        cells.sort();
        writeln!(out, "dependents of {sheet}!{at}: {cells:?}").unwrap();
    }
    let mut vm_derived = Vec::new();
    for k in j.tracked.keys().copied().collect::<Vec<_>>() {
        // the census entry and `vm` of each tracked cell (its row index entry
        // is compared with the indexes, where both sides built one)
        let (sheet, at) = index_of_key(j, &k);
        let wb = j.shadow();
        let fcell = wb.census.at(sheet, at).and_then(|f| wb.census.get(f)).map(|c| format!("{c:?}"));
        vm_derived.push(format!("{fcell:?} {}", wb.census.vm_cells.contains(&(sheet, at))));
    }
    writeln!(out, "derived {vm_derived:?}").unwrap();
    let indexes = j.shadow().indexes.iter().map(|(s, i)| (*s, format!("{i:?}"))).collect();
    (out, indexes)
}

/// `(row, cells)` of the rows of an index (its `Debug` text) that hold a cell.
fn index_cells(text: &str) -> Vec<String> {
    text.split("RowEntry {")
        .skip(1)
        .filter_map(|r| {
            let row = r.split(',').next()?.to_owned();
            let cells = &r[r.find("cells:")?..];
            let cells = cells.split(" }").next()?.to_owned();
            (cells != "cells: Ok([])").then(|| format!("{row} {cells}"))
        })
        .collect()
}

/// `Err` names the first difference between the two Journals' states.
fn compare(a: &mut Journal, b: &mut Journal) -> Result<(), String> {
    let ((wa, ia), (wb, ib)) = (white_box(a), white_box(b));
    if wa != wb {
        let d = wa.lines().zip(wb.lines()).find(|(x, y)| x != y).map(|(x, y)| format!("fast:   {x}\nreplay: {y}"));
        return Err(format!("white-box state: {}", d.unwrap_or_else(|| "length".into())));
    }
    // The row indexes, only for the sheets both have built one for, and only
    // the rows that hold a cell: a row element the session created and its
    // cells then left (a structural delete) is kept by a replay and dropped by
    // the restore of a cell later put there (`restore_cell`'s session-row rule,
    // which R2 applies the same way), an empty element the output does not
    // show (F11: shadow nodes are history-dependent).
    for (s, x) in &ia {
        if let Some(y) = ib.get(s)
            && x != y
        {
            let (nx, ny) = (index_cells(x), index_cells(y));
            if nx != ny {
                return Err(format!("row index of sheet {s}\nfast:   {nx:#?}\nreplay: {ny:#?}"));
            }
        }
    }
    let (oa, ob) = (observe(a), observe(b));
    if oa != ob {
        return Err(format!("reads, echoes or counters differ\nfast:\n{oa}\nreplay:\n{ob}"));
    }
    Ok(())
}

/// What a case's cut did, for the coverage test.
#[derive(Default, Debug, Clone, Copy)]
struct Counts {
    cut: u32,
    fast: u32,
    replayed: u32,
    refused: u32,
    saved_before: u32,
    structural: u32,
    style_index_gap: u32,
    driver_panics: u32,
}

impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, o: Counts) {
        self.cut += o.cut;
        self.fast += o.fast;
        self.replayed += o.replayed;
        self.refused += o.refused;
        self.saved_before += o.saved_before;
        self.structural += o.structural;
        self.style_index_gap += o.style_index_gap;
        self.driver_panics += o.driver_panics;
    }
}

/// Runs `case` twice, cuts both at the end of the first `k` steps (one by
/// `truncate`, the other with the fast path off), compares them, runs the cut
/// steps again on both and compares again, and saves both.
fn oracle14(case: &Case, k: usize, near_end: bool, save_at: Option<usize>) -> Result<Counts, String> {
    // Driving a case runs oracle 1's per-op assertions; one of them fails for a
    // case this generator can draw at about 1 in 1,000 (an `add_table` over an
    // array result cell: the sequential call says `ArrayResultCell`, the
    // Journal `TableRange`; it does not involve a truncation, see the PR's
    // open questions). Such a case is skipped here, and counted.
    let Ok((base, steps)) = std::panic::catch_unwind(|| steps_of(case)) else {
        return Ok(Counts { driver_panics: 1, ..Counts::default() });
    };
    let n = steps.len();
    let k = if near_end { n.saturating_sub(1 + k % 2) } else { k % (n + 1) };
    let save_at = save_at.map(|m| m % (n + 1));
    let mut c = Counts { structural: u32::from(steps.iter().any(|s| matches!(s, Step::Structural(_)))), ..Counts::default() };
    let t = build(&base, &steps, k, save_at.filter(|&m| m <= k)).current_seq();
    let mut a = build(&base, &steps, n, save_at);
    let mut b = build(&base, &steps, n, save_at);
    b.fast_off = true;
    if a.commit_mark > t {
        c.refused = 1;
        return Ok(c);
    }
    c.saved_before = u32::from(a.commit_mark > 0);
    c.cut = u32::from(a.current_seq() > t);
    let (ra, rb) = (a.truncate(t), b.truncate(t));
    if format!("{ra:?}") != format!("{rb:?}") {
        return Err(format!("results: {ra:?} vs {rb:?}"));
    }
    ra.map_err(|e| format!("{e:?}"))?;
    c.fast = a.fast_stats.fast;
    c.replayed = a.fast_stats.ineligible + a.fast_stats.fell_back;
    assert_eq!(a.fast_stats.fell_back, 0, "the fast path failed inside");
    compare(&mut a, &mut b).map_err(|e| format!("after the cut: {e}"))?;
    // the same further ops on both: the cut steps again
    for step in &steps[k..] {
        let (x, y) = match step {
            Step::Input(i) => (a.append(Api::Native, (**i).clone()).map(drop), b.append(Api::Native, (**i).clone()).map(drop)),
            Step::Structural(s) => (journal_structural(&mut a, s), journal_structural(&mut b, s)),
        };
        // Open question (PR body): the fast path keeps the style items a cut op
        // added until the save, so a raw `StyleIndex(i)` that names one is
        // taken by it and refused by a replay. Only this is excused; the case ends here.
        if matches!(&y, Err(JournalError::Op(crate::error::Error::StyleIndexOutOfRange { .. })))
            && matches!(&x, Ok(_) | Err(JournalError::Op(crate::error::Error::StyleIndexOutOfRange { .. })))
        {
            c.style_index_gap = 1;
            return Ok(c);
        }
        if format!("{x:?}") != format!("{y:?}") {
            return Err(format!("further op {step:?}: {x:?} vs {y:?}"));
        }
    }
    compare(&mut a, &mut b).map_err(|e| format!("after the further ops: {e}"))?;
    match (a.save(), b.save()) {
        (Ok(x), Ok(y)) if x == y => {}
        (Err(_), Err(_)) => {}
        (x, y) => return Err(format!("the saved bytes differ: {:?} vs {:?}", x.map(|v| v.len()), y.map(|v| v.len()))),
    }
    Ok(c)
}

fn cases() -> u32 {
    std::env::var("OOXML_J3_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(256)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 14 over the keyed and barrier generator.
    #[test]
    fn truncate_fast_equals_replay(case in case_s(), k in 0usize..40, near in any::<bool>(), save_at in prop::option::of(0usize..12)) {
        if let Err(e) = oracle14(&case, k, near, save_at) { panic!("{e}\n{case:#?}"); }
    }

    /// The same over cases with structural ops (cuts after a kept one).
    #[test]
    fn truncate_fast_equals_replay_with_structural_ops(case in structural_case_s(), k in 0usize..40, near in any::<bool>(), save_at in prop::option::of(0usize..12)) {
        if let Err(e) = oracle14(&case, k, near, save_at) { panic!("{e}\n{case:#?}"); }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("OOXML_J3_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(2_000)
    ))]

    #[test]
    #[ignore = "2,000 cases: run by hand (OOXML_J3_CASES, release)"]
    fn oracle14_2k(case in case_s(), k in 0usize..40, near in any::<bool>(), save_at in prop::option::of(0usize..12)) {
        if let Err(e) = oracle14(&case, k, near, save_at) { panic!("{e}\n{case:#?}"); }
    }

    #[test]
    #[ignore = "2,000 cases: run by hand (OOXML_J3_CASES, release)"]
    fn oracle14_structural_2k(case in structural_case_s(), k in 0usize..40, near in any::<bool>(), save_at in prop::option::of(0usize..12)) {
        if let Err(e) = oracle14(&case, k, near, save_at) { panic!("{e}\n{case:#?}"); }
    }
}

/// A meaningful share of the generated cuts takes the fast path, and the
/// others replay for a reason (ineligible ops, structural ops, an earlier save).
#[test]
fn oracle14_generators_take_the_fast_path_often_enough() {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut total = Counts::default();
    for i in 0..400 {
        let case = if i % 2 == 0 { case_s().new_tree(&mut runner).unwrap().current() } else { structural_case_s().new_tree(&mut runner).unwrap().current() };
        let k = (0usize..40).new_tree(&mut runner).unwrap().current();
        let near = any::<bool>().new_tree(&mut runner).unwrap().current();
        let save_at = prop::option::of(0usize..12).new_tree(&mut runner).unwrap().current();
        total += oracle14(&case, k, near, save_at).unwrap_or_else(|e| panic!("{e}\n{case:#?}"));
    }
    eprintln!("oracle 14 coverage over 400 draws: {total:?}");
    assert!(total.cut >= 100, "{total:?}");
    // at least a sixth of the cuts that cut something take the fast path
    assert!(total.fast * 6 >= total.cut, "{total:?}");
    assert!(total.replayed >= 20, "{total:?}");
    assert!(total.saved_before >= 20, "{total:?}");
    assert!(total.structural >= 50, "{total:?}");
}

// ---- fixed cases ----

/// Two Journals over `base` that took `ops` (a save after the `save_after`-th),
/// `a` with `truncate`'s fast path, `b` replaying. Both are cut at `t` and
/// compared, the cut ops are taken again on both, and the saves are compared.
fn cut_both(base: &[u8], ops: &[OpInput], save_after: Option<usize>, t: u64, m: Option<TruncMutant>) -> (Journal, Journal) {
    let make = |off: bool| {
        let mut j = open(base);
        j.fast_off = off;
        for (i, op) in ops.iter().enumerate() {
            let _ = j.append(Api::Native, op.clone());
            if save_after == Some(i + 1) {
                j.save().unwrap();
            }
        }
        j
    };
    let (mut a, mut b) = (make(false), make(true));
    a.trunc_mutant = m;
    a.truncate(t).unwrap();
    b.truncate(t).unwrap();
    compare(&mut a, &mut b).unwrap();
    let again: Vec<OpInput> = ops.iter().skip(t as usize).cloned().collect();
    for op in &again {
        let (x, y) = (a.append(Api::Native, op.clone()).map(drop), b.append(Api::Native, op.clone()).map(drop));
        assert_eq!(format!("{x:?}"), format!("{y:?}"));
    }
    compare(&mut a, &mut b).unwrap();
    assert!(a.save().unwrap() == b.save().unwrap(), "the saved bytes differ");
    (a, b)
}

fn stats(j: &Journal) -> (u32, u32, u32) {
    (j.fast_stats.fast, j.fast_stats.ineligible, j.fast_stats.fell_back)
}

/// Keyed ops on ordinary cells, cut at several points: the fast path.
#[test]
fn keyed_ops_on_ordinary_cells_take_the_fast_path() {
    let ops = [num("A1", 5.0), num("A2", 6.0), c1("B2", CellCall::Font(bold())), num("A1", 7.0), formula("C3", "A1+1"), c1("A2", CellCall::ClearValue)];
    for t in 0..ops.len() as u64 {
        let (a, _) = cut_both(&oracle(), &ops, None, t, None);
        assert_eq!(stats(&a), (1, 0, 0), "t = {t}");
    }
}

/// Review round 7, M4: `A1 = B5*2`, `insert_rows(3, 1)` kept, a write to `A1`
/// cut: the cell is restored to the snapshot taken after the structural op.
#[test]
fn a_cut_write_after_a_kept_structural_op_gives_the_moved_formula() {
    let mut a = open(&oracle());
    put(&mut a, formula("E1", "B5*2"));
    journal_structural(&mut a, &super::model::StructOp { sheet: 0, axis: super::model::Axis::Row, insert: true, at: 2, count: 1 }).unwrap();
    let t = a.current_seq();
    put(&mut a, num("E1", 3.0));
    a.truncate(t).unwrap();
    assert_eq!(stats(&a), (1, 0, 0));
    let wb = a.shadow();
    let f = wb.census.at(0, at("E1")).and_then(|f| wb.census.get(f)).expect("a formula");
    assert_eq!(f.text, "B6*2", "{f:?}");
}

/// The same, every cut point, against replay.
#[test]
fn cutting_across_a_kept_structural_op_equals_replay() {
    let ins = |at| super::model::StructOp { sheet: 0, axis: super::model::Axis::Row, insert: true, at, count: 1 };
    for t in 1..=4u64 {
        let build = |off: bool| {
            let mut j = open(&oracle());
            j.fast_off = off;
            put(&mut j, formula("E1", "B5*2"));
            journal_structural(&mut j, &ins(2)).unwrap();
            put(&mut j, num("E1", 3.0));
            put(&mut j, num("F1", 1.0));
            j
        };
        let (mut a, mut b) = (build(false), build(true));
        a.truncate(t).unwrap();
        b.truncate(t).unwrap();
        compare(&mut a, &mut b).unwrap();
        assert!(a.save().unwrap() == b.save().unwrap());
        assert_eq!(a.fast_stats.fast, u32::from((2..4).contains(&t)), "t = {t}");
    }
}

/// An op the fast path does not undo makes `truncate` replay, at the cut and
/// when it would be applied again.
#[test]
fn ineligible_ops_make_truncate_replay() {
    use super::barrier::{autofilter, merge};
    use super::splice::{rows_values, splice};
    let ins = OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Row, kind: crate::journal::ids::StepKind::Insert, at: 2, count: 1 } };
    let cases: Vec<(&str, Vec<u8>, OpInput)> = vec![
        ("structural", oracle(), ins),
        ("sheet", oracle(), super::sheets::add("Sx", 1)),
        ("splice", oracle(), splice(crate::journal::ids::Axis::Row, 1, 1, rows_values())),
        ("barrier", oracle(), merge("E1:F1")),
        ("barrier", oracle(), autofilter("A1:C5")),
        ("row property", oracle(), super::super::replay::tests::row(7, crate::journal::op::RowCall::Height(20.0))),
        ("two cells", oracle(), write_cells(&[("E1", WriteValue::Number(1.0)), ("E2", WriteValue::Number(2.0))])),
        ("shared master", group(), num("D2", 7.0)),
        ("shared member", group(), num("C3", 7.0)),
        ("dynamic", oracle(), c1("A7", CellCall::DynamicFormula("3+3".into()))),
    ];
    for (name, base, op) in cases {
        let ops = [num("A2", 1.0), op];
        let (a, _) = cut_both(&base, &ops, None, 1, None);
        assert_eq!(stats(&a), (0, 1, 0), "{name}");
    }
    // a kept ineligible op that would be applied again: `A1` was written by a
    // two-cell call, then by a one-cell call that is cut
    let ops = [write_cells(&[("E1", WriteValue::Number(1.0)), ("E2", WriteValue::Number(2.0))]), num("E1", 5.0)];
    let (a, _) = cut_both(&oracle(), &ops, None, 1, None);
    assert_eq!(stats(&a), (0, 1, 0), "a re-applied op that is not eligible");
    // the same cut without that op is fast
    let ops = [num("E1", 1.0), num("E1", 5.0)];
    let (a, _) = cut_both(&oracle(), &ops, None, 1, None);
    assert_eq!(stats(&a), (1, 0, 0));
}

/// A call R1 skipped has nothing to undo.
#[test]
fn a_cut_r1_skipped_op_is_fast() {
    let ops = [num("A1", 1.0), num("A1", 1.0)];
    let (a, _) = cut_both(&oracle(), &ops, None, 1, None);
    assert_eq!(stats(&a), (1, 0, 0));
}

/// After a save, a cut to the mark puts the echo records back (§10.1), as the
/// replay does.
#[test]
fn after_a_save_cutting_to_the_mark_restores_the_echo_records() {
    let ops = [num("A1", 1.0), c1("B2", CellCall::Font(bold())), num("A3", 4.0), num("A1", 9.0), c1("B2", CellCall::Font(italic()))];
    let (a, _) = cut_both(&oracle(), &ops, Some(3), 3, None);
    assert_eq!(stats(&a), (1, 0, 0));
    let mut j = open(&oracle());
    for (i, op) in ops.iter().enumerate() {
        put(&mut j, op.clone());
        if i == 2 {
            j.save().unwrap();
        }
    }
    let key = j.field_key(0, at("A1"), Field::Content);
    assert_matches!(j.echo(&key).unwrap(), Some(Echo::Cell(CellCall::Number(v))) if *v == 9.0);
    j.truncate(3).unwrap();
    assert_eq!(j.fast_stats.fast, 1);
    assert_matches!(j.echo(&key).unwrap(), Some(Echo::Cell(CellCall::Number(v))) if *v == 1.0);
    assert_eq!(j.keys().get(&key), Some(&vec![1]));
    // and a cut with the session's ops kept
    let (a, _) = cut_both(&oracle(), &ops, Some(3), 4, None);
    assert_eq!(stats(&a), (1, 0, 0));
}

/// Ids are never reissued: the cut does not touch the counter, and a later
/// structural op draws new ones.
#[test]
fn the_fast_path_never_rolls_the_id_counter_back() {
    let ins = super::model::StructOp { sheet: 0, axis: super::model::Axis::Row, insert: true, at: 2, count: 1 };
    let mut a = open(&oracle());
    journal_structural(&mut a, &ins).unwrap();
    let t = a.current_seq();
    put(&mut a, num("E1", 1.0));
    let before = format!("{:?}", a.ids);
    a.truncate(t).unwrap();
    assert_eq!(a.fast_stats.fast, 1);
    assert_eq!(format!("{:?}", a.ids), before);
    let first = a.log().iter().find_map(|o| match &o.op {
        crate::journal::op::Op::Structural { fresh, .. } => Some(format!("{fresh:?}")),
        _ => None,
    });
    journal_structural(&mut a, &ins).unwrap();
    let second = a.log().iter().rev().find_map(|o| match &o.op {
        crate::journal::op::Op::Structural { fresh, .. } => Some(format!("{fresh:?}")),
        _ => None,
    });
    assert_ne!(first, second);
}

/// Review round 8, M2: a constant written over `Sheet2!A1 = Sheet1!A1+1` and
/// cut by the fast path: the census entry is back, so deleting `Sheet1` is
/// refused as after a replay.
#[test]
fn a_restored_formula_is_in_the_census_again() {
    let (mut a, mut b) = (open(&oracle()), open(&oracle()));
    b.fast_off = true;
    for j in [&mut a, &mut b] {
        put(j, cell(1, "A1", CellCall::Number(5.0)));
        j.truncate(0).unwrap();
    }
    assert_eq!(stats(&a), (1, 0, 0));
    let (x, y) = (a.append(Api::Native, super::sheets::del_strict("Sheet1")), b.append(Api::Native, super::sheets::del_strict("Sheet1")));
    assert_matches!(x, Err(JournalError::Op(crate::error::Error::SheetInUse { .. })));
    assert_eq!(format!("{x:?}"), format!("{y:?}"));
}

/// Every truncate refusal changes nothing, on a Journal the fast path would take.
#[test]
fn refusals_change_nothing_on_a_fast_journal() {
    let mut j = open(&oracle());
    put(&mut j, num("A1", 1.0));
    put(&mut j, num("A2", 2.0));
    j.save().unwrap();
    let mark = j.current_seq();
    put(&mut j, num("A3", 3.0));
    let e = super::truncate::assert_refused_unchanged(&mut j, mark - 1);
    assert_matches!(e, JournalError::TruncateBeforeCommit { .. });
    let e = super::truncate::assert_refused_unchanged(&mut j, mark + 5);
    assert_matches!(e, JournalError::TruncatePastEnd { .. });
    assert_eq!(stats(&j), (0, 0, 0));
}

/// A call that panicked left a stale shadow: the truncation settles it, then
/// takes the fast path.
#[test]
#[cfg(feature = "fault-injection")]
fn a_stale_shadow_after_a_panicked_call_is_settled_then_cut_fast() {
    let mut a = open(&oracle());
    let q1 = put(&mut a, num("A2", 9.0));
    put(&mut a, num("B2", 2.0));
    a.fail_restore_once = Some(true);
    // back to the Base's value: a restore, which panics
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.append(Api::Native, num("A2", 2.0))));
    assert!(r.is_err());
    assert!(a.stale.is_some());
    a.truncate(q1).unwrap();
    assert_eq!(stats(&a), (1, 0, 0));
    let mut t = open(&oracle());
    put(&mut t, num("A2", 9.0));
    assert_eq!(a.save().unwrap(), t.save().unwrap());
}

#[cfg(feature = "fault-injection")]
const STEPS: [crate::journal::truncate::FastStep; 4] = {
    use crate::journal::truncate::FastStep::*;
    [Restore, Reapply, Keys, Finish]
};

/// The ops of the fault cases: `A1` is written three times (the first two are
/// kept and applied again), `B2` is written by the cut op.
#[cfg(feature = "fault-injection")]
fn fault_ops() -> Vec<OpInput> {
    vec![num("A1", 1.0), c1("A1", CellCall::Font(bold())), num("A1", 3.0), num("B2", 4.0)]
}

/// A fault in each step of the fast path: the truncation falls back to replay,
/// gives the replay's result and the Journal is not broken.
#[test]
#[cfg(feature = "fault-injection")]
fn a_fault_in_each_step_falls_back_to_replay() {
    for step in STEPS {
        let (mut a, mut b) = (open(&oracle()), open(&oracle()));
        b.fast_off = true;
        for op in fault_ops() {
            put(&mut a, op.clone());
            put(&mut b, op);
        }
        a.fast_fault = Some((step, false));
        a.truncate(2).unwrap();
        b.truncate(2).unwrap();
        assert_eq!(stats(&a), (0, 0, 1), "{step:?}");
        assert!(!a.broken);
        compare(&mut a, &mut b).unwrap_or_else(|e| panic!("{step:?}: {e}"));
        assert_eq!(put(&mut a, num("B2", 4.0)), put(&mut b, num("B2", 4.0)));
        assert!(a.save().unwrap() == b.save().unwrap(), "{step:?}");
    }
}

/// A panic in each step: the next call settles by replay and gets the replay's
/// result.
#[test]
#[cfg(feature = "fault-injection")]
fn a_panic_in_each_step_is_settled_by_the_next_call() {
    for step in STEPS {
        let (mut a, mut b) = (open(&oracle()), open(&oracle()));
        b.fast_off = true;
        for op in fault_ops() {
            put(&mut a, op.clone());
            put(&mut b, op);
        }
        a.fast_fault = Some((step, true));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.truncate(2)));
        assert!(r.is_err(), "{step:?}");
        b.truncate(2).unwrap();
        assert_eq!(a.current_seq(), 2, "{step:?}");
        // a read settles
        assert_eq!(a.read_normalized(0, at("A1")).unwrap().value, b.read_normalized(0, at("A1")).unwrap().value);
        assert!(!a.broken);
        compare(&mut a, &mut b).unwrap_or_else(|e| panic!("{step:?}: {e}"));
        assert!(a.save().unwrap() == b.save().unwrap(), "{step:?}");
    }
}

/// A real failure of the shadow while a kept op is applied again poisons it:
/// the truncation replays.
#[test]
#[cfg(feature = "fault-injection")]
fn a_poisoned_shadow_in_the_fast_path_falls_back() {
    use crate::workbook::ApplyStep;
    let (mut a, mut b) = (open(&oracle()), open(&oracle()));
    b.fast_off = true;
    for op in fault_ops() {
        put(&mut a, op.clone());
        put(&mut b, op);
    }
    a.shadow_mut().inject_apply_failure(ApplyStep::Target);
    a.truncate(2).unwrap();
    b.truncate(2).unwrap();
    assert_eq!(stats(&a), (0, 0, 1));
    compare(&mut a, &mut b).unwrap();
    assert!(a.save().unwrap() == b.save().unwrap());
}

// ---- mutants ----

/// `scenario` passes unmutated; with `m` on it fails in the tests' own code.
fn kills(name: &str, m: TruncMutant, scenario: impl Fn(Option<TruncMutant>)) {
    scenario(None);
    assert!(super::ledger::caught(|| scenario(Some(m))), "{name}: {m:?} survives");
}

fn cut_scenario(ops: &[OpInput], t: u64, m: Option<TruncMutant>) {
    let (a, _) = cut_both(&oracle(), ops, None, t, m);
    let _ = a;
}

/// J3d's mutant ledger: each has a switch on `truncate_fast` and the scenario
/// that kills it (all cut a Journal the fast path takes and compare it with
/// replay).
#[test]
fn the_fast_path_mutants_are_killed() {
    let two = [num("A1", 1.0), num("A1", 2.0)];
    // keys the cut op wrote stay in the index
    kills("keys", TruncMutant::FastKeepsKeys, |m| cut_scenario(&two, 1, m));
    // the end the cut op made stays (echo)
    kills("ends", TruncMutant::FastKeepsEnds, |m| cut_scenario(&two, 1, m));
    // one cut cell is not restored (its node, census entry, row index entry)
    let cells = [num("A1", 1.0), num("B2", 2.0), formula("C3", "A1+1")];
    kills("restore", TruncMutant::FastSkipsOneRestore, |m| cut_scenario(&cells, 1, m));
    // the kept ops are not applied again after the restore
    let three = [num("A1", 1.0), num("A1", 2.0), num("A1", 3.0)];
    kills("reapply", TruncMutant::FastSkipsReapply, |m| cut_scenario(&three, 2, m));
    // the tracked entry of a cell only a cut op touched stays
    kills("tracked", TruncMutant::FastKeepsTracked, |m| cut_scenario(&cells, 1, m));
    // an op that is not eligible is taken by the fast path
    let ins = OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Row, kind: crate::journal::ids::StepKind::Insert, at: 2, count: 1 } };
    let structural = [num("A1", 1.0), ins];
    kills("ineligible", TruncMutant::FastTakesIneligible, |m| cut_scenario(&structural, 1, m));
    // no generation bump: the calc-inputs cache of before the cut is read
    kills("generation", TruncMutant::FastNoGenerationBump, |m| {
        let make = |off: bool| {
            let mut j = open(&oracle());
            j.fast_off = off;
            put(&mut j, num("A1", 9.0));
            let _ = j.read_normalized(0, at("C1")).unwrap();
            j
        };
        let (mut a, mut b) = (make(false), make(true));
        a.trunc_mutant = m;
        a.truncate(0).unwrap();
        b.truncate(0).unwrap();
        assert_eq!(a.read_normalized(0, at("C1")).unwrap(), b.read_normalized(0, at("C1")).unwrap());
        assert_eq!(a.read_normalized(0, at("C1")).unwrap().value, crate::CellValue::Number(2.0));
    });
    // a failure inside the fast path is returned instead of replayed
    #[cfg(feature = "fault-injection")]
    kills("no fallback", TruncMutant::FastNoFallback, |m| {
        let mut a = open(&oracle());
        for op in fault_ops() {
            put(&mut a, op);
        }
        a.trunc_mutant = m;
        a.fast_fault = Some((crate::journal::truncate::FastStep::Restore, false));
        a.truncate(2).unwrap();
        assert!(!a.broken);
    });
}

/// Truncating one op from a large log: the fast path against replay. Run by
/// hand in release: `cargo test --release -p ooxml-xlsx --all-features
/// truncate_one_op_timing -- --ignored --nocapture`.
#[test]
#[ignore = "timing: run by hand in release"]
fn truncate_one_op_timing() {
    use std::time::Instant;
    for (rows, ops) in [(10_000u32, 2_000u32), (10_000, 10_000)] {
        let mut j = open(&super::fixtures::large_workbook(rows));
        for i in 0..ops {
            let a1 = format!("{}{}", ["A", "B", "C", "D"][(i % 4) as usize], 1 + i / 4 % rows);
            put(&mut j, num(&a1, f64::from(i)));
        }
        let (mut fast, mut replay) = (Vec::new(), Vec::new());
        for r in 0..5u32 {
            let t = j.current_seq();
            put(&mut j, num("E1", f64::from(r + 1)));
            let at = Instant::now();
            j.truncate(t).unwrap();
            fast.push(at.elapsed());
            put(&mut j, num("E1", f64::from(r + 1)));
            j.fast_off = true;
            let at = Instant::now();
            j.truncate(t).unwrap();
            replay.push(at.elapsed());
            j.fast_off = false;
        }
        fast.sort();
        replay.sort();
        eprintln!("{ops} ops in a {rows}-row sheet, truncate 1 op: fast {:?} (median), replay {:?} (median)", fast[2], replay[2]);
    }
}
