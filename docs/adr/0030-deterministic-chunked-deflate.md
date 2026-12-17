# ADR-0030 — Deterministic chunked DEFLATE for re-rendered worksheets

- Status: **Proposed** (revision 2, 2026-12-17)
- Date: 2026-12-17
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (Layer 1 passthrough, T1/T1b/T2),
  [ADR-0010](0010-core-performance.md) §4 (compression level, never implemented),
  [ADR-0024](0024-xlsx-edit-journal.md) §7 and §10 (Commit, `rebase_after_save`).
  ADR-0029 (PR #620, Proposed) changes what a save does after a decline. This ADR does not depend
  on it; §4 says how the two fit together.
- Spike: not committed. Appendix A has the key code and Appendix B has the raw numbers. Base `main` at `27073bc2`.
- Owner decision this ADR starts from (2026-12-17): the compressed bytes of the output may change
  **once**. The design should remove the compression floor (about 670 ms for an edited
  100,000-row sheet, which is almost all of a plain `to_bytes`).
- Review: [round 1](0030-opus-review-round1.md) (M1, M2, m1–m6, n1, n2). Revision 2 answers all of
  them; the table at the end of §0 says where.

## 0. Owner decisions (2026-12-17)

1. **Adopt** the deterministic chunked writer (D1) and reuse (D3).
2. **1,024 rows per chunk.** The owner first chose 256, then changed to 1,024 after the round-1
   numbers (m6: 256 saves about 5 ms on a local edit but costs about 0.8% more size on every
   large write). Boundaries follow the m1 rule: cut before the first row whose `N div 1024`
   differs from the previous row's, so sparse sheets still split (§2).
3. **Parallel compression**: the `parallel-deflate` feature is on by default, up to 8 workers.
   The threshold below which no thread starts is left to Claude; §3 sets it from the spike.
4. **Level (D4)**: add an opt-in public API; the default stays 6. The level is part of the reuse
   key (m3, §4).
5. **Implementer**: a Claude (Opus) subagent, as for ADR-0029 (its n3). PRs D1 → D2 → D3 (→ D4).
6. **Readers**: Claude opens the output in Excel on the VM and attaches the result to the PR.
   LibreOffice runs headless in CI. SheetJS and ExcelJS (m4) are added to the readers checked.

| Finding | Where revision 2 answers it |
|---|---|
| M1 (full flush depends on free output space) | §1 compression call rule; D1 test with three buffer capacities; D2 mutant "reuse worker buffers" |
| M2 (reuse table not bound to the text it was built from) | §4 table holds the source `Arc`, used only on `Arc::ptr_eq` and not detached; D3 registry-plan test and "drop `ptr_eq`" mutant |
| m1 (sparse sheets do not split) | §2 boundary rule on `N div 1024` change |
| m2 (Stored, bit 11, `max_part_bytes`, callback) | §2 (Stored source excluded; size guard as a real path), §5 and D1 (bit 11, non-ASCII name test), §6 D1 (registration per content type) |
| m3 (level not in the key) | §4 key includes level and R; D4 acceptance |
| m4 (readers) | §0 item 6, §6 reader checks (Excel VM, LibreOffice CI, SheetJS, ExcelJS) |
| m5 (reuse scope, S3 heading, how deflate time is measured) | S3 heading and note, Consequences, §6 "how to measure" |
| m6 (owner trade-offs) | §0 items 2, 3, 5; §3 threshold and concurrent-embedder note |
| n1 (determinism scope) | §1 "within one build"; D1 dependency line |
| n2 (ADR-0029) | §4 last bullets |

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
  `compression_level(None)`, which is flate2's default of 6. A part whose source entry was
  `Stored` is written `Stored` again.
- Dependencies: `zip` 9.9 with feature `deflate` (flate2 1.1.11 on the **zlib-rs** backend, pure
  Rust; zopfli is also pulled in), `crc32fast` 1.5.6. The same crates are in the wasm crate's
  tree. `rayon` is not.
- ADR-0010 §4 proposed `SaveOptions` with level 3 as the default. It was accepted but never
  implemented: only `to_bytes_with_deflate_level` exists, and it re-deflates every part.

## Spike results

All runs were release builds through `tools/heavy.sh` on the shared 32-thread host, median of 3,
`8` worker threads where parallel. Load average: 8.48 / 14.86 / 19.96 at the start and
6.23 / 11.45 / 17.99 at the end of the native run, and 5.27 → 5.31 (1 min) for the wasm run.

**About R.** The spike cut before rows with `N mod R = 1` and treated R = 256 as the main case.
The decision is R = 1,024 with the `N div R` rule (§2). On the spike's fixture every row is
present, so the two rules give the same cuts, and the R = 1,024 rows below (S2, Appendix B) are
valid for the decided design. Figures shown only for R = 256 (S3, part of S4) are the 256-row
spike's values; D1–D3 measure them again at R = 1,024 (§6).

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
| 6, 256 | 392 (96 KiB) | 585.7 | 75.8 | +1.02% |
| **6, 1024** (decided) | 99 (382 KiB) | 653.0 | **88.2** | **+0.24%** |
| 6, 4096 | 26 (1.4 MiB) | 668.3 | 91.5 | +0.06% |
| 3, 256 | 392 | 141.5 | 18.3 | +1.11% |
| 3, 1024 | 99 | 136.0 | 21.5 | +0.27% |
| 1, 256 | 392 | 54.3 | 6.9 | +0.77% |

Chunking without parallelism costs nothing measurable. Size grows with the number of chunks:
+0.24% at 1,024 rows per chunk. One thread deflates about 17.6 ms per MiB of text at level 6
(653.0 ms / 37.0 MiB) and about 3.7 ms per MiB at level 3.

### S3. Chunked stream, a later save of the same text history, with reuse

The spike compares each chunk of the new text with the chunk that has the same key (row group) in
the previous text. A chunk with equal bytes reuses its compressed bytes and CRC. The other chunks
are deflated. The "previous text" is the text the previous save wrote. In the product this is a
**later save of the same `Journal`** (§4). A `Journal` reopened from the bytes has no table and
reuses nothing (Appendix B's "second session" timings are of today's writer, not of reuse).

| Edit before the later save | Reused, R = 256 | 1 thread | 8 threads | Reused, R = 1,024 | 1 thread | 8 threads |
|---|---|---|---|---|---|---|
| 10 cells in one place | 391/392 | 19.4 ms | 19.3 ms | 98/99 | 24.4 ms | 24.0 ms |
| 10 rows appended at the end | 390/392 | 18.8 ms | 18.6 ms | 97/99 | 22.6 ms | 23.2 ms |
| 1 row inserted at row 50,000 | 0/392 | 610.7 ms | 90.9 ms | 0/99 | 681.2 ms | 105.1 ms |
| 2,000 random ops across the whole sheet, vs the Base | 4/391 (R = 64: 440/1,563) | — | — | not measured | — | — |

The times are upper bounds. The spike finds the boundaries with a byte-by-byte search, compares
every chunk, and copies the reused bytes twice.

- Reuse helps **local** edits and appends: 672 → about 25 ms at R = 1,024.
- It does not help an edit that renumbers rows (insert/delete rows renumber every later `r`), nor
  edits spread over the whole sheet. Those still pay the full deflate. Parallelism is what helps them.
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
again. (256 KiB chunks are smaller than the decided ~382 KiB; D1 measures the wasm first save again.)

### S5. Readers

The chunked `sheet1.xml` (level 6, R = 1024, 100,000 rows) was spliced into the Journal's output.
Every other entry was raw-copied. Then:

- Python `zipfile.testzip()` passes (CRC checked). openpyxl 3.1.5 (`read_only`) reads 100,000 rows
  with the same cell sum as the plain output. The same holds at 5,000 rows.
- `Workbook::from_bytes` opens it, and its `to_bytes` is **byte-identical** to it, because an
  untouched part is raw-copied. `Journal::from_bytes` opens it.
- Excel, LibreOffice, SheetJS and ExcelJS were **not** checked. §6 makes them acceptance
  conditions of D1.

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
compression of the chunks within a part** on native targets. Add **(b)** as the opt-in level API
of D4 (default unchanged). Record **(d)**: untouched parts are already raw-copied, and nothing
changes there.

### 1. Output is a pure function of the text

The central rule: **within one build, the compressed bytes of a chunked part depend only on its
uncompressed text and the level**, never on what an earlier save did, on thread scheduling, or on
buffer state. "One build" matters: flate2's backend is chosen by feature unification in the final
binary (any C zlib feature wins over zlib-rs), and the repository has no `Cargo.lock`, so the
versions are the embedder's. Different builds may write different bytes, as they can today.

- Chunk boundaries are computed from the text alone (§2).
- Each chunk is deflated by a **fresh** compressor with no preset dictionary, and ends with a full
  flush. The stream ends with `03 00` (an empty final block with fixed Huffman codes).
- **Compression call rule (M1).** zlib (and zlib-rs) writes an extra 5-byte flush marker when a
  `Z_FULL_FLUSH` call returns with no output space left, so the bytes depend on the free space of
  the output buffer. The rule that removes this: a chunk of `len` bytes is compressed into a
  **new** `Vec` whose capacity is at least the bound
  `len + (len >> 12) + (len >> 14) + (len >> 25) + 13 + 5`, with **one** call of
  `compress_vec(chunk, &mut out, FlushCompress::Full)`. After the call the writer checks that the
  whole input was consumed and that more than 6 bytes of space are left. If either fails, it
  discards the output and starts **from the beginning** with a fresh compressor and a larger new
  `Vec` (doubling). Buffers are never reused between chunks, workers or saves.
- Reuse is **memoization only**. A reused chunk's bytes are exactly the bytes deflating it again
  would give, because the input bytes are equal (compared byte for byte against the text the
  bytes were made from, §4), the level is equal, and the compressor is deterministic.
- Parallel and sequential compression give the same bytes, and the thread count does not change them.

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

- **Worksheet parts that are written fresh and deflated today** (dirty trees, `Replaced` bytes from
  xlsx sheet ops, whose method is `Deflated`) and that have **at least two chunks** under the rule
  below. A part whose source entry was `Stored` stays `Stored` and is not chunked. Everything else
  is written exactly as today: small sheets, every other part, every docx/pptx part, and every part
  of the explicit export paths (`to_bytes_with_compression`, `to_bytes_with_deflate_level`, the
  string-storage and style exports). So no fixture-sized test sees new bytes.
- **Boundary rule** (xlsx, R = 1,024): scan the serialized text for the literal bytes `<row r="`
  followed by a decimal `N` and `"`. Cut before such a row when it is not the first row found and
  `N div 1024` differs from the previous found row's `N div 1024`. Each chunk's key is the
  `N div 1024` of its first row (the part before the first row, the sheet header, is part of the
  first chunk). The rule depends on the text alone, and sparse sheets (missing rows, every other
  row) still split. Rows whose numbers go down, or repeat, are still cut deterministically, and
  reuse stays correct because it compares bytes. A sheet written with a prefix (`<x:row`), or with
  `r` not first, has no boundaries and stays one stream. A false match (the same bytes inside a
  comment or CDATA) only moves a cut. Any cut gives valid DEFLATE, so correctness does not depend
  on the scan.
- **Registration.** The rule is in `ooxml-xlsx`. Core takes a boundary function per **content
  type**, registered once on the `Package` through a public but `#[doc(hidden)]` setter (the two
  crates are separate, so it cannot be crate-visible). Registering per content type covers sheets
  added later (`new_parts`, sheet copy) without a per-part step. Core knows nothing about rows.
- **Size guard.** Entries whose compressed or uncompressed size would reach `u32::MAX` are written
  the old way, because the one-entry helper writes no zip64. `max_part_bytes` caps parts only on
  **read**. Until ADR-0029's R2 (`PartTooLarge` on write) lands, a save on `main` can write a part
  over 1 GiB, so this guard is a real path, decided before the first byte is written. D1 tests it
  with a boundary function on a synthetic size check (not a 4 GiB fixture).

### 3. Parallel compression (native only)

- On `not(target_family = "wasm")` with the default-on feature `parallel-deflate` of `ooxml-core`,
  chunks that need deflating are compressed on `std::thread::scope` workers. Workers =
  `min(8, available_parallelism(), chunks to deflate)`. Each worker takes chunk indexes from an
  atomic counter and returns a new `Vec` per chunk (§1). The results are placed by chunk index,
  never in completion order.
- **Inline threshold.** If the text of the chunks to deflate in one save is under **4 MiB**, the
  save deflates inline and starts no thread. From S2, 4 MiB is about 70 ms at level 6 and 15 ms at
  level 3 on one thread, while starting 8 scoped threads should cost well under 1 ms (not measured by the spike), so above the line
  parallelism pays clearly and below it the gain is at most tens of ms. The line also keeps small
  saves of a server or a multi-threaded Python embedder from starting 8 threads per save; such an
  embedder saving large sheets concurrently can still have 8 threads per save in flight, and can
  turn the feature off. D2 measures the crossover on the host and moves the constant if it is
  clearly elsewhere (recorded in the PR).
- With the feature off, or on wasm, the same code runs on one thread. Output bytes do not depend on
  the feature or the threshold (§1). Wasm's first save costs what it costs today (S4); its later
  saves get the reuse.

### 4. Reuse (later saves of the same Journal only)

- **What is kept.** After a successful rebase (ADR-0024 §7.2 step 7), each re-rendered tree's parse
  source *is* the text that was just written, and the new archive *is* the output. The rebase
  keeps, per chunked part, a table with: the source `Arc<str>` the chunks were cut from, the Base
  archive's `Arc<[u8]>` (or the entry index in it), the level and R, and for each chunk its key,
  its range in that source, its range in the entry's compressed payload, and its CRC-32. No text
  or compressed bytes are copied; the `Arc`s keep them alive and are already held by the tree and
  the Base.
- **When it is used (M2).** At the next save, a part's table is used only when
  `Arc::ptr_eq(table.source, plan.old_source())`, the part is not detached, and the level and R of
  the save equal the table's (m3). The `ptr_eq` check is the same one `rebase_after_save` already
  makes (`package/rebase.rs`). It rejects every path that puts a different text under the same
  part: a registry plan's `staged` replacement (`PartState::Parsed(d)` with a new document),
  `set_part` (`Replaced`), `reset_part` and reparse (a new `Arc`, so no reuse, which is only
  slower), and `gone` removing a part (the table is attached to the part, not to a position).
- **How it is used.** For each new chunk whose key is in the table, the writer compares it
  **byte for byte** with that key's range in **the table's source**. If equal, it copies the
  compressed range from the table's Base and combines the stored CRC. Otherwise it deflates per §1.
  Byte comparison, not a hash, so there is no collision case. Comparing all 37 MiB took 4.9 ms,
  clone included.
- **Lifetime.** The table is built inside `to_bytes_rebasable` and takes effect only in
  `rebase_after_save`'s infallible tail, together with the rest of the `Rebase`. A declined or
  failed rebase drops it, and the next save deflates everything and writes the **same** bytes (§1).
  A part that the rebase keeps as `Keep` (raw-copied, so its compressed bytes are unchanged) may
  carry its table into the next save, re-pointed at the new Base. That is a performance choice
  left to D3, not a correctness one.
- **Scope.** Reuse works only across saves of **one** `Journal`. A `Journal` or `Workbook` opened
  from bytes starts without a table, because the file's sheet was compressed by Excel as one
  stream. Plain `Workbook` does not reuse at all (its tree's source stays the original file); it
  gets §3 only.
- **With ADR-0029.** Its outcome 2 passes the rebased `Package` to `Workbook::from_package`, so the
  tables, kept on the `Package`, carry over. Its outcome 3 (`Err`, then `recover` reopens the old
  Base) loses them; the next save deflates everything and writes the same bytes (§1).

### 5. Relationship to ADR-0001 and to `Err ⇒ byte-identical`

- **T1/T1b/T2** compare decompressed XML text. This ADR changes no XML byte, so all three are
  unaffected.
- **Layer 1 passthrough** (name, method, CRC, compressed payload of every untouched entry) is
  unchanged: untouched parts are raw-copied as before. A chunked entry that a later session does
  not touch is raw-copied like any other (S5: a reopen's `to_bytes` is byte-identical).
- The **container** fields of a chunked entry (local header, no data descriptor, sizes in the
  header) come from the one-entry helper. ADR-0001 already excludes container fields from the
  guarantee. The helper must still match what `start_file` with `SimpleFileOptions::default()`
  writes today for method, time, version, flags and extra fields, including the language encoding
  flag (bit 11) for a non-ASCII name. A D1 test compares those header fields with a `start_file`
  entry, for an ASCII and a non-ASCII part name.
- **`Err ⇒ byte-identical`**: the writer has no new failure after its first byte. Deflating into a
  `Vec` cannot fail on valid input, and the size guard of §2 is decided before writing. The reuse
  table is state that changes only inside the infallible part of `rebase_after_save`. So every
  `Err` path is the same as today. The only new refusal is D4's invalid level, which changes
  nothing.

### 6. Units of implementation

Implementer: a Claude (Opus) subagent, one PR per unit, in the order below (§0 item 5). Each unit
also passes the usual definition of done (AGENTS.md) and states, in the PR, the load average of
every timing.

**How deflate time is measured (m5).** `prof("serialize")` covers the whole serialization and
cannot isolate deflate. The figures below are taken by an ignored release test that times
`Package::to_bytes` (D1, D2) or `to_bytes_rebasable` (D3) on the 100k fixture's package after the
edit, minus the same call with the sheet part's text pre-serialized, or, if simpler, by timing the
chunked writer's entry point alone on the sheet text. The PR says which.

| Unit | Scope | Acceptance |
|---|---|---|
| **D1** core writer | `ooxml-core`: `chunked` module with the deterministic writer (§1 call rule, full flush, `03 00`, CRC combine) and the one-entry raw zip helper; boundary function per content type (§2 registration); used by `write_with_compression(None, None)` and `to_bytes_rebasable` for fresh `Deflated` parts with ≥ 2 chunks; `flate2 = { default-features = false, features = ["zlib-rs"] }` and `crc32fast` as direct deps (no new crates in the lock). xlsx registers the §2 rule for the worksheet content type. | (1) Decompressed output equals today's for every fixture and the oracle generators; (2) `to_bytes_rebasable` bytes == `to_bytes` bytes on a chunked sheet; (3) an untouched reopen's `to_bytes` is byte-identical (S5); (4) calamine and `zip` read the chunked sheet; (5) **M1**: the same chunk compressed with initial capacity 0, exactly the compressed length, and 1 MiB gives the same bytes (with 0 and exact going through the restart path); (6) a `Stored` worksheet stays `Stored`; (7) header fields equal a `start_file` entry for an ASCII and a non-ASCII name (bit 11); (8) a sparse sheet (every other row, and rows starting at 1,500) splits by the `N div 1024` rule; (9) the size guard writes the old way; (10) R = 1,024 first-save size and single-thread time on the 100k fixture, native and wasm, recorded in the PR; (11) readers (below). Mutants: drop the final `03 00` (read fails); take the CRC of the first chunk only (CRC check fails); start chunks with a shared dictionary (the reopen-equality test fails); compress in a loop that grows the buffer by small steps instead of the §1 rule (test 5 fails); cut on `N mod 1024 = 1` (test 8 fails). |
| **D2** parallel | `parallel-deflate` feature (default on), `std::thread::scope`, `min(8, available_parallelism, chunks)` workers, inline under 4 MiB (§3); wasm build unaffected (`cargo build -p ooxml-xlsx-wasm --target wasm32-unknown-unknown` in CI as today) | Bytes equal with the feature on and off and with 1, 2 and 8 workers (a test that forces the worker count and the threshold); 100k fixture, R = 1,024: deflate share of a first Journal save ≤ 150 ms at 8 workers (from 672); crossover around the 4 MiB threshold measured and recorded. Mutants: assemble chunks in completion order; **reuse one output buffer per worker across chunks** (with the forced-capacity test of D1 (5) run through workers, the bytes differ). |
| **D3** reuse | `ooxml-core` rebase keeps the per-part table (§4); the writer consults it under the §4 conditions; `ooxml-xlsx` needs nothing new beyond D1 | 100k fixture, R = 1,024, a later save of the same Journal after 10 local cells: deflate share ≤ 50 ms; the output equals a fresh `Journal::from_bytes(prev)` + the same edit, **byte for byte**; a declined rebase drops the table and the next save is still byte-equal; **M2**: after a rebase, replace the sheet's tree through a registry plan with a different document whose row groups contain the same text for some keys, save, and get bytes equal to a fresh compression of that text. Mutants: skip the byte comparison (a changed chunk reuses old bytes → content check fails); keep the table after a decline; **drop the `Arc::ptr_eq` check** (the registry-plan test fails). |
| **D4** level | Public opt-in `Journal::set_deflate_level(u8)` (0–9; `Err(InvalidArgument)` otherwise, nothing changed), applies to fresh parts only (chunked or not), default 6; level stored in the reuse table (§4) | Bytes at 6 unchanged; level 3 on the 100k fixture ≤ 25 ms at 8 workers; a refused level leaves the next save byte-identical to one without the call; **m3**: a save after changing the level equals a reopen + the same edit at that level, byte for byte. Mutant: leave the level out of the table check (the m3 test fails). Record the API in a post-acceptance note. |

**Readers (D1 acceptance, m4).** A chunked 100k sheet (R = 1,024, level 6) is checked by:

- **Excel**: Claude opens it on the VM, with no repair prompt, and attaches the screenshot to the D1 PR.
- **LibreOffice**: a CI job runs `soffice --headless --convert-to csv` and compares the cell values.
- **SheetJS and ExcelJS**: the same CI job reads it with npm `xlsx` and `exceljs` in node (their own
  inflate code, not zlib) and compares the cell values.
- **openpyxl**: S5 repeated in CI with the python job if cheap.

## Alternatives considered

- **(b) alone: a lower default level.** Level 3 is 5.1× faster and 1.5% larger, and it helps wasm's
  first save too. But it is a fixed factor: 133 ms per save, every save, versus about 25 ms
  for local edits with reuse. It also changes the size of every rewritten part, small ones
  included. Kept as the opt-in D4 and not as a default change, so the "bytes change once" event
  stays limited to large sheets.
- **(c) as ADR-0010 framed it: one part per thread** (zip's `par_append_data`). The cost is one
  part, so parallelism has to split *inside* the part. That needs independent chunks, which is (a).
- **256 rows per chunk.** About 5 ms faster on a local later save (19.4 vs 24.4 ms) but +1.02%
  instead of +0.24% size on every large write. Not chosen (§0 item 2).
- **`N mod R = 1` boundaries** (revision 1). Sparse sheets lose their cuts (rows 257, 513, … may be
  empty; a sheet with only even rows never splits). Replaced by the `N div R` change rule.
- **Reuse keyed by a hash** instead of a byte comparison. It would let plain `Workbook` reuse too,
  but it needs a strong hash in core (none in std; `sha2` is only in `ooxml-xlsx`), and a weak
  one risks silently wrong output. The byte comparison is cheaper (4.9 ms for 37 MiB) and needs
  only what the rebase already holds.
- **Reuse table keyed by part name or position** (revision 1). A registry plan can put another
  text under the same name, and the copied bytes and CRC would then be wrong without any check
  noticing (M2). Replaced by the source `Arc`.
- **Boundaries at fixed byte offsets.** Any edit that changes a length moves every later cut, so
  nothing after the first edit is reused. Row-number groups are stable under length changes.
- **Content-defined chunking (rolling hash), generic in core.** It would cover any large part
  (shared strings, `document.xml`), but row renumbering defeats it for sheets anyway, and it adds a
  full pass per save. Revisit if a non-sheet part becomes the floor.
- **pigz-style dictionaries** (each chunk primed with the previous 32 KiB). They would recover most
  of the size cost, but a chunk would then depend on its predecessor, and reuse would end at
  the first edited chunk.
- **Patching `zip` upstream** for a public "raw prepared entry" constructor. It would be cleaner
  than the one-entry helper. Worth proposing, but not a dependency of this ADR.

## Consequences

- Positive: on native targets, the deflate floor of an edited large sheet goes from about 670 ms
  to about 90 ms on the first save (S2, R = 1,024), and to about 25 ms on later local-edit saves
  **of the same Journal** (S3). A Journal's first save goes from about 1,561 to about 970 ms; its
  later local-edit saves are then bounded by the rebase and derived state (about 890 ms). Wasm gets
  the later-save gain. No new crate.
- Negative: an edited worksheet with more than one 1,024-row group comes out about 0.24% larger, and
  its compressed bytes differ from what earlier versions wrote (once). A save of more than 4 MiB of
  sheet text starts up to 8 threads on native by default. About 250 lines in core (writer, helper,
  table), plus a boundary scan in xlsx.
- Unchanged: the decompressed bytes of every part, every untouched entry, every export path, and
  docx/pptx output.
- Not addressed: the rest of a Journal save (rebase and derived state, about 890 ms of the 1,561 ms
  measured, ADR-0024/0029). Edits that renumber rows still deflate everything after the edit, in
  parallel. A `Journal` reopened from bytes reuses nothing on its first save.

## Appendix A. Spike code (not committed)

An ignored test in `crates/ooxml-xlsx/src/journal/tests/` plus `flate2`/`crc32fast` dev-deps.
The parts that matter (the deflate loop below is the spike's and **does not** follow the §1 call
rule; it was deterministic only because its capacities depended on the chunk length alone):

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

Native, 100,000 rows, 8 threads, median of 3. For reference, today's writer on a Journal reopened
from the first save's output (`Journal::from_bytes(out1)`, full save, **no reuse**, §4 scope):
10 local cells 1,895.9 ms, 10 rows appended 1,995.2 ms, 1 row inserted 2,762.4 ms.

Reuse rows below compare each save's text with the previous save's text, which is what a later
save of the same Journal does.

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
that equal the Base's (1,981 of 100,000 rows changed), at R = 256 and 64 only.
