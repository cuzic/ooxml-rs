//! ADR-0030 D1 at the workbook: every xlsx `Package` carries the worksheet
//! chunk boundaries (13), and a chunked sheet is written alike by a Journal
//! save, `to_bytes_rebasable`, `Workbook::to_bytes` and a reopen (2, 3), and
//! read by `zip` and calamine (4). D3: a later save of the same Journal reuses
//! the chunks the rebase kept, and a failed or declined rebase installs none.

use std::io::{Cursor, Read};
use std::time::{Duration, UNIX_EPOCH};

use ooxml_core::Package;

use super::commit::{open, run_ops};
use super::fixtures::large_workbook;
use super::{WriteValue, write_cells};
use crate::lib_journal::commit::SaveMutant;
use crate::lib_journal::Journal as Inner;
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
        assert!(splits(&mut wb.ts_pkg_mut(), SHEET, &body), "{path}");
    }
    let mut empty = Workbook::new_empty_at(time).unwrap();
    empty.add_sheet("S", 0).unwrap();
    let part = empty.ts_sheets()[0].ts_part().clone().unwrap();
    assert!(splits(&mut empty.ts_pkg_mut(), &part, &body), "Workbook::new_empty_at");

    let mut shadow = Inner::open(base.clone()).unwrap();
    assert!(splits(&mut shadow.shadow_mut().ts_pkg_mut(), SHEET, &body), "Journal shadow at open");
    let mut replayed = Inner::open(base.clone()).unwrap();
    replayed.rebuild().unwrap();
    assert!(splits(&mut replayed.shadow_mut().ts_pkg_mut(), SHEET, &body), "Journal shadow after a replay (recover)");
    let mut saved = Inner::open(base.clone()).unwrap();
    saved.save().unwrap();
    assert!(splits(&mut saved.shadow_mut().ts_pkg_mut(), SHEET, &body), "Journal shadow after a save (rebased)");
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

fn num(cell: &str, v: f64) -> super::OpInput {
    write_cells(&[(cell, WriteValue::Number(v))])
}

/// D3: a later save of the same Journal consults the table its rebase kept
/// and writes the bytes of a reopen of the previous save with the same edit;
/// a Journal opened from bytes has no table.
#[test]
fn a_later_journal_save_reuses_the_rebased_chunks() {
    let base = base();
    let mut j = open(&base, None);
    assert_eq!(j.shadow_mut().ts_pkg().chunk_table_len(SHEET), None, "opened from bytes");
    run_ops(&mut j, &[num("A3000", 0.5)]);
    let mut prev = j.save().unwrap();
    assert!(chunked(&prev, SHEET));
    // header and five row groups
    assert_eq!(j.shadow_mut().ts_pkg().chunk_table_len(SHEET), Some(6));
    for ops in [vec![num("A10", 7.0)], vec![num("B4500", 1.0), num("C4501", 2.0)], vec![num("A1", 1.0), num("A1500", 1.0), num("A2500", 1.0), num("A3500", 1.0), num("A4500", 1.0)]] {
        run_ops(&mut j, &ops);
        let out = j.save().unwrap();
        let mut reopened = open(&prev, None);
        assert_eq!(reopened.shadow_mut().ts_pkg().chunk_table_len(SHEET), None);
        run_ops(&mut reopened, &ops);
        assert!(reopened.save().unwrap() == out, "{ops:?}: a reopen + the same edit");
        assert!(chunked(&out, SHEET));
        assert_eq!(j.shadow_mut().ts_pkg().chunk_table_len(SHEET), Some(6), "{ops:?}: the new table");
        prev = out;
    }
}

/// D3 with ADR-0029 R2: a rebase that fails, or a save the core declines, fails the save
/// and installs no table; `recover` replays onto the old Base, and the retry writes the
/// bytes of a Journal that never failed, whether the old Base carried a table or not.
/// The `None`s here hold because `recover` rebuilds the shadow (`RebaseFails` fails before core's
/// `rebase_after_save`); core's rule that a refused rebase installs no table is checked by
/// `a_refused_rebase_installs_no_table` in `ooxml-core` (round 1 n1).
#[test]
fn a_failed_or_declined_rebase_installs_no_table() {
    use crate::lib_journal::replay::SHADOW_MAX_PART_BYTES;
    let base = base();
    let a = [num("A3000", 0.5)];
    let mut ok = open(&base, None);
    run_ops(&mut ok, &a);
    let first = ok.save().unwrap();
    assert_eq!(ok.shadow_mut().ts_pkg().chunk_table_len(SHEET), Some(6));
    // the old Base has no table: a failure, then a retry
    let mut j = open(&base, Some(SaveMutant::RebaseFails));
    run_ops(&mut j, &a);
    assert!(j.save().is_err());
    assert!(**j.base() == *base);
    assert_eq!(j.shadow_mut().ts_pkg().chunk_table_len(SHEET), None, "the replayed shadow has no table");
    *j.ts_mutant_mut() = None;
    assert!(j.save().unwrap() == first, "the retry");
    assert_eq!(j.shadow_mut().ts_pkg().chunk_table_len(SHEET), Some(6));
    // the old Base has a table: a failure, then a retry
    let b = [num("A10", 7.0), num("A6000", 1.0)];
    let mut reopened = open(&first, None);
    run_ops(&mut reopened, &b);
    let second = reopened.save().unwrap();
    run_ops(&mut j, &b);
    *j.ts_mutant_mut() = Some(SaveMutant::RebaseFails);
    crate::mutant_env::own();
    assert!(j.save().is_err());
    assert!(**j.base() == *first);
    assert_eq!(j.shadow_mut().ts_pkg().chunk_table_len(SHEET), None, "the replay onto the old Base has no table");
    *j.ts_mutant_mut() = None;
    assert!(j.save().unwrap() == second, "the retry writes a reopen's bytes");
    // header and six row groups (A6000 starts one)
    assert_eq!(j.shadow_mut().ts_pkg().chunk_table_len(SHEET), Some(7));
    // a decline: the shadow, opened under a part limit, keeps it, and `b` grows the sheet
    // past it; the replay opens without the limit, so the retry saves
    let size = |z: &[u8]| Package::from_bytes(z.to_vec()).unwrap().read_part(SHEET).unwrap().len() as u64;
    let limit = size(&second) - 1;
    assert!(size(&first) <= limit);
    SHADOW_MAX_PART_BYTES.set(Some(limit));
    let mut d = open(&base, None);
    SHADOW_MAX_PART_BYTES.set(None);
    run_ops(&mut d, &a);
    assert!(d.save().unwrap() == first);
    assert_eq!(d.shadow_mut().ts_pkg().chunk_table_len(SHEET), Some(6));
    run_ops(&mut d, &b);
    let declined = d.save();
    std::assert_matches!(declined, Err(crate::lib_journal::JournalError::Internal { source: crate::Error::Core(ooxml_core::Error::PartTooLarge { .. }), .. }));
    assert!(**d.base() == *first);
    assert_eq!(d.shadow_mut().ts_pkg().chunk_table_len(SHEET), None, "a declined save installs no table");
    assert!(d.save().unwrap() == second, "the retry writes a reopen's bytes");
}

/// D3 acceptance: the second save of a Journal on the 100k fixture after 10
/// cells in one place, with the table its first save kept and without (a
/// reopen of the first save with the same edit). Times `to_bytes_rebasable`
/// of the shadow's package after the edit (`&self`, so the same state each
/// run) and `to_bytes` of the first output untouched (the rest of the save).
/// The deflate share alone is `chunked_reuse_entry_time` in `ooxml-core`.
///
/// `tools/heavy.sh cargo test --release -p ooxml-xlsx --lib chunked_reuse_time -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn chunked_reuse_time() {
    use std::time::Instant;
    let median = |f: &dyn Fn() -> usize| {
        let mut runs: Vec<(f64, usize)> = (0..3)
            .map(|_| {
                let t = Instant::now();
                let n = f();
                (t.elapsed().as_secs_f64() * 1e3, n)
            })
            .collect();
        runs.sort_by(|a, b| a.0.total_cmp(&b.0));
        runs[1]
    };
    let base = large_workbook(100_000);
    let mut j = open(&base, None);
    run_ops(&mut j, &[num("A50000", 0.5)]);
    let first = j.save().unwrap();
    let edit: Vec<_> = (0..10).map(|i| num(&format!("{}{}", ["A", "B", "C", "D", "E"][i % 5], 70_000 + i / 5), i as f64 + 0.25)).collect();
    for (label, mut j) in [("reuse", j), ("no table (reopen)", open(&first, None))] {
        run_ops(&mut j, &edit);
        let table = j.shadow_mut().ts_pkg().chunk_table_len(SHEET);
        let pkg = &j.shadow_mut().ts_pkg();
        let (save_ms, len) = median(&|| pkg.to_bytes_rebasable().unwrap().0.len());
        println!("{label}: table {table:?}; to_bytes_rebasable {save_ms:.1} ms ({len} bytes)");
    }
    let untouched = Package::from_bytes(first).unwrap();
    let (rest_ms, _) = median(&|| untouched.to_bytes().unwrap().len());
    println!("rest of the save (first output untouched): {rest_ms:.1} ms");
    println!("profile: {}, parallel-deflate {}", if cfg!(debug_assertions) { "debug" } else { "release" }, cfg!(feature = "parallel-deflate"));
}

/// D3 with ADR-0029 outcome 2: the full rebuild (`Workbook::from_package`)
/// keeps the package, so its table, and the next save still writes a reopen's bytes.
#[test]
fn a_full_rebuild_keeps_the_table() {
    let _g = super::rebase::force_full();
    let mut j = open(&base(), None);
    run_ops(&mut j, &[num("A3000", 0.5)]);
    let prev = j.save().unwrap();
    assert_eq!(j.shadow_mut().ts_pkg().chunk_table_len(SHEET), Some(6));
    run_ops(&mut j, &[num("A10", 7.0)]);
    let out = j.save().unwrap();
    let mut r = open(&prev, None);
    run_ops(&mut r, &[num("A10", 7.0)]);
    assert!(r.save().unwrap() == out);
}

/// D4: a refused level changes nothing (the next save is the save without the
/// call); level 6 is the default; every level writes a zip whose parts read
/// back as the default's, and a lower level writes a larger entry.
#[test]
fn the_deflate_level_of_a_journal() {
    let base = base();
    let save = |level: Option<u8>, refused: &[u8]| {
        let mut j = Journal::from_bytes(base.clone()).unwrap();
        if let Some(level) = level {
            j.set_deflate_level(level).unwrap();
        }
        for &bad in refused {
            std::assert_matches!(j.set_deflate_level(bad), Err(crate::Error::InvalidArgument { cell: None, .. }));
        }
        journal_edit(&mut j, 3_000, 0.5);
        j.to_bytes().unwrap()
    };
    let default = save(None, &[]);
    assert!(save(None, &[10, u8::MAX]) == default, "a refused level");
    assert!(save(Some(6), &[]) == default, "level 6");
    assert!(save(Some(1), &[10]) == save(Some(1), &[]), "a refused level keeps the one set before");
    let parts = |zip: &[u8]| {
        let pkg = Package::from_bytes(zip.to_vec()).unwrap();
        pkg.part_names().map(|n| (n.to_owned(), pkg.read_part(n).unwrap())).collect::<Vec<_>>()
    };
    let mut sizes = Vec::new();
    for level in 0..=9 {
        let out = save(Some(level), &[]);
        assert!(parts(&out) == parts(&default), "level {level}: the same parts");
        assert!(chunked(&out, SHEET), "level {level}");
        sizes.push(raw(&out, SHEET).len());
    }
    assert!(sizes[0] > sizes[1] && sizes[1] > sizes[6] && sizes[6] >= sizes[9], "{sizes:?}");
}

/// D4 m3 at the Journal: a save after a level change writes the bytes of a
/// reopen of the previous save with the same edit at that level (the table of
/// the level-6 save is not reused), also after a failed save replays the shadow.
#[test]
fn a_level_change_writes_a_reopens_bytes() {
    let base = base();
    let mut j = open(&base, None);
    run_ops(&mut j, &[num("A3000", 0.5)]);
    let mut prev = j.save().unwrap();
    for (level, ops, fail) in [(3u8, num("A10", 7.0), false), (3, num("B4500", 1.0), false), (1, num("C20", 2.0), true), (6, num("A1", 1.0), false)] {
        *j.ts_deflate_level_mut() = level;
        run_ops(&mut j, std::slice::from_ref(&ops));
        if fail {
            *j.ts_mutant_mut() = Some(SaveMutant::RebaseFails);
            crate::mutant_env::own();
            assert!(j.save().is_err());
            *j.ts_mutant_mut() = None;
        }
        let out = j.save().unwrap();
        let mut reopened = open(&prev, None);
        *reopened.ts_deflate_level_mut() = level;
        run_ops(&mut reopened, &[ops]);
        assert!(reopened.save().unwrap() == out, "level {level}: a reopen + the same edit");
        prev = out;
    }
}

/// D4 numbers: `Package::to_bytes` on the 100k fixture with the sheet text
/// set afresh, at levels 1, 3, 6 and 9 (the rest of the save is
/// `chunked_first_save_size_and_time`'s "sheet untouched").
///
/// `tools/heavy.sh cargo test --release -p ooxml-xlsx --all-features --lib chunked_level_save_time -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn chunked_level_save_time() {
    use std::time::Instant;
    const CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
    let base = large_workbook(100_000);
    let text = Package::from_bytes(base.clone()).unwrap().read_part(SHEET).unwrap();
    let mut pkg = Package::from_bytes(base).unwrap();
    pkg.set_chunk_boundaries(CT, crate::sheet_chunks::boundaries);
    pkg.set_part(SHEET, text.clone()).unwrap();
    println!("profile: {}, parallel-deflate {}", if cfg!(debug_assertions) { "debug" } else { "release" }, cfg!(feature = "parallel-deflate"));
    println!("sheet1.xml: {} bytes of text", text.len());
    println!("| level | to_bytes ms | entry bytes | file bytes |");
    for level in [1, 3, 6, 9] {
        pkg.set_deflate_level(level).unwrap();
        let mut runs: Vec<(f64, Vec<u8>)> = (0..3)
            .map(|_| {
                let t = Instant::now();
                let out = pkg.to_bytes().unwrap();
                (t.elapsed().as_secs_f64() * 1e3, out)
            })
            .collect();
        runs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (ms, out) = runs.swap_remove(1);
        assert_eq!(Package::from_bytes(out.clone()).unwrap().read_part(SHEET).unwrap(), text);
        println!("| {level} | {ms:.1} | {} | {} |", raw(&out, SHEET).len(), out.len());
    }
}
