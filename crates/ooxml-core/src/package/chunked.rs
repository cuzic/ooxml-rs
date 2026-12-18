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
        #[cfg(test)]
        if mutated!(ChunkRetriesSameCompressor) {
            return retry_same_compressor(chunk, compress, std::mem::take(scratch));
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

/// How many workers deflate a part of `len` bytes cut into `chunks` (§3):
/// `min(8, cpus, chunks)` at or above 4 MiB on native targets with
/// `parallel-deflate`, one otherwise. `cpus` is asked only above the
/// threshold, since `available_parallelism` reads cgroup files on Linux. The
/// bytes do not depend on the answer (§1).
fn workers(len: usize, chunks: usize, cpus: impl FnOnce() -> usize) -> usize {
    cfg_select! {
        all(feature = "parallel-deflate", not(target_family = "wasm")) => {
            /// Most workers on one part (ADR-0030 §0 item 3).
            const MAX_WORKERS: usize = 8;
            /// Less text than this is deflated inline (§3, round 2 m7 rule; numbers in the ADR note).
            const INLINE_BELOW: usize = 4 << 20;
            if len < INLINE_BELOW { 1 } else { cpus().min(MAX_WORKERS).min(chunks) }
        }
        _ => {
            let _ = (len, chunks, cpus);
            1
        }
    }
}

/// The `ChunkRetriesSameCompressor` mutant (ADR-0030 D2): a short output is
/// finished by calling the same compressor again instead of restarting.
#[cfg(test)]
fn retry_same_compressor(chunk: &[u8], mut compress: Compress, mut out: Vec<u8>) -> Vec<u8> {
    loop {
        out.reserve(bound(chunk.len()));
        let rest = &chunk[compress.total_in() as usize..];
        compress.compress_vec(rest, &mut out, FlushCompress::Full).expect("deflate");
        if compress.total_in() == chunk.len() as u64 && out.capacity() - out.len() > 6 {
            return out;
        }
    }
}

/// The chunked stream of `text` and its CRC-32.
pub(crate) fn deflate_chunked(text: &[u8], ranges: &[Range<usize>], level: u32) -> (Vec<u8>, u32) {
    let cpus = || std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    deflate_chunked_with(text, ranges, level, workers(text.len(), ranges.len(), cpus), None)
}

/// [`deflate_chunked`] on a forced number of workers, with an initial
/// capacity for every chunk's first call (`None`: the §1 bound).
pub(crate) fn deflate_chunked_with(
    text: &[u8], ranges: &[Range<usize>], level: u32, workers: usize, capacity: Option<usize>,
) -> (Vec<u8>, u32) {
    let capacity = |chunk: &[u8]| capacity.unwrap_or_else(|| bound(chunk.len()));
    let mut stream = Vec::new();
    let workers = workers.min(ranges.len());
    if workers > 1 {
        for out in deflate_on_workers(text, ranges, level, workers, &capacity) {
            stream.extend_from_slice(&out);
        }
    } else {
        // one thread: each chunk goes straight into the stream, no per-chunk output is held
        let mut scratch = Vec::new();
        for range in ranges {
            let chunk = &text[range.clone()];
            stream.extend_from_slice(&deflate_chunk(chunk, level, capacity(chunk), &mut scratch));
        }
    }
    let mut crc = crc32fast::Hasher::new();
    for (i, range) in ranges.iter().enumerate() {
        let mut one = crc32fast::Hasher::new();
        one.update(&text[range.clone()]);
        if i == 0 || !mutated!(ChunkCrcFirstOnly) {
            crc.combine(&one);
        }
    }
    if !mutated!(ChunkTerminatorDropped) {
        stream.extend_from_slice(&[0x03, 0x00]);
    }
    (stream, crc.finalize())
}

/// Deflates every chunk on `workers` threads, the caller's included, each
/// taking chunk indexes from a shared counter (§3). A thread that cannot be
/// started (`RLIMIT_NPROC`, a pids limit) leaves its share to the others, down
/// to the caller alone. The outputs come back in chunk order, whatever order
/// the workers finish in.
fn deflate_on_workers(
    text: &[u8], ranges: &[Range<usize>], level: u32, workers: usize, capacity: &(dyn Fn(&[u8]) -> usize + Sync),
) -> Vec<Vec<u8>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let (tx, rx) = std::sync::mpsc::channel();
    let mut outputs = vec![Vec::new(); ranges.len()];
    let work = |tx: std::sync::mpsc::Sender<(usize, Vec<u8>)>| {
        let mut scratch = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(range) = ranges.get(i) else { break };
            let chunk = &text[range.clone()];
            let out = deflate_chunk(chunk, level, capacity(chunk), &mut scratch);
            if tx.send((i, out)).is_err() {
                break;
            }
        }
    };
    #[cfg(test)]
    let mutant = crate::xml::mutant::active();
    std::thread::scope(|s| {
        for _ in 1..workers {
            let tx = tx.clone();
            let spawned = if mutated!(ChunkSpawnFails) {
                Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
            } else {
                std::thread::Builder::new().spawn_scoped(s, move || {
                    #[cfg(test)]
                    crate::xml::mutant::set(mutant);
                    work(tx);
                })
            };
            if spawned.is_err() {
                break;
            }
        }
        work(tx);
        for (k, (i, out)) in rx.into_iter().enumerate() {
            let at = if mutated!(ChunkCompletionOrder) { k } else { i };
            outputs[at] = out;
        }
    });
    outputs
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
