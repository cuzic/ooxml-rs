//! Oracle 10 (the task's §6; J0b §4.4). Not a gate: it prints numbers.
//!
//! `cargo test -p ooxml-xlsx --release --lib journal::tests::measure -- --ignored --nocapture`
//! with `OOXML_J0_ROWS` (default 10,000) and `OOXML_J0_OPS` (default 2,000)
//! for `append_cost`; `insert_rows_cost` and `axis_vec_cost` take no knobs.

use std::time::Instant;

use super::fixtures::large_workbook;
use super::*;
use crate::journal::ids::{AxisVec, IdCounter};
use crate::reference::MAX_ROWS;
use crate::workbook::CalcPolicy;

fn env(name: &str, default: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// A fixed-seed generator (xorshift).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Random cells of `A`..`J`: half numbers, a quarter strings, a quarter styles.
fn ops(rows: u32, n: u32) -> Vec<OpInput> {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    (0..n)
        .map(|_| {
            let at = CellIndex {
                row: (rng.next() % u64::from(rows)) as u32,
                col: (rng.next() % 10) as u32,
            };
            let call = match rng.next() % 4 {
                0 | 1 => CellCall::Number((rng.next() % 1000) as f64),
                2 => CellCall::String(format!("s{}", rng.next() % 50)),
                _ if rng.next().is_multiple_of(2) => {
                    CellCall::Font(if rng.next().is_multiple_of(2) {
                        bold()
                    } else {
                        italic()
                    })
                }
                _ => CellCall::Fill(if rng.next().is_multiple_of(2) {
                    red()
                } else {
                    blue()
                }),
            };
            OpInput {
                sheet: 0,
                kind: OpKind::Cell { at, call },
            }
        })
        .collect()
}

/// Each op followed by the write that puts the Base value back (numbers only).
fn write_back_ops(rows: u32, n: u32) -> Vec<OpInput> {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut out = Vec::new();
    for _ in 0..n / 2 {
        let at = CellIndex {
            row: (rng.next() % u64::from(rows)) as u32,
            col: (rng.next() % 10) as u32,
        };
        let base = f64::from((at.row + 1) * 10 + at.col);
        out.push(OpInput {
            sheet: 0,
            kind: OpKind::Cell {
                at,
                call: CellCall::Number(base + 1.0),
            },
        });
        out.push(OpInput {
            sheet: 0,
            kind: OpKind::Cell {
                at,
                call: CellCall::Number(base),
            },
        });
    }
    out
}

fn micros(f: impl FnOnce()) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64() * 1e6
}

fn bare(base: &[u8], ops: &[OpInput], policy: CalcPolicy) -> f64 {
    let mut wb = Workbook::from_bytes(base.to_vec()).unwrap();
    wb.set_calc_policy(policy);
    micros(|| {
        for op in ops {
            let _ = super::super::op::apply_seq(&mut wb, op);
        }
    }) / ops.len() as f64
}

fn journal(base: &[u8], ops: &[OpInput]) -> (f64, usize) {
    let mut j = Journal::open(base.to_vec()).unwrap();
    let us = micros(|| {
        for op in ops {
            let _ = j.append(Api::Native, op.clone());
        }
    }) / ops.len() as f64;
    (us, j.open_snapshots())
}

#[test]
#[ignore = "a measurement, not a gate"]
fn append_cost() {
    let (rows, n) = (env("OOXML_J0_ROWS", 10_000), env("OOXML_J0_OPS", 2_000));
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    println!("profile: {profile}, rows {rows}, ops {n}");
    let base = large_workbook(rows);
    println!("base: {} KiB", base.len() / 1024);
    // 1. open
    let t_bare = micros(|| drop(Workbook::from_bytes(base.clone()).unwrap())) / 1e3;
    let t_journal = micros(|| drop(Journal::open(base.clone()).unwrap())) / 1e3;
    println!("open: Workbook::from_bytes {t_bare:.1} ms, Journal::open {t_journal:.1} ms");
    // 2. keyed append, both run orders
    let ops = ops(rows, n);
    for order in ["journal first", "bare first"] {
        let (j, snaps);
        let (keep, strip);
        if order == "journal first" {
            (j, snaps) = journal(&base, &ops);
            keep = bare(&base, &ops, CalcPolicy::KeepStaleCaches);
            strip = bare(&base, &ops, CalcPolicy::default());
        } else {
            keep = bare(&base, &ops, CalcPolicy::KeepStaleCaches);
            strip = bare(&base, &ops, CalcPolicy::default());
            (j, snaps) = journal(&base, &ops);
        }
        println!(
            "{order}: Journal {j:.1} us/op, bare KeepStaleCaches {keep:.1}, bare default {strip:.1}; open snapshots {snaps}"
        );
    }
    // by kind (a diagnostic)
    for (name, keep) in [("numbers", 0), ("strings", 1), ("styles", 2)] {
        let sub: Vec<OpInput> = ops
            .iter()
            .filter(|o| {
                let OpKind::Cell { call, .. } = &o.kind else {
                    return false;
                };
                let k = match call {
                    CellCall::Number(_) => 0,
                    CellCall::String(_) => 1,
                    _ => 2,
                };
                k == keep
            })
            .cloned()
            .collect();
        let (j, _) = journal(&base, &sub);
        let b = bare(&base, &sub, CalcPolicy::KeepStaleCaches);
        println!(
            "  {name} only ({} ops): Journal {j:.1} us/op, bare {b:.1}",
            sub.len()
        );
    }
    // 3. write-back heavy: each op followed by its revert
    let wb_ops = write_back_ops(rows, n);
    let (jw, snaps) = journal(&base, &wb_ops);
    let bw = bare(&base, &wb_ops, CalcPolicy::KeepStaleCaches);
    println!(
        "write-back: Journal {jw:.1} us/op, bare KeepStaleCaches {bw:.1} ({:.1}x); open snapshots {snaps}",
        jw / bw
    );
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn profile() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

/// 10 x `insert_rows(0, 1)` on 100,000 rows, on a bare workbook and on one
/// opened as the shadow is.
#[test]
#[ignore = "a measurement, not a gate"]
fn insert_rows_cost() {
    println!("profile: {}, 100,000 rows x (A..J + K = A*2)", profile());
    let base = large_workbook(100_000);
    for (name, shadow) in [("bare (default policy)", false), ("shadow-like", true)] {
        let mut wb = Workbook::from_bytes(base.clone()).unwrap();
        if shadow {
            wb.set_calc_policy(CalcPolicy::KeepStaleCaches);
            wb.validate_strips = true;
            // as the Journal's shadow is set (C5)
            wb.freeze_dimension = true;
        }
        let ms: Vec<f64> = (0..10)
            .map(|_| {
                micros(|| {
                    wb.worksheet_by_index(0)
                        .unwrap()
                        .insert_rows(0, 1)
                        .expect("insert_rows");
                }) / 1e3
            })
            .collect();
        let each: Vec<String> = ms.iter().map(|m| format!("{m:.1}")).collect();
        println!(
            "{name}: insert_rows(0, 1) x10 in ms: [{}]; first {:.1}, last {:.1}, median {:.1}",
            each.join(", "),
            ms[0],
            ms[9],
            median(ms.clone())
        );
    }
}

/// `AxisVec::<RowId>` costs at R runs.
#[test]
#[ignore = "a measurement, not a gate"]
fn axis_vec_cost() {
    println!("profile: {}", profile());
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    for r in [1usize, 1_000, 10_000] {
        let mut ids = IdCounter::new();
        let mut v = AxisVec::<RowId>::base(MAX_ROWS);
        let step = (MAX_ROWS / r as u32).max(2);
        let mut at = step;
        while v.run_count() < r && at < MAX_ROWS - 1 {
            v.insert(at, 1, &mut ids);
            at += step;
        }
        let runs = v.run_count();
        let ins = micros(|| {
            for _ in 0..10 {
                v.insert(0, 1, &mut ids);
            }
        }) / 10.0;
        let del = micros(|| {
            for _ in 0..10 {
                v.delete(0, 1, &mut ids);
            }
        }) / 10.0;
        let pos: Vec<u32> = (0..10_000)
            .map(|_| (rng.next() % u64::from(MAX_ROWS)) as u32)
            .collect();
        let mut sink = 0u64;
        let id_at = micros(|| {
            for &p in &pos {
                if let RowId::Base(n) = v.id_at(p) {
                    sink += u64::from(n);
                }
            }
        }) / 10_000.0;
        let live: Vec<RowId> = pos[..1_000].iter().map(|&p| v.id_at(p)).collect();
        let index_of = micros(|| {
            for &id in &live {
                sink += u64::from(v.index_of(id).expect("a live id"));
            }
        }) / 1_000.0;
        // the worst case of `index_of` scans every run: the id of the last run,
        // and one that is not on the axis (never issued, and deleted)
        let last = v.id_at(v.len() - 1);
        let dead = v.id_at(1);
        v.delete(1, 1, &mut ids);
        let worst = |id: RowId, sink: &mut u64| {
            let t = micros(|| {
                for _ in 0..1_000 {
                    *sink += u64::from(v.index_of(std::hint::black_box(id)).unwrap_or(0));
                }
            }) / 1_000.0;
            (t, v.index_of(id))
        };
        let (last_us, last_at) = worst(last, &mut sink);
        let (dead_us, dead_at) = worst(dead, &mut sink);
        let (never_us, _) = worst(RowId::New(u64::MAX), &mut sink);
        assert!(last_at.is_some() && dead_at.is_none());
        println!(
            "R = {r} ({runs} runs): insert {ins:.2} us, delete {del:.2} us, id_at {id_at:.3} us, index_of {index_of:.2} us (random live); worst: last run {last_us:.2} us, dead id {dead_us:.2} us, never issued {never_us:.2} us (sink {sink})"
        );
    }
}

/// Oracle 10, J1g: the save (with its rebase) against a sequential `to_bytes`, on
/// the same ops (ADR-0024 §7.3's target is 2x; no gate). `OOXML_J1G_ROWS` is
/// a comma-separated list (default `10000,100000`), `OOXML_J0_OPS` the ops.
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::save_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn save_cost() {
    let n = env("OOXML_J0_OPS", 2_000);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n}", profile());
    for rows in rows {
        let base = large_workbook(rows);
        let ops = ops(rows, n);
        let (mut seq, mut save, mut bytes) = (Vec::new(), Vec::new(), 0);
        for _ in 0..3 {
            // sequential: the ops through the public path, then one `to_bytes`
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            seq.push(micros(|| bytes = wb.to_bytes().unwrap().len()) / 1e3);
            // the Journal: append all, then the save (steps 2-7, the rebase included)
            let mut j = Journal::open(base.clone()).unwrap();
            for op in &ops {
                let _ = j.append(Api::Native, op.clone());
            }
            save.push(micros(|| drop(j.save().unwrap())) / 1e3);
        }
        let (s, j) = (median(seq), median(save));
        println!(
            "rows {rows} ({} KiB base, {} KiB out): sequential to_bytes {s:.1} ms; Journal::save {j:.1} ms ({:.2}x)",
            base.len() / 1024,
            bytes / 1024,
            j / s,
        );
    }
}

/// The second session's append cost per op after a save (§7.3 fixture: the
/// same ops reversed). `OOXML_J1G_ROWS`, `OOXML_J0_OPS` as in `save_cost`.
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::second_session_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn second_session_cost() {
    let n = env("OOXML_J0_OPS", 2_000);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n}", profile());
    for rows in rows {
        let base = large_workbook(rows);
        let ops = ops(rows, n);
        let back: Vec<OpInput> = ops.iter().rev().cloned().collect();
        let mut j = Journal::open(base.clone()).unwrap();
        for op in &ops {
            let _ = j.append(Api::Native, op.clone());
        }
        drop(j.save().unwrap());
        let us = micros(|| {
            for op in &back {
                let _ = j.append(Api::Native, op.clone());
            }
        }) / back.len() as f64;
        println!("rows {rows}: second-session append {us:.1} us/op");
    }
}

/// Oracle 10, C6c: the save with the rebase, against a sequential `to_bytes`, and the second session's append
/// cost per op after each (the same ops reversed, mostly write-backs: the
/// §7.3 fixture). ADR-0024 §7.3's target is 2x a sequential `to_bytes`.
/// `OOXML_J1G_ROWS` is a comma-separated list (default `10000,100000`),
/// `OOXML_J0_OPS` the ops, `OOXML_C6_RUNS` the runs (default 3). ADR-0029 R1 adds the
/// row of the full rebuild (forced on both saves); `OOXML_C6_VARIANTS` picks rows and
/// their order (`rebase`, `full`). R2 removed the reopen rows (the path is gone).
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::rebase_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn rebase_cost() {
    let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    // (name, label, full rebuild forced: ADR-0029 R1's switch)
    let all = [
        ("rebase", "save + rebase (C6c)", false),
        ("full", "save + rebase + full rebuild (ADR-0029, forced)", true),
    ];
    // `OOXML_C6_VARIANTS=full,rebase`: these rows, in this order (default: both)
    let picked: Vec<_> = match std::env::var("OOXML_C6_VARIANTS") {
        Ok(v) => v.split(',').filter_map(|k| all.iter().find(|a| a.0 == k.trim()).copied()).collect(),
        Err(_) => all.to_vec(),
    };
    println!("profile: {}, ops {n}, runs {runs}", profile());
    for rows in rows {
        let base = large_workbook(rows);
        let ops = ops(rows, n);
        let back: Vec<OpInput> = ops.iter().rev().cloned().collect();
        let mut seq = Vec::new();
        // per variant: save ms, then the second session's append µs/op and second save ms
        let mut t: Vec<(Vec<f64>, Vec<f64>, Vec<f64>)> = vec![Default::default(); picked.len()];
        for _ in 0..runs {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            seq.push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            for (i, &(_, _, full)) in picked.iter().enumerate() {
                let _g = full.then(super::rebase::force_full);
                let full_before = super::rebase::full_outcomes();
                let mut j = Journal::open(base.clone()).unwrap();
                for op in &ops {
                    let _ = j.append(Api::Native, op.clone());
                }
                t[i].0.push(micros(|| drop(j.save().unwrap())) / 1e3);
                t[i].1.push(micros(|| {
                    for op in &back {
                        let _ = j.append(Api::Native, op.clone());
                    }
                }) / back.len() as f64);
                t[i].2.push(micros(|| drop(j.save().unwrap())) / 1e3);
                assert_eq!(super::rebase::full_outcomes() - full_before, if full { 2 } else { 0 }, "the full rebuilds of the row");
            }
        }
        let s = median(seq);
        println!("rows {rows}: sequential to_bytes {s:.1} ms");
        for (i, (_, name, ..)) in picked.iter().enumerate() {
            let (a, b, c) = t[i].clone();
            let a = median(a);
            let tail = if b.is_empty() {
                String::new()
            } else {
                let c = median(c);
                format!("; second session {:.1} us/op, second save {c:.1} ms ({:.2}x)", median(b), c / s)
            };
            println!("  {name}: {a:.1} ms ({:.2}x){tail}", a / s);
        }
    }
}

/// The cost of a save that re-renders `xl/metadata.xml`: the §7.3 fixture's ops
/// plus 20 dynamic-array (SEQUENCE) writes, save + rebase, and the second
/// session's save.
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::rebase_cost_dynamic -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn rebase_cost_dynamic() {
        let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n} + 20 dynamic, runs {runs}", profile());
    for rows in rows {
        let base = large_workbook(rows);
        let mut ops = ops(rows, n);
        ops.extend((0..20).map(|i| OpInput {
            sheet: 0,
            kind: OpKind::Cell {
                at: CellIndex { row: 1 + 4 * i, col: 12 },
                call: CellCall::DynamicFormula("_xlfn.SEQUENCE(3)".into()),
            },
        }));
        let back: Vec<OpInput> = ops.iter().rev().cloned().collect();
        let mut seq = Vec::new();
        let mut t: (Vec<f64>, Vec<f64>, Vec<f64>) = Default::default();
        for _ in 0..runs {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            seq.push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            {
                let mut j = Journal::open(base.clone()).unwrap();
                for op in &ops {
                    let _ = j.append(Api::Native, op.clone());
                }
                let before = (super::rebase::outcomes(), super::rebase::full_outcomes());
                t.0.push(micros(|| drop(j.save().unwrap())) / 1e3);
                println!("  first save rebased {} (full rebuild {})", super::rebase::outcomes() - before.0, super::rebase::full_outcomes() - before.1);
                t.1.push(micros(|| {
                    for op in &back {
                        let _ = j.append(Api::Native, op.clone());
                    }
                }) / back.len() as f64);
                t.2.push(micros(|| drop(j.save().unwrap())) / 1e3);
            }
        }
        let s = median(seq);
        println!("rows {rows}: sequential to_bytes {s:.1} ms");
        {
            let name = "save + rebase";
            let (a, b, c) = t.clone();
            let (a, c) = (median(a), median(c));
            println!("  {name}: {a:.1} ms ({:.2}x); second session {:.1} us/op, second save {c:.1} ms ({:.2}x)", a / s, median(b), c / s);
        }
    }
}

/// ADR-0024 C6f: save + rebase of a workbook with a chart sheet, against the
/// path the save took before (the full rebuild since ADR-0029) the bundle was vouched for
/// (`OOXML_NO_CHARTSHEET_BUNDLE=1` is that "before"). The §7.3 fixture, the
/// session's ops plus a chart sheet over the first column.
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::rebase_cost_chartsheet -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn rebase_cost_chartsheet() {
    measuring();
        let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let off = std::env::var_os("OOXML_NO_CHARTSHEET_BUNDLE").is_some();
    super::super::rebase::NO_CHARTSHEET_BUNDLE.with(|c| c.set(off));
    // `OOXML_CS_DROP_REGISTRIES=1`: `add_chart_sheet` drops the registries, as before the follow-up
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(std::env::var_os("OOXML_CS_DROP_REGISTRIES").is_some()));
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n} + a chart sheet, bundle vouched: {}, runs {runs}", profile(), !off);
    for rows in rows {
        let base = large_workbook(rows);
        let mut ops = ops(rows, n);
        let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$50"));
        let add = crate::journal::op::SheetCall::AddChart { name: "Plot".into(), chart: Box::new(chart), position: 1 };
        ops.push(OpInput { sheet: 0, kind: OpKind::Sheet(add) });
        if std::env::var_os("OOXML_C6F_WORKSHEET").is_some() {
            let add = crate::journal::op::SheetCall::Add { name: "Extra".into(), position: 1, id: None };
            *ops.last_mut().unwrap() = OpInput { sheet: 0, kind: OpKind::Sheet(add) };
        }
        let back: Vec<OpInput> = ops[..ops.len() - 1].iter().rev().cloned().collect();
        let mut seq = Vec::new();
        let mut t: (Vec<f64>, Vec<f64>, Vec<f64>) = Default::default();
        for _ in 0..runs {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            seq.push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            {
                let mut j = Journal::open(base.clone()).unwrap();
                for op in &ops {
                    let _ = j.append(Api::Native, op.clone());
                }
                let before = (super::rebase::outcomes(), super::rebase::full_outcomes());
                t.0.push(micros(|| drop(j.save().unwrap())) / 1e3);
                println!("  first save rebased {} (full rebuild {})", super::rebase::outcomes() - before.0, super::rebase::full_outcomes() - before.1);
                t.1.push(micros(|| {
                    for op in &back {
                        let _ = j.append(Api::Native, op.clone());
                    }
                }) / back.len() as f64);
                t.2.push(micros(|| drop(j.save().unwrap())) / 1e3);
            }
        }
        let s = median(seq);
        println!("rows {rows}: sequential to_bytes {s:.1} ms");
        {
            let name = "save + rebase";
            let (a, b, c) = t.clone();
            let (a, c) = (median(a), median(c));
            println!("  {name}: {a:.1} ms ({:.2}x); second session {:.1} us/op, second save {c:.1} ms ({:.2}x)", a / s, median(b), c / s);
        }
    }
    super::super::rebase::NO_CHARTSHEET_BUNDLE.with(|c| c.set(false));
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(false));
}

/// ADR-0024 C6g: save + rebase of a workbook whose session adds external
/// hyperlinks (a worksheet relationships part is re-rendered), against the
/// path the save took before (the full rebuild since ADR-0029) the rule (`OOXML_NO_HYPERLINK_RELS=1` is
/// that "before"). The §7.3 fixture, the session's ops plus 20 links.
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::rebase_cost_hyperlinks -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn rebase_cost_hyperlinks() {
        let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let off = std::env::var_os("OOXML_NO_HYPERLINK_RELS").is_some();
    super::super::rebase::NO_HYPERLINK_RELS.with(|c| c.set(off));
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n} + 20 external hyperlinks, sheet rels vouched: {}, runs {runs}", profile(), !off);
    for rows in rows {
        let base = large_workbook(rows);
        let mut ops = ops(rows, n);
        let plain = ops.len();
        for r in 1..=20 {
            ops.push(super::barrier::link(&format!("Z{r}"), crate::Link::Url(format!("https://example.com/{r}")), None));
        }
        let back: Vec<OpInput> = ops[..plain].iter().rev().cloned().collect();
        let mut seq = Vec::new();
        let mut t: (Vec<f64>, Vec<f64>, Vec<f64>) = Default::default();
        for _ in 0..runs {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            seq.push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            {
                let mut j = Journal::open(base.clone()).unwrap();
                for op in &ops {
                    let _ = j.append(Api::Native, op.clone());
                }
                let before = (super::rebase::outcomes(), super::rebase::full_outcomes());
                t.0.push(micros(|| drop(j.save().unwrap())) / 1e3);
                println!("  first save rebased {} (full rebuild {})", super::rebase::outcomes() - before.0, super::rebase::full_outcomes() - before.1);
                t.1.push(micros(|| {
                    for op in &back {
                        let _ = j.append(Api::Native, op.clone());
                    }
                }) / back.len() as f64);
                t.2.push(micros(|| drop(j.save().unwrap())) / 1e3);
            }
        }
        let s = median(seq);
        println!("rows {rows}: sequential to_bytes {s:.1} ms");
        {
            let name = "save + rebase";
            let (a, b, c) = t.clone();
            let (a, c) = (median(a), median(c));
            println!("  {name}: {a:.1} ms ({:.2}x); second session {:.1} us/op, second save {c:.1} ms ({:.2}x)", a / s, median(b), c / s);
        }
    }
    super::super::rebase::NO_HYPERLINK_RELS.with(|c| c.set(false));
}

/// ADR-0024 C6h: save + rebase of a workbook whose session adds notes (a comments
/// part, a VML drawing and the sheet's relationships are re-rendered), against
/// the path the save took before the rule (the full rebuild since ADR-0029) (`OOXML_NO_COMMENT_PARTS=1`
/// is that "before"). The §7.3 fixture, the session's ops plus 20 notes.
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::rebase_cost_notes -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn rebase_cost_notes() {
        let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let off = std::env::var_os("OOXML_NO_COMMENT_PARTS").is_some();
    super::super::rebase::NO_COMMENT_PARTS.with(|c| c.set(off));
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n} + 20 notes, comment parts vouched: {}, runs {runs}", profile(), !off);
    for rows in rows {
        let base = large_workbook(rows);
        let mut ops = ops(rows, n);
        let plain = ops.len();
        for r in 1..=20 {
            ops.push(super::barrier2::cell_call(&format!("Z{r}"), crate::journal::op::BarrierCall::AddNote(crate::Note::new("n").author("Ana"))));
        }
        let back: Vec<OpInput> = ops[..plain].iter().rev().cloned().collect();
        let mut seq = Vec::new();
        let mut t: (Vec<f64>, Vec<f64>, Vec<f64>) = Default::default();
        for _ in 0..runs {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            seq.push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            {
                let mut j = Journal::open(base.clone()).unwrap();
                for op in &ops {
                    let _ = j.append(Api::Native, op.clone());
                }
                let before = (super::rebase::outcomes(), super::rebase::full_outcomes());
                t.0.push(micros(|| drop(j.save().unwrap())) / 1e3);
                println!("  first save rebased {} (full rebuild {})", super::rebase::outcomes() - before.0, super::rebase::full_outcomes() - before.1);
                t.1.push(micros(|| {
                    for op in &back {
                        let _ = j.append(Api::Native, op.clone());
                    }
                }) / back.len() as f64);
                t.2.push(micros(|| drop(j.save().unwrap())) / 1e3);
            }
        }
        let s = median(seq);
        println!("rows {rows}: sequential to_bytes {s:.1} ms");
        {
            let name = "save + rebase";
            let (a, b, c) = t.clone();
            let (a, c) = (median(a), median(c));
            println!("  {name}: {a:.1} ms ({:.2}x); second session {:.1} us/op, second save {c:.1} ms ({:.2}x)", a / s, median(b), c / s);
        }
    }
    super::super::rebase::NO_COMMENT_PARTS.with(|c| c.set(false));
}

/// ADR-0024 C6i: save + rebase of a workbook whose session adds tables (their parts
/// and the sheet's relationships are re-rendered), against
/// the path the save took before the rule (the full rebuild since ADR-0029) (`OOXML_NO_TABLE_PARTS=1`
/// is that "before"). The §7.3 fixture, the session's ops plus 20 tables.
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::rebase_cost_tables -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn rebase_cost_tables() {
        let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let off = std::env::var_os("OOXML_NO_TABLE_PARTS").is_some();
    super::super::rebase::NO_TABLE_PARTS.with(|c| c.set(off));
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n} + 20 tables, table parts vouched: {}, runs {runs}", profile(), !off);
    for rows in rows {
        let base = large_workbook(rows);
        let mut ops = ops(rows, n);
        let plain = ops.len();
        for k in 0..20 {
            ops.push(super::barrier2::table(&format!("Z{}:AA{}", 1 + 4 * k, 3 + 4 * k), |t| t));
        }
        let back: Vec<OpInput> = ops[..plain].iter().rev().cloned().collect();
        let mut seq = Vec::new();
        let mut t: (Vec<f64>, Vec<f64>, Vec<f64>) = Default::default();
        for _ in 0..runs {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            seq.push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            {
                let mut j = Journal::open(base.clone()).unwrap();
                for op in &ops {
                    let _ = j.append(Api::Native, op.clone());
                }
                let before = (super::rebase::outcomes(), super::rebase::full_outcomes());
                t.0.push(micros(|| drop(j.save().unwrap())) / 1e3);
                println!("  first save rebased {} (full rebuild {})", super::rebase::outcomes() - before.0, super::rebase::full_outcomes() - before.1);
                t.1.push(micros(|| {
                    for op in &back {
                        let _ = j.append(Api::Native, op.clone());
                    }
                }) / back.len() as f64);
                t.2.push(micros(|| drop(j.save().unwrap())) / 1e3);
            }
        }
        let s = median(seq);
        println!("rows {rows}: sequential to_bytes {s:.1} ms");
        {
            let name = "save + rebase";
            let (a, b, c) = t.clone();
            let (a, c) = (median(a), median(c));
            println!("  {name}: {a:.1} ms ({:.2}x); second session {:.1} us/op, second save {c:.1} ms ({:.2}x)", a / s, median(b), c / s);
        }
    }
    super::super::rebase::NO_TABLE_PARTS.with(|c| c.set(false));
}

/// The measurements time the narrowed rebuild, not its verification (a whole rebuild
/// beside it); `OOXML_NARROW_OFF=1` makes every structural op do the whole rebuild
/// (the "before" column of ADR-0024 C6f follow-up 5).
pub(super) fn measuring() {
    crate::workbook::VERIFY_NARROW.with(|c| c.set(false));
    crate::workbook::VERIFY_ROW_SHIFT.with(|c| c.set(false));
    crate::registry::styles::VERIFY_SCAN_MEMO.set(false);
    crate::journal::commit::VERIFY_SERIALIZE_ONCE.set(false);
    crate::edit::VERIFY_SEED_DEDUP.set(false);
    crate::registry::strings::VERIFY_OPEN_COUNTS.set(false);
    crate::rebase::VERIFY_VIEWS_ONLY.set(false);
    crate::registry::strings::VERIFY_SST_SCAN.set(false);
    crate::sheet_ops::grid::VERIFY_RENUMBER.set(false);
    crate::sheet_ops::grid::VERIFY_FORMULA_PATHS.set(false);
    crate::workbook::NARROW_OFF.with(|c| c.set(std::env::var_os("OOXML_NARROW_OFF").is_some()));
    // ADR-0031 C2: `OOXML_C2_OFF=1` takes `copy_sheet`'s old paths
    crate::sheet_ops::copy_sheet::VERIFY_FAST_WALK.set(false);
    crate::sheet_ops::copy_sheet::FULL_WALK.set(std::env::var_os("OOXML_C2_OFF").is_some());
    crate::sheet_ops::copy_sheet::REUSE_TREE_OFF.set(std::env::var_os("OOXML_C2_OFF").is_some());
    crate::registry::VERIFY_TREE_COUNT.set(false);
    crate::sheet_ops::copy_sheet::VERIFY_COPY_KEEP.set(false);
    crate::sheet_ops::copy_sheet::VERIFY_COPY_INDEX.set(false);
    // #655: `OOXML_CENSUS_TREE_OFF=1` scans a clean tree's text for the census (the old path)
    crate::workbook::VERIFY_CENSUS_TREE.set(false);
    crate::workbook::CENSUS_TREE_OFF.set(std::env::var_os("OOXML_CENSUS_TREE_OFF").is_some());
    crate::registry::TREE_COUNT_OFF.set(std::env::var_os("OOXML_C2_OFF").is_some());
}

/// Perf follow-up to C6f: where a chart sheet's save time goes. The §7.3
/// fixture and its ops, then one `add_chart_sheet` (sequential `Workbook`),
/// timed apart from `to_bytes`; also the same with a worksheet add, and
/// `Workbook::rebuild` alone on the same workbook.
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::chart_sheet_phases -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn chart_sheet_phases() {
    measuring();
    let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n}, runs {runs}", profile());
    for rows in rows {
        let base = large_workbook(rows);
        let ops = ops(rows, n);
        let mut m: [Vec<f64>; 6] = Default::default();
        for _ in 0..runs {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            crate::workbook::PROF.with(|p| p.borrow_mut().clear());
            m[0].push(micros(|| wb.rebuild().unwrap()) / 1e3);
            crate::workbook::PROF.with(|p| println!("  rebuild phases: {:?}", p.borrow()));
            let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$50"));
            m[1].push(micros(|| wb.add_chart_sheet("Plot", &chart, 1).unwrap()) / 1e3);
            m[2].push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            m[3].push(micros(|| wb.add_sheet("Extra", 1).unwrap()) / 1e3);
            m[4].push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            let mut wb2 = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb2, op);
            }
            m[5].push(micros(|| drop(wb2.to_bytes().unwrap())) / 1e3);
        }
        println!("rows {rows}: to_bytes without add {:.1} ms; rebuild alone {:.1} ms; add_chart_sheet {:.1} ms, then to_bytes {:.1} ms; add_sheet {:.1} ms, then to_bytes {:.1} ms",
            median(m[5].clone()), median(m[0].clone()), median(m[1].clone()), median(m[2].clone()), median(m[3].clone()), median(m[4].clone()));
    }
}

/// ADR-0024 C6j: save + rebase of a workbook whose session adds images (the drawing, its
/// relationships, the media and the sheet's relationships are re-rendered), against
/// the path the save took before the rule (the full rebuild since ADR-0029) (`OOXML_NO_DRAWING_PARTS=1`
/// is that "before"). The §7.3 fixture, the session's ops plus 20 images.
///
/// `cargo test -p ooxml-xlsx --release --lib journal::tests::measure::rebase_cost_images -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn rebase_cost_images() {
        let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let off = std::env::var_os("OOXML_NO_DRAWING_PARTS").is_some();
    super::super::rebase::NO_DRAWING_PARTS.with(|c| c.set(off));
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    println!("profile: {}, ops {n} + 20 images, drawing parts vouched: {}, runs {runs}", profile(), !off);
    for rows in rows {
        let base = large_workbook(rows);
        let mut ops = ops(rows, n);
        let plain = ops.len();
        for k in 0..20 {
            let at = format!("Z{}", 1 + 4 * k);
            ops.push(if k % 2 == 0 { super::rebase::img(0, &at, None) } else { super::rebase::img_other(0, &at, None) });
        }
        let back: Vec<OpInput> = ops[..plain].iter().rev().cloned().collect();
        let mut seq = Vec::new();
        let mut t: (Vec<f64>, Vec<f64>, Vec<f64>) = Default::default();
        for _ in 0..runs {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            for op in &ops {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            seq.push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            {
                let mut j = Journal::open(base.clone()).unwrap();
                for op in &ops {
                    let _ = j.append(Api::Native, op.clone());
                }
                let before = (super::rebase::outcomes(), super::rebase::full_outcomes());
                t.0.push(micros(|| drop(j.save().unwrap())) / 1e3);
                println!("  first save rebased {} (full rebuild {})", super::rebase::outcomes() - before.0, super::rebase::full_outcomes() - before.1);
                t.1.push(micros(|| {
                    for op in &back {
                        let _ = j.append(Api::Native, op.clone());
                    }
                }) / back.len() as f64);
                t.2.push(micros(|| drop(j.save().unwrap())) / 1e3);
            }
        }
        let s = median(seq);
        println!("rows {rows}: sequential to_bytes {s:.1} ms");
        {
            let name = "save + rebase";
            let (a, b, c) = t.clone();
            let (a, c) = (median(a), median(c));
            println!("  {name}: {a:.1} ms ({:.2}x); second session {:.1} us/op, second save {c:.1} ms ({:.2}x)", a / s, median(b), c / s);
        }
    }
    super::super::rebase::NO_DRAWING_PARTS.with(|c| c.set(false));
}

/// ADR-0024 C6f follow-up (structural ops keep the registries): what the work after
/// each public structural op costs on the §7.3 fixture's workbook (2,000 session
/// writes first, so both registries are active), for the op itself, for the next
/// string write plus the next style write (which scan every sheet when the op
/// dropped the registries) and for the `to_bytes` after them. A Journal save
/// (Rebase) after the ops it logs, against a sequential `to_bytes`, follows.
/// `OOXML_KR_DROP=1` makes every structural op drop the registries, as before
/// (the "before" column). `OOXML_PREFILTER_OFF=1` turns off the rename's scan
/// prefilter, `OOXML_MARKERS_OFF=1` the delete's table/pivot prefilter,
/// `OOXML_PHASES=1` prints the op's phase timers.
///
/// `cargo test -p ooxml-xlsx --release --all-features --lib journal::tests::measure::structural_ops_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn structural_ops_cost() {
    measuring();
        use crate::journal::op::{DeleteMode, SheetCall};
    let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "10000,100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    let only = std::env::var("OOXML_KR_ONLY").ok();
    #[cfg(test)]
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(std::env::var_os("OOXML_KR_DROP").is_some()));
    // `OOXML_PREFILTER_OFF=1`: the rename scans every part and formula (the "before" of the prefilter)
    if std::env::var_os("OOXML_PREFILTER_OFF").is_some() {
        crate::sheet_ops::prefilter_mode::MODE.with(|m| m.set(crate::sheet_ops::prefilter_mode::Mode::Off));
    }
    // `OOXML_MARKERS_OFF=1`: the delete parses every part for tables and pivots (the "before" of its prefilter)
    crate::sheet_ops::prefilter_mode::MARKERS_OFF.with(|m| m.set(std::env::var_os("OOXML_MARKERS_OFF").is_some()));
    type Op = fn(&mut Workbook);
    let sheet1 = |wb: &mut Workbook| wb.sheets.iter().position(|s| s.name == "Sheet1").unwrap();
    let ops_list: Vec<(&str, Op)> = vec![
        ("add_sheet", |wb| wb.add_sheet("Added", 1).unwrap()),
        ("add_chart_sheet", |wb| {
            let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$50"));
            wb.add_chart_sheet("Plot", &chart, 1).unwrap()
        }),
        ("move_sheet", |wb| wb.move_sheet(2, 0).unwrap()),
        ("rename_sheet", |wb| drop(wb.rename_sheet("Extra", "Extra2").unwrap())),
        ("delete_sheet", |wb| drop(wb.delete_sheet("Extra").unwrap())),
        ("set_sheet_state", |wb| wb.set_sheet_state("Extra", crate::SheetState::Hidden).unwrap()),
        ("set_tab_color", |wb| wb.set_tab_color("Sheet1", Some(0x00FF00)).unwrap()),
        ("set_defined_name", |wb| wb.set_defined_name("Kept", "Sheet1!$A$1:$A$3", None, None).unwrap()),
        ("set_print_references", |wb| {
            wb.worksheet_by_name("Sheet1").unwrap().set_print_references(false, &["Sheet1!$A$1:$B$2".to_owned()]).unwrap()
        }),
        ("insert_rows", |wb| drop(wb.worksheet_by_name("Sheet1").unwrap().insert_rows(5, 1).unwrap())),
        ("delete_rows", |wb| drop(wb.worksheet_by_name("Sheet1").unwrap().delete_rows(5, 1).unwrap())),
        // ADR-0033 §9: a second op on the same sheet (the first one untimed)
        ("insert_rows_2nd", |wb| drop(wb.worksheet_by_name("Sheet1").unwrap().insert_rows(5, 1).unwrap())),
        ("delete_rows_2nd", |wb| drop(wb.worksheet_by_name("Sheet1").unwrap().delete_rows(5, 1).unwrap())),
        ("insert_cols", |wb| drop(wb.worksheet_by_name("Sheet1").unwrap().insert_cols(11, 1).unwrap())),
        ("delete_cols", |wb| drop(wb.worksheet_by_name("Sheet1").unwrap().delete_cols(9, 1).unwrap())),
        // the formula column `K`: no style in it (the session's styled cells are in `A`..`J`)
        ("delete_cols_unstyled", |wb| drop(wb.worksheet_by_name("Sheet1").unwrap().delete_cols(10, 1).unwrap())),
        ("rename_table", |wb| drop(wb.rename_table("Sales", "Sales2").unwrap())),
        ("rename_table_column", |wb| drop(wb.rename_table_column("Sales", "h1", "h3").unwrap())),
        ("copy_sheet", |wb| drop(wb.copy_sheet(crate::SheetRef::Name("Sheet1"), "Copy", 1).unwrap())),
    ];
    println!("profile: {}, ops {n}, runs {runs}, drop registries (before): {}", profile(), std::env::var_os("OOXML_KR_DROP").is_some());
    // `OOXML_STYLED=1`: column `B` styled (`large_workbook_with`)
    let styled = std::env::var_os("OOXML_STYLED").is_some();
    for rows in rows {
        let base = super::fixtures::large_workbook_with(rows, styled);
        let session = ops(rows, n);
        // the workbook every op starts from: two more sheets, a table, the session's writes
        let prepared = |base: &[u8]| {
            let mut wb = Workbook::from_bytes(base.to_vec()).unwrap();
            wb.add_sheet("Other", 1).unwrap();
            wb.add_sheet("Extra", 2).unwrap();
            {
                let mut ws = wb.worksheet_by_name("Other").unwrap();
                for (c, h) in ["h1", "h2"].into_iter().enumerate() {
                    ws.cell_mut(0, c as u32).unwrap().set_string(h).unwrap();
                }
                ws.add_table(crate::Table::new(crate::CellRange::parse("A1:B3").unwrap()).name("Sales")).unwrap();
            }
            for op in &session {
                let _ = super::super::op::apply_seq(&mut wb, op);
            }
            wb
        };
        let plain = prepared(&base);
        let s = median((0..runs).map(|_| micros(|| drop(plain.to_bytes().unwrap())) / 1e3).collect());
        println!("rows {rows}: sequential to_bytes {s:.1} ms");
        for (name, op) in &ops_list {
            if only.as_ref().is_some_and(|o| !o.split(',').any(|x| x == *name)) {
                continue;
            }
            let (mut t_op, mut t_next, mut t_str, mut t_bytes) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for _ in 0..runs {
                let mut wb = prepared(&base);
                if name.ends_with("_2nd") {
                    op(&mut wb);
                }
                crate::workbook::PROF.with(|p| p.borrow_mut().clear());
                t_op.push(micros(|| op(&mut wb)) / 1e3);
                if std::env::var_os("OOXML_PHASES").is_some() {
                    crate::workbook::PROF.with(|p| println!("    {name} phases: {:?}", p.borrow()));
                }
                let at = sheet1(&mut wb);
                let write = |wb: &mut Workbook, call: CellCall, row: u32| {
                    let input = OpInput { sheet: at, kind: OpKind::Cell { at: CellIndex { row, col: 0 }, call } };
                    super::super::op::apply_seq(wb, &input).unwrap();
                };
                // the string write alone (the string registry), then the style write
                let one = micros(|| write(&mut wb, CellCall::String("next-write".into()), 20)) / 1e3;
                let two = micros(|| write(&mut wb, CellCall::Fill(red()), 21)) / 1e3;
                t_str.push(one);
                t_next.push(one + two);
                t_bytes.push(micros(|| drop(wb.to_bytes().unwrap())) / 1e3);
            }
            let (o, nx, b, st) = (median(t_op), median(t_next), median(t_bytes), median(t_str));
            println!("  {name:<22} op {o:8.1} ms   next string write {st:8.1} ms   next string+style write {nx:8.1} ms   to_bytes {b:8.1} ms   (write+bytes {:.2}x)", (nx + b) / s);
        }
        // Journal saves, Rebase, for the ops the Journal logs
        let jops: Vec<(&str, OpInput)> = vec![
            ("add_sheet", super::sheets::add("Added", 1)),
            ("move_sheet", super::sheets::mv(0, 1)),
            ("rename_sheet", super::sheets::ren("Extra", "Extra2")),
            ("delete_sheet", super::sheets::del("Extra")),
            ("set_tab_color", super::tab_color::tab(0, &[("rgb", "FF00FF00")])),
            ("insert_rows", OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Row, kind: crate::journal::ids::StepKind::Insert, at: 5, count: 1 } }),
            ("delete_rows", OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Row, kind: crate::journal::ids::StepKind::Delete, at: 5, count: 1 } }),
            ("insert_rows_2nd", OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Row, kind: crate::journal::ids::StepKind::Insert, at: 5, count: 1 } }),
            ("delete_rows_2nd", OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Row, kind: crate::journal::ids::StepKind::Delete, at: 5, count: 1 } }),
            ("insert_cols", OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Col, kind: crate::journal::ids::StepKind::Insert, at: 1, count: 2 } }),
            ("delete_cols", OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Col, kind: crate::journal::ids::StepKind::Delete, at: 1, count: 1 } }),
            ("copy_sheet", OpInput { sheet: 0, kind: OpKind::Sheet(SheetCall::Copy { source: 0, new_name: "Copy".into(), position: 1 }) }),
        ];
        let _ = (DeleteMode::Lenient, std::mem::size_of::<SheetCall>());
        for (name, op) in jops {
            if only.as_ref().is_some_and(|o| !o.split(',').any(|x| x == name)) {
                continue;
            }
            let mut t = Vec::new();
            let mut seqs = Vec::new();
            let mut appends = Vec::new();
            for _ in 0..runs {
                let mut with_extra = Workbook::from_bytes(base.clone()).unwrap();
                with_extra.add_sheet("Extra", 1).unwrap();
                let base2 = with_extra.to_bytes().unwrap();
                let mut j = Journal::open(base2.clone()).unwrap();
                for o in &session {
                    let _ = j.append(Api::Native, o.clone());
                }
                let mut wb = Workbook::from_bytes(base2).unwrap();
                for o in &session {
                    let _ = super::super::op::apply_seq(&mut wb, o);
                }
                if name.ends_with("_2nd") {
                    j.append(Api::Native, op.clone()).unwrap();
                    super::super::op::apply_seq(&mut wb, &op).unwrap();
                }
                crate::workbook::PROF.with(|p| p.borrow_mut().clear());
                let ta = micros(|| { j.append(Api::Native, op.clone()).unwrap(); }) / 1e3;
                appends.push(ta);
                if std::env::var_os("OOXML_PHASES").is_some() {
                    crate::workbook::PROF.with(|p| println!("    journal {name} append {ta:.1} ms phases: {:?}", p.borrow()));
                }
                super::super::op::apply_seq(&mut wb, &op).unwrap();
                let mut seq_out = Vec::new();
                seqs.push(micros(|| seq_out = wb.to_bytes().unwrap()) / 1e3);
                crate::workbook::PROF.with(|p| p.borrow_mut().clear());
                let mut j_out = Vec::new();
                t.push(micros(|| j_out = j.save().unwrap()) / 1e3);
                if std::env::var_os("OOXML_HASH").is_some() {
                    use std::hash::{Hash, Hasher};
                    let h = |b: &[u8]| { let mut s = std::hash::DefaultHasher::new(); b.hash(&mut s); s.finish() };
                    println!("    hash {name}: journal {:016x} sequential {:016x}", h(&j_out), h(&seq_out));
                }
                if std::env::var_os("OOXML_PHASES").is_some() {
                    crate::workbook::PROF.with(|p| println!("    journal {name} save phases: {:?}", p.borrow()));
                }
            }
            let (a, q) = (median(t), median(seqs));
            println!("  journal {name:<14} append {:8.1} ms   save+rebase {a:8.1} ms ({:.2}x of a sequential to_bytes {q:.1} ms)", median(appends), a / q);
        }
    }
    #[cfg(test)]
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(false));
}

/// `large_workbook` and a second sheet whose formula caches a shared string (`t="s"`) that reads
/// `Sheet1`: an insert in `Sheet1` strips it (default policy), taking the cache off the string
/// registry's count.
fn large_strip_workbook(rows: u32) -> Vec<u8> {
    use super::fixtures::{custom_styles, package, plain};
    let base = large_workbook(rows);
    let pkg = ooxml_core::Package::from_bytes(base).unwrap();
    let s1 = String::from_utf8(pkg.read_part("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    let a = s1.find("<dimension").unwrap();
    let b = s1.find("</worksheet>").unwrap();
    let other = r#"<dimension ref="A1:A1"/><sheetData><row r="1"><c r="A1" t="s"><f>INDEX(Sheet1!A1:A5,1)&amp;""</f><v>0</v></c></row></sheetData>"#;
    package(&[("Sheet1", s1[a..b].to_owned()), ("Other", other.into())], &[plain("x")], None, &custom_styles(false))
}

/// What a stripping insert costs (ADR-0024 C6f follow-up 4): the op, the next string write and the
/// next string+style write (a scan of every sheet when the op dropped the string registry), and a
/// Journal save. `OOXML_KR_DROP=1` makes every structural op drop the registries.
///
/// `cargo test -p ooxml-xlsx --release --all-features --lib journal::tests::measure::strip_insert_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn strip_insert_cost() {
        let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS").unwrap_or_else(|_| "10000,100000".into()).split(',').filter_map(|v| v.trim().parse().ok()).collect();
    #[cfg(test)]
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(std::env::var_os("OOXML_KR_DROP").is_some()));
    println!("profile: {}, ops {n}, runs {runs}, drop registries (before): {}", profile(), std::env::var_os("OOXML_KR_DROP").is_some());
    for rows in rows {
        let base = large_strip_workbook(rows);
        let session = ops(rows, n);
        for (name, op) in [
            ("insert_rows", (|wb: &mut Workbook| drop(wb.worksheet_by_name("Sheet1").unwrap().insert_rows(5, 1).unwrap())) as fn(&mut Workbook)),
            ("insert_cols", |wb| drop(wb.worksheet_by_name("Sheet1").unwrap().insert_cols(11, 1).unwrap())),
        ] {
            let (mut t_op, mut t_str, mut t_both, mut t_strips) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for _ in 0..runs {
                let mut wb = Workbook::from_bytes(base.clone()).unwrap();
                for o in &session {
                    let _ = super::super::op::apply_seq(&mut wb, o);
                }
                let before = wb.count_shared_cells().unwrap();
                t_op.push(micros(|| op(&mut wb)) / 1e3);
                t_strips.push(f64::from(u32::try_from(before - wb.count_shared_cells().unwrap()).unwrap()));
                let write = |wb: &mut Workbook, call: CellCall, row: u32| {
                    super::super::op::apply_seq(wb, &OpInput { sheet: 0, kind: OpKind::Cell { at: CellIndex { row, col: 0 }, call } }).unwrap();
                };
                let one = micros(|| write(&mut wb, CellCall::String("next-write".into()), 20)) / 1e3;
                let two = micros(|| write(&mut wb, CellCall::Fill(red()), 21)) / 1e3;
                t_str.push(one);
                t_both.push(one + two);
            }
            println!(
                "rows {rows}: {name:<12} op {:8.1} ms   next string write {:8.1} ms   next string+style write {:8.1} ms   (t=\"s\" caches stripped: {})",
                median(t_op),
                median(t_str),
                median(t_both),
                median(t_strips)
            );
        }
        // a Journal save after the insert (the shadow runs without strips)
        let jop = OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Row, kind: crate::journal::ids::StepKind::Insert, at: 5, count: 1 } };
        let mut t = Vec::new();
        for _ in 0..runs {
            let mut j = Journal::open(base.clone()).unwrap();
            for o in &session {
                let _ = j.append(Api::Native, o.clone());
            }
            j.append(Api::Native, jop.clone()).unwrap();
            t.push(micros(|| drop(j.save().unwrap())) / 1e3);
        }
        println!("rows {rows}: journal insert_rows save+rebase {:8.1} ms", median(t));
    }
    #[cfg(test)]
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(false));
}

/// The fixed cost of a Journal save (the style registry refresh, ADR-0024 C4b note): the §7.3
/// fixture (no session ops), a first save, then one more op and a timed save, per policy:
/// a write of the value the cell already has ("no-op"), a number write, and `insert_rows(5, 1)`.
/// `OOXML_PHASES=1` prints the save's phase timers; `OOXML_STYLED=1` styles column `B` and adds
/// a number and a string write to a cell with the largest `s`. `delta` counts the timed saves
/// whose style refresh took the style delta.
///
/// `cargo test -p ooxml-xlsx --release --all-features --lib journal::tests::measure::save_fixed_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn save_fixed_cost() {
        measuring();
    let runs = env("OOXML_C6_RUNS", 3);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    let phases = std::env::var_os("OOXML_PHASES").is_some();
    println!("profile: {}, runs {runs}", profile());
    // `OOXML_STYLED=1`: column `B` styled, the largest `s` on every fourth row (`B3` has it)
    let styled = std::env::var_os("OOXML_STYLED").is_some();
    let cell = |row: u32, v: f64| OpInput { sheet: 0, kind: OpKind::Cell { at: CellIndex { row, col: 0 }, call: CellCall::Number(v) } };
    for rows in rows {
        let base = super::fixtures::large_workbook_with(rows, styled);
        let mut cases: Vec<(&str, OpInput)> = vec![
            // `A8` holds 80 in the Base
            ("no-op write", cell(7, 80.0)),
            ("one write", cell(7, 81.5)),
            ("insert_rows", OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Row, kind: crate::journal::ids::StepKind::Insert, at: 5, count: 1 } }),
        ];
        if styled {
            let b3 = |call| OpInput { sheet: 0, kind: OpKind::Cell { at: CellIndex { row: 2, col: 1 }, call } };
            cases.push(("B3 number", b3(CellCall::Number(7.5))));
            // re-renders the `c` tag that holds the largest `s`
            cases.push(("B3 string", b3(CellCall::String("x".into()))));
        }
        println!("styled: {styled}");
        {
            for (name, op) in &cases {
                let mut t = Vec::new();
                let mut delta = 0;
                for _ in 0..runs {
                    let mut j = Journal::open(base.clone()).unwrap();
                    // a first save, so the timed one starts from a saved shadow
                    j.append(Api::Native, cell(3, 1.25)).unwrap();
                    drop(j.save().unwrap());
                    j.append(Api::Native, op.clone()).unwrap();
                    crate::workbook::PROF.with(|p| p.borrow_mut().clear());
                    let hits = crate::registry::styles::SCAN_DELTA_HITS.get();
                    t.push(micros(|| drop(j.save().unwrap())) / 1e3);
                    delta += crate::registry::styles::SCAN_DELTA_HITS.get() - hits;
                    if phases {
                        crate::workbook::PROF.with(|p| println!("    {name} phases: {:?}", p.borrow()));
                    }
                }
                println!("rows {rows} {name:<12} save {:8.1} ms, delta {delta}/{runs}", median(t));
            }
        }
    }
}

/// The cost of `Journal::open` (activation) by phase, then one write and a save on the opened
/// Journal: the §7.3 fixture, `OOXML_J1G_ROWS` rows (default 100,000), median of `OOXML_C6_RUNS`
/// (default 3). `OOXML_STYLED=1` styles column `B`. The phases are those of the open and the
/// save (`R4` is the save's); a phase reached more than once is summed.
///
/// `cargo test -p ooxml-xlsx --release --all-features --lib journal::tests::measure::open_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn open_cost() {
    measuring();
    let runs = env("OOXML_C6_RUNS", 3);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    let styled = std::env::var_os("OOXML_STYLED").is_some();
    println!("profile: {}, runs {runs}, styled: {styled}", profile());
    let write = OpInput { sheet: 0, kind: OpKind::Cell { at: CellIndex { row: 7, col: 0 }, call: CellCall::Number(81.5) } };
    for rows in rows {
        let base = super::fixtures::large_workbook_with(rows, styled);
        let (mut open, mut append, mut save) = (Vec::new(), Vec::new(), Vec::new());
        let mut phases: Vec<(&'static str, Vec<f64>)> = Vec::new();
        for _ in 0..runs {
            crate::workbook::PROF.with(|p| p.borrow_mut().clear());
            let mut j = None;
            open.push(micros(|| j = Some(Journal::open(base.clone()).unwrap())) / 1e3);
            let mut j = j.unwrap();
            append.push(micros(|| { j.append(Api::Native, write.clone()).unwrap(); }) / 1e3);
            save.push(micros(|| drop(j.save().unwrap())) / 1e3);
            let mut sums: Vec<(&'static str, f64)> = Vec::new();
            crate::workbook::PROF.with(|p| {
                for &(name, ms) in p.borrow().iter() {
                    match sums.iter_mut().find(|(n, _)| *n == name) {
                        Some(e) => e.1 += ms,
                        None => sums.push((name, ms)),
                    }
                }
            });
            for (name, ms) in sums {
                match phases.iter_mut().find(|(n, _)| *n == name) {
                    Some(e) => e.1.push(ms),
                    None => phases.push((name, vec![ms])),
                }
            }
        }
        println!("rows {rows}: open {:.1} ms, first write {:.2} ms, save {:.1} ms", median(open), median(append), median(save));
        for (name, v) in phases {
            println!("    {name:<32} {:8.1} ms", median(v));
        }
    }
}

/// ADR-0024 C6f follow-up 7: a Journal `set_sheet_state` (the only workbook-only op the Journal
/// takes that ends in a rebuild) after the session's writes: the `append` and the `Rebase` save
/// after it, with a hash of the saved bytes (to compare with another build). The base is
/// `large_workbook` with `Extra` at 1; "show" cases hide the sheet in the base first.
///
/// `cargo test -p ooxml-xlsx --release --all-features --lib journal::tests::measure::sheet_state_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn sheet_state_cost() {
    use crate::SheetState::{Hidden, VeryHidden, Visible};
        use crate::journal::op::BarrierCall::SetSheetState;
    use std::hash::{DefaultHasher, Hash, Hasher};
    measuring();
    let n = env("OOXML_J0_OPS", 2_000);
    let runs = env("OOXML_C6_RUNS", 3);
    let rows: Vec<u32> = std::env::var("OOXML_J1G_ROWS")
        .unwrap_or_else(|_| "100000".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    let on = super::barrier2::on;
    // (name, the sheet hidden in the base, the op)
    let cases: Vec<(&str, Option<&str>, OpInput)> = vec![
        ("hide Extra", None, on(1, SetSheetState(Hidden))),
        ("very hide Extra", None, on(1, SetSheetState(VeryHidden))),
        ("show Extra", Some("Extra"), on(1, SetSheetState(Visible))),
        ("hide Sheet1 (first visible moves)", None, on(0, SetSheetState(Hidden))),
        ("show Sheet1 (first visible moves)", Some("Sheet1"), on(0, SetSheetState(Visible))),
    ];
    println!("profile: {}, ops {n}, runs {runs}", profile());
    for rows in rows {
        let session = ops(rows, n);
        for (name, hidden, op) in &cases {
            let mut with_extra = Workbook::from_bytes(super::fixtures::large_workbook(rows)).unwrap();
            with_extra.add_sheet("Extra", 1).unwrap();
            if let Some(h) = hidden {
                with_extra.set_sheet_state(h, Hidden).unwrap();
            }
            let base = with_extra.to_bytes().unwrap();
            let (mut t_append, mut t_save, mut hashes) = (Vec::new(), Vec::new(), std::collections::BTreeSet::new());
            for _ in 0..runs {
                let mut j = Journal::open(base.clone()).unwrap();
                for o in &session {
                    let _ = j.append(Api::Native, o.clone());
                }
                t_append.push(micros(|| { j.append(Api::Native, op.clone()).unwrap(); }) / 1e3);
                let mut out = Vec::new();
                t_save.push(micros(|| out = j.save().unwrap()) / 1e3);
                let mut h = DefaultHasher::new();
                out.hash(&mut h);
                hashes.insert(format!("{:016x}", h.finish()));
            }
            println!("  rows {rows} {name:<36} append {:8.1} ms   save+rebase {:8.1} ms   output {hashes:?}", median(t_append), median(t_save));
        }
    }
}

/// PR "string write sst": the first string write after the open activates the shared-string
/// registry; a new string and one already in the `sst` ("x"), and the `Rebase` save after it.
///
/// `cargo test -p ooxml-xlsx --release --all-features --lib journal::tests::measure::string_write_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn string_write_cost() {
    measuring();
    let runs = env("OOXML_C6_RUNS", 3);
    let rows = env("OOXML_J1G_ROWS", 100_000);
    println!("profile: {}, runs {runs}", profile());
    let base = super::fixtures::large_workbook_with(rows, false);
    for text in ["new text", "x"] {
        let write = OpInput { sheet: 0, kind: OpKind::Cell { at: CellIndex { row: 7, col: 0 }, call: CellCall::String(text.into()) } };
        let (mut append, mut save, mut hash) = (Vec::new(), Vec::new(), 0u64);
        for _ in 0..runs {
            let mut j = Journal::open(base.clone()).unwrap();
            append.push(micros(|| { j.append(Api::Native, write.clone()).unwrap(); }) / 1e3);
            let mut out = Vec::new();
            save.push(micros(|| out = j.save().unwrap()) / 1e3);
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut h = DefaultHasher::new();
            out.hash(&mut h);
            hash = h.finish();
        }
        println!("rows {rows} {text:?}: first string write {:.1} ms, save {:.1} ms, out {hash:016x}", median(append), median(save));
    }
}

/// ADR-0032 §5, M8 (the spike's S2, repeated by G3): on one sheet of `OOXML_J1G_ROWS` rows (default
/// 100,000; `A` a `t="s"` cell, `B` a number) and an `sst` of as many items, 200 times a number
/// write to `B{i}` and then the XML of shared-string item `i + 1`. Prints each whole loop and the
/// median of `OOXML_C6_RUNS`.
#[test]
#[ignore = "a measurement, not a gate"]
fn shared_string_read_after_write_cost() {
    let runs = env("OOXML_C6_RUNS", 3);
    let rows = env("OOXML_J1G_ROWS", 100_000);
    let template = crate::Workbook::new().unwrap();
    let sheet_part = template.worksheet_part().to_owned();
    let mut pkg = ooxml_core::Package::from_bytes(template.to_bytes().unwrap()).unwrap();
    let ns = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
    let items: String = (0..rows).map(|i| format!("<si><t>s{i}</t></si>")).collect();
    pkg.set_part("xl/sharedStrings.xml", format!("<sst {ns}>{items}</sst>").into_bytes()).unwrap();
    let cells: String = (0..rows).map(|i| format!(r#"<row r="{r}"><c r="A{r}" t="s"><v>{i}</v></c><c r="B{r}"><v>{i}</v></c></row>"#, r = i + 1)).collect();
    pkg.set_part(&sheet_part, format!("<worksheet {ns}><sheetData>{cells}</sheetData></worksheet>").into_bytes()).unwrap();
    let bytes = pkg.to_bytes().unwrap();
    let mut t = Vec::new();
    for _ in 0..runs {
        let mut wb = crate::Workbook::from_bytes(bytes.clone()).unwrap();
        // builds the index
        wb.shared_string_items_xml(&[0]).unwrap();
        t.push(micros(|| {
            for i in 0..200 {
                wb.worksheet_by_index(0).unwrap().cell_mut(i, 1).unwrap().set_number(f64::from(i) + 0.5).unwrap();
                let v = wb.shared_string_items_xml(&[i + 1]).unwrap();
                assert_eq!(v[0].as_deref(), Some(format!("<t>s{}</t>", i + 1).as_str()));
            }
        }) / 1e3);
    }
    println!("profile: {}, rows {rows}: read after write x200 {t:.1?} ms, median {:.1} ms", profile(), median(t.clone()));
}
