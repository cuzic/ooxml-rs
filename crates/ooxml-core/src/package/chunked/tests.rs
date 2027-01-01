//! ADR-0030 D1 at the package: the chunked writer's bytes depend on the text
//! alone, the entry reads back with its CRC, and everything outside §2 is
//! written as before.

use std::io::Read;

use super::*;
use crate::xml::XmlDocument;
use crate::xml::mutant::{Mutant, panics_with};
use crate::{Package, PartContent, PartNameRequest, RegistryPlan};

const SHEET_CT: &str = "application/test.sheet+xml";
const SHEET: &str = "x/sheet1.xml";

/// Cuts before every `<r ` whose number starts a new group of 1,000 (a stand-in
/// for the xlsx rule, which lives in `ooxml-xlsx`).
fn cut_rows(text: &[u8]) -> Vec<(usize, ChunkKey)> {
    let mut out = vec![(0, ChunkKey::Header)];
    let mut at = 0;
    while let Some(i) = text[at..].windows(4).position(|w| w == b"<r n") {
        let start = at + i;
        let digits: String = text[start + 6..].iter().take_while(|b| b.is_ascii_digit()).map(|&b| b as char).collect();
        let n: u32 = digits.parse().unwrap();
        if n.is_multiple_of(1000) {
            out.push((start, ChunkKey::Group(n / 1000)));
        }
        at = start + 4;
    }
    out
}

/// A text of `rows` rows of about 100 bytes, with some bytes ≥ 0x90 (UTF-8).
fn text(rows: u32) -> Vec<u8> {
    // a header that shares text with the rows, so a dictionary would show
    let mut s = String::from("<?xml version=\"1.0\"?><t>");
    for n in 0..60u32 {
        s.push_str(&format!("<a>{}</a><b>é{}</b><c>{}</c>", n * 7, n % 13, n.wrapping_mul(2_654_435_761)));
    }
    for n in 0..rows {
        s.push_str(&format!("<r n=\"{n}\"><a>{}</a><b>é{}</b><c>{}</c></r>", n * 7, n % 13, n.wrapping_mul(2_654_435_761)));
    }
    s.push_str("</t>");
    s.into_bytes()
}

fn zip_of(entries: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
    let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes, method) in entries {
        zw.start_file(*name, SimpleFileOptions::default().compression_method(*method)).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn base(method: CompressionMethod) -> Vec<u8> {
    let ct = format!(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/{SHEET}" ContentType="{SHEET_CT}"/></Types>"#
    );
    zip_of(&[("[Content_Types].xml", ct.as_bytes(), CompressionMethod::Deflated), (SHEET, b"<t/>", method)])
}

/// A package whose sheet is replaced by `body`, with or without the boundary function.
fn package(body: &[u8], method: CompressionMethod, registered: bool) -> Package {
    let mut pkg = Package::from_bytes(base(method)).unwrap();
    if registered {
        pkg.set_chunk_boundaries(SHEET_CT, cut_rows);
    }
    pkg.set_part(SHEET, body.to_vec()).unwrap();
    pkg
}

fn raw_entry(zip: &[u8], name: &str) -> (Vec<u8>, CompressionMethod) {
    let mut a = ZipArchive::new(Cursor::new(zip)).unwrap();
    let i = a.index_for_name(name).unwrap();
    let mut f = a.by_index_raw(i).unwrap();
    let method = f.compression();
    let mut v = Vec::new();
    f.read_to_end(&mut v).unwrap();
    (v, method)
}

/// Reads an entry through `zip`, which checks the CRC-32.
fn read_entry(zip: &[u8], name: &str) -> std::io::Result<Vec<u8>> {
    let mut a = ZipArchive::new(Cursor::new(zip)).unwrap();
    let mut f = a.by_name(name).unwrap();
    let mut v = Vec::new();
    f.read_to_end(&mut v)?;
    Ok(v)
}

/// Inflates a raw DEFLATE stream to its final block.
fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut d = flate2::Decompress::new(false);
    let mut out = Vec::with_capacity(data.len() * 20);
    let status = d.decompress_vec(data, &mut out, flate2::FlushDecompress::Finish).ok()?;
    (status == flate2::Status::StreamEnd && d.total_in() == data.len() as u64).then_some(out)
}

fn is_chunked(raw: &[u8]) -> bool {
    raw.ends_with(&[0x03, 0x00]) && raw.windows(4).any(|w| w == [0, 0, 0xff, 0xff])
}

#[test]
fn a_chunked_entry_reads_back_with_its_crc_and_final_block() {
    let body = text(30_000);
    assert!(body.len() > MIN_CHUNKED_LEN);
    let out = package(&body, CompressionMethod::Deflated, true).to_bytes().unwrap();
    let (raw, method) = raw_entry(&out, SHEET);
    assert_eq!(method, CompressionMethod::Deflated);
    assert_eq!(inflate(&raw).as_deref(), Some(&body[..]), "one stream, ends in a final block");
    assert!(is_chunked(&raw), "the sheet is chunked");
    assert_eq!(read_entry(&out, SHEET).unwrap(), body, "zip reads it and the CRC-32 matches");
    // the chunks are the boundary function's
    let ranges = chunk_ranges(&body, cut_rows).unwrap();
    assert_eq!(ranges.len(), 31);
    let (stream, crc) = deflate_chunked(&body, &ranges, LEVEL);
    assert_eq!((stream, crc), (raw, crc32fast::hash(&body)));
}

#[test]
fn to_bytes_rebasable_writes_the_bytes_of_to_bytes() {
    let pkg = package(&text(30_000), CompressionMethod::Deflated, true);
    let out = pkg.to_bytes().unwrap();
    let (rebasable, rebase) = pkg.to_bytes_rebasable().unwrap();
    assert_eq!(&*rebasable, &out[..]);
    let mut pkg = pkg;
    pkg.rebase_after_save(rebase.unwrap()).unwrap();
    // the chunked entry is now an untouched part: raw-copied
    assert_eq!(pkg.to_bytes().unwrap(), out);
    assert_eq!(Package::from_bytes(out.clone()).unwrap().to_bytes().unwrap(), out);
}

/// §1: no state outside the text. A save of another package in between, a
/// second save, and a fresh package with the same text give the same bytes.
#[test]
fn chunked_bytes_do_not_depend_on_earlier_saves() {
    let body = text(30_000);
    let first = package(&body, CompressionMethod::Deflated, true).to_bytes().unwrap();
    let other = package(&text(25_000), CompressionMethod::Deflated, true).to_bytes().unwrap();
    assert!(is_chunked(&raw_entry(&other, SHEET).0));
    let again = package(&body, CompressionMethod::Deflated, true).to_bytes().unwrap();
    assert_eq!(first, again);
}

/// §1 call rule (M1, round 2 m1): the bytes do not depend on the capacity the
/// first call gets. 0 and the exact length go through the restart path.
#[test]
fn a_chunk_is_the_same_for_every_initial_capacity() {
    let body = text(4_000);
    let mut bin = body.clone();
    bin.extend((0..60_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8 | 0x90));
    for (chunk, level) in [(&body, 6), (&bin, 6), (&bin, 1), (&body, 0), (&bin, 0), (&bin, 3), (&bin, 9)] {
        let reference = deflate_chunk(chunk, level, bound(chunk.len()), &mut Vec::new());
        for capacity in [0, reference.len(), 1 << 20] {
            let got = deflate_chunk(chunk, level, capacity, &mut Vec::new());
            assert_eq!(got, reference, "level {level}, initial capacity {capacity}");
        }
        // a reused scratch buffer with something in it changes nothing
        let mut scratch = vec![0xAA; 3 << 20];
        assert_eq!(deflate_chunk(chunk, level, 0, &mut scratch), reference);
        let mut d = flate2::Decompress::new(false);
        let mut out = Vec::with_capacity(chunk.len() + 64);
        d.decompress_vec(&reference, &mut out, flate2::FlushDecompress::Sync).unwrap();
        assert_eq!(&out, chunk);
    }
}

/// §2, round 2 m5: under 1 MiB a part is one stream, written as today.
#[test]
fn a_sheet_under_one_mib_is_one_stream_and_one_over_is_chunked() {
    let mut rows = 9_000;
    while text(rows + 100).len() < MIN_CHUNKED_LEN {
        rows += 100;
    }
    let under = text(rows);
    let over = text(rows + 200);
    assert!(under.len() < MIN_CHUNKED_LEN && over.len() >= MIN_CHUNKED_LEN);
    assert!(chunk_ranges(&over, cut_rows).unwrap().len() >= 2);
    let plain = package(&under, CompressionMethod::Deflated, false).to_bytes().unwrap();
    assert_eq!(package(&under, CompressionMethod::Deflated, true).to_bytes().unwrap(), plain, "today's bytes");
    let out = package(&over, CompressionMethod::Deflated, true).to_bytes().unwrap();
    assert!(is_chunked(&raw_entry(&out, SHEET).0));
    assert_ne!(out, package(&over, CompressionMethod::Deflated, false).to_bytes().unwrap());
}

/// §2: a part whose source entry was `Stored` stays `Stored` and is not chunked.
#[test]
fn a_stored_sheet_stays_stored() {
    let body = text(30_000);
    let out = package(&body, CompressionMethod::Stored, true).to_bytes().unwrap();
    assert_eq!(raw_entry(&out, SHEET), (body.clone(), CompressionMethod::Stored));
    assert_eq!(out, package(&body, CompressionMethod::Stored, false).to_bytes().unwrap());
}

/// §2: the explicit export paths are written as before.
#[test]
fn the_export_paths_are_not_chunked() {
    let body = text(30_000);
    let on = package(&body, CompressionMethod::Deflated, true);
    let off = package(&body, CompressionMethod::Deflated, false);
    assert_eq!(on.to_bytes_with_compression(true).unwrap(), off.to_bytes_with_compression(true).unwrap());
    assert_eq!(on.to_bytes_with_deflate_level(6).unwrap(), off.to_bytes_with_deflate_level(6).unwrap());
    assert_eq!(on.to_bytes_unchunked().unwrap(), off.to_bytes().unwrap());
}

/// §2 size guard: an entry whose size would reach the limit is written the old
/// way, decided before anything is written.
#[test]
fn the_size_guard_writes_the_old_way() {
    let body = text(30_000);
    let write = |limit: u64, chunker: Option<ChunkBoundaries>, bytes: &[u8]| {
        let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
        write_fresh(&mut zw, SHEET, bytes, CompressionMethod::Deflated, chunker, limit, None, LEVEL).unwrap();
        zw.finish().unwrap().into_inner()
    };
    let plain = write(ZIP32_LIMIT, None, &body);
    assert!(is_chunked(&raw_entry(&write(ZIP32_LIMIT, Some(cut_rows), &body), SHEET).0));
    // the text reaches the limit
    assert_eq!(write(body.len() as u64, Some(cut_rows), &body), plain);
    assert!(is_chunked(&raw_entry(&write(body.len() as u64 + 1, Some(cut_rows), &body), SHEET).0));
    // the compressed stream reaches it: incompressible bytes grow under DEFLATE
    let mut noise = body.clone();
    let mut x = 0x2545_f491_4f6c_dd1du64;
    for b in &mut noise {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = x as u8;
    }
    let cut_noise: ChunkBoundaries = |t| vec![(0, ChunkKey::Header), (t.len() / 2, ChunkKey::Group(1))];
    let stream = deflate_chunked(&noise, &chunk_ranges(&noise, cut_noise).unwrap(), LEVEL).0;
    assert!(stream.len() > noise.len());
    let limit = noise.len() as u64 + 1;
    assert_eq!(write(limit, Some(cut_noise), &noise), write(ZIP32_LIMIT, None, &noise));
    // the limit counts the local header too (review m2): 30 bytes and the name
    let entry = (stream.len() + 30 + SHEET.len()) as u64;
    assert_eq!(write(entry, Some(cut_noise), &noise), write(ZIP32_LIMIT, None, &noise));
    assert!(is_chunked(&raw_entry(&write(entry + 1, Some(cut_noise), &noise), SHEET).0));
}

/// D4 (review m1): past the size guard every level reads back, with or
/// without a chunker; zip refuses level 0, so 0 is written at 1.
#[test]
fn the_size_guard_writes_every_level() {
    let body = text(30_000);
    let write = |limit: u64, chunker: Option<ChunkBoundaries>, level: u32| {
        let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
        write_fresh(&mut zw, SHEET, &body, CompressionMethod::Deflated, chunker, limit, None, level).unwrap();
        zw.finish().unwrap().into_inner()
    };
    let limit = body.len() as u64;
    for chunker in [None, Some(cut_rows as ChunkBoundaries)] {
        for level in 0..=9 {
            let out = write(limit, chunker, level);
            assert_eq!(read_entry(&out, SHEET).unwrap(), body, "level {level}");
            assert!(!is_chunked(&raw_entry(&out, SHEET).0), "level {level}: the old way");
        }
        assert_eq!(write(limit, chunker, 0), write(limit, chunker, 1));
    }
}

/// #707 m2: the ZIP64 `large_file` threshold is `>= u32::MAX`, like
/// `zip`'s own (`ZIP64_BYTES_THR`; the value itself is the sentinel).
#[test]
fn large_file_starts_at_u32_max() {
    assert!(!needs_large_file(0));
    assert!(!needs_large_file(ZIP32_LIMIT - 1));
    assert!(needs_large_file(ZIP32_LIMIT));
    assert!(needs_large_file(ZIP32_LIMIT + 1));
    assert!(needs_large_file(u64::MAX));
}

/// §2 "at least two chunks": a part of 1 MiB or more in which the function
/// finds only the header is written as if no function were registered (review m1).
#[test]
fn a_large_sheet_with_no_boundary_is_one_stream() {
    let body = text(30_000);
    assert!(body.len() >= MIN_CHUNKED_LEN);
    let mut pkg = Package::from_bytes(base(CompressionMethod::Deflated)).unwrap();
    pkg.set_chunk_boundaries(SHEET_CT, |_| vec![(0, ChunkKey::Header)]);
    pkg.set_part(SHEET, body.clone()).unwrap();
    let plain = package(&body, CompressionMethod::Deflated, false).to_bytes().unwrap();
    assert_eq!(pkg.to_bytes().unwrap(), plain);
}

/// One large chunk, then many small ones: with two or more workers the first
/// chunk finishes last, so an order other than the chunk order shows.
fn uneven_ranges(text: &[u8]) -> Vec<Range<usize>> {
    let half = text.len() / 2;
    let mut starts = vec![0, half];
    starts.extend((half..text.len()).step_by(16 << 10).skip(1));
    let ends = starts[1..].iter().copied().chain([text.len()]);
    starts.iter().copied().zip(ends).map(|(a, b)| a..b).collect()
}

const ONE_THREAD: usize = 1;

/// ADR-0030 D2: the bytes are the same with 1, 2 and 8 workers and as this
/// build writes them (`parallel-deflate` on or off; CI also runs this test with
/// `--no-default-features`).
#[test]
fn the_bytes_do_not_depend_on_workers_or_threshold() {
    let body = text(30_000);
    let ranges = uneven_ranges(&body);
    let reference = deflate_chunked_with(&body, &ranges, LEVEL, ONE_THREAD, None);
    assert_eq!(inflate(&reference.0).as_deref(), Some(&body[..]));
    assert_eq!(reference.1, crc32fast::hash(&body));
    for workers in [1, 2, 8] {
        let got = deflate_chunked_with(&body, &ranges, LEVEL, workers, None);
        assert!(got == reference, "{workers} workers");
    }
    assert!(deflate_chunked(&body, &ranges, LEVEL) == reference, "this build's workers and threshold");
    // and through the package, with the registered function's cuts
    let out = package(&body, CompressionMethod::Deflated, true).to_bytes().unwrap();
    let cuts = chunk_ranges(&body, cut_rows).unwrap();
    assert_eq!(raw_entry(&out, SHEET).0, deflate_chunked_with(&body, &cuts, LEVEL, ONE_THREAD, None).0);
}

/// ADR-0030 D2, round 2 m2: the §1 restart holds on workers too. A first call
/// with too little room starts again with a fresh compressor, so the bytes
/// equal those of a first call with the bound. (With capacity 0 the mutant
/// gives the same bytes; 4096 is the case that catches it, so keep it.)
#[test]
fn a_short_output_restarts_on_workers() {
    let body = text(30_000);
    let ranges = uneven_ranges(&body);
    let reference = deflate_chunked_with(&body, &ranges, LEVEL, ONE_THREAD, None);
    for capacity in [0, 4096] {
        let got = deflate_chunked_with(&body, &ranges, LEVEL, 2, Some(capacity));
        assert!(got == reference, "initial capacity {capacity}");
    }
}

/// ADR-0030 D2, PR #630 M1: when no worker thread can be started, the caller
/// deflates every chunk itself and the bytes are those of one thread.
#[test]
fn the_caller_finishes_when_no_thread_starts() {
    let body = text(30_000);
    let ranges = uneven_ranges(&body);
    let reference = deflate_chunked_with(&body, &ranges, LEVEL, ONE_THREAD, None);
    for workers in [2, 8] {
        crate::xml::mutant::set(Some(Mutant::ChunkSpawnFails));
        let got = deflate_chunked_with(&body, &ranges, LEVEL, workers, None);
        crate::xml::mutant::set(None);
        assert!(got == reference, "{workers} workers, none started");
    }
}

/// ADR-0030 §3: the workers and the threshold this build chooses.
#[test]
fn this_build_chooses_its_workers_by_size_and_cpus() {
    const T: usize = 4 << 20;
    let never = || -> usize { panic!("cpus asked below the threshold") };
    assert_eq!(workers(T - 1, 100, never), 1);
    assert_eq!(workers(0, 100, never), 1);
    if cfg!(all(feature = "parallel-deflate", not(target_family = "wasm"))) {
        assert_eq!(workers(T, 100, || 16), 8);
        assert_eq!(workers(T, 100, || 3), 3);
        assert_eq!(workers(T, 5, || 16), 5);
        assert_eq!(workers(T, 1, || 16), 1);
    } else {
        assert_eq!(workers(T, 100, || 16), 1);
    }
}

/// The fields of the central directory entry and local header at `name`.
fn headers(zip: &[u8], name: &str) -> (Vec<u8>, Vec<u8>) {
    let central = zip.windows(4).rposition(|w| w == [0x50, 0x4b, 0x01, 0x02]).unwrap();
    // one entry per zip below; the local header is at its offset
    let at = |o: usize| u32::from_le_bytes(zip[o..o + 4].try_into().unwrap()) as usize;
    let local = at(central + 42);
    let name_len = u16::from_le_bytes(zip[local + 26..local + 28].try_into().unwrap()) as usize;
    assert_eq!(&zip[local + 30..local + 30 + name_len], name.as_bytes());
    // local: version needed, flags, method, time, date, name and extra lengths (not CRC, sizes)
    let mut l = zip[local + 4..local + 14].to_vec();
    l.extend_from_slice(&zip[local + 26..local + 30 + name_len]);
    // central: made by .. date, then name/extra/comment lengths, disk, attributes, name
    let mut c = zip[central + 4..central + 16].to_vec();
    c.extend_from_slice(&zip[central + 28..central + 42]);
    c.extend_from_slice(&zip[central + 46..central + 46 + name_len]);
    (l, c)
}

/// §5: a chunked entry's header fields equal a `start_file` entry's, bit 11
/// for a non-ASCII name included.
#[test]
fn a_chunked_entry_has_the_header_fields_of_start_file() {
    let body = text(30_000);
    for name in ["xl/worksheets/sheet1.xml", "xl/worksheets/表1.xml"] {
        let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
        write_fresh(&mut zw, name, &body, CompressionMethod::Deflated, Some(cut_rows), ZIP32_LIMIT, None, LEVEL).unwrap();
        let chunked = zw.finish().unwrap().into_inner();
        assert!(is_chunked(&raw_entry(&chunked, name).0));
        let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
        zw.start_file(name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(None)).unwrap();
        zw.write_all(&body).unwrap();
        let plain = zw.finish().unwrap().into_inner();
        let (cl, cc) = headers(&chunked, name);
        let (pl, pc) = headers(&plain, name);
        assert_eq!(cl, pl, "local header of {name}");
        assert_eq!(cc, pc, "central directory entry of {name}");
        let flags = u16::from_le_bytes([cl[2], cl[3]]);
        assert_eq!(flags & (1 << 11) != 0, !name.is_ascii(), "bit 11 of {name}");
    }
}

/// Every hand mutant of the chunked writer, with the test that kills it.
#[test]
fn chunked_mutants_are_killed() {
    type Killer = (Mutant, &'static str, fn());
    let cases: [Killer; 7] = [
        (Mutant::ChunkTerminatorDropped, "a_chunked_entry_reads_back_with_its_crc_and_final_block", a_chunked_entry_reads_back_with_its_crc_and_final_block),
        (Mutant::ChunkCrcFirstOnly, "a_chunked_entry_reads_back_with_its_crc_and_final_block", a_chunked_entry_reads_back_with_its_crc_and_final_block),
        (Mutant::ChunkSharedDictionary, "chunked_bytes_do_not_depend_on_earlier_saves", chunked_bytes_do_not_depend_on_earlier_saves),
        (Mutant::ChunkGrowsInSteps, "a_chunk_is_the_same_for_every_initial_capacity", a_chunk_is_the_same_for_every_initial_capacity),
        (Mutant::ChunkAnySize, "a_sheet_under_one_mib_is_one_stream_and_one_over_is_chunked", a_sheet_under_one_mib_is_one_stream_and_one_over_is_chunked),
        (Mutant::ChunkCompletionOrder, "the_bytes_do_not_depend_on_workers_or_threshold", the_bytes_do_not_depend_on_workers_or_threshold),
        (Mutant::ChunkRetriesSameCompressor, "a_short_output_restarts_on_workers", a_short_output_restarts_on_workers),
    ];
    for (m, killer, f) in cases {
        assert!(panics_with(m, f), "{m:?} survives {killer}");
    }
}

/// The rows of the xlsx crate's `large_workbook` fixture (ADR-0024 §7.3) up to
/// `rows`, cut by the xlsx rule: a header chunk, then `(N - 1) div 1024` groups.
fn sheet_rows(rows: u32) -> (Vec<u8>, Vec<Range<usize>>) {
    let mut s = String::from(r#"<worksheet><dimension ref="A1"/><sheetData>"#);
    let mut starts = vec![0];
    for r in 1..=rows {
        if (r - 1).is_multiple_of(1024) {
            starts.push(s.len());
        }
        s.push_str(&format!(r#"<row r="{r}" spans="1:11">"#));
        for (i, c) in "ABCDEFGHIJ".chars().enumerate() {
            s.push_str(&format!(r#"<c r="{c}{r}"><v>{}</v></c>"#, r as usize * 10 + i));
        }
        s.push_str(&format!(r#"<c r="K{r}"><f>A{r}*2</f><v>{}</v></c></row>"#, r * 20));
    }
    s.push_str("</sheetData></worksheet>");
    let ends = starts[1..].iter().copied().chain([s.len()]);
    let ranges = starts.iter().copied().zip(ends).map(|(a, b)| a..b).collect();
    (s.into_bytes(), ranges)
}

/// ADR-0030 D2 numbers: the writer's entry point alone on the sheet text, inline
/// and on 8 workers, for the §3 threshold (round 2 m7) and the 100k fixture.
/// `tools/heavy.sh cargo test --release -p ooxml-core --lib chunked_parallel_time -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn chunked_parallel_time() {
    use std::time::Instant;
    let median = |text: &[u8], ranges: &[Range<usize>], workers: usize| {
        let mut runs: Vec<(f64, usize)> = (0..3)
            .map(|_| {
                let t = Instant::now();
                let (stream, _) = deflate_chunked_with(text, ranges, LEVEL, workers, None);
                (t.elapsed().as_secs_f64() * 1e3, stream.len())
            })
            .collect();
        runs.sort_by(|a, b| a.0.total_cmp(&b.0));
        runs[1]
    };
    let eight = 8;
    println!("profile: {}", if cfg!(debug_assertions) { "debug" } else { "release" });
    println!("| text MiB | chunks | inline ms | 8 workers ms | saved ms |");
    for mib in [1usize, 2, 3, 4, 5, 6, 8] {
        let mut rows = 1;
        while sheet_rows(rows * 256).0.len() < mib << 20 {
            rows += 1;
        }
        let (text, ranges) = sheet_rows(rows * 256);
        let (one, _) = median(&text, &ranges, ONE_THREAD);
        let (par, _) = median(&text, &ranges, eight);
        println!("| {:.2} | {} | {one:.1} | {par:.1} | {:.1} |", text.len() as f64 / f64::from(1 << 20), ranges.len(), one - par);
    }
    let (text, ranges) = sheet_rows(100_000);
    let (one, len) = median(&text, &ranges, ONE_THREAD);
    let (par, _) = median(&text, &ranges, eight);
    println!("100k rows: {} bytes of text, {} chunks, inline {one:.1} ms, 8 workers {par:.1} ms", text.len(), ranges.len());
    // on workers every chunk's output is held until the stream is assembled, then the stream
    println!("chunk outputs held at once on workers: {} bytes, plus the stream {len} bytes", len - 2);
}

// ---- ADR-0030 D3: reuse of a rebase's chunks by a later save ----

/// The elements before the first row of [`text`] (60 header triples).
const HEADER_ELEMENTS: usize = 180;

/// A package opened from a zip whose sheet entry is `body`, with the boundary function.
fn opened(zip: &[u8]) -> Package {
    let mut pkg = Package::from_bytes(zip.to_vec()).unwrap();
    pkg.set_chunk_boundaries(SHEET_CT, cut_rows);
    pkg
}

fn base_with(body: &[u8]) -> Vec<u8> {
    let ct = format!(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/{SHEET}" ContentType="{SHEET_CT}"/></Types>"#
    );
    zip_of(&[("[Content_Types].xml", ct.as_bytes(), CompressionMethod::Deflated), (SHEET, body, CompressionMethod::Deflated)])
}

/// Replaces the text of element `path` of the sheet (an edit of the tree, so the part is re-rendered).
fn set_text(pkg: &mut Package, path: &[usize], value: &str) {
    use crate::xml::{RawItem, RawText, SStr, mark_path_dirty, node_at_mut};
    let doc = pkg.xml_part_mut(SHEET).unwrap();
    mark_path_dirty(doc.root_mut(), path);
    node_at_mut(doc.root_mut(), path).set_children(vec![RawItem::Text(RawText::written(SStr::from(value), false))]);
}

/// The first child of row `n` (rows of [`text`] are numbered from 0).
fn row(n: usize) -> [usize; 2] {
    [HEADER_ELEMENTS + n, 0]
}

/// A save as the Journal makes it: `to_bytes_rebasable`, then the rebase.
/// Returns the output and how many chunks it took from a table.
fn save(pkg: &mut Package) -> (Vec<u8>, usize) {
    REUSED.with(|n| n.set(0));
    let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
    let reused = REUSED.with(std::cell::Cell::get);
    pkg.rebase_after_save(rebase.unwrap()).unwrap();
    (out.to_vec(), reused)
}

type Edit = fn(&mut Package);

/// A later save that reuses the chunks it can writes the bytes of a reopen of
/// the previous output with the same edit (§1: reuse is memoization only).
#[test]
fn a_later_save_reuses_unchanged_chunks_and_writes_a_reopens_bytes() {
    let body = text(30_000);
    let chunks = chunk_ranges(&body, cut_rows).unwrap().len();
    assert_eq!(chunks, 31);
    let mut pkg = opened(&base_with(&body));
    assert_eq!(pkg.chunk_table_len(SHEET), None, "an opened package has no table");
    set_text(&mut pkg, &row(5), "x");
    let (mut prev, reused) = save(&mut pkg);
    assert_eq!(reused, 0);
    assert_eq!(pkg.chunk_table_len(SHEET), Some(chunks));
    let cases: [(&str, Edit, usize); 5] = [
        ("one row", |p| set_text(p, &row(12_345), "y"), chunks - 1),
        ("the header only", |p| set_text(p, &[0], "head"), chunks - 1),
        ("one row, longer", |p| set_text(p, &row(29_999), "a much longer value than before"), chunks - 1),
        ("every chunk", |p| {
            set_text(p, &[1], "h");
            for g in 0..30 {
                set_text(p, &row(g * 1000 + 7), "z");
            }
        }, 0),
        ("the same row again, back to its first value", |p| set_text(p, &row(12_345), &(12_345 * 7).to_string()), chunks - 1),
    ];
    for (what, edit, expected) in cases {
        edit(&mut pkg);
        let mut reopened = opened(&prev);
        edit(&mut reopened);
        let reference = reopened.to_bytes().unwrap();
        // `to_bytes` consults the table too
        REUSED.with(|n| n.set(0));
        assert!(pkg.to_bytes().unwrap() == reference, "{what}: to_bytes");
        assert_eq!(REUSED.with(std::cell::Cell::get), expected, "{what}: to_bytes reused");
        let (out, reused) = save(&mut pkg);
        assert!(out == reference, "{what}: the bytes of a reopen + the same edit");
        assert_eq!(reused, expected, "{what}: chunks reused");
        assert!(is_chunked(&raw_entry(&out, SHEET).0));
        assert_eq!(read_entry(&out, SHEET).unwrap(), reopened.read_part(SHEET).unwrap(), "{what}: CRC and text");
        prev = out;
    }
}

/// §4 lifetime: a save that leaves the sheet untouched keeps its table, moved
/// to the new output; a part removed and added back starts without one.
#[test]
fn a_kept_part_keeps_its_table_and_a_part_added_back_has_none() {
    let body = text(30_000);
    let mut pkg = opened(&base_with(&body));
    set_text(&mut pkg, &row(5), "x");
    save(&mut pkg);
    // a save that does not touch the sheet: raw-copied, at another offset
    pkg.add_part(PartNameRequest::Exact("a/first.xml".into()), "application/test.other+xml", PartContent::Bytes(b"<a/>".to_vec())).unwrap();
    let (prev, _) = save(&mut pkg);
    assert_eq!(pkg.chunk_table_len(SHEET), Some(31), "the kept part's table");
    set_text(&mut pkg, &row(20_000), "y");
    let mut reopened = opened(&prev);
    set_text(&mut reopened, &row(20_000), "y");
    let (out, reused) = save(&mut pkg);
    assert!(out == reopened.to_bytes().unwrap());
    assert_eq!(reused, 30);
    // removed, saved, and added back with the same text
    let text_now = pkg.read_part(SHEET).unwrap();
    pkg.remove_part(SHEET, &[]).unwrap();
    let (prev, _) = save(&mut pkg);
    let add = |p: &mut Package| {
        let doc = XmlDocument::parse(&text_now).unwrap();
        p.add_part(PartNameRequest::Exact(SHEET.into()), SHEET_CT, PartContent::Xml(doc)).unwrap();
    };
    add(&mut pkg);
    let mut reopened = opened(&prev);
    add(&mut reopened);
    let (out, reused) = save(&mut pkg);
    assert_eq!(reused, 0);
    assert!(out == reopened.to_bytes().unwrap());
    assert!(is_chunked(&raw_entry(&out, SHEET).0));
}

/// M2 (round 2 m3): after a rebase, a registry plan puts another document
/// under the sheet's name whose text equals the old one in some row groups and
/// differs in others at the same offsets. The save compresses that text afresh.
#[test]
fn a_tree_staged_by_a_registry_plan_is_compressed_afresh() {
    let body = text(30_000);
    let mut pkg = opened(&base_with(&body));
    set_text(&mut pkg, &row(5), "x");
    let (prev, _) = save(&mut pkg);
    let old = pkg.read_part(SHEET).unwrap();
    // `é` and `è` are both two bytes: the rows before 15,000 change, every offset stays
    let half = String::from_utf8(old.clone()).unwrap();
    let cut = half.find("<r n=\"15000\"").unwrap();
    let staged = format!("{}{}", half[..cut].replace('é', "è"), &half[cut..]);
    assert_eq!(staged.len(), old.len());
    let stage = |p: &mut Package| {
        let mut plan = RegistryPlan::new(p);
        plan.stage_part(p, SHEET, XmlDocument::parse(staged.as_bytes()).unwrap()).unwrap();
        p.apply(plan).unwrap();
    };
    stage(&mut pkg);
    let consulted = pkg.chunk_table_len(SHEET);
    let mut reopened = opened(&prev);
    stage(&mut reopened);
    let (out, reused) = save(&mut pkg);
    assert!(out == reopened.to_bytes().unwrap(), "a fresh compression of the staged text");
    assert_eq!(read_entry(&out, SHEET).unwrap(), staged.as_bytes());
    assert_eq!((reused, consulted), (0, None), "a detached part with a new source consults no table");
}

/// §4 lifetime: a rebase refused as stale installs nothing; the next save
/// reuses the table of the last rebase that took effect.
#[test]
fn a_refused_rebase_installs_no_table() {
    let body = text(30_000);
    let mut pkg = opened(&base_with(&body));
    set_text(&mut pkg, &row(5), "x");
    let (prev, _) = save(&mut pkg);
    set_text(&mut pkg, &row(1_234), "y");
    let (_, rebase) = pkg.to_bytes_rebasable().unwrap();
    set_text(&mut pkg, &row(20_000), "z");
    assert!(pkg.rebase_after_save(rebase.unwrap()).is_err());
    let mut reopened = opened(&prev);
    set_text(&mut reopened, &row(1_234), "y");
    set_text(&mut reopened, &row(20_000), "z");
    let (out, reused) = save(&mut pkg);
    assert!(out == reopened.to_bytes().unwrap());
    assert_eq!(reused, 29, "the table of the last rebase, consulted");
}

/// Round 1 m3: releasing, resetting or replacing a part drops its table, so
/// the old source text it holds is freed.
#[test]
fn releasing_resetting_or_replacing_a_part_drops_its_table() {
    let body = text(30_000);
    let has_table = |p: &Package| p.parts[p.find(SHEET).unwrap()].deflated.is_some();
    let drops: [(&str, Edit); 3] = [
        ("release_part", |p| assert!(p.release_part(SHEET))),
        ("reset_part", |p| p.reset_part(SHEET).unwrap()),
        ("set_part", |p| p.set_part(SHEET, b"<t/>".to_vec()).unwrap()),
    ];
    for (what, drop) in drops {
        let mut pkg = opened(&base_with(&body));
        set_text(&mut pkg, &row(5), "x");
        save(&mut pkg);
        assert!(has_table(&pkg), "{what}: a table before");
        drop(&mut pkg);
        assert!(!has_table(&pkg), "{what}: the table is dropped");
    }
}

/// D3 through the writer: chunks taken from a table, on one thread or on
/// workers, give the stream and CRC-32 of deflating every chunk.
#[test]
fn reused_chunks_give_the_bytes_of_deflating_them() {
    let body = text(30_000);
    let ranges = uneven_ranges(&body);
    let (stream, crc, layout) = deflate_chunks(&body, &ranges, LEVEL, &[], |_, _| ONE_THREAD, None);
    let reused: Vec<Option<Reused<'_>>> =
        layout.iter().enumerate().map(|(i, (r, c))| (i % 3 != 1).then(|| (&stream[r.clone()], *c))).collect();
    // D2's threshold and worker count see only the chunks deflated (round 1 m1)
    let todo: Vec<&Range<usize>> = ranges.iter().zip(&reused).filter(|(_, r)| r.is_none()).map(|(r, _)| r).collect();
    let deflated = (todo.iter().map(|r| r.len()).sum::<usize>(), todo.len());
    for workers in [1, 2, 8] {
        REUSED.with(|n| n.set(0));
        let mut asked = None;
        let (s, c, l) = deflate_chunks(&body, &ranges, LEVEL, &reused, |len, chunks| {
            asked = Some((len, chunks));
            workers
        }, None);
        assert!(s == stream && c == crc && l == layout, "{workers} workers");
        assert_eq!(REUSED.with(std::cell::Cell::get), reused.iter().flatten().count());
        assert_eq!(asked, Some(deflated), "{workers} workers: the threshold counts the chunks deflated");
    }
    assert_eq!(crc, crc32fast::hash(&body));
}

/// Every hand mutant of D3, with the test that kills it.
#[test]
fn reuse_mutants_are_killed() {
    type Killer = (Mutant, &'static str, fn());
    let cases: [Killer; 4] = [
        (Mutant::ChunkReuseSkipsCompare, "a_later_save_reuses_unchanged_chunks_and_writes_a_reopens_bytes", a_later_save_reuses_unchanged_chunks_and_writes_a_reopens_bytes),
        (Mutant::ChunkReuseAnySource, "a_tree_staged_by_a_registry_plan_is_compressed_afresh", a_tree_staged_by_a_registry_plan_is_compressed_afresh),
        (Mutant::ChunkTablesBeforeCheck, "a_refused_rebase_installs_no_table", a_refused_rebase_installs_no_table),
        (Mutant::ChunkReuseAnyLevel, "a_table_is_reused_only_at_its_level", a_table_is_reused_only_at_its_level),
    ];
    for (m, killer, f) in cases {
        assert!(panics_with(m, f), "{m:?} survives {killer}");
    }
}

/// ADR-0030 D3 numbers: the writer's entry point alone on the 100k fixture's
/// sheet text, a later save after 10 cells in one row group, with the table of
/// the previous text (the byte comparison included) and without.
/// `tools/heavy.sh cargo test --release -p ooxml-core --lib chunked_reuse_entry_time -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn chunked_reuse_entry_time() {
    use std::time::Instant;
    let (old, ranges) = sheet_rows(100_000);
    let keys = |text: &[u8]| -> Vec<(Range<usize>, ChunkKey)> {
        crate::package::chunked::chunk_cuts(text, |t| {
            // the xlsx rule on this text: the ranges of `sheet_rows` (same lengths below)
            let (_, r) = sheet_rows(100_000);
            let _ = t;
            r.iter().skip(1).enumerate().map(|(g, r)| (r.start, ChunkKey::Group(g as u32))).collect()
        })
        .unwrap()
    };
    let cuts = keys(&old);
    assert_eq!(cuts.len(), ranges.len());
    let (stream, _, layout) = deflate_chunks(&old, &ranges, LEVEL, &[], this_build, None);
    let chunks = cuts.iter().zip(&layout).map(|((text, key), (deflated, crc))| Chunk { key: *key, text: text.clone(), deflated: deflated.clone(), crc: *crc }).collect();
    let source: Arc<str> = Arc::from(String::from_utf8(old.clone()).unwrap());
    let table = ChunkTable::new(source, chunks, Arc::from(stream), 0, LEVEL);
    // 10 cells of rows 70,000 and 70,001 get other digits of the same length
    let mut new = old.clone();
    let at = String::from_utf8_lossy(&old).find(r#"<row r="70000""#).unwrap();
    let mut changed = 0;
    for b in &mut new[at..] {
        if changed == 10 {
            break;
        }
        if *b == b'>' {
            changed += 1;
        } else if b.is_ascii_digit() && changed % 2 == 1 {
            *b = b'0' + (*b - b'0' + 1) % 10;
        }
    }
    let median = |f: &dyn Fn() -> (Vec<u8>, usize)| {
        let mut runs: Vec<(f64, (Vec<u8>, usize))> = (0..3)
            .map(|_| {
                let t = Instant::now();
                let r = f();
                (t.elapsed().as_secs_f64() * 1e3, r)
            })
            .collect();
        runs.sort_by(|a, b| a.0.total_cmp(&b.0));
        runs.swap_remove(1)
    };
    let (with_ms, (with, reused)) = median(&|| {
        let reused = table.reusable(&new, &cuts, LEVEL);
        let n = reused.iter().flatten().count();
        (deflate_chunks(&new, &ranges, LEVEL, &reused, this_build, None).0, n)
    });
    let (without_ms, (without, _)) = median(&|| (deflate_chunks(&new, &ranges, LEVEL, &[], this_build, None).0, 0));
    assert!(with == without, "reuse writes the same bytes");
    println!("profile: {}, parallel-deflate {}", if cfg!(debug_assertions) { "debug" } else { "release" }, cfg!(feature = "parallel-deflate"));
    println!("100k rows: {} bytes, {} chunks, {reused} reused; with the table {with_ms:.1} ms, without {without_ms:.1} ms", new.len(), ranges.len());
}

// ---- ADR-0030 D4: the DEFLATE level of fresh parts ----

/// A refused level changes nothing: the level stays and the next save is the
/// save without the call.
#[test]
fn a_refused_level_changes_nothing() {
    let body = text(30_000);
    let mut pkg = package(&body, CompressionMethod::Deflated, true);
    let reference = package(&body, CompressionMethod::Deflated, true).to_bytes().unwrap();
    for level in [10, 11, u8::MAX] {
        assert!(matches!(pkg.set_deflate_level(level), Err(crate::Error::Package(_))), "{level}");
    }
    assert_eq!(pkg.deflate_level, LEVEL);
    assert!(pkg.to_bytes().unwrap() == reference);
    pkg.set_deflate_level(1).unwrap();
    assert!(pkg.set_deflate_level(10).is_err());
    assert_eq!(pkg.deflate_level, 1, "a refusal keeps the level set before");
    // `fork` copies the level (review m1)
    assert!(pkg.fork().to_bytes().unwrap() == pkg.to_bytes().unwrap());
}

/// Every level writes a zip that reads back (CRC checked) with the same text,
/// chunked or not; level 6 writes the bytes of a package never given a level.
#[test]
fn every_level_reads_back_and_six_is_the_default() {
    let body = text(30_000);
    let fresh = |level: Option<u8>, registered: bool| {
        let mut pkg = package(&body, CompressionMethod::Deflated, registered);
        if let Some(level) = level {
            pkg.set_deflate_level(level).unwrap();
        }
        pkg.to_bytes().unwrap()
    };
    for registered in [true, false] {
        let default = fresh(None, registered);
        assert!(fresh(Some(6), registered) == default, "registered {registered}: level 6 is the default");
        let mut sizes = Vec::new();
        for level in 0..=9u8 {
            let out = fresh(Some(level), registered);
            assert_eq!(read_entry(&out, SHEET).unwrap(), body, "level {level}");
            let (raw, method) = raw_entry(&out, SHEET);
            assert_eq!(method, CompressionMethod::Deflated);
            assert_eq!(inflate(&raw).unwrap(), body, "level {level}: one raw DEFLATE stream");
            // unregistered, a level other than 6 is one chunk of the same writer (zip refuses level 0)
            let ranges = if registered { chunk_ranges(&body, cut_rows).unwrap() } else { std::iter::once(0..body.len()).collect() };
            if registered || level != 6 {
                assert!(raw == deflate_chunked(&body, &ranges, u32::from(level)).0, "level {level}");
            }
            sizes.push(raw.len());
        }
        assert!(sizes[0] > body.len() && sizes[1] > sizes[9], "registered {registered}: the level is used: {sizes:?}");
    }
}

/// m3: a table written at one level is not reused at another; a save after
/// the change is a reopen of the previous output + the same edit at the new
/// level, byte for byte, and the next save at that level reuses again.
#[test]
fn a_table_is_reused_only_at_its_level() {
    let body = text(30_000);
    let chunks = chunk_ranges(&body, cut_rows).unwrap().len();
    let mut pkg = opened(&base_with(&body));
    set_text(&mut pkg, &row(5), "x");
    let (mut prev, _) = save(&mut pkg);
    assert_eq!(pkg.chunk_table_len(SHEET), Some(chunks));
    for (level, edit_row, reused) in [(3u8, 12_345, 0), (3, 20_000, chunks - 1), (9, 7, 0), (6, 8, 0)] {
        pkg.set_deflate_level(level).unwrap();
        set_text(&mut pkg, &row(edit_row), "y");
        let mut reopened = opened(&prev);
        reopened.set_deflate_level(level).unwrap();
        set_text(&mut reopened, &row(edit_row), "y");
        let (out, got) = save(&mut pkg);
        assert!(out == reopened.to_bytes().unwrap(), "level {level}, row {edit_row}: a reopen + the same edit");
        assert_eq!(got, reused, "level {level}, row {edit_row}: chunks reused");
        prev = out;
    }
}

/// ADR-0030 D4 numbers: the writer's entry point alone on the 100k fixture's
/// sheet text at levels 1, 3, 6 and 9, inline and on 8 workers.
/// `tools/heavy.sh cargo test --release -p ooxml-core --lib chunked_level_time -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a gate"]
fn chunked_level_time() {
    use std::time::Instant;
    let (text, ranges) = sheet_rows(100_000);
    let median = |level: u32, workers: usize| {
        let mut runs: Vec<(f64, usize)> = (0..3)
            .map(|_| {
                let t = Instant::now();
                let (stream, _) = deflate_chunked_with(&text, &ranges, level, workers, None);
                (t.elapsed().as_secs_f64() * 1e3, stream.len())
            })
            .collect();
        runs.sort_by(|a, b| a.0.total_cmp(&b.0));
        runs[1]
    };
    println!("profile: {}", if cfg!(debug_assertions) { "debug" } else { "release" });
    println!("100k rows: {} bytes of text, {} chunks", text.len(), ranges.len());
    println!("| level | inline ms | 8 workers ms | entry bytes |");
    for level in [1, 3, 6, 9] {
        let (one, len) = median(level, ONE_THREAD);
        let (par, _) = median(level, 8);
        println!("| {level} | {one:.1} | {par:.1} | {len} |");
    }
}

/// `rows` rows padded in the header to exactly `len` bytes when `len` is given.
fn padded(rows: u32, len: Option<usize>) -> Vec<u8> {
    let mut body = text(rows);
    if let Some(len) = len {
        assert!(body.len() <= len);
        let at = body.windows(5).position(|w| w == b"<r n=").unwrap();
        let pad = vec![b' '; len - body.len()];
        body.splice(at..at, pad);
    }
    body
}

/// The package write of `body` through `write_to_with_entries`, the groups
/// the test rule cuts it into pushed one by one.
fn entry_bytes(body: &[u8], level: u8) -> Vec<u8> {
    let cuts = cut_rows(body);
    let footer = body.len() - 4;
    let first = cuts.get(1).map_or(footer, |c| c.0);
    let mut entry = ChunkedEntry::new(level);
    let ends: Vec<usize> = cuts[1..].iter().skip(1).map(|c| c.0).chain([footer]).collect();
    for (&(start, key), &end) in cuts[1..].iter().zip(&ends) {
        entry.push_group(key, &body[start..end]);
    }
    entry.set_header_footer(body[..first].to_vec(), body[footer..].to_vec());
    let pkg = package(b"<t/>", CompressionMethod::Deflated, true);
    pkg.write_to_with_entries(Cursor::new(Vec::new()), vec![(SHEET.into(), entry)]).unwrap().into_inner()
}

/// ADR-0042 §7: an entry's bytes are what `Package` writes for the same text.
#[test]
fn an_entry_writes_the_bytes_of_the_package() {
    // the most rows whose text stays below 1 MiB
    let mut near = 15_000;
    while text(near + 100).len() < MIN_CHUNKED_LEN - 1 {
        near += 100;
    }
    let bodies = [
        padded(0, None),
        padded(12, None),
        padded(near, Some(MIN_CHUNKED_LEN - 1)),
        padded(near, Some(MIN_CHUNKED_LEN)),
        padded(30_000, None), // the rows alone pass 1 MiB: streamed
    ];
    for level in [6u8, 3] {
        for body in &bodies {
            let mut pkg = package(body, CompressionMethod::Deflated, true);
            pkg.set_deflate_level(level).unwrap();
            let (got, want) = (entry_bytes(body, level), pkg.to_bytes().unwrap());
            let at = got.iter().zip(&want).position(|(a, b)| a != b);
            assert_eq!(read_entry(&got, SHEET).unwrap().len(), body.len());
            assert!(got == want, "level {level}, {} bytes, first difference at {at:?}, lengths {} and {}", body.len(), got.len(), want.len());
            assert_eq!(read_entry(&got, SHEET).unwrap(), *body);
        }
    }
}

#[test]
fn an_entry_of_a_missing_part_writes_nothing() {
    let pkg = package(b"<t/>", CompressionMethod::Deflated, true);
    let entry = ChunkedEntry::new(6);
    let err = pkg.write_to_with_entries(Cursor::new(Vec::new()), vec![("nope.xml".into(), entry)]).unwrap_err();
    assert!(matches!(err, crate::Error::PartNotFound(_)), "{err:?}");
}
