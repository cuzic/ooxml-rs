//! Range writes into a new workbook: the Journal against the sequential
//! `Workbook`, 10,000 and 40,000 cells (issue #521). Each Journal case should
//! take about 4 times as long at 40,000 cells as at 10,000 (linear); the
//! ratio is printed, not asserted.
//!
//! cargo bench -p ooxml-bench --bench range_write

use std::hint::black_box;
use std::time::{Duration, Instant};

use ooxml_xlsx::{CellIndex, CellWrite, Journal, SheetRef, Workbook};

const COLS: u32 = 10;

fn cells(n: u32) -> Vec<(CellIndex, CellWrite<'static>)> {
    (0..n)
        .map(|i| (CellIndex { row: i / COLS, col: i % COLS }, CellWrite::Number(f64::from(i) + 0.5)))
        .collect()
}

/// The best of three runs of `f` on a new object each time.
fn best<T>(mut setup: impl FnMut() -> T, mut f: impl FnMut(&mut T)) -> Duration {
    (0..3)
        .map(|_| {
            let mut state = setup();
            let start = Instant::now();
            f(&mut state);
            let elapsed = start.elapsed();
            black_box(&state);
            elapsed
        })
        .min()
        .unwrap()
}

fn main() {
    let sizes = [10_000u32, 40_000];
    type Case = (&'static str, fn(u32) -> Duration);
    let cases: [Case; 4] = [
        ("journal/write_cells", |n| {
            let w = cells(n);
            best(|| Journal::new().unwrap(), |j| j.write_cells(SheetRef::Index(0), &w).unwrap())
        }),
        ("journal/write_changed_cells", |n| {
            let w = cells(n);
            best(|| Journal::new().unwrap(), |j| {
                black_box(j.write_changed_cells(SheetRef::Index(0), &w).unwrap());
            })
        }),
        ("sequential/write_cells", |n| {
            let w = cells(n);
            best(|| Workbook::new().unwrap(), |wb| wb.write_cells(SheetRef::Index(0), &w).unwrap())
        }),
        ("sequential/write_changed_cells", |n| {
            let w = cells(n);
            best(|| Workbook::new().unwrap(), |wb| {
                black_box(wb.write_changed_cells(SheetRef::Index(0), &w).unwrap());
            })
        }),
    ];
    println!("{:<34} {:>12} {:>12} {:>8}", "case", "10,000", "40,000", "ratio");
    for (name, run) in cases {
        let [small, large] = sizes.map(run);
        println!(
            "{name:<34} {:>9.1} ms {:>9.1} ms {:>7.1}x",
            small.as_secs_f64() * 1e3,
            large.as_secs_f64() * 1e3,
            large.as_secs_f64() / small.as_secs_f64()
        );
    }
}
