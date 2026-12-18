//! ADR-0030 D1 at the workbook: every xlsx `Package` carries the worksheet
//! chunk boundaries (13), and a chunked sheet is written alike by a Journal
//! save, `to_bytes_rebasable`, `Workbook::to_bytes` and a reopen (2, 3), and
//! read by `zip` and calamine (4).

use std::io::{Cursor, Read};
use std::time::{Duration, UNIX_EPOCH};

use ooxml_core::Package;

use super::fixtures::large_workbook;
use crate::journal::Journal as Inner;
use crate::mutant_hooks::{Guard, Hook};
use crate::{CellIndex, CellWrite, Journal, SheetRef, Workbook};

const SHEET: &str = "xl/worksheets/sheet1.xml";

/// 5,000 rows: about 1.2 MiB of sheet text, five row groups.
fn base() -> Vec<u8> {
    large_workbook(5_000)
}

fn raw(zip: &[u8], name: &str) -> Vec<u8> {
    let mut a = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
    let i = a.index_for_name(name).unwrap();
    let mut v = Vec::new();
    a.by_index_raw(i).unwrap().read_to_end(&mut v).unwrap();
    v
}

/// Full-flush markers and the `03 00` final block: the §1 stream, not zlib's one stream.
fn chunked(zip: &[u8], name: &str) -> bool {
    let raw = raw(zip, name);
    raw.ends_with(&[0x03, 0x00]) && raw.windows(4).filter(|w| *w == [0, 0, 0xff, 0xff]).count() >= 2
}

fn splits(pkg: &mut Package, part: &str, body: &[u8]) -> bool {
    pkg.set_part(part, body.to_vec()).unwrap();
    chunked(&pkg.to_bytes().unwrap(), part)
}

/// Round 2 m6, D1 (13): the `Package` of every construction path splits a
/// ≥ 1 MiB sheet with several row groups. The paths are those of
/// `Workbook::load_package`'s callers and the Journal's shadow.
#[test]
fn every_xlsx_package_splits_a_large_sheet() {
    let base = base();
    let body = Package::from_bytes(base.clone()).unwrap().read_part(SHEET).unwrap();
    assert!(body.len() >= 1 << 20, "{} bytes", body.len());
    let time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let books: Vec<(&str, Workbook)> = vec![
        ("Workbook::from_bytes", Workbook::from_bytes(base.clone()).unwrap()),
        ("Workbook::from_bytes_allow_empty", Workbook::from_bytes_allow_empty(base.clone()).unwrap()),
        ("Workbook::from_package", Workbook::from_package(Package::from_bytes(base.clone()).unwrap()).unwrap()),
        ("Workbook::new_at (template)", Workbook::new_at(time).unwrap()),
        ("Workbook::fork", Workbook::from_package(Package::from_bytes(base.clone()).unwrap()).unwrap().fork()),
    ];
    for (path, mut wb) in books {
        assert!(splits(&mut wb.pkg, SHEET, &body), "{path}");
    }
    let mut empty = Workbook::new_empty_at(time).unwrap();
    empty.add_sheet("S", 0).unwrap();
    let part = empty.sheets[0].part.clone().unwrap();
    assert!(splits(&mut empty.pkg, &part, &body), "Workbook::new_empty_at");

    let mut shadow = Inner::open(base.clone()).unwrap();
    assert!(splits(&mut shadow.shadow_mut().pkg, SHEET, &body), "Journal shadow at open");
    let mut replayed = Inner::open(base.clone()).unwrap();
    replayed.rebuild().unwrap();
    assert!(splits(&mut replayed.shadow_mut().pkg, SHEET, &body), "Journal shadow after a replay (recover)");
    let mut saved = Inner::open(base.clone()).unwrap();
    saved.save().unwrap();
    assert!(splits(&mut saved.shadow_mut().pkg, SHEET, &body), "Journal shadow after a save (rebased)");
}

fn edit(wb: &mut Workbook, row: u32, value: f64) {
    wb.worksheet_by_index(0).unwrap().cell_mut(row, 0).unwrap().set_number(value).unwrap();
}

fn journal_edit(j: &mut Journal, row: u32, value: f64) {
    j.write_cells(SheetRef::Index(0), &[(CellIndex::new(row, 0).unwrap(), CellWrite::Number(value))]).unwrap();
}

/// D1 (2), (3) and §1 consequences on a chunked sheet: `to_bytes_rebasable`
/// equals `to_bytes`, an untouched reopen is byte-identical, and a Journal's
/// later save equals a reopen of its first save with the same edit.
#[test]
fn a_chunked_sheet_is_written_alike_on_every_path() {
    let base = base();
    let mut wb = Workbook::from_bytes(base.clone()).unwrap();
    edit(&mut wb, 3_000, 0.5);
    let out = wb.to_bytes().unwrap();
    assert!(chunked(&out, SHEET));
    assert_eq!(&*wb.to_bytes_rebasable().unwrap().0, &out[..], "to_bytes_rebasable");
    assert_eq!(Workbook::from_bytes(out.clone()).unwrap().to_bytes().unwrap(), out, "untouched reopen");

    let mut j = Journal::from_bytes(base).unwrap();
    journal_edit(&mut j, 3_000, 0.5);
    let first = j.to_bytes().unwrap();
    assert!(chunked(&first, SHEET));
    journal_edit(&mut j, 10, 7.0);
    let second = j.to_bytes().unwrap();
    let mut reopened = Journal::from_bytes(first).unwrap();
    journal_edit(&mut reopened, 10, 7.0);
    assert_eq!(reopened.to_bytes().unwrap(), second, "a later save equals a reopen + the same edit");
    assert!(chunked(&second, SHEET));
}

/// §2: the export paths write a large edited sheet as one stream, as before.
#[test]
fn the_exports_do_not_chunk() {
    let mut wb = Workbook::from_bytes(base()).unwrap();
    edit(&mut wb, 3_000, 0.5);
    assert!(chunked(&wb.to_bytes().unwrap(), SHEET));
    assert!(!chunked(&wb.to_bytes_without_cell_styles(None, None, None).unwrap(), SHEET));
    assert!(!chunked(&wb.to_bytes_without_cell_styles(Some(false), None, None).unwrap(), SHEET));
}

/// D1 (4): calamine reads the chunked sheet, with the edit.
#[test]
fn calamine_reads_a_chunked_sheet() {
    use calamine::Reader;
    let mut wb = Workbook::from_bytes(base()).unwrap();
    edit(&mut wb, 4_999, 0.25);
    let out = wb.to_bytes().unwrap();
    assert!(chunked(&out, SHEET));
    let mut book = calamine::Xlsx::new(Cursor::new(out)).unwrap();
    let range = book.worksheet_range("Sheet1").unwrap();
    assert_eq!(range.height(), 5_000);
    for r in [0usize, 1_023, 1_024, 2_500, 4_998] {
        assert_eq!(range.get((r, 1)), Some(&calamine::Data::Float(((r + 1) * 10 + 1) as f64)), "B{}", r + 1);
    }
    assert_eq!(range.get((4_999, 0)), Some(&calamine::Data::Float(0.25)));
}

/// The mutant of the registration place (D1 mutant "register only in `from_bytes`").
#[test]
fn registration_mutant_is_killed() {
    let _on = Guard::set(Hook::ChunkRegisterOnlyFromBytes);
    assert!(std::panic::catch_unwind(every_xlsx_package_splits_a_large_sheet).is_err(), "survives every_xlsx_package_splits_a_large_sheet");
}

/// D1 (10): first-save size and single-thread time at R = 1,024 on the 100k
/// fixture (ADR-0024 §7.3). Times `Package::to_bytes` with the sheet text
/// pre-serialized (a `set_part`), chunked and as one stream, and the same call
/// with the sheet untouched (raw-copied), whose time is the rest of the save.
///
/// `cargo test --release -p ooxml-xlsx --lib chunked_first_save -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn chunked_first_save_size_and_time() {
    use std::time::Instant;
    const CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
    let base = large_workbook(100_000);
    let text = Package::from_bytes(base.clone()).unwrap().read_part(SHEET).unwrap();
    let median = |f: &dyn Fn() -> Vec<u8>| {
        let mut runs: Vec<(f64, Vec<u8>)> = (0..3)
            .map(|_| {
                let t = Instant::now();
                let out = f();
                (t.elapsed().as_secs_f64() * 1e3, out)
            })
            .collect();
        runs.sort_by(|a, b| a.0.total_cmp(&b.0));
        runs.swap_remove(1)
    };
    let untouched = Package::from_bytes(base.clone()).unwrap();
    let mut plain = Package::from_bytes(base.clone()).unwrap();
    plain.set_part(SHEET, text.clone()).unwrap();
    let mut split = Package::from_bytes(base).unwrap();
    split.set_chunk_boundaries(CT, crate::sheet_chunks::boundaries);
    split.set_part(SHEET, text.clone()).unwrap();
    let (rest_ms, _) = median(&|| untouched.to_bytes().unwrap());
    let (plain_ms, plain_out) = median(&|| plain.to_bytes().unwrap());
    let (split_ms, split_out) = median(&|| split.to_bytes().unwrap());
    let (plain_len, split_len) = (raw(&plain_out, SHEET).len(), raw(&split_out, SHEET).len());
    assert!(chunked(&split_out, SHEET) && !chunked(&plain_out, SHEET));
    let chunks = crate::sheet_chunks::boundaries(&text).len();
    println!("profile: {}", if cfg!(debug_assertions) { "debug" } else { "release" });
    println!("sheet1.xml: {} bytes of text, {chunks} chunks", text.len());
    println!("to_bytes, sheet untouched (rest of the save): {rest_ms:.1} ms (median of 3)");
    println!("to_bytes, one stream: {plain_ms:.1} ms, entry {plain_len} bytes");
    println!(
        "to_bytes, chunked (this build: parallel-deflate {}): {split_ms:.1} ms, entry {split_len} bytes ({:+.2}%)",
        cfg!(feature = "parallel-deflate"),
        (split_len as f64 / plain_len as f64 - 1.0) * 100.0
    );
}
