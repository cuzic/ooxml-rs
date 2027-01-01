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
//!
//! D3 (§4): after a rebase, the chunks of a re-rendered tree's entry are kept
//! as a [`ChunkTable`] on the part. The next save copies the compressed bytes
//! of every chunk whose text equals, byte for byte, the table's chunk of the
//! same key, and deflates the others. Equal text and level give equal bytes,
//! so the output is the one a save without the table writes.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Cursor, Seek, Write};
use std::ops::Range;
use std::sync::Arc;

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

/// zip's default DEFLATE level, which `start_file` uses with `compression_level(None)`,
/// and the package's until [`crate::Package::set_deflate_level`] (ADR-0030 D4).
pub(crate) const LEVEL: u32 = 6;

/// Sizes at or above this are written the old way: the one-entry zip has no zip64.
pub(crate) const ZIP32_LIMIT: u64 = u32::MAX as u64;

/// Whether a fresh entry of `len` uncompressed bytes needs the ZIP64
/// `large_file` option: `zip` refuses sizes at or above [`ZIP32_LIMIT`]
/// without it (its own `ZIP64_BYTES_THR`; the value itself is the
/// sentinel, so the comparison is `>=`).
pub(crate) fn needs_large_file(len: u64) -> bool {
    len >= ZIP32_LIMIT
}

/// The chunk ranges of `text`, or `None` when it stays one stream.
#[cfg(test)]
pub(crate) fn chunk_ranges(text: &[u8], boundaries: ChunkBoundaries) -> Option<Vec<Range<usize>>> {
    Some(chunk_cuts(text, boundaries)?.into_iter().map(|(r, _)| r).collect())
}

/// The chunk ranges of `text` with their keys (the first is [`ChunkKey::Header`]),
/// or `None` when it stays one stream.
pub(crate) fn chunk_cuts(text: &[u8], boundaries: ChunkBoundaries) -> Option<Vec<(Range<usize>, ChunkKey)>> {
    if text.len() < MIN_CHUNKED_LEN && !mutated!(ChunkAnySize) {
        return None;
    }
    let mut starts = vec![(0, ChunkKey::Header)];
    for (start, key) in boundaries(text) {
        if start > starts.last().expect("not empty").0 && start < text.len() {
            starts.push((start, key));
        }
    }
    if starts.len() < 2 {
        return None;
    }
    let ends = starts[1..].iter().map(|&(s, _)| s).chain([text.len()]);
    Some(starts.iter().zip(ends).map(|(&(a, key), b)| (a..b, key)).collect())
}

/// One chunk of a chunked entry: its key, its text in the source, its
/// compressed bytes counted from the start of the entry's data, and its CRC-32.
#[derive(Clone, Debug)]
pub(crate) struct Chunk {
    key: ChunkKey,
    text: Range<usize>,
    deflated: Range<usize>,
    crc: u32,
}

/// What a later save of a part may reuse (ADR-0030 §4): the chunks of the
/// entry a rebase made the original, the text they were cut from and the
/// archive that holds their compressed bytes. Both are `Arc`s the package
/// holds anyway (the tree's source and the archive), so nothing is copied.
#[derive(Clone)]
pub(crate) struct ChunkTable {
    source: Arc<str>,
    base: Arc<[u8]>,
    /// Where the entry's compressed data starts in `base`.
    data: usize,
    level: u32,
    chunks: Vec<Chunk>,
}

impl std::fmt::Debug for ChunkTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChunkTable").field("level", &self.level).field("chunks", &self.chunks.len()).finish_non_exhaustive()
    }
}

impl ChunkTable {
    /// The table of an entry written from `source` with `chunks`, whose data starts at `data` in `base`.
    pub(crate) fn new(source: Arc<str>, chunks: Vec<Chunk>, base: Arc<[u8]>, data: usize, level: u32) -> Self {
        Self { source, base, data, level, chunks }
    }

    /// The same table for the entry raw-copied into `base` at `data` (a part the rebase keeps).
    pub(crate) fn moved(&self, base: Arc<[u8]>, data: usize) -> Self {
        Self { base, data, ..self.clone() }
    }

    pub(crate) fn source(&self) -> &Arc<str> {
        &self.source
    }

    pub(crate) fn len(&self) -> usize {
        self.chunks.len()
    }

    /// For each cut of `text`, the compressed bytes and CRC-32 of the table's
    /// chunk of the same key (the first, if the key repeats) when its text in
    /// the table's source is byte for byte the cut's and the level is the
    /// table's; `None` where the cut must be deflated.
    fn reusable(&self, text: &[u8], cuts: &[(Range<usize>, ChunkKey)], level: u32) -> Vec<Option<Reused<'_>>> {
        if level != self.level && !mutated!(ChunkReuseAnyLevel) {
            return vec![None; cuts.len()];
        }
        let mut by_key = HashMap::with_capacity(self.chunks.len());
        for c in &self.chunks {
            by_key.entry(c.key).or_insert(c);
        }
        let source = self.source.as_bytes();
        cuts.iter()
            .map(|(range, key)| {
                let old = by_key.get(key)?;
                let same = mutated!(ChunkReuseSkipsCompare) || source.get(old.text.clone()) == Some(&text[range.clone()]);
                same.then(|| (&self.base[self.data + old.deflated.start..self.data + old.deflated.end], old.crc))
            })
            .collect()
    }
}

/// The table a fresh write of a parsed part consults (§4): only while the
/// tree's source is the table's own and the part is not detached. This only
/// keeps a save from comparing a whole part against a table that cannot
/// match; correctness comes from comparing each chunk with the table's source.
pub(crate) fn consulted<'a>(table: Option<&'a ChunkTable>, source: &Arc<str>, detached: bool) -> Option<Cow<'a, ChunkTable>> {
    let table = table?;
    if mutated!(ChunkReuseAnySource) {
        // round 2 m3 mutant: no narrowing, and the comparison is with the current tree's source
        return Some(Cow::Owned(ChunkTable { source: source.clone(), ..table.clone() }));
    }
    (Arc::ptr_eq(&table.source, source) && !detached).then_some(Cow::Borrowed(table))
}

/// A chunk's compressed bytes and CRC-32 taken from a table.
type Reused<'a> = (&'a [u8], u32);

/// A chunk's range in the stream and its CRC-32.
type Placed = (Range<usize>, u32);

#[cfg(test)]
thread_local! {
    /// Chunks the writer took from a table in this thread (tests only).
    pub(crate) static REUSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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
#[cfg(test)]
pub(crate) fn deflate_chunked(text: &[u8], ranges: &[Range<usize>], level: u32) -> (Vec<u8>, u32) {
    let (stream, crc, _) = deflate_chunks(text, ranges, level, &[], this_build, None);
    (stream, crc)
}

/// This build's workers for `len` bytes of text in `chunks` chunks to deflate (§3).
fn this_build(len: usize, chunks: usize) -> usize {
    workers(len, chunks, || std::thread::available_parallelism().map_or(1, std::num::NonZero::get))
}

/// [`deflate_chunked`] on a forced number of workers, with an initial
/// capacity for every chunk's first call (`None`: the §1 bound).
#[cfg(test)]
pub(crate) fn deflate_chunked_with(
    text: &[u8], ranges: &[Range<usize>], level: u32, workers: usize, capacity: Option<usize>,
) -> (Vec<u8>, u32) {
    let (stream, crc, _) = deflate_chunks(text, ranges, level, &[], |_, _| workers, capacity);
    (stream, crc)
}

/// The chunked stream of `text`, its CRC-32, and each chunk's range in the
/// stream and CRC-32. A chunk with `Some` in `reused` (an index past its end
/// is `None`) is copied from there; the others are deflated on
/// `workers(text to deflate, chunks to deflate)` workers (D2: the §3 threshold
/// counts only what is deflated).
pub(crate) fn deflate_chunks(
    text: &[u8], ranges: &[Range<usize>], level: u32, reused: &[Option<Reused<'_>>],
    workers: impl FnOnce(usize, usize) -> usize, capacity: Option<usize>,
) -> (Vec<u8>, u32, Vec<Placed>) {
    let capacity = |chunk: &[u8]| capacity.unwrap_or_else(|| bound(chunk.len()));
    let reused_at = |i: usize| reused.get(i).copied().flatten();
    let todo: Vec<Range<usize>> = ranges.iter().enumerate().filter(|&(i, _)| reused_at(i).is_none()).map(|(_, r)| r.clone()).collect();
    let workers = workers(todo.iter().map(ExactSizeIterator::len).sum(), todo.len()).min(todo.len());
    // with one worker each chunk goes straight into the stream, no per-chunk output is held
    let mut deflated = if workers > 1 { deflate_on_workers(text, &todo, level, workers, &capacity) } else { Vec::new() }.into_iter();
    let mut scratch = Vec::new();
    let mut stream = Vec::new();
    let mut crc = crc32fast::Hasher::new();
    let mut layout = Vec::with_capacity(ranges.len());
    for (i, range) in ranges.iter().enumerate() {
        let chunk = &text[range.clone()];
        let start = stream.len();
        let one = match reused_at(i) {
            Some((bytes, crc)) => {
                #[cfg(test)]
                REUSED.with(|n| n.set(n.get() + 1));
                stream.extend_from_slice(bytes);
                crc32fast::Hasher::new_with_initial_len(crc, chunk.len() as u64)
            }
            None => {
                match deflated.next() {
                    Some(out) => stream.extend_from_slice(&out),
                    None => stream.extend_from_slice(&deflate_chunk(chunk, level, capacity(chunk), &mut scratch)),
                }
                let mut one = crc32fast::Hasher::new();
                one.update(chunk);
                one
            }
        };
        layout.push((start..stream.len(), one.clone().finalize()));
        if i == 0 || !mutated!(ChunkCrcFirstOnly) {
            crc.combine(&one);
        }
    }
    if !mutated!(ChunkTerminatorDropped) {
        stream.extend_from_slice(&[0x03, 0x00]);
    }
    (stream, crc.finalize(), layout)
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

/// A part's text built piece by piece and deflated as it goes (ADR-0042 §7).
///
/// The caller gives the rows group by group with [`Self::push_group`] and the
/// text around them with [`Self::set_header_footer`]. Once the rows held reach
/// [`MIN_CHUNKED_LEN`] every completed group is deflated and only its bytes are
/// kept; the newest group is held back so the footer joins it, where D1's cuts
/// put it. The bytes written equal what [`write_fresh`] writes for the same text
/// at the same level: a part below 1 MiB (or with no group) is the short path.
#[doc(hidden)]
pub struct ChunkedEntry {
    level: u32,
    header: Vec<u8>,
    footer: Vec<u8>,
    /// Text of the groups not yet deflated, and where each starts in it.
    held: Vec<u8>,
    cuts: Vec<usize>,
    streaming: bool,
    /// Compressed groups, and the CRC-32 and length of the text they came from.
    spool: Vec<u8>,
    rows_crc: crc32fast::Hasher,
    rows_len: u64,
    scratch: Vec<u8>,
}

impl std::fmt::Debug for ChunkedEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChunkedEntry").field("rows_len", &self.rows_len).field("streaming", &self.streaming).finish_non_exhaustive()
    }
}

impl ChunkedEntry {
    /// An empty entry that deflates at `level` (0-9; the caller checks it).
    pub fn new(level: u8) -> Self {
        Self {
            level: u32::from(level),
            header: Vec::new(),
            footer: Vec::new(),
            held: Vec::new(),
            cuts: Vec::new(),
            streaming: false,
            spool: Vec::new(),
            rows_crc: crc32fast::Hasher::new(),
            rows_len: 0,
            scratch: Vec::new(),
        }
    }

    /// The text before the first row and the text after the last group; known at finish.
    pub fn set_header_footer(&mut self, header: Vec<u8>, footer: Vec<u8>) {
        self.header = header;
        self.footer = footer;
    }

    /// The bytes of the rows given so far (the limit of ADR-0042 §8 counts them).
    pub fn rows_len(&self) -> u64 {
        self.rows_len
    }

    /// Appends one group of rows. `key` names the group as the registered
    /// boundary function would; only D3's reuse reads it, so it is not kept.
    pub fn push_group(&mut self, _key: ChunkKey, text: &[u8]) {
        self.cuts.push(self.held.len());
        self.held.extend_from_slice(text);
        self.rows_len += text.len() as u64;
        self.streaming |= self.held.len() >= MIN_CHUNKED_LEN;
        if self.streaming {
            self.flush_held(true);
        }
    }

    /// Deflates the held groups, all but the newest with `keep_last`.
    fn flush_held(&mut self, keep_last: bool) {
        let n = self.cuts.len() - usize::from(keep_last);
        if n == 0 {
            return;
        }
        let end = self.cuts.get(n).copied().unwrap_or(self.held.len());
        for i in 0..n {
            let stop = self.cuts.get(i + 1).copied().unwrap_or(end);
            self.deflate_group(self.cuts[i]..stop);
        }
        self.held.drain(..end);
        self.cuts.drain(..n);
        for c in &mut self.cuts {
            *c -= end;
        }
    }

    fn deflate_group(&mut self, range: Range<usize>) {
        let chunk = &self.held[range];
        self.spool.extend_from_slice(&deflate_chunk(chunk, self.level, bound(chunk.len()), &mut self.scratch));
        let mut one = crc32fast::Hasher::new();
        one.update(chunk);
        self.rows_crc.combine(&one);
    }

    /// Writes the entry as `name`. Errors with [`crate::Error::Package`] when a size
    /// reaches [`ZIP32_LIMIT`] (ADR-0042 §8 keeps callers below it).
    pub(crate) fn write_into<W: Write + Seek>(mut self, zw: &mut ZipWriter<W>, name: &str) -> Result<()> {
        let (header, footer) = (std::mem::take(&mut self.header), std::mem::take(&mut self.footer));
        let total = header.len() as u64 + self.rows_len + footer.len() as u64;
        let (stream, crc) = if self.streaming {
            // the newest group takes the footer, then the header chunk goes in front of the spool
            self.held.extend_from_slice(&footer);
            self.deflate_group(0..self.held.len());
            let mut stream = deflate_chunk(&header, self.level, bound(header.len()), &mut self.scratch);
            stream.append(&mut self.spool);
            stream.extend_from_slice(&[0x03, 0x00]);
            let mut crc = crc32fast::Hasher::new();
            crc.update(&header);
            crc.combine(&self.rows_crc);
            (stream, crc.finalize())
        } else {
            let mut text = header;
            let h = text.len();
            text.append(&mut self.held);
            text.extend_from_slice(&footer);
            if total >= MIN_CHUNKED_LEN as u64 && !self.cuts.is_empty() {
                let mut starts: Vec<usize> = std::iter::once(0).chain(self.cuts.iter().map(|c| h + c)).collect();
                starts.push(text.len());
                let ranges: Vec<Range<usize>> = starts.windows(2).map(|w| w[0]..w[1]).collect();
                let (stream, crc, _) = deflate_chunks(&text, &ranges, self.level, &[], this_build, None);
                (stream, crc)
            } else {
                write_fresh(zw, name, &text, CompressionMethod::Deflated, None, ZIP32_LIMIT, None, self.level)?;
                return Ok(());
            }
        };
        if total >= ZIP32_LIMIT || (stream.len() + 30 + name.len()) as u64 >= ZIP32_LIMIT {
            return Err(crate::Error::Package(format!("part {name:?} is too large for a one-entry zip")));
        }
        let size = u32::try_from(total).expect("below the limit");
        let mut one = ZipArchive::new(Cursor::new(one_entry_zip(name, &stream, crc, size)))?;
        drop(stream);
        zw.raw_copy_file(one.by_index_raw(0)?)?;
        Ok(())
    }
}

/// Writes a fresh part the way `write_with_compression(None, None, true)` does,
/// at DEFLATE `level`: chunked when `boundaries` cuts it (§2) and every size
/// stays below `limit`, otherwise `start_file` with the default options. A
/// chunked part takes what it can from `reuse` (§4) and returns its chunks, for
/// the table of a rebase. At a level other than [`LEVEL`] an uncut part is one
/// chunk of the same writer (D4: zip's `start_file` refuses level 0), and
/// returns no chunks.
#[expect(clippy::too_many_arguments, reason = "the two writers' state, passed as is")]
pub(crate) fn write_fresh<W: Write + Seek>(
    zw: &mut ZipWriter<W>, name: &str, bytes: &[u8], method: CompressionMethod, boundaries: Option<ChunkBoundaries>, limit: u64,
    reuse: Option<&ChunkTable>, level: u32,
) -> Result<Option<Vec<Chunk>>> {
    let limit = limit.min(ZIP32_LIMIT);
    let mut whole = false;
    if method == CompressionMethod::Deflated
        && (bytes.len() as u64) < limit
        && let Some(cuts) = boundaries.and_then(|b| chunk_cuts(bytes, b)).or_else(|| {
            whole = true;
            (level != LEVEL).then(|| vec![(0..bytes.len(), ChunkKey::Header)])
        })
    {
        let reused = reuse.filter(|_| !whole).map_or_default(|t| t.reusable(bytes, &cuts, level));
        let ranges: Vec<Range<usize>> = cuts.iter().map(|(r, _)| r.clone()).collect();
        let (stream, crc, layout) = deflate_chunks(bytes, &ranges, level, &reused, this_build, None);
        // the local header (30 bytes and the name) is inside the offsets `one_entry_zip` keeps in u32
        if ((stream.len() + 30 + name.len()) as u64) < limit {
            let size = u32::try_from(bytes.len()).expect("below the limit");
            let mut one = ZipArchive::new(Cursor::new(one_entry_zip(name, &stream, crc, size)))?;
            zw.raw_copy_file(one.by_index_raw(0)?)?;
            if whole {
                return Ok(None);
            }
            let chunks = cuts.into_iter().zip(layout).map(|((text, key), (deflated, crc))| Chunk { key, text, deflated, crc });
            return Ok(Some(chunks.collect()));
        }
    }
    // past the size guard zip writes the level itself; it refuses 0, so that is written at 1
    let level = (method == CompressionMethod::Deflated && level != LEVEL).then(|| i64::from(level.max(1)));
    zw.start_file(name, SimpleFileOptions::default().compression_method(method).compression_level(level))?;
    zw.write_all(bytes)?;
    Ok(None)
}

#[cfg(test)]
mod tests;
