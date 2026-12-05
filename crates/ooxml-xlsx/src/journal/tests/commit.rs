//! J1a: Commit under (A′) (ADR-0024 §7.2, §9.3, §10.1): oracle 5 (no-ops
//! save as the Base), oracle 12's second-session cases and derived-state
//! comparison, oracle 3's save rows, and a mutant per piece of the save.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
#[cfg(feature = "fault-injection")]
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
use crate::journal::commit::SaveMutant;
#[cfg(feature = "fault-injection")]
use crate::journal::commit::SaveStep;
#[cfg(feature = "fault-injection")]
use crate::journal::op::RowCall;
use crate::journal::op::apply_seq;
use crate::journal::replay::tests::{derived, feed, group, group_prefix, oracle, oracle_prefix};
#[cfg(feature = "fault-injection")]
use crate::journal::replay::tests::{row, same, twin};
use crate::journal::tests::fixtures::oracle_workbook;

/// Every entry of a package, by name.
pub(super) fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).expect("a package");
    let mut out = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("an entry");
        let name = f.name().expect("a name").into_owned();
        let mut body = Vec::new();
        f.read_to_end(&mut body).expect("bytes");
        out.insert(name, body);
    }
    out
}

pub(super) fn text(p: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(
        p.get(name)
            .unwrap_or_else(|| panic!("no part {name}"))
            .clone(),
    )
    .unwrap()
}

pub(super) fn open(base: &[u8], m: Option<SaveMutant>) -> Journal {
    let mut j = Journal::open(base.to_vec()).unwrap();
    j.mutant = m;
    j
}

pub(super) fn run_ops(j: &mut Journal, ops: &[OpInput]) {
    for op in ops {
        j.append(Api::Native, op.clone())
            .unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    }
}

/// The sequential reference of `ops` over `base`.
fn seq_output(base: &[u8], ops: &[OpInput]) -> Vec<u8> {
    let mut wb = Workbook::from_bytes(base.to_vec()).unwrap();
    for op in ops {
        apply_seq(&mut wb, op).unwrap();
    }
    wb.to_bytes().unwrap()
}

/// A part of the output of a Journal over `base` after `ops`.
pub(super) fn saved(base: &[u8], ops: &[OpInput], m: Option<SaveMutant>) -> Vec<u8> {
    let mut j = open(base, m);
    run_ops(&mut j, ops);
    j.save().unwrap()
}

/// Does any part of the shadow's worksheets hold a dirty node?
pub(super) fn sheets_dirty(j: &mut Journal) -> bool {
    let n = j.shadow().sheets.len();
    (0..n).any(|i| {
        let part = j.shadow().sheets[i].part.clone().unwrap();
        j.shadow_mut()
            .pkg
            .xml_part(&part)
            .unwrap()
            .root()
            .subtree_dirty()
    })
}

/// Journal-side equality of two shadows over the cells `j` tracks or `keys`
/// names, ignoring the log (the seqs of a continued Journal differ).
fn same_shadow(a: &mut Journal, b: &mut Journal, keys: &[CellKey]) {
    assert!(
        a.shadow().to_bytes().unwrap() == b.shadow().to_bytes().unwrap(),
        "shadow bytes"
    );
    assert_eq!(
        a.shadow().__index_fingerprint(),
        b.shadow().__index_fingerprint(),
        "index fingerprint"
    );
    for k in keys {
        assert_eq!(derived(a, k), derived(b, k), "derived {k:?}");
    }
}

fn key(j: &Journal, a1: &str) -> CellKey {
    j.cell_key(0, at(a1))
}

// ---- oracle 5: GetPut and no-ops ----

/// The five no-op shapes of oracle 5 on `oracle_workbook` (each saves as
/// the Base).
fn no_op_shapes() -> Vec<(&'static str, Vec<OpInput>)> {
    vec![
        ("write the Base value", vec![num("A1", 1.0)]),
        ("write then revert", vec![num("A2", 9.0), num("A2", 2.0)]),
        (
            "a string and a style patch written then reverted",
            vec![
                c1("A2", CellCall::String("zz".into())),
                num("A2", 2.0),
                c1("A3", CellCall::Font(italic())),
                c1("A3", CellCall::StyleIndex(1)),
                c1("A4", CellCall::Fill(red())),
                c1("A4", CellCall::StyleIndex(0)),
            ],
        ),
        (
            "a value write under a dependent then revert",
            vec![num("A1", 9.0), num("A1", 1.0)],
        ),
        (
            "a formula written away and back, its cache kept",
            vec![num("C1", 5.0), formula("C1", "A1*2")],
        ),
    ]
}

#[test]
fn an_empty_journal_saves_the_base() {
    let base = oracle();
    let mut j = open(&base, None);
    assert_eq!(j.save().unwrap(), base);
    assert_eq!(j.commit_mark(), 0);
}

#[test]
fn no_ops_save_as_the_base_in_the_first_session_and_after_a_save() {
    let base = oracle();
    for (name, ops) in no_op_shapes() {
        let mut j = open(&base, None);
        run_ops(&mut j, &ops);
        let out = j.save().unwrap();
        assert!(out == base, "{name}: the first session");
        assert_eq!(j.commit_mark(), ops.len() as u64, "{name}");
        // after a save: change something real, save, then the same shape
        // on the new Base (its cells are untouched by the real edit)
        let mut j = open(&base, None);
        run_ops(&mut j, &[num("A4", 0.0)]); // TRUE becomes 0
        let b2 = j.save().unwrap();
        assert!(b2 != base, "{name}");
        run_ops(&mut j, &ops);
        let out = j.save().unwrap();
        assert!(out == b2, "{name}: after a save");
    }
}

#[test]
fn an_op_r1_skips_leaves_no_dirty_node() {
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &[num("A1", 1.0), c1("A3", CellCall::StyleIndex(1))]);
    assert!(j.log().iter().all(|o| !o.applied), "both are skipped");
    assert!(!sheets_dirty(&mut j));
    // a mutant: R1 skips nothing, so the cell node is marked (then restored)
    run_ops(&mut j, &[num("A1", 9.0)]);
    assert!(sheets_dirty(&mut j), "an applied write is dirty");
}

// ---- oracle 12: replay equality and the second session ----

#[test]
fn m1_a_second_session_write_back_keeps_the_first_output() {
    let base = oracle();
    let mut j = open(&base, None);
    run_ops(&mut j, &[num("A1", 6.0)]);
    let out1 = j.save().unwrap();
    run_ops(&mut j, &[num("A1", 7.0), num("A1", 6.0)]);
    let out2 = j.save().unwrap();
    assert!(out2 == out1, "M1");
    // the second session is an ordinary save of a Journal on `out1`
    assert_eq!(j.commit_mark(), 3);
}

#[test]
fn m4_a_later_clean_node_written_and_back_keeps_the_first_output() {
    let base = oracle();
    let mut j = open(&base, None);
    run_ops(&mut j, &[num("A1", 6.0), num("A3", 4.5)]);
    let out1 = j.save().unwrap();
    // A5 is later in the same part: a clean node whose span the save moved
    run_ops(&mut j, &[num("A5", 8.0), formula("A5", "1+1")]);
    let out2 = j.save().unwrap();
    assert!(out2 == out1, "M4");
}

/// After a save the shadow is the reopened output: nothing dirty, the same
/// bytes, and the same derived state as a Journal opened from the output.
fn after_save_shadow_is_a_fresh_open(m: Option<SaveMutant>) {
    let base = oracle();
    let mut j = open(&base, m);
    run_ops(
        &mut j,
        &[
            num("A1", 6.0),
            c1("B3", CellCall::String("new".into())),
            c1("C3", CellCall::Fill(red())),
            formula("A3", "A1+1"),
        ],
    );
    let keys: Vec<CellKey> = ["A1", "B3", "C3", "A3", "C1", "A5"]
        .iter()
        .map(|a| key(&j, a))
        .collect();
    let out = j.save().unwrap();
    assert!(!sheets_dirty(&mut j), "nothing is dirty after the save");
    let mut fresh = open(&out, None);
    same_shadow(&mut j, &mut fresh, &keys);
    // and both go on alike: a write-back of a saved cell, a refusal
    for jj in [&mut j, &mut fresh] {
        run_ops(jj, &[num("A1", 7.0), num("A1", 6.0)]);
    }
    same_shadow(&mut j, &mut fresh, &keys);
    assert!(j.save().unwrap() == out, "the write-back saves the output");
}

#[test]
fn the_shadow_after_a_save_is_a_fresh_open_of_the_output() {
    after_save_shadow_is_a_fresh_open(None);
}

#[test]
fn replay_gives_the_bytes_of_the_live_shadow_before_and_after_a_save() {
    for (base, prefix) in [(oracle(), oracle_prefix()), (group(), group_prefix())] {
        let mut a = open(&base, None);
        feed(&mut a, &prefix);
        let mut b = open(&base, None);
        feed(&mut b, &prefix);
        // b is marked stale, so its save rebuilds the shadow by replay first
        b.stale = Some(crate::journal::replay::Mark {
            log_len: b.log().len(),
            next_seq: b.next_seq(),
        });
        let (oa, ob) = (a.save().unwrap(), b.save().unwrap());
        assert!(oa == ob, "first session");
        // a second session on both
        let more = [
            num("A2", 5.0),
            num("B2", 1.5),
            c1("C3", CellCall::Font(bold())),
        ];
        feed(&mut a, &more);
        feed(&mut b, &more);
        b.stale = Some(crate::journal::replay::Mark {
            log_len: b.log().len(),
            next_seq: b.next_seq(),
        });
        assert!(a.save().unwrap() == b.save().unwrap(), "second session");
    }
}

// ---- R3, R4, C5, C7 against the sequential reference ----

#[test]
fn r3_strips_dependents_and_flags_as_sequential_does() {
    for (base, ops) in [
        (oracle(), vec![num("A1", 9.0)]),
        (oracle(), vec![formula("A3", "A1+1"), num("A2", 8.0)]),
        (group(), vec![num("A2", 3.0)]),
        (group(), vec![num("D1", 21.0), num("A2", 1.5)]),
    ] {
        let out = saved(&base, &ops, None);
        let seq = seq_output(&base, &ops);
        let (a, b) = (parts(&out), parts(&seq));
        assert_eq!(
            a.keys().collect::<Vec<_>>(),
            b.keys().collect::<Vec<_>>(),
            "{ops:?}"
        );
        for n in [
            "xl/worksheets/sheet1.xml",
            "xl/worksheets/sheet2.xml",
            "xl/workbook.xml",
        ] {
            assert_eq!(text(&a, n), text(&b, n), "{n}: {ops:?}");
        }
    }
}

fn r3_scenario(m: Option<SaveMutant>) {
    let out = saved(&oracle(), &[num("A1", 9.0)], m);
    let p = parts(&out);
    assert!(
        text(&p, "xl/workbook.xml").contains("fullCalcOnLoad"),
        "the flag"
    );
    assert!(
        !text(&p, "xl/worksheets/sheet1.xml").contains(r#"<c r="C1"><f>A1*2</f><v>"#),
        "C1 stripped"
    );
}

fn r4_scenario(m: Option<SaveMutant>) {
    let base = oracle();
    let ops = [
        c1("E2", CellCall::String("session only".into())),
        num("E2", 4.0),
        c1("E2", CellCall::Font(italic())),
        c1("E2", CellCall::StyleIndex(0)),
        num("A1", 9.0),
    ];
    let p = parts(&saved(&base, &ops, m));
    let b = parts(&base);
    assert!(
        text(&p, "xl/sharedStrings.xml") == text(&b, "xl/sharedStrings.xml"),
        "sst back to the Base's"
    );
    assert!(
        text(&p, "xl/styles.xml") == text(&b, "xl/styles.xml"),
        "styles back to the Base's"
    );
}

fn c7_scenario(m: Option<SaveMutant>) {
    let base = oracle();
    // `D3` has no cell and no `s`: a style round trip must leave no `s="0"`
    let long = [
        num("D3", 9.0),
        c1("D3", CellCall::Font(bold())),
        c1("D3", CellCall::StyleIndex(0)),
    ];
    let short = [num("D3", 9.0)];
    let (a, b) = (saved(&base, &long, m), saved(&base, &short, None));
    assert_eq!(
        text(&parts(&a), "xl/worksheets/sheet1.xml"),
        text(&parts(&b), "xl/worksheets/sheet1.xml")
    );
}

fn dimension_scenario(m: Option<SaveMutant>) {
    // the Base's dimension is A1:A2; C3 is written and restored, A1 changed
    let base = oracle_workbook("A1:A2");
    let out = saved(&base, &[num("C3", 9.0), num("C3", 7.0), num("A1", 5.0)], m);
    let s = text(&parts(&out), "xl/worksheets/sheet1.xml");
    assert!(s.contains(r#"<dimension ref="A1:A2"/>"#), "{s}");
    // a changed cell outside it does grow it
    let out = saved(&base, &[num("C3", 9.0)], m);
    assert!(text(&parts(&out), "xl/worksheets/sheet1.xml").contains(r#"<dimension ref="A1:C3"/>"#));
}

fn reopen_scenario(m: Option<SaveMutant>) {
    after_save_shadow_is_a_fresh_open(m);
}

/// `scenario` passes unmutated and fails under `m`.
fn kills(m: SaveMutant, scenario: fn(Option<SaveMutant>)) {
    scenario(None);
    let r = std::panic::catch_unwind(|| scenario(Some(m)));
    assert!(r.is_err(), "{m:?} survived");
}

#[test]
fn mutant_no_r3_is_killed() {
    kills(SaveMutant::NoR3, r3_scenario);
}

#[test]
fn mutant_no_r4_is_killed() {
    kills(SaveMutant::NoR4, r4_scenario);
}

#[test]
fn mutant_no_c7_is_killed() {
    kills(SaveMutant::NoC7, c7_scenario);
}

#[test]
fn mutant_dimension_by_restored_cell_is_killed() {
    kills(SaveMutant::DimensionByTracked, dimension_scenario);
}

#[test]
fn mutant_no_reopen_is_killed() {
    kills(SaveMutant::NoReopen, reopen_scenario);
}

// ---- the owner's J1 decision: a restored formula keeps its snapshot cache ----

#[test]
fn set_number_then_the_same_set_formula_keeps_the_snapshot_cache() {
    let base = oracle();
    let mut j = open(&base, None);
    // C1 = A1*2 (cached 2); the formula comes back with its Base cache, and
    // a changed input then strips it (sequential never had a cache after
    // `set_formula`, so the Journal's subset clause holds either way)
    run_ops(&mut j, &[num("C1", 5.0), formula("C1", "A1*2")]);
    assert!(
        j.save().unwrap() == base,
        "no input changed: the cache stays"
    );
    run_ops(
        &mut j,
        &[num("C1", 5.0), formula("C1", "A1*2"), num("A1", 9.0)],
    );
    let out = j.save().unwrap();
    assert!(!text(&parts(&out), "xl/worksheets/sheet1.xml").contains(r#"<f>A1*2</f><v>"#));
}

// ---- oracle 3: save rows ----

#[cfg(feature = "fault-injection")]
pub(super) const STEPS: [SaveStep; 7] = [
    SaveStep::FinishCalc,
    SaveStep::Compact,
    SaveStep::Dimension,
    SaveStep::Canonical,
    SaveStep::Serialize,
    SaveStep::Reopen,
    SaveStep::Swap,
];

#[cfg(feature = "fault-injection")]
fn fault_ops() -> Vec<OpInput> {
    vec![
        num("A1", 9.0),
        c1("E2", CellCall::String("s".into())),
        c1("E2", CellCall::Font(italic())),
        formula("C3", "A1+1"),
        row(2, RowCall::Height(20.0)),
    ]
}

#[test]
#[cfg(feature = "fault-injection")]
fn a_failed_or_panicking_save_changes_nothing_and_a_retry_gives_the_same_bytes() {
    fault_rows(crate::journal::SavePolicy::Reopen);
}

/// The same rows under C6a's `Rebase`: the rebuilt shadow is built before the
/// swap, so a fault at `Reopen` or `Swap` leaves the old shadow and the Base.
#[test]
#[cfg(feature = "fault-injection")]
fn a_failed_or_panicking_save_changes_nothing_under_rebase_too() {
    fault_rows(crate::journal::SavePolicy::Rebase);
}

#[cfg(feature = "fault-injection")]
fn fault_rows(policy: crate::journal::SavePolicy) {
    let base = oracle();
    let ops = fault_ops();
    let reference = saved(&base, &ops, None);
    for step in STEPS {
        for panic in [false, true] {
            let mut j = open(&base, None);
            j.set_save_policy(policy);
            run_ops(&mut j, &ops);
            let log_before = j.log().len();
            j.save_fault = Some((step, panic));
            let r = catch_unwind(AssertUnwindSafe(|| j.save()));
            if panic {
                assert!(r.is_err(), "{step:?}: the panic got out");
                assert!(j.stale.is_some(), "{step:?}: a panic leaves the stale mark");
            } else {
                assert!(
                    matches!(r, Ok(Err(JournalError::Internal { .. }))),
                    "{step:?}: {r:?}"
                );
                assert!(j.stale.is_none() && !j.broken, "{step:?}");
            }
            assert!(
                **j.base() == *base.as_slice(),
                "{step:?}: the Base is unchanged"
            );
            assert_eq!(j.log().len(), log_before, "{step:?}: the log");
            assert_eq!(j.commit_mark(), 0, "{step:?}");
            assert_eq!(j.next_seq(), ops.len() as u64 + 1, "{step:?}");
            if !panic {
                // already rebuilt: the shadow is the twin's
                let mut t = twin(&base, &ops);
                same(&mut j, &mut t);
            }
            // the retry (a panic's mark is settled by the call itself)
            let out = j.save().unwrap();
            assert!(
                out == reference,
                "{step:?} panic={panic}: the retry's bytes"
            );
            assert_eq!(j.commit_mark(), ops.len() as u64);
        }
    }
}

#[test]
#[cfg(feature = "fault-injection")]
fn a_fault_in_the_replay_of_a_failed_save_breaks_the_journal() {
    use crate::workbook::ApplyStep;
    let mut j = open(&oracle(), None);
    run_ops(&mut j, &fault_ops());
    j.save_fault = Some((SaveStep::Compact, false));
    j.replay_fault = Some((ApplyStep::Target, false));
    j.shadow_mut().fault = None;
    // the replay's first op fails: the save's recovery fails
    let r = j.save();
    assert!(matches!(r, Err(JournalError::Internal { .. })), "{r:?}");
    assert!(j.broken);
    assert!(matches!(j.save(), Err(JournalError::Broken { .. })));
}

#[test]
#[cfg(feature = "fault-injection")]
fn mutant_stale_mark_after_step_2_is_killed() {
    // a panic after step 2 must leave the mark; the next call rebuilds
    let scenario = |m: Option<SaveMutant>| {
        let base = oracle();
        let mut j = open(&base, m);
        run_ops(&mut j, &fault_ops());
        j.save_fault = Some((SaveStep::FinishCalc, true));
        let r = catch_unwind(AssertUnwindSafe(|| j.save()));
        assert!(r.is_err());
        assert!(j.stale.is_some(), "a panic after step 2 leaves the mark");
    };
    scenario(None);
    assert!(
        catch_unwind(|| scenario(Some(SaveMutant::StaleAfterStep2))).is_err(),
        "survived"
    );
}

#[test]
#[cfg(feature = "fault-injection")]
fn mutant_publish_before_serialization_is_killed() {
    let scenario = |m: Option<SaveMutant>| {
        let base = oracle();
        let mut j = open(&base, m);
        run_ops(&mut j, &fault_ops());
        j.save_fault = Some((SaveStep::Serialize, false));
        assert!(j.save().is_err());
        assert_eq!(
            j.log().len(),
            fault_ops().len(),
            "the log is unchanged by a failed save"
        );
    };
    scenario(None);
    assert!(
        catch_unwind(|| scenario(Some(SaveMutant::PublishEarly))).is_err(),
        "survived"
    );
}

// ---- R3's seeds (white-box) ----

#[test]
fn seeds_are_content_changes_as_p_compares_and_restores_drop_them() {
    let mut j = open(&oracle(), None);
    // a value then its Base value: no seed; a style-only write: no content seed
    run_ops(
        &mut j,
        &[
            num("A1", 9.0),
            num("A2", 5.0),
            c1("A3", CellCall::Font(italic())),
        ],
    );
    let i = j.calc_inputs().unwrap();
    assert_eq!(i.seeds.len(), 2, "{i:?}");
    assert!(
        i.style_seeds.is_empty(),
        "an insensitive workbook has no style seeds: {i:?}"
    );
    assert!(!i.formula_set_changed);
    run_ops(&mut j, &[num("A1", 1.0), formula("A2", "B1+1")]);
    let i = j.calc_inputs().unwrap();
    assert_eq!(i.seeds.len(), 1, "A1 is restored: {i:?}");
    assert!(i.formula_set_changed, "A2 gained a formula");
    assert!(i.cached.is_empty());
}

// ---- oracle 10: the save's cost against sequential `to_bytes` (not a gate) ----

/// `cargo test -p ooxml-xlsx --release --all-features --lib journal::tests::commit -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn save_cost_against_sequential_to_bytes() {
    use crate::journal::tests::fixtures::large_workbook;
    use std::time::Instant;
    for rows in [10_000u32, 100_000] {
        let base = large_workbook(rows);
        let ops: Vec<OpInput> = (0..2_000u32)
            .map(|i| {
                let r = (i.wrapping_mul(2_654_435_761) % rows) + 1;
                num(
                    &format!("{}{r}", ["A", "C", "E"][(i % 3) as usize]),
                    f64::from(i),
                )
            })
            .collect();
        let mut seq = Workbook::from_bytes(base.clone()).unwrap();
        let mut j = open(&base, None);
        for op in &ops {
            apply_seq(&mut seq, op).unwrap();
            j.append(Api::Native, op.clone()).unwrap();
        }
        let t = Instant::now();
        let a = seq.to_bytes().unwrap();
        let seq_ms = t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        let b = j.save().unwrap();
        let save_ms = t.elapsed().as_secs_f64() * 1e3;
        println!(
            "rows {rows:>7}, {} ops: sequential to_bytes {seq_ms:.1} ms, save (steps 2-7 incl. reopen) {save_ms:.1} ms = {:.2}x ({} vs {} bytes)",
            ops.len(),
            save_ms / seq_ms,
            a.len(),
            b.len()
        );
    }
}

// ---- J1g: oracle 1 saves the Journal that went through faults (PR 206 m4) ----

/// `finish_live` saves the Journal under test itself; a Journal that diverged
/// from the sequential side (an op only it saw) is caught there.
#[test]
fn finish_live_catches_a_journal_that_diverged() {
    let ok = std::panic::catch_unwind(|| {
        let mut p = Pair::new(&oracle());
        p.step(num("A1", 5.0)).unwrap();
        p.finish_live();
    });
    assert!(ok.is_ok(), "the live Journal saves what a replay saves");
    let bad = std::panic::catch_unwind(|| {
        let mut p = Pair::new(&oracle());
        p.step(num("A1", 5.0)).unwrap();
        // an op the sequential side never saw
        p.j.append(Api::Native, num("A2", 9.0)).unwrap();
        p.finish_live();
    });
    assert!(bad.is_err(), "a diverged Journal passed oracle 1");
}
