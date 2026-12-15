//! ADR-0023 oracle 14. Set OOXML_RANGE_BENCH_DIR to a new scratch directory.

use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant};

use ooxml_xlsx::{CellRange, ReadOptions, SheetRef, Workbook};
use rust_xlsxwriter::{Format, Formula};

const ROWS: u32 = 10_000;
const COLS: u16 = 100;

#[derive(Clone, Copy)]
enum Input {
    Numeric,
    SharedStrings,
    Styles,
}

fn generate(path: &Path, input: Input) {
    let formats: Vec<_> = match input {
        Input::Styles => (0..ROWS)
            .map(|row| {
                Format::new()
                    .set_font_color(0x00_30_00 + row / 100)
                    .set_background_color(0xD0_D0_00 + row % 100)
                    .set_num_format("0.00")
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut writer = rust_xlsxwriter::Workbook::new();
    let sheet = writer.add_worksheet();
    for row in 0..ROWS {
        for col in 0..COLS {
            match input {
                Input::Numeric if (row, col) == (0, 1) => {
                    sheet
                        .write_formula(row, col, Formula::new("=A1*2").set_result("2"))
                        .unwrap();
                }
                Input::Numeric => {
                    sheet
                        .write_number(row, col, row + u32::from(col) + 1)
                        .unwrap();
                }
                Input::SharedStrings => {
                    sheet
                        .write_string(
                            row,
                            col,
                            format!("shared {}", (row + u32::from(col)) % ROWS),
                        )
                        .unwrap();
                }
                Input::Styles => {
                    sheet
                        .write_number_with_format(row, col, row, &formats[row as usize])
                        .unwrap();
                }
            }
        }
    }
    writer.save(path).unwrap();
}

/// Median elapsed time, excluding destruction of the result.
fn median<T>(mut run: impl FnMut() -> T) -> Duration {
    let mut times = [Duration::ZERO; 5];
    for time in &mut times {
        let start = Instant::now();
        let result = black_box(run());
        *time = start.elapsed();
        drop(result);
    }
    times.sort_unstable();
    times[2]
}

fn main() {
    let Some(dir) = std::env::var_os("OOXML_RANGE_BENCH_DIR") else {
        eprintln!("set OOXML_RANGE_BENCH_DIR to a new scratch directory");
        return;
    };
    let dir = Path::new(&dir);
    std::fs::create_dir(dir).unwrap();
    println!("| 1M-cell input | Open (ms) | Warm cells()/value() (ms) | Warm read_range (ms) |");
    println!("|---|---:|---:|---:|");
    let range = CellRange::parse("A1:CV10000").unwrap();
    for (name, input) in [
        ("Numeric", Input::Numeric),
        ("Shared strings", Input::SharedStrings),
        ("10,000 styles", Input::Styles),
    ] {
        let path = dir.join(format!("{name}.xlsx"));
        generate(&path, input);
        let open = median(|| Workbook::open(&path).unwrap());
        let mut wb = Workbook::open(&path).unwrap();
        wb.read_range(SheetRef::Index(0), range, &ReadOptions::default())
            .unwrap();
        let scan = median(|| {
            let worksheet = wb.worksheet_by_index(0).unwrap();
            for cell in worksheet.cells() {
                black_box(cell.unwrap().value().unwrap());
            }
        });
        let read = median(|| {
            wb.read_range(SheetRef::Index(0), range, &ReadOptions::default())
                .unwrap()
        });
        println!(
            "| {name} | {:.2} | {:.2} | {:.2} |",
            open.as_secs_f64() * 1000.0,
            scan.as_secs_f64() * 1000.0,
            read.as_secs_f64() * 1000.0,
        );
    }
}
