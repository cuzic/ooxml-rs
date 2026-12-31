//! J3d: `truncate_fast` (ADR-0024 §10.3, Test oracle 14).
//!
//! `truncate` takes the fast path when every cut op is one a cell restore
//! undoes (judged at append, `Fast`), and replays otherwise or when the fast
//! path fails inside. Oracle 14: after a cut by either, the Journals are the
//! same: bytes (the saved output), normalized reads, echoes, and white-box the
//! census, the row indexes, `tracked`, the key index and the ends; then the
//! same further ops give equal results on both. Shared strings and styles are
//! compared through the saved bytes. R4 drops unreferenced shared strings left
//! by a fast cut. A cut that grew a style table replays.

use std::assert_matches;
use std::collections::BTreeMap;
use std::fmt::Write as _;

use proptest::prelude::*;

use super::oracle1::{Case, case_s, structural_case_s};
use super::truncate::{Step, build, observe, open, put, steps_of};
use crate::lib_journal::op::{Field, WriteValue};
use crate::lib_journal::view::Echo;
use super::*;
use crate::journal::replay::{group, maps, oracle};
use crate::lib_journal::truncate::TruncMutant;

/// The two Journals' state, white-box, as text; the row indexes apart (only
/// the sheets both have built one for are compared).
fn white_box(j: &mut Journal) -> (String, BTreeMap<usize, String>) {
    let mut out = String::new();
    for o in j.log() {
        writeln!(out, "log {} {:?} {:?} {} {:?}", o.ts_seq(), o.ts_origin(), o.ts_op(), o.ts_applied(), o.ts_fast()).unwrap();
    }
    writeln!(out, "next {} mark {} epoch {:?} dead_fx {}", j.ts_next_seq(), j.ts_commit_mark(), j.ts_epoch(), j.ts_dead_fx_changed()).unwrap();
    writeln!(out, "ids {:?}", j.ts_ids()).unwrap();
    writeln!(out, "maps {}", maps(j)).unwrap();
    writeln!(out, "calcs {:?} carried {:?}", j.ts_calcs(), j.ts_carried()).unwrap();
    for (k, t) in j.ts_tracked() {
        writeln!(
            out,
            "tracked {k:?} since {} differs {} snap {:?} state {:?} cseq {:?} sseqs {:?} base_p {:?}",
            t.ts_since(),
            t.ts_differs(),
            t.ts_snap().node().map(crate::lib_journal::state::tree),
            t.ts_state(),
            t.ts_content_seq(),
            t.ts_style_seqs(),
            t.ts_base_p()
        )
        .unwrap();
    }
    let mut keys: Vec<_> = j.ts_keys().iter().map(|(k, v)| format!("{k:?} {v:?}")).collect();
    keys.sort();
    writeln!(out, "keys {keys:?}").unwrap();
    let mut ends: Vec<_> = j.ts_echo_ends().iter().map(|(k, v)| format!("{k:?} {v}")).collect();
    ends.sort();
    writeln!(out, "ends {ends:?}").unwrap();
    let mut records: Vec<_> = j.ts_records().iter().map(|(k, r)| format!("{k:?} {r:?}")).collect();
    records.sort();
    writeln!(out, "records {records:?}").unwrap();
    writeln!(out, "raw_input {:?}", j.ts_raw_input().keys().collect::<Vec<_>>()).unwrap();
    // the census: by position (the formula ids differ), the dependents of each cell
    let positions: Vec<(usize, CellIndex)>;
    {
        let wb = j.shadow();
        let mut cells: Vec<String> = wb.ts_census().ts_by_pos().iter().map(|((s, a), f)| format!("{s}!{a} {:?}", wb.ts_census().get(*f))).collect();
        cells.sort();
        writeln!(out, "census {cells:?}").unwrap();
        let mut vm: Vec<_> = wb.ts_census().ts_vm_cells().iter().map(|(s, a)| format!("{s}!{a}")).collect();
        vm.sort();
        let mut imp: Vec<_> = wb.ts_census().ts_implicit_references().iter().copied().collect();
        imp.sort_unstable();
        writeln!(out, "vm {vm:?} implicit {imp:?} bx {} block {}", wb.ts_census().ts_bx_any(), wb.ts_census().ts_block().is_some()).unwrap();
        positions = wb.ts_census().alive().map(|(_, c)| (c.ts_sheet(), c.ts_at())).collect();
    }
    let mut positions = positions;
    positions.sort_by_key(|&(s, a)| (s, a.row, a.col));
    for (sheet, at) in positions {
        let wb = j.shadow_mut();
        let mut cells: Vec<String> = wb.compute_dependents(sheet, at).ts_cells().iter().map(|(s, c)| format!("{s}!{c}")).collect();
        cells.sort();
        writeln!(out, "dependents of {sheet}!{at}: {cells:?}").unwrap();
    }
    let mut vm_derived = Vec::new();
    for k in j.ts_tracked().keys().copied().collect::<Vec<_>>() {
        // the census entry and `vm` of each tracked cell (its row index entry
        // is compared with the indexes, where both sides built one)
        let (sheet, at) = index_of_key(j, &k);
        let wb = j.shadow();
        let fcell = wb.ts_census().at(sheet, at).and_then(|f| wb.ts_census().get(f)).map(|c| format!("{c:?}"));
        vm_derived.push(format!("{fcell:?} {}", wb.ts_census().ts_vm_cells().contains(&(sheet, at))));
    }
    writeln!(out, "derived {vm_derived:?}").unwrap();
    // which parts a save would write again (PR #302 M1: a cut that leaves a
    // sheet dirty changes the bytes)
    let parts: Vec<String> = j.shadow().ts_sheets().iter().filter_map(|e| e.ts_part().clone()).collect();
    let mut dirty = Vec::new();
    for part in parts {
        let d = j.shadow_mut().ts_pkg_mut().xml_part(&part).is_ok_and(|d| d.is_dirty());
        dirty.push(format!("{part}:{d}"));
    }
    writeln!(out, "dirty {dirty:?}").unwrap();
    let indexes = j.shadow().ts_indexes().iter().map(|(s, i)| (*s, format!("{i:?}"))).collect();
    (out, indexes)
}

/// `Err` names the first difference between the two Journals' states.
fn compare(a: &mut Journal, b: &mut Journal) -> Result<(), String> {
    let ((wa, ia), (wb, ib)) = (white_box(a), white_box(b));
    if wa != wb {
        let d = wa.lines().zip(wb.lines()).find(|(x, y)| x != y).map(|(x, y)| format!("fast:   {x}\nreplay: {y}"));
        return Err(format!("white-box state: {}", d.unwrap_or_else(|| "length".into())));
    }
    // The row indexes, whole (PR #302 M2: an empty session row counts), for
    // the sheets both have built one for.
    for (s, x) in &ia {
        if let Some(y) = ib.get(s)
            && x != y
        {
            return Err(format!("row index of sheet {s}\nfast:   {x}\nreplay: {y}"));
        }
    }
    let (oa, ob) = (observe(a), observe(b));
    if oa != ob {
        return Err(format!("reads, echoes or counters differ\nfast:\n{oa}\nreplay:\n{ob}"));
    }
    Ok(())
}

thread_local! {
    /// A mutant the fast cuts of `oracle14` run under (the tests that show the
    /// oracle kills it).
    static ORACLE_MUTANT: std::cell::Cell<(Option<TruncMutant>, Option<crate::mutant_hooks::Hook>)> = const { std::cell::Cell::new((None, None)) };
}

/// `j.truncate(t)` under the thread's oracle mutant.
fn mutated_truncate(j: &mut Journal, t: u64) -> Result<(), JournalError> {
    let (m, hook) = ORACLE_MUTANT.get();
    *j.ts_trunc_mutant_mut() = m;
    let _g = hook.map(crate::mutant_hooks::Guard::set);
    j.truncate(t)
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
    immediate_saves: u32,
    immediate_fast_saves: u32,
}

impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, o: Counts) {
        self.cut += o.cut;
        self.fast += o.fast;
        self.replayed += o.replayed;
        self.refused += o.refused;
        self.saved_before += o.saved_before;
        self.structural += o.structural;
        self.immediate_saves += o.immediate_saves;
        self.immediate_fast_saves += o.immediate_fast_saves;
    }
}

fn compare_saved_bytes(a: Result<Vec<u8>, JournalError>, b: Result<Vec<u8>, JournalError>) -> Result<bool, String> {
    match (a, b) {
        (Ok(a), Ok(b)) if a == b => Ok(true),
        (Err(a), Err(b)) if format!("{a:?}") == format!("{b:?}") => Ok(false),
        (a, b) => Err(format!("saved bytes or errors differ: {:?} vs {:?}", a.map(|v| v.len()), b.map(|v| v.len()))),
    }
}

#[test]
fn save_comparison_distinguishes_errors_from_successful_bytes() {
    assert_matches!(compare_saved_bytes(Ok(vec![1]), Ok(vec![1])), Ok(true));
    assert_matches!(
        compare_saved_bytes(Err(JournalError::Broken { at: 1 }), Err(JournalError::Broken { at: 1 })),
        Ok(false)
    );
    assert!(compare_saved_bytes(Err(JournalError::Broken { at: 1 }), Err(JournalError::Broken { at: 2 })).is_err());
}

/// Runs `case` twice, cuts both at the end of the first `k` steps (one by
/// `truncate`, the other with the fast path off), compares them, runs the cut
/// steps again on both and compares again, and saves both.
fn oracle14(case: &Case, k: usize, near_end: bool, save_at: Option<usize>, ragged: bool) -> Result<Counts, String> {
    let (base, steps) = steps_of(case);
    let base = if ragged { ragged_base(&base) } else { base };
    oracle14_on(&base, &steps, k, near_end, save_at)
}

/// Oracle 14 over a Base and the steps taken on it.
fn oracle14_on(base: &[u8], steps: &[Step], k: usize, near_end: bool, save_at: Option<usize>) -> Result<Counts, String> {
    let _twins = crate::comments::threads::StateGuids::on();
    let base = base.to_vec();
    let n = steps.len();
    let k = if near_end { n.saturating_sub(1 + k % 2) } else { k % (n + 1) };
    let save_at = save_at.map(|m| m % (n + 1));
    let mut c = Counts { structural: u32::from(steps.iter().any(|s| matches!(s, Step::Structural(_)))), ..Counts::default() };
    let t = build(&base, steps, k, save_at.filter(|&m| m <= k)).current_seq();
    let mut a = build(&base, steps, n, save_at);
    let mut b = build(&base, steps, n, save_at);
    *b.ts_fast_off_mut() = true;
    if a.ts_commit_mark() > t {
        c.refused = 1;
        return Ok(c);
    }
    c.saved_before = u32::from(a.ts_commit_mark() > 0);
    c.cut = u32::from(a.current_seq() > t);
    let (ra, rb) = (mutated_truncate(&mut a, t), b.truncate(t));
    if format!("{ra:?}") != format!("{rb:?}") {
        return Err(format!("results: {ra:?} vs {rb:?}"));
    }
    ra.map_err(|e| format!("{e:?}"))?;
    c.fast = a.ts_fast_stats().ts_fast();
    c.replayed = a.ts_fast_stats().ts_ineligible() + a.ts_fast_stats().ts_fell_back();
    assert_eq!(a.ts_fast_stats().ts_fell_back(), 0, "the fast path failed inside");
    compare(&mut a, &mut b).map_err(|e| format!("after the cut: {e}"))?;
    // saved right after the cut, on both sides (further ops would overwrite
    // what a stale dirty flag or an empty row changed), on Journals of their
    // own so that the further ops below still run on unsaved ones (M3)
    {
        let mut a2 = build(&base, steps, n, save_at);
        let mut b2 = build(&base, steps, n, save_at);
        *b2.ts_fast_off_mut() = true;
        mutated_truncate(&mut a2, t).map_err(|e| format!("{e:?}"))?;
        b2.truncate(t).map_err(|e| format!("{e:?}"))?;
        let saved = compare_saved_bytes(a2.save(), b2.save()).map_err(|e| format!("immediately after the cut: {e}"))?;
        c.immediate_saves = u32::from(saved);
        c.immediate_fast_saves = u32::from(saved && a2.ts_fast_stats().ts_fast() > 0);
    }
    // the same further ops on both: the cut steps again
    for step in &steps[k..] {
        let (x, y) = match step {
            Step::Input(i) => (a.append(Api::Native, (**i).clone()).map(drop), b.append(Api::Native, (**i).clone()).map(drop)),
            Step::Structural(s) => (journal_structural(&mut a, s), journal_structural(&mut b, s)),
        };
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
    crate::journal::case_count("OOXML_J3_CASES", 256)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 14 over the keyed and barrier generator.
    #[test]
    fn truncate_fast_equals_replay(case in case_s(), k in 0usize..40, near in any::<bool>(), save_at in prop::option::of(0usize..12), ragged in any::<bool>()) {
        if let Err(e) = oracle14(&case, k, near, save_at, ragged) { panic!("{e}\n{case:#?}"); }
    }

    /// The same over cases with structural ops (cuts after a kept one).
    #[test]
    fn truncate_fast_equals_replay_with_structural_ops(case in structural_case_s(), k in 0usize..40, near in any::<bool>(), save_at in prop::option::of(0usize..12), ragged in any::<bool>()) {
        if let Err(e) = oracle14(&case, k, near, save_at, ragged) { panic!("{e}\n{case:#?}"); }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("OOXML_J3_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(2_000)
    ))]

    #[test]
    #[ignore = "2,000 cases: run by hand (OOXML_J3_CASES, release)"]
    fn oracle14_2k(case in case_s(), k in 0usize..40, near in any::<bool>(), save_at in prop::option::of(0usize..12), ragged in any::<bool>()) {
        if let Err(e) = oracle14(&case, k, near, save_at, ragged) { panic!("{e}\n{case:#?}"); }
    }

    #[test]
    #[ignore = "2,000 cases: run by hand (OOXML_J3_CASES, release)"]
    fn oracle14_ragged_2k(steps in ragged_steps_s().prop_map(|s| accepted_only(&ragged_keyed_base(), s)), k in 0usize..12, near in any::<bool>(), save_at in prop::option::of(0usize..10)) {
        if let Err(e) = oracle14_on(&ragged_keyed_base(), &steps, k, near, save_at) { panic!("{e}\n{steps:#?}"); }
    }

    #[test]
    #[ignore = "2,000 cases: run by hand (OOXML_J3_CASES, release)"]
    fn oracle14_structural_2k(case in structural_case_s(), k in 0usize..40, near in any::<bool>(), save_at in prop::option::of(0usize..12), ragged in any::<bool>()) {
        if let Err(e) = oracle14(&case, k, near, save_at, ragged) { panic!("{e}\n{case:#?}"); }
    }
}

/// A meaningful share of the generated cuts takes the fast path, and the
/// others replay for a reason (ineligible ops, structural ops, an earlier save).
#[test]
fn oracle14_generators_take_the_fast_path_often_enough() {
    if crate::journal::skip_in_pr("oracle14_generators_take_the_fast_path_often_enough") {
        return;
    }
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut total = Counts::default();
    for i in 0..400 {
        let case = if i % 2 == 0 { case_s().new_tree(&mut runner).unwrap().current() } else { structural_case_s().new_tree(&mut runner).unwrap().current() };
        let k = (0usize..40).new_tree(&mut runner).unwrap().current();
        let near = any::<bool>().new_tree(&mut runner).unwrap().current();
        let save_at = prop::option::of(0usize..12).new_tree(&mut runner).unwrap().current();
        let ragged = any::<bool>().new_tree(&mut runner).unwrap().current();
        total += oracle14(&case, k, near, save_at, ragged).unwrap_or_else(|e| panic!("{e}\n{case:#?}"));
    }
    eprintln!("oracle 14 coverage over 400 draws: {total:?}");
    assert!(total.cut >= 100, "{total:?}");
    // at least a ninth of the cuts that cut something take the fast path. The
    // stream is deterministic but depends on the feature set (fault-injection
    // is a cfg in the generators): CI runs `cargo test --workspace
    // --all-features` and draws 36 fast of 291 cuts (12.4%); without features
    // the same stream draws 45 of 298 (15.1%). origin/main drew 47 of 286
    // (16.4%) under --all-features, and so does this tree with the DispTable
    // arm of `keyed_op_s` removed: the arm shifted the stream, the fast path
    // itself did not regress. Reproduce:
    // `cargo test -p ooxml-xlsx --lib --all-features oracle14_generators -- --nocapture`
    assert!(total.fast * 9 >= total.cut, "{total:?}");
    assert!(total.replayed >= 20, "{total:?}");
    assert!(total.immediate_saves >= 200, "{total:?}");
    assert!(total.immediate_fast_saves >= 25, "{total:?}");
    assert!(total.saved_before >= 20, "{total:?}");
    assert!(total.structural >= 50, "{total:?}");
}

/// `base` with its first sheet's formatting made ragged (single quotes, a
/// space before `/>`, empty rows at the end), so that nodes are not in the
/// canonical form a re-render would give them: a stale dirty flag then shows
/// in the saved bytes (PR #302 M1/M3).
fn ragged_base(base: &[u8]) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut z = zip::ZipArchive::new(Cursor::new(base)).expect("a package");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("an entry");
        let name = f.name().expect("a name").into_owned();
        let mut body = Vec::new();
        f.read_to_end(&mut body).expect("bytes");
        if name == "xl/worksheets/sheet1.xml" {
            let t = String::from_utf8(body).expect("text");
            let t = t.replace("</sheetData>", "<row r='30' /><row r='31' s='1' customFormat='1' /></sheetData>").replace("<sheetData>", "<sheetData >");
            body = t.replace(r#"<row r="6" s="2" customFormat="1"/>"#, "<row r='6'  s='2' customFormat='1' />").into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("zip");
        out.write_all(&body).expect("zip");
    }
    out.finish().expect("zip").into_inner()
}

/// The Base of the keyed generator: containers that are empty or in a form a
/// re-render would change (no canonical text), so that a stale dirty flag or
/// an extra empty row shows in the bytes.
fn ragged_keyed_base() -> Vec<u8> {
    ragged_package(&["<sheetData ><row r='1' ><c r='A1'><v>1</v></c></row><row r='3' /></sheetData>", "<sheetData />"])
}

/// Keyed ops (and a few structural ones) on a small grid of the ragged Base.
fn ragged_steps_s() -> impl Strategy<Value = Vec<Step>> {
    use super::model::{Axis, StructOp};
    let cell_s = (0usize..2, 0usize..2, 1u32..5).prop_map(|(sheet, col, row)| (sheet, format!("{}{row}", ["A", "B"][col])));
    let keyed = (cell_s, 0u8..6, 0u8..30).prop_map(|((sheet, a1), what, v)| {
        let call = match what {
            0 => CellCall::Number(f64::from(v)),
            1 => CellCall::String(format!("s{v}")),
            2 => CellCall::Font(bold()),
            3 => CellCall::ClearValue,
            4 => CellCall::StyleIndex(u32::from(v) % 9),
            _ => CellCall::Formula("A1+1".into()),
        };
        Step::Input(Box::new(cell(sheet, &a1, call)))
    });
    let structural = (0usize..2, any::<bool>(), any::<bool>(), 0u32..4).prop_map(|(sheet, row, insert, at)| {
        Step::Structural(StructOp { sheet, axis: if row { Axis::Row } else { Axis::Col }, insert, at, count: 1 })
    });
    // #923: a column delete drops the plain row it empties, so the plain empty session row M2 needs
    // comes from a row call that sets nothing (`Hidden(false)`), which a later cell write then sees
    let row_call = (0usize..2, 0u32..5).prop_map(|(sheet, row)| {
        Step::Input(Box::new(OpInput::ts_new(sheet, OpKind::Row { row, call: crate::lib_journal::op::RowCall::Hidden(false) })))
    });
    prop::collection::vec(prop_oneof![8 => keyed, 1 => structural, 2 => row_call], 2..10)
}

/// `steps` without the structural ops a Journal refuses (`build` expects the
/// accepted ones); the keyed ones stay, a refusal there is repeated by both sides.
fn accepted_only(base: &[u8], steps: Vec<Step>) -> Vec<Step> {
    let mut j = open(base);
    steps
        .into_iter()
        .filter(|s| match s {
            Step::Input(i) => {
                let _ = j.append(Api::Native, (**i).clone());
                true
            }
            Step::Structural(o) => journal_structural(&mut j, o).is_ok(),
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 14 over a ragged Base and mostly keyed ops: the cut cells share
    /// empty containers, which is where M1 and M2 live.
    #[test]
    fn truncate_fast_equals_replay_on_a_ragged_base(steps in ragged_steps_s().prop_map(|s| accepted_only(&ragged_keyed_base(), s)), k in 0usize..12, near in any::<bool>(), save_at in prop::option::of(0usize..10)) {
        if let Err(e) = oracle14_on(&ragged_keyed_base(), &steps, k, near, save_at) { panic!("{e}\n{steps:#?}"); }
    }
}

/// Oracle 14 kills the M1 and M2 mutants (PR #302 round 1, M3): over
/// deterministic draws, the comparison right after the cut fails with the
/// mutant on and passes with it off.
#[test]
fn oracle14_kills_the_m1_and_m2_mutants() {
    if crate::journal::skip_in_pr("oracle14_kills_the_m1_and_m2_mutants") {
        return;
    }
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;
    let run = |m: Option<TruncMutant>, hook: Option<crate::mutant_hooks::Hook>| -> Option<String> {
        ORACLE_MUTANT.set((m, hook));
        let mut runner = TestRunner::deterministic();
        let mut found = None;
        for _ in 0..1500 {
            let steps = accepted_only(&ragged_keyed_base(), ragged_steps_s().new_tree(&mut runner).unwrap().current());
            let k = (0usize..12).new_tree(&mut runner).unwrap().current();
            let near = any::<bool>().new_tree(&mut runner).unwrap().current();
            let save_at = prop::option::of(0usize..10).new_tree(&mut runner).unwrap().current();
            if let Err(e) = oracle14_on(&ragged_keyed_base(), &steps, k, near, save_at) {
                found = Some(e);
                break;
            }
        }
        ORACLE_MUTANT.set((None, None));
        found
    };
    assert_eq!(run(None, None), None, "the oracle fails unmutated");
    let m1 = run(Some(TruncMutant::FastRestoresOldestFirst), None);
    assert!(m1.is_some(), "M1 (oldest snapshot first) survives oracle 14");
    let m2 = run(None, Some(crate::mutant_hooks::Hook::DropSeenRow));
    assert!(m2.is_some(), "M2 (a seen session row dropped) survives oracle 14");
    eprintln!("M1: {}\nM2: {}", m1.unwrap().lines().next().unwrap_or(""), m2.unwrap().lines().next().unwrap_or(""));
}

// ---- fixed cases ----

/// Two Journals over `base` that took `ops` (a save after the `save_after`-th),
/// `a` with `truncate`'s fast path, `b` replaying. Both are cut at `t` and
/// compared, the cut ops are taken again on both, and the saves are compared.
fn cut_both(base: &[u8], ops: &[OpInput], save_after: Option<usize>, t: u64, m: Option<TruncMutant>) -> (Journal, Journal) {
    let make = |off: bool| {
        let mut j = open(base);
        *j.ts_fast_off_mut() = off;
        for (i, op) in ops.iter().enumerate() {
            let _ = j.append(Api::Native, op.clone());
            if save_after == Some(i + 1) {
                j.save().unwrap();
            }
        }
        j
    };
    let (mut a, mut b) = (make(false), make(true));
    *a.ts_trunc_mutant_mut() = m;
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
    (j.ts_fast_stats().ts_fast(), j.ts_fast_stats().ts_ineligible(), j.ts_fast_stats().ts_fell_back())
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
    let f = wb.ts_census().at(0, at("E1")).and_then(|f| wb.ts_census().get(f)).expect("a formula");
    assert_eq!(f.ts_text(), "B6*2", "{f:?}");
}

/// The same, every cut point, against replay.
#[test]
fn cutting_across_a_kept_structural_op_equals_replay() {
    let ins = |at| super::model::StructOp { sheet: 0, axis: super::model::Axis::Row, insert: true, at, count: 1 };
    for t in 1..=4u64 {
        let build = |off: bool| {
            let mut j = open(&oracle());
            *j.ts_fast_off_mut() = off;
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
        assert_eq!(a.ts_fast_stats().ts_fast(), u32::from((2..4).contains(&t)), "t = {t}");
    }
}

/// An op the fast path does not undo makes `truncate` replay, at the cut and
/// when it would be applied again.
#[test]
fn ineligible_ops_make_truncate_replay() {
    use super::barrier::{autofilter, merge};
    use super::splice::{rows_values, splice};
    let ins = OpInput::ts_new(0, OpKind::Structural { axis: crate::lib_journal::ids::Axis::Row, kind: crate::lib_journal::ids::StepKind::Insert, at: 2, count: 1 });
    let cases: Vec<(&str, Vec<u8>, OpInput)> = vec![
        ("structural", oracle(), ins),
        ("sheet", oracle(), super::sheets::add("Sx", 1)),
        ("splice", oracle(), splice(crate::lib_journal::ids::Axis::Row, 1, 1, rows_values())),
        ("barrier", oracle(), merge("E1:F1")),
        ("barrier", oracle(), autofilter("A1:C5")),
        ("row property", oracle(), super::replay::row(7, crate::lib_journal::op::RowCall::Height(20.0))),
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
    let ops = [num("A1", 1.0), c1("B2", CellCall::Font(bold())), num("A3", 4.0), num("A1", 9.0), c1("A4", CellCall::Font(bold()))];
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
    assert_eq!(j.ts_fast_stats().ts_fast(), 1);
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
    let before = format!("{:?}", a.ts_ids());
    a.truncate(t).unwrap();
    assert_eq!(a.ts_fast_stats().ts_fast(), 1);
    assert_eq!(format!("{:?}", a.ts_ids()), before);
    let first = a.log().iter().find_map(|o| match &o.ts_op() {
        crate::lib_journal::op::Op::Structural { fresh, .. } => Some(format!("{fresh:?}")),
        _ => None,
    });
    journal_structural(&mut a, &ins).unwrap();
    let second = a.log().iter().rev().find_map(|o| match &o.ts_op() {
        crate::lib_journal::op::Op::Structural { fresh, .. } => Some(format!("{fresh:?}")),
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
    *b.ts_fast_off_mut() = true;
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
    *a.ts_fail_restore_once_mut() = Some(true);
    // back to the Base's value: a restore, which panics
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.append(Api::Native, num("A2", 2.0))));
    assert!(r.is_err());
    assert!(a.ts_stale().is_some());
    a.truncate(q1).unwrap();
    assert_eq!(stats(&a), (1, 0, 0));
    let mut t = open(&oracle());
    put(&mut t, num("A2", 9.0));
    assert_eq!(a.save().unwrap(), t.save().unwrap());
}

#[cfg(feature = "fault-injection")]
const STEPS: [crate::lib_journal::truncate::FastStep; 4] = {
    use crate::lib_journal::truncate::FastStep::*;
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
        *b.ts_fast_off_mut() = true;
        for op in fault_ops() {
            put(&mut a, op.clone());
            put(&mut b, op);
        }
        *a.ts_fast_fault_mut() = Some((step, false));
        a.truncate(2).unwrap();
        b.truncate(2).unwrap();
        assert_eq!(stats(&a), (0, 0, 1), "{step:?}");
        assert!(!a.ts_broken());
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
        *b.ts_fast_off_mut() = true;
        for op in fault_ops() {
            put(&mut a, op.clone());
            put(&mut b, op);
        }
        *a.ts_fast_fault_mut() = Some((step, true));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.truncate(2)));
        assert!(r.is_err(), "{step:?}");
        b.truncate(2).unwrap();
        assert_eq!(a.current_seq(), 2, "{step:?}");
        // a read settles
        assert_eq!(a.read_normalized(0, at("A1")).unwrap().ts_value(), b.read_normalized(0, at("A1")).unwrap().ts_value());
        assert!(!a.ts_broken());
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
    *b.ts_fast_off_mut() = true;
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
    let ins = OpInput::ts_new(0, OpKind::Structural { axis: crate::lib_journal::ids::Axis::Row, kind: crate::lib_journal::ids::StepKind::Insert, at: 2, count: 1 });
    let structural = [num("A1", 1.0), ins];
    kills("ineligible", TruncMutant::FastTakesIneligible, |m| cut_scenario(&structural, 1, m));
    // no generation bump: the calc-inputs cache of before the cut is read
    kills("generation", TruncMutant::FastNoGenerationBump, |m| {
        let make = |off: bool| {
            let mut j = open(&oracle());
            *j.ts_fast_off_mut() = off;
            put(&mut j, num("A1", 9.0));
            let _ = j.read_normalized(0, at("C1")).unwrap();
            j
        };
        let (mut a, mut b) = (make(false), make(true));
        *a.ts_trunc_mutant_mut() = m;
        a.truncate(0).unwrap();
        b.truncate(0).unwrap();
        assert_eq!(a.read_normalized(0, at("C1")).unwrap(), b.read_normalized(0, at("C1")).unwrap());
        assert_eq!(*a.read_normalized(0, at("C1")).unwrap().ts_value(), crate::CellValue::Number(2.0));
    });
    // a failure inside the fast path is returned instead of replayed
    #[cfg(feature = "fault-injection")]
    kills("no fallback", TruncMutant::FastNoFallback, |m| {
        let mut a = open(&oracle());
        for op in fault_ops() {
            put(&mut a, op);
        }
        *a.ts_trunc_mutant_mut() = m;
        *a.ts_fast_fault_mut() = Some((crate::lib_journal::truncate::FastStep::Restore, false));
        a.truncate(2).unwrap();
        assert!(!a.ts_broken());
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
            *j.ts_fast_off_mut() = true;
            let at = Instant::now();
            j.truncate(t).unwrap();
            replay.push(at.elapsed());
            *j.ts_fast_off_mut() = false;
        }
        // a cut `set_fill` that created a style item: replays (owner decision 2026-12-03)
        let mut grew = Vec::new();
        for r in 0..5u32 {
            let t = j.current_seq();
            put(&mut j, c1("E1", CellCall::Fill(fill_n(1_000 + r))));
            let at = Instant::now();
            j.truncate(t).unwrap();
            grew.push(at.elapsed());
        }
        fast.sort();
        replay.sort();
        grew.sort();
        eprintln!("{ops} ops in a {rows}-row sheet, truncate 1 op: fast {:?} (median), replay {:?} (median), a cut that grew styles {:?} (median)", fast[2], replay[2], grew[2]);
    }
}

// ---- PR #302 round 1: M1, M2, M3 ----

/// A package with the given worksheet bodies (`Sheet1`, `Sheet2`, ...).
fn ragged_package(bodies: &[&str]) -> Vec<u8> {
    let names = ["Sheet1", "Sheet2", "Sheet3"];
    let sheets: Vec<(&str, String)> = bodies.iter().enumerate().map(|(i, b)| (names[i], (*b).to_owned())).collect();
    super::fixtures::package(&sheets, &[], None, &super::fixtures::custom_styles(false))
}

/// Two Journals over `base` that took `ops`; `a` (fast) and `b` (replay) are
/// cut at `t`, compared, and saved right after the cut: the bytes must be
/// equal. `m` switches a mutant on for the fast cut only.
fn cut_and_save(base: &[u8], ops: &[OpInput], t: u64, m: Option<TruncMutant>, hook: Option<crate::mutant_hooks::Hook>) {
    let make = |off: bool| {
        let mut j = open(base);
        *j.ts_fast_off_mut() = off;
        for op in ops {
            let _ = j.append(Api::Native, op.clone());
        }
        j
    };
    let (mut a, mut b) = (make(false), make(true));
    *a.ts_trunc_mutant_mut() = m;
    {
        let _g = hook.map(crate::mutant_hooks::Guard::set);
        a.truncate(t).unwrap();
    }
    b.truncate(t).unwrap();
    compare(&mut a, &mut b).unwrap();
    assert!(a.save().unwrap() == b.save().unwrap(), "the bytes saved right after the cut differ");
}

/// M1: two new cells in one self-closing `sheetData` (and one self-closing
/// row), cut: no dirty sheet stays, the bytes are replay's.
#[test]
fn m1_two_cells_in_one_empty_container_leave_nothing_dirty() {
    let sd = |m: Option<TruncMutant>| {
        let base = ragged_package(&["<sheetData />", "<sheetData />", "<sheetData />"]);
        let ops = [cell(2, "A1", CellCall::Number(5.0)), cell(1, "A1", CellCall::Number(1.0)), cell(1, "A2", CellCall::Number(1.0))];
        cut_and_save(&base, &ops, 1, m, None);
    };
    let row = |m: Option<TruncMutant>| {
        let base = ragged_package(&["<sheetData><row r='3' /></sheetData>", "<sheetData />"]);
        let ops = [cell(1, "A1", CellCall::Number(5.0)), num("A3", 1.0), num("B3", 2.0)];
        cut_and_save(&base, &ops, 1, m, None);
    };
    sd(None);
    row(None);
    // the oldest snapshot first leaves the parent dirty (killed by `compare`'s dirty flags and the bytes)
    assert!(super::ledger::caught(|| sd(Some(TruncMutant::FastRestoresOldestFirst))), "sheetData: survives");
    assert!(super::ledger::caught(|| row(Some(TruncMutant::FastRestoresOldestFirst))), "row: survives");
}

/// M2: a row a snapshot saw (made by an earlier kept op, with no cell left) stays as an empty
/// element, as after a replay. A column delete no longer leaves such a row (#923 drops it), so
/// a kept `Hidden(false)` makes the plain empty row and the cut op writes into it.
#[test]
fn m2_a_row_a_snapshot_saw_stays() {
    use crate::lib_journal::op::RowCall;
    let run = |hook: Option<crate::mutant_hooks::Hook>| {
        let ops = [crate::journal::replay::row(7, RowCall::Hidden(false)), num("B8", 2.0)];
        cut_and_save(&oracle(), &ops, 1, None, hook);
    };
    run(None);
    assert!(super::ledger::caught(|| run(Some(crate::mutant_hooks::Hook::DropSeenRow))), "the seen row is dropped");
}

// ---- the reviewer's random comparison (PR #302 round 1), kept ----

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// An op on one of the first `sheets` sheets: a keyed one on a small grid, or
/// (with chance `hard` percent) one the fast path never takes.
fn random_op(r: &mut Rng, sheets: usize, hard: u64) -> OpInput {
    use crate::lib_journal::ids::{Axis as IAxis, StepKind};
    let sheet = r.below(sheets as u64) as usize;
    let a1 = format!("{}{}", ["A", "B", "C", "D"][r.below(4) as usize], 1 + r.below(9));
    if r.below(100) < hard {
        return match r.below(4) {
            0 | 1 => {
                let axis = if r.below(2) == 0 { IAxis::Row } else { IAxis::Col };
                let kind = if r.below(2) == 0 { StepKind::Insert } else { StepKind::Delete };
                OpInput::ts_new(sheet, OpKind::Structural { axis, kind, at: r.below(6) as u32, count: 1 + r.below(2) as u32 })
            }
            2 => OpInput::ts_new(sheet, OpKind::Row { row: 1 + r.below(9) as u32, call: crate::lib_journal::op::RowCall::Height(20.0) }),
            _ => cell(sheet, &a1, CellCall::DynamicFormula("A1:A2".into())),
        };
    }
    let call = match r.below(8) {
        0 => CellCall::Number(r.below(50) as f64),
        1 => CellCall::String(format!("s{}", r.below(5))),
        2 => CellCall::Formula(format!("{}+1", ["A1", "B2", "C3"][r.below(3) as usize])),
        3 => CellCall::Font(if r.below(2) == 0 { bold() } else { italic() }),
        4 => CellCall::Fill(red()),
        5 => CellCall::ClearValue,
        6 => CellCall::StyleIndex(r.below(9) as u32),
        _ => CellCall::Bool(r.below(2) == 0),
    };
    cell(sheet, &a1, call)
}

/// One random case: appends, cuts at random call boundaries (after which the
/// cut ops' successors are drawn anew), saves; the fast and the replaying
/// Journal agree on every result, on the state (`compare`) after every cut and
/// on the bytes of every save.
fn random_case(seed: u64) -> Result<(u32, u32), String> {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let ragged_two = ragged_package(&["<sheetData />", "<sheetData />"]);
    let ragged_rows = ragged_package(&["<sheetData><row r='3' /><row r='5' ></row></sheetData>", "<sheetData >\n</sheetData>"]);
    let bases = [ragged_two, ragged_rows, oracle(), group(), super::fixtures::position_workbook(), ragged_base(&oracle())];
    let base = &bases[r.below(bases.len() as u64) as usize];
    let hard = [0, 5, 15][r.below(3) as usize];
    let (mut a, mut b) = (open(base), open(base));
    *b.ts_fast_off_mut() = true;
    let sheets = a.shadow().ts_sheets().len().min(2);
    let steps = 4 + r.below(14);
    let mut cuts = 0;
    for step in 0..steps {
        let what = r.below(10);
        let ctx = |e: String| format!("seed {seed} step {step}: {e}");
        if what < 6 {
            let op = random_op(&mut r, sheets, hard);
            let (x, y) = (a.append(Api::Native, op.clone()).map(drop), b.append(Api::Native, op.clone()).map(drop));
            if format!("{x:?}") != format!("{y:?}") {
                return Err(ctx(format!("{op:?}: {x:?} vs {y:?}")));
            }
        } else if what < 9 {
            let (lo, hi) = (a.ts_commit_mark(), a.current_seq());
            let t = lo + r.below(hi - lo + 1);
            let (x, y) = (a.truncate(t), b.truncate(t));
            if format!("{x:?}") != format!("{y:?}") {
                return Err(ctx(format!("truncate({t}): {x:?} vs {y:?}")));
            }
            if x.is_ok() && hi > t {
                cuts += 1;
                compare(&mut a, &mut b).map_err(|e| ctx(format!("after truncate({t}): {e}")))?;
                if r.below(3) == 0 {
                    compare_saved_bytes(a.save(), b.save())
                        .map_err(|e| ctx(format!("immediately after truncate({t}): {e}")))?;
                }
            }
        } else {
            compare_saved_bytes(a.save(), b.save()).map_err(ctx)?;
        }
    }
    compare(&mut a, &mut b).map_err(|e| format!("seed {seed}: at the end: {e}"))?;
    compare_saved_bytes(a.save(), b.save()).map_err(|e| format!("seed {seed}: final save: {e}"))?;
    Ok((cuts, a.ts_fast_stats().ts_fast()))
}

/// The reviewer's random comparison, 10,000 cases by default
/// (`OOXML_J3_RANDOM`; release).
#[test]
#[ignore = "10,000 random cases: run by hand in release"]
fn random_cuts_agree_with_replay() {
    let n: u64 = std::env::var("OOXML_J3_RANDOM").ok().and_then(|v| v.parse().ok()).unwrap_or(10_000);
    let (mut cuts, mut fast) = (0, 0);
    for seed in 0..n {
        let (c, f) = random_case(seed).unwrap_or_else(|e| panic!("{e}"));
        cuts += c;
        fast += f;
    }
    eprintln!("{n} cases: {cuts} cuts that cut something, {fast} fast");
    assert!(fast * 3 >= cuts, "the fast path is rarely taken: {fast} of {cuts}");
}

/// A short run in CI.
#[test]
fn random_cuts_agree_with_replay_short() {
    for seed in 0..150 {
        random_case(seed).unwrap_or_else(|e| panic!("{e}"));
    }
}


// ---- PR #302: a cut that grew a style table replays (owner decision 2026-12-03) ----

fn pair(base: &[u8]) -> (Journal, Journal) {
    let (a, mut b) = (open(base), open(base));
    *b.ts_fast_off_mut() = true;
    (a, b)
}

/// A solid fill of a colour nobody else uses: `n` makes it new.
fn fill_n(n: u32) -> crate::Fill {
    crate::Fill::Pattern { pattern: "solid".into(), fg: Some(crate::Color::rgb(0x01_0000 + n)), bg: None }
}

/// (1) A cut `set_font` that created an xf, then `set_style_index` to it:
/// refused alike by the fast and the replaying side.
fn growth_then_raw_index(m: Option<TruncMutant>) {
    let (mut a, mut b) = pair(&oracle());
    *a.ts_trunc_mutant_mut() = m;
    for j in [&mut a, &mut b] {
        put(j, c1("A1", CellCall::Font(italic())));
        j.truncate(0).unwrap();
    }
    let (x, y) = (a.append(Api::Native, c1("C1", CellCall::StyleIndex(4))).map(drop), b.append(Api::Native, c1("C1", CellCall::StyleIndex(4))).map(drop));
    assert_eq!(format!("{x:?}"), format!("{y:?}"));
    assert_matches!(y, Err(JournalError::Op(crate::error::Error::StyleIndexOutOfRange { .. })));
    compare(&mut a, &mut b).unwrap();
    assert!(a.save().unwrap() == b.save().unwrap());
}

#[test]
fn a_cut_that_created_an_xf_replays_and_its_index_is_refused_alike() {
    growth_then_raw_index(None);
    let (mut a, _) = pair(&oracle());
    put(&mut a, c1("A1", CellCall::Font(italic())));
    a.truncate(0).unwrap();
    assert_eq!(stats(&a), (0, 1, 0));
}

/// (2) The 255th rolled-back new fill: accepted, as after a replay.
#[test]
fn rolling_back_a_new_fill_three_hundred_times_behaves_as_after_replay() {
    let (mut a, mut b) = pair(&oracle());
    for n in 0..300 {
        let op = c1("A1", CellCall::Fill(fill_n(n)));
        let (x, y) = (a.append(Api::Native, op.clone()).map(drop), b.append(Api::Native, op).map(drop));
        assert_eq!(format!("{x:?}"), format!("{y:?}"), "round {n}");
        x.unwrap();
        a.truncate(0).unwrap();
        b.truncate(0).unwrap();
    }
    assert_eq!(stats(&a).0, 0);
    compare(&mut a, &mut b).unwrap();
    assert!(a.save().unwrap() == b.save().unwrap());
}

/// (3) A cut `set_font` that reused an existing xf, and (4) value-only cuts,
/// stay fast.
#[test]
fn a_cut_that_reused_an_xf_and_value_only_cuts_stay_fast() {
    let reuse = [c1("B2", CellCall::Font(bold()))];
    let (a, _) = cut_both(&oracle(), &reuse, None, 0, None);
    assert_eq!(stats(&a), (1, 0, 0));
    let values = [num("A1", 1.0), num("B2", 2.0), formula("C3", "A1+1")];
    let (a, _) = cut_both(&oracle(), &values, None, 1, None);
    assert_eq!(stats(&a), (1, 0, 0));
}

/// Kill the missing growth mark. The separate reserved-fills test kills
/// `OnlyCellXfsMark`.
#[test]
fn the_growth_mark_mutants_are_killed() {
    growth_then_raw_index(None);
    assert!(super::ledger::caught(|| growth_then_raw_index(Some(TruncMutant::FastNoGrowthMark))), "mark not recorded: survives");
    // These ordinary new styles grow both the component table and cellXfs,
    // so they do not by themselves distinguish a cellXfs-only mark.
    let grows = [
        c1("A1", CellCall::Font(italic())),
        c1("A1", CellCall::Fill(fill_n(7))),
        c1("A1", CellCall::Border(thin())),
        c1("A1", CellCall::NumFormat("0.0000".into())),
    ];
    for op in grows {
        let mut j = open(&oracle());
        let before = j.shadow_mut().style_growth_mark().unwrap();
        put(&mut j, op.clone());
        let after = j.shadow_mut().style_growth_mark().unwrap();
        assert_ne!(before, after, "{op:?} grew nothing");
        assert!(after[4] > before[4], "{op:?}: a table grew without cellXfs");
        assert!(j.log()[0].ts_fast().ts_grew_styles(), "{op:?}");
        // and with the mark on `cellXfs` only the cut is still replayed
        let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::OnlyCellXfsMark);
        let mut k = open(&oracle());
        put(&mut k, op);
        assert!(k.log()[0].ts_fast().ts_grew_styles());
    }
}

/// Fills may grow when a write reuses an existing cellXf (review round 2).
fn reserved_fills_then_cut(after_insert: bool, growth_mark: Option<crate::mutant_hooks::Hook>) {
    let styles = super::fixtures::custom_styles(false)
        .replace(r#"<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>"#, "")
        .replacen(
            r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
            r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyFill="1"/>"#,
            1,
        );
    let base = super::fixtures::package(&[("Sheet1", "<sheetData/>".into())], &[], None, &styles);
    let (mut fast, mut replay) = pair(&base);
    let op = c1("A1", CellCall::Fill(crate::Fill::NoFill));
    let before = fast.shadow_mut().style_growth_mark().unwrap();
    if after_insert {
        insert_first_row_cold(&mut fast);
        insert_first_row_cold(&mut replay);
        assert!(fast.shadow().ts_registries().ts_styles().is_none());
    }
    let cut = fast.current_seq();
    {
        let _guard = growth_mark.map(crate::mutant_hooks::Guard::set);
        put(&mut fast, op.clone());
    }
    let after = fast.shadow_mut().style_growth_mark().unwrap();
    assert_eq!((before[2], after[2]), (0, 2), "reserve the two default fills");
    assert_eq!(before[4], after[4], "reuse an existing cellXf");
    put(&mut replay, op);
    fast.truncate(cut).unwrap();
    replay.truncate(cut).unwrap();
    assert_eq!(stats(&fast), (0, 1, 0), "growing fills requires replay");
    assert_eq!(fast.shadow_mut().style_growth_mark().unwrap(), before);
    assert!(compare_saved_bytes(fast.save(), replay.save()).unwrap());
}

#[test]
fn a_cell_xfs_only_mark_misses_reserved_fill_growth() {
    for after_insert in [false, true] {
        reserved_fills_then_cut(after_insert, None);
        assert!(
            super::ledger::caught(|| reserved_fills_then_cut(after_insert, Some(crate::mutant_hooks::Hook::OnlyCellXfsMark))),
            "cellXfs-only growth mark survives (after insert: {after_insert})"
        );
    }
}

fn insert_first_row_cold(j: &mut Journal) {
    use super::model::{Axis, StructOp};

    journal_structural(j, &StructOp { sheet: 0, axis: Axis::Row, insert: true, at: 0, count: 1 })
        .unwrap();
    // An insert keeps the registries across its rebuild now (ADR-0024 C6f follow-up);
    // these tests are about the cold branch, which the rebuild used to leave behind.
    *j.shadow_mut().ts_registries_mut() = Default::default();
}

#[test]
fn no_style_plan_leaves_the_registry_cold_during_append_and_replay() {
    use crate::registry::styles::activation_count;

    let (mut live, mut replay) = pair(&oracle());
    let starts = activation_count();
    for j in [&mut live, &mut replay] {
        for _ in 0..2 {
            insert_first_row_cold(j);
            for op in [
                num("D1", 4.0),
                formula("E1", "D1+1"),
                c1("F1", CellCall::Bool(true)),
                c1("D1", CellCall::ClearValue),
            ] {
                put(j, op);
                assert!(!j.log().last().unwrap().ts_fast().ts_grew_styles());
            }
            assert!(j.shadow().ts_registries().ts_styles().is_none());
        }
    }
    assert_eq!(activation_count(), starts, "append activated styles");
    replay.rebuild().unwrap();
    assert!(replay.shadow().ts_registries().ts_styles().is_none());
    assert_eq!(activation_count(), starts, "replay activated styles");
    assert!(compare_saved_bytes(live.save(), replay.save()).unwrap());
}

#[test]
fn value_only_fast_cuts_leave_styles_cold() {
    use crate::registry::styles::activation_count;

    for reapply in [false, true] {
        let (mut fast, mut replay) = pair(&oracle());
        for j in [&mut fast, &mut replay] {
            insert_first_row_cold(j);
            if reapply {
                put(j, num("A2", 6.0));
            }
            put(j, num("A2", 8.0));
        }
        let cut = fast.current_seq() - 1;
        let starts = activation_count();
        fast.truncate(cut).unwrap();
        assert_eq!(stats(&fast), (1, 0, 0));
        assert!(fast.shadow().ts_registries().ts_styles().is_none());
        assert_eq!(activation_count(), starts);
        replay.truncate(cut).unwrap();
        assert!(compare_saved_bytes(fast.save(), replay.save()).unwrap());
    }
}

#[test]
fn fast_reapply_reports_growth_and_falls_back() {
    let (mut fast, mut replay) = pair(&oracle());
    for j in [&mut fast, &mut replay] {
        insert_first_row_cold(j);
        put(j, c1("A2", CellCall::Font(bold())));
        put(j, num("A2", 8.0));
    }
    *fast.ts_trunc_mutant_mut() = Some(TruncMutant::ForceKeptStyleGrowth);
    crate::mutant_env::own();
    let cut = fast.current_seq() - 1;
    fast.truncate(cut).unwrap();
    replay.truncate(cut).unwrap();
    assert_eq!(stats(&fast), (0, 0, 1));
    assert!(compare_saved_bytes(fast.save(), replay.save()).unwrap());
}

#[test]
fn style_plans_after_an_insert_observe_if_they_grow_a_table() {
    use crate::registry::styles::activation_count;

    for (op, growing_table) in [
        (c1("B1", CellCall::Font(bold())), None),
        (c1("B1", CellCall::Font(italic())), Some(1)),
        (c1("B1", CellCall::Border(thin())), Some(3)),
        (c1("B1", CellCall::DateTime(date())), None),
        (c1("B1", CellCall::NumberWithFormat(1.0, crate::Format::new().set_num_format("0.0000"))), Some(0)),
    ] {
        let mut j = open(&oracle());
        let before = j.shadow_mut().style_growth_mark().unwrap();
        insert_first_row_cold(&mut j);
        let cut = j.current_seq();
        let starts = activation_count();
        put(&mut j, op);
        assert_eq!(activation_count() - starts, 1, "the style plan was cold");
        let after = j.shadow_mut().style_growth_mark().unwrap();
        if let Some(table) = growing_table {
            assert!(before[table] < after[table], "expected component growth");
        }
        assert_eq!(j.log().last().unwrap().ts_fast().ts_grew_styles(), before != after);
        j.truncate(cut).unwrap();
        assert_eq!(stats(&j), if before == after { (1, 0, 0) } else { (0, 1, 0) });
    }
}

#[test]
fn raw_style_indices_after_a_post_insert_growth_cut_match_replay() {
    let (mut fast, mut replay) = pair(&oracle());
    for j in [&mut fast, &mut replay] {
        insert_first_row_cold(j);
        let cut = j.current_seq();
        put(j, c1("A1", CellCall::Font(italic())));
        j.truncate(cut).unwrap();
    }
    assert_eq!(stats(&fast), (0, 1, 0));
    for index in [3, 4, 5] {
        let op = c1("B1", CellCall::StyleIndex(index));
        let a = fast.append(Api::Native, op.clone());
        let b = replay.append(Api::Native, op);
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
        if index < 4 {
            a.unwrap();
        } else {
            assert_matches!(a, Err(JournalError::Op(crate::error::Error::StyleIndexOutOfRange { .. })));
        }
    }
    assert!(compare_saved_bytes(fast.save(), replay.save()).unwrap());
}

#[test]
#[cfg(feature = "fault-injection")]
fn a_fault_in_a_cold_value_write_after_an_insert_recovers_without_activating_styles() {
    use crate::registry::styles::activation_count;
    use crate::workbook::ApplyStep;

    for step in [ApplyStep::Registries, ApplyStep::Target] {
        let (mut faulted, mut twin) = pair(&oracle());
        for j in [&mut faulted, &mut twin] {
            insert_first_row_cold(j);
            assert!(j.shadow().ts_registries().ts_styles().is_none());
        }
        let starts = activation_count();
        faulted.shadow_mut().inject_apply_failure(step);
        assert_matches!(
            faulted.append(Api::Native, num("A2", 51.0)),
            Err(JournalError::Internal { .. })
        );
        assert_eq!(faulted.current_seq(), twin.current_seq());
        let next = num("A2", 52.0);
        assert_eq!(put(&mut faulted, next.clone()), put(&mut twin, next));
        assert!(faulted.shadow().ts_registries().ts_styles().is_none());
        assert_eq!(activation_count(), starts);
        assert!(compare_saved_bytes(faulted.save(), twin.save()).unwrap());
    }
}

// ---- J3e-b (PR #302 round 2, unverified points) ----

/// What disturbs a call near a style-growing op.
#[derive(Clone, Copy, Debug)]
enum Disturb {
    /// A style call that would grow a table panics in the apply phase.
    Panic,
    /// The same call fails (a refusal that recovers by replay).
    Fault,
    /// A call refused before it applies anything.
    Refused,
    /// A replay of the whole log.
    Rebuild,
}

#[cfg(feature = "fault-injection")]
fn disturb(j: &mut Journal, d: Disturb) {
    use crate::workbook::ApplyStep;
    let grow = || c1("C3", CellCall::Fill(fill_n(7)));
    match d {
        Disturb::Panic => {
            j.shadow_mut().inject_apply_panic(ApplyStep::Registries);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| j.append(Api::Native, grow())));
            assert!(r.is_err(), "the call panicked");
        }
        Disturb::Fault => {
            j.shadow_mut().inject_apply_failure(ApplyStep::Registries);
            let r = j.append(Api::Native, grow());
            assert_matches!(r, Err(JournalError::Op(_) | JournalError::Internal { .. }));
        }
        Disturb::Refused => {
            let r = j.append(Api::Native, c1("C3", CellCall::StyleIndex(9999)));
            assert_matches!(r, Err(JournalError::Op(crate::error::Error::StyleIndexOutOfRange { .. })));
        }
        Disturb::Rebuild => j.rebuild().unwrap(),
    }
}

/// Ops `1: A2 = 9`, `2: A1` gets a new fill (grows `fills` and `cellXfs`),
/// `3: B2 = 3`. The disturbance comes before the growing op (`early`) or
/// after it (when it is a panic or a replay, the growing op is then in the
/// log the settle or the rebuild replays).
#[cfg(feature = "fault-injection")]
fn growth_after(d: Disturb, early: bool) {
    let (mut a, mut b) = pair(&oracle());
    for j in [&mut a, &mut b] {
        put(j, num("A2", 9.0));
        if early {
            disturb(j, d);
        }
        put(j, c1("A1", CellCall::Fill(fill_n(1))));
        if !early {
            disturb(j, d);
        }
        put(j, num("B2", 3.0));
    }
    // the value-only cut stays fast
    a.truncate(2).unwrap();
    b.truncate(2).unwrap();
    assert_eq!(stats(&a), (1, 0, 0), "{d:?} early={early}: a value-only cut");
    compare(&mut a, &mut b).unwrap_or_else(|e| panic!("{d:?} early={early}: {e}"));
    // the cut of the call that grew `fills` replays
    a.truncate(1).unwrap();
    b.truncate(1).unwrap();
    assert_eq!(stats(&a), (1, 1, 0), "{d:?} early={early}: the growing cut replays");
    compare(&mut a, &mut b).unwrap_or_else(|e| panic!("{d:?} early={early}: {e}"));
    // the same calls again: a raw style index is refused alike, bytes are equal
    for j in [&mut a, &mut b] {
        put(j, c1("A1", CellCall::Fill(fill_n(1))));
        put(j, num("B2", 3.0));
    }
    compare(&mut a, &mut b).unwrap_or_else(|e| panic!("{d:?} early={early}: {e}"));
    assert!(a.save().unwrap() == b.save().unwrap(), "{d:?} early={early}");
}

/// The growth mark is read again after a call that panicked, one that failed,
/// one that was refused, and a replay: a value-only cut stays fast and a cut
/// of the call that grew a table replays, as on a Journal that never fast-cuts.
#[test]
#[cfg(feature = "fault-injection")]
fn the_growth_mark_survives_a_panicked_failed_or_refused_call_and_a_replay() {
    for d in [Disturb::Panic, Disturb::Fault, Disturb::Refused, Disturb::Rebuild] {
        for early in [true, false] {
            growth_after(d, early);
        }
    }
}

/// A refused call (which grew nothing) between two growing ones: the second
/// is judged against the table the first left, not against the refused one.
#[test]
fn a_refused_call_leaves_no_growth_mark_on_the_next_call() {
    let (mut a, mut b) = pair(&oracle());
    for j in [&mut a, &mut b] {
        put(j, c1("A1", CellCall::Fill(fill_n(1))));
        let r = j.append(Api::Native, c1("C3", CellCall::StyleIndex(9999)));
        assert_matches!(r, Err(JournalError::Op(_)));
        // reuses the xf the first call made: grows nothing
        put(j, c1("A2", CellCall::Fill(fill_n(1))));
    }
    a.truncate(1).unwrap();
    b.truncate(1).unwrap();
    assert_eq!(stats(&a), (1, 0, 0), "the reuse is a value-like cut: fast");
    compare(&mut a, &mut b).unwrap();
    assert!(a.save().unwrap() == b.save().unwrap());
}

/// Both the fast path and the replay behind it fail: the Journal ends in the
/// defined Broken state (`Broken { at }`, `at` = the commit mark), and
/// `truncate(at)` recovers it to the Base.
#[test]
#[cfg(feature = "fault-injection")]
fn a_fast_path_and_a_replay_that_both_fail_leave_the_journal_broken_and_recoverable() {
    use crate::workbook::ApplyStep;
    for save_first in [false, true] {
        let mut j = open(&oracle());
        let mut twin = open(&oracle());
        put(&mut j, num("A1", 1.0));
        if save_first {
            put(&mut twin, num("A1", 1.0));
            j.save().unwrap();
            twin.save().unwrap();
        }
        let at = j.current_seq();
        for op in [num("A1", 2.0), num("B2", 4.0)] {
            put(&mut j, op);
        }
        // the fast path fails in its first step; the replay's first apply fails
        *j.ts_fast_fault_mut() = Some((crate::lib_journal::truncate::FastStep::Restore, false));
        *j.ts_replay_fault_mut() = Some((ApplyStep::Target, false));
        // keep one op, so the replay has something to apply
        let cut = at + 1;
        let e = j.truncate(cut).expect_err("the replay failed");
        assert_matches!(e, JournalError::Internal { .. });
        assert_eq!(stats(&j).2, 1, "the fast path was tried and fell back");
        assert!(j.ts_broken(), "save_first = {save_first}");
        // refused with the defined error, and nothing changes
        let r = j.append(Api::Native, num("C1", 1.0));
        assert_matches!(r, Err(JournalError::Broken { at: a }) if a == j.ts_commit_mark());
        assert_matches!(j.save(), Err(JournalError::Broken { .. }));
        // above the mark: refused
        let r = j.truncate(cut);
        // `cut = at + 1 > commit_mark` always
        assert_matches!(r, Err(JournalError::Broken { at: a }) if a == j.ts_commit_mark(), "save_first = {save_first}");
        // recoverable by truncate(at)
        j.truncate(j.ts_commit_mark()).unwrap();
        assert!(!j.ts_broken());
        assert_eq!(j.current_seq(), j.ts_commit_mark());
        same_as(&mut j, &mut twin);
        assert!(j.save().unwrap() == twin.save().unwrap(), "save_first = {save_first}");
        // and takes calls again
        assert_eq!(put(&mut j, num("C1", 1.0)), put(&mut twin, num("C1", 1.0)));
    }
}

#[cfg(feature = "fault-injection")]
fn same_as(a: &mut Journal, b: &mut Journal) {
    crate::journal::replay::same(a, b);
}

// ---- DT-6 fast_truncate_paths (issue #739; ADR-0024 §10.3, Test oracle 14) ----

/// How a row's cut went: `(fast, replayed, refused)`, from `Counts` (one of them is 1).
type Path = (u32, u32, u32);
const FAST: Path = (1, 0, 0);
const REPLAYED: Path = (0, 1, 0);
const REFUSED: Path = (0, 0, 1);

struct Dt6 {
    name: &'static str,
    base: Vec<u8>,
    steps: Vec<Step>,
    k: usize,
    near_end: bool,
    save_at: Option<usize>,
    want: Path,
}

fn input(op: OpInput) -> Step {
    Step::Input(Box::new(op))
}

fn path(c: Counts) -> Path {
    (c.fast.min(1), c.replayed.min(1), c.refused)
}

/// A row that is not refused really cut, and compared saved bytes right after the cut (not two
/// equal `Err`s); a fast row did so on a fast cut (the guarantee the skipped coverage test gave).
fn assert_compared(name: &str, want: Path, c: Counts) {
    if want != REFUSED {
        assert!(c.cut == 1 && c.immediate_saves == 1, "row {name}: no cut or no byte comparison: {c:?}");
    }
    if want == FAST {
        assert_eq!(c.immediate_fast_saves, 1, "row {name}: the byte comparison was not of a fast cut: {c:?}");
    }
}

/// The rows. Axes: the cut op (§10.3 lists what the fast path takes: a keyed single-cell op on an
/// ordinary cell; and what makes it replay: a cut structural, sheet, splice, barrier or row/col op,
/// a `write_cells` of several cells, a shared or array cell, a kept op that would be re-applied
/// and is not eligible) x `k` (what is kept) x `save_at` (a save before, at or after the cut
/// point) x the Base (the oracle workbook, or the ragged one where a stale dirty flag shows).
/// Not the full product: every cut-op row has one `k` and one `save_at`, chosen so that each of
/// the three values of `k` (0, 1, near the end) and of `save_at` (none, at the mark, past the
/// cut) meets at least two cut ops and both Bases, which is pairwise for these four axes.
fn dt6_rows() -> Vec<Dt6> {
    use super::barrier::merge;
    use super::splice::{rows_values, splice};
    let o = oracle;
    let ins = || Step::Structural(super::truncate::insert_row());
    let dyn_ = c1("A7", CellCall::DynamicFormula("3+3".into()));
    let row = |name, base, steps, k, near_end, save_at, want| Dt6 { name, base, steps, k, near_end, save_at, want };
    vec![
        // eligible cut ops (fast): the cut cell is put back from its snapshot
        row("keyed/number_over_kept", o(), vec![input(num("A2", 1.0)), input(num("A2", 5.0))], 1, false, None, FAST),
        row("keyed/formula_new_cell", o(), vec![input(num("A2", 1.0)), input(formula("E1", "A1+1"))], 1, false, None, FAST),
        row("keyed/clear_value", o(), vec![input(num("A2", 1.0)), input(c1("A2", CellCall::ClearValue))], 1, false, Some(0), FAST),
        row("keyed/string_new_cell", o(), vec![input(num("A2", 1.0)), input(c1("J9", CellCall::String("s".into())))], 1, false, None, FAST),
        row("keyed/r1_skipped_cut_op", o(), vec![input(num("A1", 1.0)), input(num("A1", 1.0))], 1, false, None, FAST),
        row("keyed/two_cut_one_cell", o(), vec![input(num("A2", 1.0)), input(num("A3", 2.0)), input(num("A3", 3.0))], 1, false, None, FAST),
        row("keyed/cut_to_everything", o(), vec![input(num("A2", 1.0)), input(num("A3", 2.0))], 0, false, None, FAST),
        row("keyed/cut_to_the_mark", o(), vec![input(num("A2", 1.0)), input(num("A3", 2.0))], 1, false, Some(1), FAST),
        row("keyed/near_end_one", o(), vec![input(num("A2", 1.0)), input(num("A3", 2.0)), input(num("A4", 3.0))], 0, true, None, FAST),
        row("keyed/near_end_two", o(), vec![input(num("A2", 1.0)), input(num("A3", 2.0)), input(num("A4", 3.0))], 1, true, Some(0), FAST),
        // a structural op that is kept: the cut write is restored, the kept ops re-applied (round 7 M4)
        row("keyed/cut_after_kept_structural", o(), vec![input(formula("A1", "B5*2")), ins(), input(num("A1", 4.0))], 2, false, None, FAST),
        // replayed: ineligible cut ops
        row("replay/structural", o(), vec![input(num("A2", 1.0)), ins()], 1, false, None, REPLAYED),
        row("replay/sheet_op", o(), vec![input(num("A2", 1.0)), input(super::sheets::add("Sx", 1))], 1, false, None, REPLAYED),
        row("replay/splice", o(), vec![input(num("A2", 1.0)), input(splice(crate::lib_journal::ids::Axis::Row, 1, 1, rows_values()))], 1, false, Some(1), REPLAYED),
        row("replay/barrier", o(), vec![input(num("A2", 1.0)), input(merge("E1:F1"))], 1, false, None, REPLAYED),
        row("replay/row_property", o(), vec![input(num("A2", 1.0)), input(super::replay::row(7, crate::lib_journal::op::RowCall::Height(20.0)))], 1, false, None, REPLAYED),
        row("replay/write_cells_two", o(), vec![input(num("A2", 1.0)), input(write_cells(&[("E1", WriteValue::Number(1.0)), ("E2", WriteValue::Number(2.0))]))], 1, false, None, REPLAYED),
        row("replay/kept_write_cells_reapplied", o(), vec![input(write_cells(&[("E1", WriteValue::Number(1.0)), ("E2", WriteValue::Number(2.0))])), input(num("E1", 5.0))], 1, false, None, REPLAYED),
        row("replay/shared_master", group(), vec![input(num("A2", 1.0)), input(num("D2", 7.0))], 1, false, None, REPLAYED),
        row("replay/shared_member", group(), vec![input(num("A2", 1.0)), input(num("C3", 7.0))], 1, false, None, REPLAYED),
        row("replay/dynamic", o(), vec![input(num("A2", 1.0)), input(dyn_)], 1, false, None, REPLAYED),
        // refused: a save after the cut point commits the cut ops (`TruncateBeforeCommit`; oracle 14 skips them)
        row("refused/save_past_the_cut", o(), vec![input(num("A2", 1.0)), input(num("A3", 2.0))], 1, false, Some(2), REFUSED),
        // the ragged Base: containers that a re-render would change
        row("ragged/keyed_cut_in_empty_row", ragged_keyed_base(), vec![input(cell(0, "A2", CellCall::Number(1.0))), input(cell(0, "A3", CellCall::Number(2.0))), input(cell(0, "B3", CellCall::Number(3.0)))], 1, false, None, FAST),
        row("ragged/cut_in_empty_sheetdata", ragged_keyed_base(), vec![input(cell(1, "A1", CellCall::Number(1.0))), input(cell(1, "A2", CellCall::Number(2.0)))], 0, false, Some(0), FAST),
        row("ragged/structural_cut", ragged_keyed_base(), vec![input(cell(0, "A2", CellCall::Number(1.0))), Step::Structural(super::model::StructOp { sheet: 0, axis: super::model::Axis::Col, insert: true, at: 1, count: 1 })], 1, false, None, REPLAYED),
        row("ragged/save_past_the_cut", ragged_keyed_base(), vec![input(cell(0, "A2", CellCall::Number(1.0))), input(cell(0, "A3", CellCall::Number(2.0)))], 1, false, Some(2), REFUSED),
    ]
}

#[test]
fn dt6_fast_truncate_paths() {
    for r in dt6_rows() {
        // the premise: every step is taken (`accepted_only` would drop a refused structural op)
        let kept = accepted_only(&r.base, r.steps.clone());
        assert_eq!(kept.len(), r.steps.len(), "{}: a step is refused", r.name);
        let j = build(&r.base, &r.steps, r.steps.len(), None);
        assert!(j.current_seq() > 0 && j.log().len() >= r.steps.len(), "{}: calls logged: {}", r.name, j.log().len());
        let c = oracle14_on(&r.base, &r.steps, r.k, r.near_end, r.save_at).unwrap_or_else(|e| panic!("{}: {e}", r.name));
        assert_eq!(path(c), r.want, "row {}: {c:?}", r.name);
        assert_compared(r.name, r.want, c);
    }
}

/// `f` under the oracle mutant, as `(unmutated passes, mutated is caught)`.
fn caught_with(m: Option<TruncMutant>, hook: Option<crate::mutant_hooks::Hook>, f: impl Fn() -> Result<Counts, String>) -> bool {
    ORACLE_MUTANT.set((m, hook));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&f));
    ORACLE_MUTANT.set((None, None));
    !matches!(r, Ok(Ok(_)))
}

/// The cases the deterministic oracle-14 loops (`oracle14_kills_the_m1_and_m2_mutants`, run with
/// `--all-features`) drew first for M1 (and, before #923, M2), frozen: draw 0 of
/// `ragged_steps_s` on `ragged_keyed_base`. Cells are 0-based in the debug dump: `(2, 1)` is B3.
fn frozen_m1() -> (Vec<Step>, usize, bool, Option<usize>) {
    (
        vec![
            input(cell(0, "B3", CellCall::Formula("A1+1".into()))),
            input(cell(0, "A4", CellCall::Number(2.0))),
            input(cell(0, "B4", CellCall::Font(bold()))),
        ],
        0,
        false,
        None,
    )
}

/// M2's draw is hand-built since #923 (a column delete drops the row it empties, so the
/// generator's old draw 201 no longer reaches `DropSeenRow`): a kept `Hidden(false)` makes the
/// plain empty row 4, the cut `B4` write saw it.
fn frozen_m2() -> (Vec<Step>, usize, bool, Option<usize>) {
    use crate::lib_journal::op::RowCall;
    (vec![input(crate::journal::replay::row(3, RowCall::Hidden(false))), input(cell(0, "B4", CellCall::Number(1.0)))], 1, false, None)
}

/// The mutant rows: unmutated, the frozen draw passes; with the mutant on, oracle 14 fails.
/// M1 (`FastRestoresOldestFirst`, PR #302): two cut cells in one empty container leave it dirty.
/// M2 (`Hook::DropSeenRow`): a row a kept op's snapshot saw is dropped instead of left empty.
#[test]
fn dt6_frozen_draws_kill_the_m1_and_m2_mutants() {
    for (name, (steps, k, near, save_at), m, hook) in [
        ("M1", frozen_m1(), Some(TruncMutant::FastRestoresOldestFirst), None),
        ("M2", frozen_m2(), None, Some(crate::mutant_hooks::Hook::DropSeenRow)),
    ] {
        let base = ragged_keyed_base();
        assert_eq!(accepted_only(&base, steps.clone()).len(), steps.len(), "{name}: a step is refused");
        let run = || oracle14_on(&base, &steps, k, near, save_at);
        assert!(!caught_with(None, None, run), "{name}: the frozen draw fails unmutated");
        assert!(caught_with(m, hook, run), "{name}: survives oracle 14 on its frozen draw");
    }
}

/// Oracle 14 does not compare `generation`; §10.3's "rebuilds the shadow before it returns" is
/// seen by a reader holding a handle as the generation bump, on the fast path and on replay alike.
fn dt6_generation_bumps(m: Option<TruncMutant>) -> Result<Counts, String> {
    for r in dt6_rows().into_iter().filter(|r| r.want != REFUSED) {
        let n = r.steps.len();
        let k = r.k % (n + 1);
        let k = if r.near_end { n.saturating_sub(1 + r.k % 2) } else { k };
        let save_at = r.save_at.map(|x| x % (n + 1));
        let t = build(&r.base, &r.steps, k, save_at.filter(|&x| x <= k)).current_seq();
        let mut j = build(&r.base, &r.steps, n, save_at);
        *j.ts_trunc_mutant_mut() = m;
        let before = j.ts_generation();
        j.truncate(t).map_err(|e| format!("{}: {e:?}", r.name))?;
        // not in §10.3: inferred from the implementation note "`generation` needs no extra bump: every
        // append and every replay already bumps it". The fast path bumps once; a replay at least once.
        let ok = if r.want == FAST { j.ts_generation() == before + 1 } else { j.ts_generation() > before };
        if !ok {
            return Err(format!("{}: generation {before} -> {}", r.name, j.ts_generation()));
        }
    }
    Ok(Counts::default())
}

#[test]
fn dt6_a_cut_bumps_the_generation() {
    dt6_generation_bumps(None).unwrap();
}

/// Which `TruncMutant`s the DT-6 rows and the frozen draws kill (printed with --nocapture).
#[test]
fn dt6_rows_kill_the_fast_path_mutants() {
    use TruncMutant::*;
    let rows = dt6_rows();
    let mut survivors = Vec::new();
    for m in [FastKeepsKeys, FastKeepsEnds, FastSkipsOneRestore, FastSkipsReapply, FastKeepsTracked, FastNoGenerationBump, FastTakesIneligible, FastRestoresOldestFirst] {
        let killed = rows.iter().any(|r| caught_with(Some(m), None, || oracle14_on(&r.base, &r.steps, r.k, r.near_end, r.save_at)))
            || dt6_generation_bumps(Some(m)).is_err()
            || {
                let (steps, k, near, save_at) = frozen_m1();
                caught_with(Some(m), None, || oracle14_on(&ragged_keyed_base(), &steps, k, near, save_at))
            };
        eprintln!("DT-6 {m:?}: {}", if killed { "killed" } else { "SURVIVES" });
        if !killed {
            survivors.push(m);
        }
    }
    assert!(survivors.is_empty(), "{survivors:?}");
}
