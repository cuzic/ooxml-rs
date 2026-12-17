# ADR-0030 — Deterministic chunked DEFLATE for re-rendered worksheets

- Status: **Proposed** (revision 1, 2026-12-17)
- Date: 2026-12-17
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (Layer 1 passthrough, T1/T1b/T2),
  [ADR-0010](0010-core-performance.md) §4 (compression level, never implemented),
  [ADR-0024](0024-xlsx-edit-journal.md) §7 and §10 (Commit, `rebase_after_save`).
  ADR-0029 (PR #620, Proposed) changes what a save does after a decline. This ADR does not depend on it.
- Spike: not committed. Appendix A has the key code and Appendix B has the raw numbers. Base `main` at `27073bc2`.
- Owner decision this ADR starts from (2026-12-17): the compressed bytes of the output may change
  **once**. The design should remove the compression floor (about 670 ms for an edited
  100,000-row sheet, which is almost all of a plain `to_bytes`).

## Context

When a worksheet is edited, the save serializes it again and deflates the whole part at zip's
default level (6). On the §7.3 fixture of ADR-0024 (100,000 rows, `sheet1.xml` is 37.0 MiB),
the spike measured:

| | ms (median of 3) |
|---|---|
| sequential `Workbook::to_bytes` after 2,000 ops | 682.9 |
| deflating `sheet1.xml` alone, level 6 | 671.9 |
| CRC-32 of `sheet1.xml` | 2.0 |
| `Journal` save (ADR-0024 commit + rebase) | 1,561.1 |

So deflate is 98% of `to_bytes` and 43% of a Journal save. A second save that changes 10
cells deflates all 37 MiB again. Nothing in the save keeps compressed output from one save to
the next.

What the writer does today (`crates/ooxml-core/src/package.rs`, `write_with_compression`;
`package/rebase.rs`, `to_bytes_rebasable`):

- (d) **Untouched parts are already raw-copied.** `Raw` parts and clean, non-detached `Parsed`
  parts go through `ZipWriter::raw_copy_file` in `to_bytes`, `save` and `to_bytes_rebasable`.
  There is nothing to gain there. Two export paths deliberately deflate untouched parts again:
  `to_bytes_with_deflate_level` (every deflated part) and `to_bytes_with_compression(c)` (parts
  whose method differs from `c`). This ADR leaves both as they are.
- Fresh parts (dirty trees, `Replaced` bytes) go through `start_file` + `write_all` with
  `compression_level(None)`, which is flate2's default of 6.
- Dependencies: `zip` 9.9 with feature `deflate` (flate2 1.1.11 on the **zlib-rs** backend, pure
  Rust; zopfli is also pulled in), `crc32fast` 1.5.6. The same crates are in the wasm crate's
  tree. `rayon` is not.
- ADR-0010 §4 proposed `SaveOptions` with level 3 as the default. It was accepted but never
  implemented: only `to_bytes_with_deflate_level` exists, and it re-deflates every part.

## Spike results

All runs were release builds through `tools/heavy.sh` on the shared 32-thread host, median of 3,
`8` worker threads where parallel. Load average: 8.48 / 14.86 / 19.96 at the start and
6.23 / 11.45 / 17.99 at the end of the native run, and 5.27 → 5.31 (1 min) for the wasm run.

### S1. Levels (whole stream, zlib-rs, native)

| Level | ms | Size (% of raw) |
|---|---|---|
| 1 | 45.6 | 17.29% |
| 2 | 74.0 | 10.97% |
| 3 | 132.8 | 10.76% |
| 4 | 228.1 | 10.60% |
| **6** (today) | **671.9** | **10.60%** |
| 9 | 1,243.6 | 10.22% |

On zlib-rs, level 3 is 5.1× faster than level 6 and 1.5% larger. Level 1 is 1.6× larger.

### S2. Chunked stream, first save (no reuse)

The sheet is cut before every `<row r="N"` with `N mod R = 1`. Each chunk is deflated by a fresh
raw compressor ending in a full flush, and the stream ends with the empty final block `03 00`.

| Level, R | Chunks (avg) | 1 thread ms | 8 threads ms | Size vs whole |
|---|---|---|---|---|
| 6, 256 | 392 (96 KiB) | 585.7 | **75.8** | +1.02% |
| 6, 1024 | 99 (382 KiB) | 653.0 | 88.2 | +0.24% |
| 6, 4096 | 26 (1.4 MiB) | 668.3 | 91.5 | +0.06% |
| 3, 256 | 392 | 141.5 | 18.3 | +1.11% |
| 3, 1024 | 99 | 136.0 | 21.5 | +0.27% |
| 1, 256 | 392 | 54.3 | 6.9 | +0.77% |

Chunking without parallelism costs nothing measurable. Size grows with the number of chunks,
by up to 1.1% at 256 rows per chunk.

### S3. Chunked stream, a later save with reuse

The spike compares each chunk of the new text with the chunk that has the same key (row group) in
the previous text. A chunk with equal bytes reuses its compressed bytes and CRC. The other chunks
are deflated.

| Second-session edit | Chunks reused (R = 256) | Time (level 6, 1 thread) | Time (level 6, 8 threads) |
|---|---|---|---|
| 10 cells in one place | 391/392 | 19.4 ms | 19.3 ms |
| 10 rows appended at the end | 390/392 | 18.8 ms | 18.6 ms |
| 1 row inserted at row 50,000 | 0/392 | 610.7 ms | 90.9 ms |
| (2,000 random ops across the whole sheet, vs the Base) | 4/391 (R = 256), 440/1,563 (R = 64) | — | — |

The 19 ms is an upper bound. The spike finds the boundaries with a byte-by-byte search, compares
every chunk, and copies the reused bytes twice. It is the same at every level and every R.

- Reuse helps **local** edits and appends: 672 → about 20 ms.
- It does not help an edit that renumbers rows (insert/delete rows renumber every later `r`), nor
  edits spread over the whole sheet (2,000 random ops touch 1,981 rows, so almost every group
  changes). Those still pay the full deflate. Parallelism is what helps them.
- The **first** save after open has no previous chunks, because Excel writes one stream. Only
  parallelism (or a lower level) helps it.

### S4. Wasm (wasm32-unknown-unknown, node 26, one thread)

A scratch crate with the same flate2 1.1.11 / zlib-rs / crc32fast 1.5.6 and the same row text
(38.8 MB):

| | Whole ms | Chunked ms (256 KiB chunks, **including** an inflate check and CRC combine) |
|---|---|---|
| level 1 | 110.0 | 187.0 |
| level 3 | 221.5 | 294.9 |
| level 6 | 725.0 | 769.9 |
| CRC-32 whole | 21.1 | — |

Full flush, the `03 00` terminator and `crc32fast::Hasher::combine` all work on wasm. On wasm,
deflate runs at the same speed as native single-threaded. CRC-32 is 10× slower than native
(no CLMUL), so on wasm CRCs of reused chunks are combined instead of the whole part being hashed
again.

### S5. Readers

The chunked `sheet1.xml` (level 6, R = 1024, 100,000 rows) was spliced into the Journal's output.
Every other entry was raw-copied. Then:

- Python `zipfile.testzip()` passes (CRC checked). openpyxl 3.1.5 (`read_only`) reads 100,000 rows
  with the same cell sum as the plain output. The same holds at 5,000 rows.
- `Workbook::from_bytes` opens it, and its `to_bytes` is **byte-identical** to it, because an
  untouched part is raw-copied. `Journal::from_bytes` opens it.
- Excel and LibreOffice were **not** checked: no LibreOffice on the host, and the Excel VM was not
  used. The stream is ordinary RFC 1951 (pigz and zlib `Z_FULL_FLUSH` write the same shape), but
  §7 makes these checks acceptance conditions.

### S6. Can the current crates do it

- Full flush: `flate2::Compress::compress_vec(.., FlushCompress::Full)` on zlib-rs. Yes, on native
  and wasm.
- CRC combine: `crc32fast::Hasher::combine` (crc32fast 1.5). Yes.
- Parallelism: `std::thread::scope`. No rayon. zip 9.9's `par_append_data` uses rayon and works one
  part per task, so it would not split the one large sheet.
- Writing a precompressed entry: **zip 9.9 has no public way** to add raw DEFLATE bytes with a known
  CRC and sizes. The constructor of `PreparedZipFile` is private, and `ZipFileBuilder` only
  compresses. The spike builds a one-entry zip in memory (local header, data, central directory,
  end record; about 60 lines) and passes its entry to `ZipWriter::raw_copy_file`. That costs one
  extra copy of the compressed bytes (about 4 MB, under 1 ms).
- **No new dependency.** `flate2` and `crc32fast` become direct dependencies of `ooxml-core`. Both
  are already in its tree through `zip`, at the same versions.

## Decision

Adopt **(a) chunked DEFLATE with reuse** in a deterministic form, and **(c) parallel
compression of the chunks within a part** on native targets. Defer **(b)** (a level option) to
an optional unit. Record **(d)**: untouched parts are already raw-copied, and nothing changes there.

### 1. Output is a pure function of the text

The central rule: **the compressed bytes of a chunked part depend only on its uncompressed text**
(and on the level and the zlib-rs version), never on what an earlier save did. So:

- chunk boundaries are computed from the text alone (§2);
- each chunk is deflated by a **fresh** compressor with no preset dictionary, and ends with a full
  flush. The stream ends with `03 00` (an empty final block with fixed Huffman codes);
- reuse is **memoization only**. A reused chunk's bytes are exactly the bytes deflating it again
  would give, because the input bytes are equal (compared byte for byte, §4) and the compressor
  is deterministic;
- parallel and sequential compression give the same bytes, and thread count does not change them.

Consequences:

- `Package::to_bytes_rebasable` still returns the same bytes as `to_bytes` (its contract). A
  Journal save, a replay, a sequential `Workbook::to_bytes` and a reopen followed by the same
  edit all write equal bytes. The existing tests that compare whole outputs between these paths
  (`keep.rs` "writes after equal a reopen's", `fast.rs`/`truncate.rs`/`commit.rs` twin saves, the
  oracle 12 live-vs-replay check) keep holding without change.
- The bytes change **once**: at the release that ships this, and only for parts §2 chunks.
  After that the same edit gives the same bytes again. Upgrading zlib-rs could change them, as it
  can today.

### 2. Which parts are chunked, and where

- **Worksheet parts that are written fresh** (dirty trees, `Replaced` bytes from xlsx sheet ops)
  and that have **at least two chunks** under the rule below. Everything else is written exactly as
  today: small sheets, every other part, every docx/pptx part, and every part of the explicit
  export paths (`to_bytes_with_compression`, `to_bytes_with_deflate_level`, the string-storage and
  style exports). So no fixture-sized test sees new bytes.
- **Boundary rule** (xlsx): cut before every `<row r="N"` in the serialized text where
  `N mod 256 = 1` and the position is not 0. N is the decimal value of the attribute as written,
  and the match is on the literal bytes `<row r="`. A sheet written with a prefix (`<x:row`), or
  with `r` not first, has no boundaries and stays one stream. A false match (the same bytes inside
  a comment or CDATA) only moves a cut. Any cut gives valid DEFLATE, so correctness does not depend
  on the scan. The rule is in `ooxml-xlsx`. Core receives it as a callback per part (§6 D1), so
  core knows nothing about rows.
- **256 rows per chunk** (owner question 2). It costs about 1.0% in size and gives the finest
  reuse measured. 1,024 rows costs 0.24% and reuses about 4× less for scattered edits.
- Entries whose compressed or uncompressed size would reach `u32::MAX` are written the old way.
  The one-entry helper writes no zip64, and `max_part_bytes` already caps parts at 1 GiB, so this is
  a guard and not a path.

### 3. Parallel compression (native only)

- On `not(target_family = "wasm")`, chunks that need deflating are compressed on
  `std::thread::scope` workers. The number of workers is `available_parallelism()`, capped at 8
  (owner question 3). With one chunk to deflate, or one worker, it runs inline.
- Behind a default-on cargo feature `parallel-deflate` of `ooxml-core` (owner question 3), so an
  embedder that forbids threads can turn it off. Output bytes do not depend on the feature (§1).
- Wasm runs the same chunked code on one thread. Its first save costs what it costs today
  (S4: 725 → 770 ms including a check the product does not do). Its later saves get the reuse.

### 4. Reuse (Journal saves only)

- After a successful rebase (ADR-0024 §7.2 step 7), each re-rendered tree's parse source *is* the
  text that was just written, and the new archive *is* the output. The rebase therefore keeps, per
  chunked part, a small table: for each chunk its key `N div 256`, its range in that source text,
  its range in the output's entry payload, and its CRC-32. That is 32 bytes per chunk, and there
  is **no copy** of text or compressed bytes: both are already held as the tree's source and the
  Base.
- At the next save, for each new chunk with a key in the table, the writer compares it **byte for
  byte** with the old range of the old source. While serializing, the save holds both texts
  (`SpanPlan::old_source`). If they are equal, it copies the old compressed range and combines the
  stored CRC. Otherwise it deflates. Byte comparison, not a hash, so there is no collision case.
  Comparing all 37 MiB took 4.9 ms, clone included.
- The table is built inside `to_bytes_rebasable` and only takes effect in `rebase_after_save`'s
  infallible tail, together with the rest of the `Rebase`. A declined or failed rebase drops it.
  The next save then deflates everything and writes the **same** bytes (§1).
- Plain `Workbook` does not reuse. Its tree's source stays the original file, which Excel
  compressed as one stream. It gets §3 only.

### 5. Relationship to ADR-0001 and to `Err ⇒ byte-identical`

- **T1/T1b/T2** compare decompressed XML text. This ADR changes no XML byte, so all three are
  unaffected.
- **Layer 1 passthrough** (name, method, CRC, compressed payload of every untouched entry) is
  unchanged: untouched parts are raw-copied as before. A chunked entry that a later session does
  not touch is raw-copied like any other (S5: a reopen's `to_bytes` is byte-identical).
- The **container** fields of a chunked entry (local header, no data descriptor, sizes in the
  header) come from the one-entry helper. ADR-0001 already excludes container fields from the
  guarantee. The helper must still match what `start_file` with `SimpleFileOptions::default()`
  writes today for method, time, version, flags and extra fields; a D1 test compares those header
  fields with a `start_file` entry.
- **`Err ⇒ byte-identical`**: the writer has no new failure after its first byte. Deflating into a
  `Vec` cannot fail on valid input, and the size guard of §2 is decided before writing. The reuse
  table is state that changes only inside the infallible part of `rebase_after_save`. So every
  `Err` path is the same as today. No new refusal is introduced.

### 6. Units of implementation

| Unit | Scope | Acceptance |
|---|---|---|
| **D1** core writer | `ooxml-core`: `chunked` module with the deterministic writer (fresh compressor per chunk, full flush, `03 00`, CRC combine) and the one-entry raw zip helper; a per-part boundary callback on `Package` (crate-visible setter used by `ooxml-xlsx`); used by `write_with_compression(None, None)` and `to_bytes_rebasable` for fresh parts with ≥ 2 chunks; `flate2` + `crc32fast` as direct deps (no new crates in `Cargo.lock`). xlsx registers the §2 rule for worksheet parts. | (1) Decompressed output equals today's for every fixture and the oracle generators; (2) `to_bytes_rebasable` bytes == `to_bytes` bytes on a chunked sheet; (3) an untouched reopen's `to_bytes` is byte-identical (S5); (4) calamine and `zip` read the chunked sheet; (5) mutants: drop the final `03 00` (read fails), take the CRC of the first chunk only (CRC check fails), start chunks with a shared dictionary (the reopen-equality test fails). |
| **D2** parallel | `parallel-deflate` feature, `std::thread::scope`, cap 8; wasm build unaffected (`cargo build -p ooxml-xlsx-wasm --target wasm32-unknown-unknown` in CI as today) | Bytes equal with the feature on and off (a test that runs the writer with 1 and N workers); 100k fixture: deflate share of a first Journal save ≤ 150 ms at 8 workers (from 672), load average reported. Mutant: assemble chunks in completion order. |
| **D3** reuse | `ooxml-core` rebase keeps the chunk table; the writer consults it; `ooxml-xlsx` needs nothing new beyond D1 | 100k fixture, second session of 10 local cells: deflate share ≤ 50 ms; the output equals a fresh `Journal::from_bytes(prev)` + the same edit, **byte for byte**; a declined rebase drops the table and the next save is still byte-equal. Mutants: skip the byte comparison (a changed chunk reuses old bytes → content check fails); keep the table after a decline. |
| **D4** (optional, owner question 4) level for Journal saves | `Journal::set_deflate_level(u8)` (0–9; `Err(InvalidArgument)` otherwise, nothing changed), applies to fresh parts only (chunked or not), default 6 | Bytes at 6 unchanged; level 3 on the 100k fixture ≤ 25 ms at 8 workers; a refused level leaves the next save byte-identical to one without the call. |

Each unit also passes the usual definition of done (AGENTS.md). Before D1 merges, two manual
checks are done: a chunked 100k sheet opens in **Excel** (the pad2py VM) and in **LibreOffice**
without a repair prompt, and openpyxl reads it (repeat S5 in CI with the python job if cheap).

## Alternatives considered

- **(b) alone: a lower default level.** Level 3 is 5.1× faster and 1.5% larger, and it helps wasm's
  first save too. But it is a fixed factor: 133 ms per save, every save, versus about 20 ms
  for local edits with reuse. It also changes the size of every rewritten part, small ones
  included. Kept as the opt-in D4 and not as a default change, so the "bytes change once" event
  stays limited to large sheets.
- **(c) as ADR-0010 framed it: one part per thread** (zip's `par_append_data`). The cost is one
  part, so parallelism has to split *inside* the part. That needs independent chunks, which is (a).
- **Reuse keyed by a hash** instead of a byte comparison. It would let plain `Workbook` reuse too,
  but it needs a strong hash in core (none in std; `sha2` is only in `ooxml-xlsx`), and a weak
  one risks silently wrong output. The byte comparison is cheaper (4.9 ms for 37 MiB) and needs
  only what the rebase already holds.
- **Boundaries at fixed byte offsets.** Any edit that changes a length moves every later cut, so
  nothing after the first edit is reused. Row-number groups are stable under length changes.
- **Content-defined chunking (rolling hash), generic in core.** It would cover any large part
  (shared strings, `document.xml`), but row renumbering defeats it for sheets anyway, and it adds a
  full pass per save. Revisit if a non-sheet part becomes the floor.
- **pigz-style dictionaries** (each chunk primed with the previous 32 KiB). They would recover most
  of the 1% size cost, but a chunk would then depend on its predecessor, and reuse would end at
  the first edited chunk.
- **Patching `zip` upstream** for a public "raw prepared entry" constructor. It would be cleaner
  than the one-entry helper. Worth proposing, but not a dependency of this ADR.

## Consequences

- Positive: on native targets, the deflate floor of an edited large sheet goes from about 670 ms
  to about 80 ms on the first save, and to about 20 ms on later local-edit Journal saves (S2, S3).
  Wasm gets the later-save gain. No new crate.
- Negative: an edited worksheet with more than 256 rows comes out about 1% larger, and its
  compressed bytes differ from what earlier versions wrote (once). The save starts threads on
  native by default. About 250 lines in core (writer, helper, table), plus a boundary scan in xlsx.
- Unchanged: the decompressed bytes of every part, every untouched entry, every export path, and
  docx/pptx output.
- Not addressed: the rest of a Journal save (rebase and derived state, about 890 ms of the 1,561 ms
  measured, ADR-0024/0029). Edits that renumber rows still deflate everything after the edit, in
  parallel.

## Open questions for the project owner

1. **Adopt the deterministic chunked writer (D1) with reuse (D3)?** Proposed: yes, for worksheet
   parts with ≥ 2 chunks only.
2. **Rows per chunk.** Proposed: 256 (+1.0% size, finest reuse). Alternative: 1,024 (+0.24%).
3. **Threads.** Proposed: the `parallel-deflate` feature on by default, up to 8 workers. Alternatives:
   off by default, or no cap.
4. **Level option for Journal saves (D4).** Proposed: add it as an opt-in, default 6, and not change
   the default. Alternative: drop D4, or change the default to 3, which revives ADR-0010 §4's
   proposal for fresh parts only.
5. **Implementer and PR split.** Proposed: D1, D2 and D3 as three PRs in that order (D4 separately
   if wanted), implemented by Codex (or by a Sonnet subagent, as for the ADR-0024 line).
6. **Manual reader check.** Excel on the VM and LibreOffice before D1 merges. Is a check by Claude
   on the VM enough, or does the owner want to open the file?

## Appendix A. Spike code (not committed)

An ignored test in `crates/ooxml-xlsx/src/journal/tests/` plus `flate2`/`crc32fast` dev-deps.
The parts that matter:

```rust
// One chunk: fresh raw compressor, ends with a full flush (no BFINAL).
fn deflate(data: &[u8], level: u32, finish: bool) -> Vec<u8> {
    let mut c = Compress::new(Compression::new(level), false);
    let mut out = Vec::with_capacity(data.len() / 4 + 64);
    let flush = if finish { FlushCompress::Finish } else { FlushCompress::Full };
    let mut inp = data;
    loop {
        if out.capacity() - out.len() < 64 { out.reserve(out.capacity().max(4096)); }
        let before = c.total_in();
        let st = c.compress_vec(inp, &mut out, flush).unwrap();
        inp = &inp[(c.total_in() - before) as usize..];
        if st == Status::StreamEnd || (!finish && inp.is_empty() && out.capacity() - out.len() >= 64) { break; }
    }
    out
}

// Assemble: concatenate chunks, combine CRCs, end with an empty final block.
for c in chunks { z.extend_from_slice(&c.z); crc.combine(&c.crc); n += c.raw_len; }
z.extend_from_slice(&[0x03, 0x00]);

// Place it: a one-entry zip (local header: 20, 0, 8, 0, 0x21, crc, csize, usize, name;
// central directory; end record), then `ZipWriter::raw_copy_file(one.by_index_raw(0)?)`.
```

Boundaries: before `<row r="N"` with `N % R == 1`. Reuse: chunks matched by key `N / R`
and compared byte for byte against the previous save's text. Workers: `std::thread::scope`
pulling chunk indexes from an `AtomicUsize`. Checks run on every variant: inflate equals the
text, and the combined CRC equals `crc32(text)`.

The wasm crate exports `make(rows)`, `run(level, chunk_bytes)` and `crc()`, and node times it
(`performance.now()`, median of 3).

## Appendix B. Raw numbers

Native, 100,000 rows, 8 threads, median of 3. Journal second-session saves (from
`Journal::from_bytes(out1)`, full save, today's writer): 10 local cells 1,895.9 ms, 10 rows
appended 1,995.2 ms, 1 row inserted 2,762.4 ms.

| Level, R | Scenario | Reused | 1 thread ms | 8 threads ms |
|---|---|---|---|---|
| 6, 1024 | local 10 cells | 98/99 | 24.4 | 24.0 |
| 6, 1024 | append 10 rows | 97/99 | 22.6 | 23.2 |
| 6, 1024 | insert 1 row | 0/99 | 681.2 | 105.1 |
| 6, 4096 | local 10 cells | 25/26 | 48.1 | 47.5 |
| 6, 4096 | insert 1 row | 0/26 | 712.4 | 112.2 |
| 3, 256 | insert 1 row | 0/392 | 141.3 | 31.5 |
| 1, 256 | insert 1 row | 0/392 | 60.3 | 20.0 |

The "random" scenario in the raw log (save 2 after the same 2,000 ops reversed) reuses 391/392.
Reversing the ops leaves almost every cell as it was, so the row is not a measure of scattered
edits. The scattered-edit figure in S3 instead counts the row groups of the first save's sheet
that equal the Base's (1,981 of 100,000 rows changed).
