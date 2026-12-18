//! Deterministic chunked DEFLATE for large re-rendered parts (ADR-0030 D1).
//!
//! A part whose content type has a registered [`ChunkBoundaries`] function,
//! whose text is at least [`MIN_CHUNKED_LEN`] and that the function cuts into
//! at least two chunks is written as one DEFLATE stream made of independent
//! pieces: each chunk is deflated by a fresh raw compressor and ends with a
//! full flush, and the stream ends with the empty final block `03 00`. The
//! bytes depend only on the text and the level (§1), never on buffer sizes or
//! on earlier saves. The entry reaches the output through a one-entry zip and
//! `ZipWriter::raw_copy_file`, because `zip` has no public way to add
//! precompressed bytes.

use std::io::{Cursor, Seek, Write};
use std::ops::Range;

use flate2::{Compress, Compression, FlushCompress};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::Result;

/// Which chunk of a part this is, as the registered function names it. Only
/// the reuse of ADR-0030 D3 reads it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChunkKey {
    /// The text before the first boundary.
    Header,
    /// A group of the format's choosing (xlsx: `(row - 1) div 1024`).
    Group(u32),
}

/// Cuts a part's text: the start offset and key of each chunk, in order. A
/// start that is not above the previous one, or not inside the text, is
/// ignored; the first chunk always starts at 0.
#[doc(hidden)]
pub type ChunkBoundaries = fn(&[u8]) -> Vec<(usize, ChunkKey)>;

/// Parts with less text are one stream, as before (ADR-0030 §2, round 2 m5).
pub(crate) const MIN_CHUNKED_LEN: usize = 1 << 20;

/// zip's default DEFLATE level, which `start_file` uses with `compression_level(None)`.
const LEVEL: u32 = 6;

/// Sizes at or above this are written the old way: the one-entry zip has no zip64.
pub(crate) const ZIP32_LIMIT: u64 = u32::MAX as u64;

/// The chunk ranges of `text`, or `None` when it stays one stream.
pub(crate) fn chunk_ranges(text: &[u8], boundaries: ChunkBoundaries) -> Option<Vec<Range<usize>>> {
    if text.len() < MIN_CHUNKED_LEN && !mutated!(ChunkAnySize) {
        return None;
    }
    let mut starts = vec![0];
    for (start, _) in boundaries(text) {
        if start > *starts.last().expect("not empty") && start < text.len() {
            starts.push(start);
        }
    }
    if starts.len() < 2 {
        return None;
    }
    let ends = starts[1..].iter().copied().chain([text.len()]);
    Some(starts.iter().copied().zip(ends).map(|(a, b)| a..b).collect())
}

/// zlib's `deflateBound` for a raw stream, plus the 5 bytes of a flush marker.
fn bound(len: usize) -> usize {
    len + (len >> 12) + (len >> 14) + (len >> 25) + 13 + 5
}

/// Deflates one chunk with a fresh compressor and a full flush (§1 call rule).
///
/// One `compress_vec` call into `scratch`, cleared and given `capacity` spare
/// bytes. It counts only when the whole input was consumed and more than 6
/// bytes of space are left; otherwise the output is discarded and the chunk
/// starts again with a fresh compressor and `max(bound, 2 × capacity)`. So the
/// bytes do not depend on `capacity` or on what `scratch` held.
pub(crate) fn deflate_chunk(chunk: &[u8], level: u32, mut capacity: usize, scratch: &mut Vec<u8>) -> Vec<u8> {
    #[cfg(test)]
    if mutated!(ChunkGrowsInSteps) {
        return deflate_chunk_in_steps(chunk, level, capacity);
    }
    loop {
        scratch.clear();
        scratch.reserve_exact(capacity);
        let mut compress = Compress::new(Compression::new(level), false);
        #[cfg(test)]
        if mutated!(ChunkSharedDictionary) {
            PREVIOUS.with_borrow(|p| if !p.is_empty() {
                compress.set_dictionary(p).expect("raw stream takes a dictionary");
            });
        }
        let ok = compress.compress_vec(chunk, scratch, FlushCompress::Full).is_ok();
        if ok && compress.total_in() == chunk.len() as u64 && scratch.capacity() - scratch.len() > 6 {
            #[cfg(test)]
            if mutated!(ChunkSharedDictionary) {
                PREVIOUS.with_borrow_mut(|p| *p = chunk[chunk.len().saturating_sub(32 * 1024)..].to_vec());
            }
            return scratch.as_slice().to_vec();
        }
        capacity = bound(chunk.len()).max(capacity.saturating_mul(2));
    }
}

#[cfg(test)]
thread_local! {
    /// The dictionary of the `ChunkSharedDictionary` mutant: the last chunk compressed.
    static PREVIOUS: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The `ChunkGrowsInSteps` mutant: the spike's loop, which keeps calling the
/// same compressor and grows the buffer by small steps (not the §1 rule).
#[cfg(test)]
fn deflate_chunk_in_steps(chunk: &[u8], level: u32, capacity: usize) -> Vec<u8> {
    let mut compress = Compress::new(Compression::new(level), false);
    let mut out = Vec::with_capacity(capacity);
    let mut input = chunk;
    loop {
        if out.capacity() - out.len() < 8 {
            out.reserve(64);
        }
        let before = compress.total_in();
        compress.compress_vec(input, &mut out, FlushCompress::Full).expect("deflate");
        input = &input[(compress.total_in() - before) as usize..];
        if input.is_empty() && out.capacity() - out.len() >= 8 {
            return out;
        }
    }
}

/// The chunked stream of `text` and its CRC-32.
pub(crate) fn deflate_chunked(text: &[u8], ranges: &[Range<usize>], level: u32) -> (Vec<u8>, u32) {
    let mut stream = Vec::new();
    let mut crc = crc32fast::Hasher::new();
    let mut scratch = Vec::new();
    for (i, range) in ranges.iter().enumerate() {
        let chunk = &text[range.clone()];
        stream.extend_from_slice(&deflate_chunk(chunk, level, bound(chunk.len()), &mut scratch));
        let mut one = crc32fast::Hasher::new();
        one.update(chunk);
        if i == 0 || !mutated!(ChunkCrcFirstOnly) {
            crc.combine(&one);
        }
    }
    if !mutated!(ChunkTerminatorDropped) {
        stream.extend_from_slice(&[0x03, 0x00]);
    }
    (stream, crc.finalize())
}

/// A zip with one `Deflated` entry holding `data`, with the header fields
/// `start_file(name, SimpleFileOptions::default())` writes (ADR-0030 §5).
/// The caller keeps the local header and `data` below [`ZIP32_LIMIT`].
fn one_entry_zip(name: &str, data: &[u8], crc: u32, size: u32) -> Vec<u8> {
    let name = name.as_bytes();
    let flags: u16 = if name.is_ascii() { 0 } else { 1 << 11 };
    let compressed = u32::try_from(data.len()).expect("below ZIP32_LIMIT");
    let name_len = u16::try_from(name.len()).expect("a zip entry name fits in u16");
    // version 2.0, flags, method 8, time 00:00, date 1980-01-01, CRC, sizes, name length
    let common = |out: &mut Vec<u8>| {
        for v in [20u16, flags, 8, 0, 0x21] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, compressed, size] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&name_len.to_le_bytes());
    };
    let mut out = Vec::with_capacity(data.len() + 2 * name.len() + 100);
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    common(&mut out);
    out.extend_from_slice(&0u16.to_le_bytes()); // extra field length
    out.extend_from_slice(name);
    out.extend_from_slice(data);
    let central = u32::try_from(out.len()).expect("below ZIP32_LIMIT plus a header");
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    out.extend_from_slice(&(0x0300u16 | 20).to_le_bytes()); // made by: Unix, 2.0
    common(&mut out);
    // extra, comment, disk start, internal attributes
    for v in [0u16; 4] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(0o100_644u32 << 16).to_le_bytes()); // external: regular file, 0644
    out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
    out.extend_from_slice(name);
    let central_len = u32::try_from(out.len() - central as usize).expect("one central entry fits");
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, 1, 1] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&central_len.to_le_bytes());
    out.extend_from_slice(&central.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Writes a fresh part the way `write_with_compression(None, None, true)` does:
/// chunked when `boundaries` cuts it (§2) and every size stays below `limit`,
/// otherwise `start_file` with the default options.
pub(crate) fn write_fresh<W: Write + Seek>(
    zw: &mut ZipWriter<W>, name: &str, bytes: &[u8], method: CompressionMethod, boundaries: Option<ChunkBoundaries>, limit: u64,
) -> Result<()> {
    let limit = limit.min(ZIP32_LIMIT);
    if method == CompressionMethod::Deflated
        && let Some(boundaries) = boundaries
        && (bytes.len() as u64) < limit
        && let Some(ranges) = chunk_ranges(bytes, boundaries)
    {
        let (stream, crc) = deflate_chunked(bytes, &ranges, LEVEL);
        // the local header (30 bytes and the name) is inside the offsets `one_entry_zip` keeps in u32
        if ((stream.len() + 30 + name.len()) as u64) < limit {
            let size = u32::try_from(bytes.len()).expect("below the limit");
            let mut one = ZipArchive::new(Cursor::new(one_entry_zip(name, &stream, crc, size)))?;
            zw.raw_copy_file(one.by_index_raw(0)?)?;
            return Ok(());
        }
    }
    zw.start_file(name, SimpleFileOptions::default().compression_method(method).compression_level(None))?;
    zw.write_all(bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests;
