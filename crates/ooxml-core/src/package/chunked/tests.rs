//! ADR-0030 D1 at the package: the chunked writer's bytes depend on the text
//! alone, the entry reads back with its CRC, and everything outside §2 is
//! written as before.

use std::io::Read;

use super::*;
use crate::Package;
use crate::xml::mutant::{Mutant, panics_with};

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
    for (chunk, level) in [(&body, 6), (&bin, 6), (&bin, 1)] {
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
        write_fresh(&mut zw, SHEET, bytes, CompressionMethod::Deflated, chunker, limit).unwrap();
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
        write_fresh(&mut zw, name, &body, CompressionMethod::Deflated, Some(cut_rows), ZIP32_LIMIT).unwrap();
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
    let cases: [Killer; 5] = [
        (Mutant::ChunkTerminatorDropped, "a_chunked_entry_reads_back_with_its_crc_and_final_block", a_chunked_entry_reads_back_with_its_crc_and_final_block),
        (Mutant::ChunkCrcFirstOnly, "a_chunked_entry_reads_back_with_its_crc_and_final_block", a_chunked_entry_reads_back_with_its_crc_and_final_block),
        (Mutant::ChunkSharedDictionary, "chunked_bytes_do_not_depend_on_earlier_saves", chunked_bytes_do_not_depend_on_earlier_saves),
        (Mutant::ChunkGrowsInSteps, "a_chunk_is_the_same_for_every_initial_capacity", a_chunk_is_the_same_for_every_initial_capacity),
        (Mutant::ChunkAnySize, "a_sheet_under_one_mib_is_one_stream_and_one_over_is_chunked", a_sheet_under_one_mib_is_one_stream_and_one_over_is_chunked),
    ];
    for (m, killer, f) in cases {
        assert!(panics_with(m, f), "{m:?} survives {killer}");
    }
}
