//! Spike tests and measurements (throwaway). Mounted as
//! `journal::tests::spike_c6` under the `spike-c6` feature.
//!
//! `cargo test -p ooxml-xlsx --release --features spike-c6 --lib journal::tests::spike_c6 -- --ignored --nocapture`

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

/// A counting allocator (this test binary only): live and peak heap bytes.
struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
// SAFETY: forwards to `System` and only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(live, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        if new >= l.size() {
            let live = LIVE.fetch_add(new - l.size(), Relaxed) + new - l.size();
            PEAK.fetch_max(live, Relaxed);
        } else {
            LIVE.fetch_sub(l.size() - new, Relaxed);
        }
        unsafe { System.realloc(p, l, new) }
    }
}
#[global_allocator]
static ALLOC: Counting = Counting;

/// (result, ms, peak heap above the starting point in MiB, live heap kept in MiB)
fn measured<T>(f: impl FnOnce() -> T) -> (T, f64, f64, f64) {
    let start = LIVE.load(Relaxed);
    PEAK.store(start, Relaxed);
    let t = Instant::now();
    let r = f();
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let mib = |b: usize| b as f64 / 1048576.0;
    (r, ms, mib(PEAK.load(Relaxed).saturating_sub(start)), mib(LIVE.load(Relaxed)) - mib(start))
}

use super::fixtures::large_workbook;
use super::*;
use crate::spike_c6;

fn env(name: &str, default: u32) -> u32 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// The §7.3 mix (measure.rs `ops`): half numbers, a quarter strings, a quarter styles.
fn ops(rows: u32, n: u32, seed: u64) -> Vec<OpInput> {
    let mut rng = Rng(seed);
    (0..n)
        .map(|_| {
            let at = CellIndex { row: (rng.next() % u64::from(rows)) as u32, col: (rng.next() % 10) as u32 };
            let call = match rng.next() % 4 {
                0 | 1 => CellCall::Number((rng.next() % 1000) as f64),
                2 => CellCall::String(format!("s{}", rng.next() % 50)),
                _ if rng.next().is_multiple_of(2) => {
                    CellCall::Font(if rng.next().is_multiple_of(2) { bold() } else { italic() })
                }
                _ => CellCall::Fill(if rng.next().is_multiple_of(2) { red() } else { blue() }),
            };
            OpInput { sheet: 0, kind: OpKind::Cell { at, call } }
        })
        .collect()
}

fn micros(f: impl FnOnce()) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64() * 1e6
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// Q2 at the workbook level: a workbook that rebased on its own output, then
/// took more edits, saves the same bytes as a workbook reopened from that
/// output and given the same edits. Three sessions; sizes small.
#[test]
fn workbook_rebase_equals_reopen() {
    for seed in 1..=40u64 {
        let rows = 30;
        let mut a = Workbook::from_bytes(large_workbook(rows)).unwrap();
        for session in 0..3u64 {
            let first = ops(rows, 25, seed * 97 + session);
            for op in &first {
                let _ = super::super::op::apply_seq(&mut a, op);
            }
            let (out, _) = a.to_bytes_rebase().unwrap();
            assert_eq!(out, Workbook::to_bytes(&a).unwrap(), "seed {seed} session {session}: a clean rebased workbook must save its output");
            let mut b = Workbook::from_bytes(out).unwrap();
            let second = ops(rows, 25, seed * 131 + session + 7);
            for op in &second {
                let ra = super::super::op::apply_seq(&mut a, op).is_ok();
                let rb = super::super::op::apply_seq(&mut b, op).is_ok();
                assert_eq!(ra, rb, "seed {seed}: same refusal");
            }
            assert_eq!(a.to_bytes().unwrap(), b.to_bytes().unwrap(), "seed {seed} session {session}: edit after rebase != edit after reopen");
            // continue from the reopened copy's edited state as the shared prefix
            a = b;
        }
    }
}

/// Oracle 10 for C6 (the spike): save alone, save + reopen (A'), save + rebase
/// by the span walk, a sequential `to_bytes`, and the second session's append
/// cost per op (the same ops reversed) after each. Release, `OOXML_C6_RUNS` runs.
#[test]
#[ignore = "a measurement, not a gate"]
fn spike_rebase_cost() {
    let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n}, runs {runs}", if cfg!(debug_assertions) { "debug" } else { "release" });
    for rows in rows {
        let base = large_workbook(rows);
        let ops = ops(rows, n, 0x9E37_79B9_7F4A_7C15);
        let back: Vec<OpInput> = ops.iter().rev().cloned().collect();
        let mut seq = Vec::new();
        // per variant: save ms, second session append us/op, second save ms, walk stats
        let mut t: [(Vec<f64>, Vec<f64>, Vec<f64>); 3] = Default::default();
        let mut stats = None;
        let mut counts_ms = Vec::new();
        // Q1: the same tree serialized plainly and rebased: ms, peak MiB, kept MiB
        let (mut q_plain, mut q_rebase) = (Vec::new(), Vec::new());
        for _ in 0..runs {
            let mut j = Journal::open(base.clone()).unwrap();
            for op in &ops {
                let _ = j.append(Api::Native, op.clone());
            }
            let (f1, f2) = (j.shadow.fork(), j.shadow.fork());
            let (plain, p_ms, p_peak, _) = measured(|| f1.to_bytes().unwrap());
            let mut f2 = f2;
            let (rebased, r_ms, r_peak, r_kept) = measured(|| f2.to_bytes_rebase().unwrap());
            assert_eq!(plain, rebased.0, "the rebase output is the plain output");
            q_plain.push((p_ms, p_peak));
            q_rebase.push((r_ms, r_peak, r_kept));
            stats = Some(rebased.1);
        }
        for _ in 0..runs {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            seq.push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            for (i, (mode, no_reopen)) in [(false, true), (false, false), (true, false)].into_iter().enumerate() {
                spike_c6::set_enabled(Some(mode));
                let mut j = Journal::open(base.clone()).unwrap();
                if no_reopen {
                    j.mutant = Some(crate::journal::commit::SaveMutant::NoReopen);
                }
                for op in &ops {
                    let _ = j.append(Api::Native, op.clone());
                }
                t[i].0.push(micros(|| drop(j.save().unwrap())) / 1e3);
                if mode {
                    counts_ms.push(spike_c6::COUNTS_MS.with(|m| m.get()));
                    stats = spike_c6::LAST.with(|l| l.get());
                }
                t[i].1.push(micros(|| {
                    for op in &back {
                        let _ = j.append(Api::Native, op.clone());
                    }
                }) / back.len() as f64);
                t[i].2.push(micros(|| drop(j.save().unwrap())) / 1e3);
            }
        }
        spike_c6::set_enabled(None);
        let s = median(seq);
        println!("rows {rows}: sequential to_bytes {s:.1} ms");
        for (i, name) in ["save, shadow kept (old spans)", "save + reopen (A')", "save + span-walk rebase"].into_iter().enumerate() {
            let (a, b, c) = t[i].clone();
            let (a, c) = (median(a), median(c));
            println!("  {name}: {a:.1} ms ({:.2}x); second session {:.1} us/op, second save {c:.1} ms ({:.2}x)", a / s, median(b), c / s);
        }
        println!("  walk: {stats:?}; of the rebase save, re-reading the Base counts (base_sst_counts, base_style_counts): {:.1} ms", median(counts_ms.clone()));
        let med = |v: Vec<f64>| median(v);
        println!(
            "  Q1 plain to_bytes {:.1} ms (peak +{:.1} MiB); rebase to_bytes {:.1} ms (peak +{:.1} MiB, kept +{:.1} MiB after dropping the output)",
            med(q_plain.iter().map(|x| x.0).collect()),
            med(q_plain.iter().map(|x| x.1).collect()),
            med(q_rebase.iter().map(|x| x.0).collect()),
            med(q_rebase.iter().map(|x| x.1).collect()),
            med(q_rebase.iter().map(|x| x.2).collect())
        );
    }
}

/// Parts that are added, removed and rewritten between saves (a new sheet, an
/// insert/delete of rows, a deleted sheet) rebase like a reopen too.
#[test]
fn structural_session_rebase_equals_reopen() {
    for seed in 1..=15u64 {
        let rows = 20;
        let mut a = Workbook::from_bytes(large_workbook(rows)).unwrap();
        let mut b: Option<Workbook> = None;
        for session in 0..5u64 {
            // `a` and (after the first save) `b` take the same structural op and edits
            for w in std::iter::once(&mut a).chain(b.as_mut()) {
                match session {
                    0 => w.add_sheet("Extra", 1).unwrap(),
                    1 => drop(w.worksheet_by_index(0).unwrap().insert_rows(3, 2).unwrap()),
                    2 => drop(w.worksheet_by_index(0).unwrap().delete_rows(5, 1).unwrap()),
                    3 => drop(w.delete_sheet("Extra").unwrap()),
                    _ => w.add_sheet("Again", 1).unwrap(), // the removed part's name is not reused after a reopen either
                }
                for op in ops(rows, 15, seed * 31 + session).iter().map(|o| OpInput { sheet: usize::from(session < 3 || session == 4 && o.sheet == 0 && seed % 2 == 0), kind: o.kind.clone() }) {
                    let _ = super::super::op::apply_seq(w, &op);
                }
            }
            if let Some(b) = &b {
                assert_eq!(a.to_bytes().unwrap(), b.to_bytes().unwrap(), "seed {seed} session {session}: rebased != reopened");
            }
            let (out, _) = a.to_bytes_rebase().unwrap();
            b = Some(Workbook::from_bytes(out).unwrap());
        }
    }
}
