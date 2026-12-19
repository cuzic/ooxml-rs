# ADR-0030 — Deterministic chunked DEFLATE for re-rendered worksheets

- Status: **Accepted** (revision 3, 2026-12-17)
- Review: [round 1](0030-opus-review-round1.md) found two Majors (M1 full flush depends on free
  output space, M2 reuse table not bound to its text), fixed in revision 2;
  [round 2](0030-opus-review-round2.md) converged (Minor 7, nit 3), all taken up in revision 3
  and cited as "round 2 m1" and so on (table at the end of §0).
- Date: 2026-12-17
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (Layer 1 passthrough, T1/T1b/T2),
  [ADR-0010](0010-core-performance.md) §4 (compression level, never implemented),
  [ADR-0024](0024-xlsx-edit-journal.md) §7 and §10 (Commit, `rebase_after_save`).
  [ADR-0029](0029-xlsx-journal-drop-reopen.md) (Accepted, revision 3) changes what a save does after a decline. This ADR does not depend
  on it; §4 says how the two fit together.
- Spike: not committed. Appendix A has the key code and Appendix B has the raw numbers. Base `main` at `27073bc2`.
- Owner decision this ADR starts from (2026-12-17): the compressed bytes of the output may change
  **once**. The design should remove the compression floor (about 670 ms for an edited
  100,000-row sheet, which is almost all of a plain `to_bytes`).

## 0. Owner decisions (2026-12-17)

1. **Adopt** the deterministic chunked writer (D1) and reuse (D3).
2. **1,024 rows per chunk.** The owner first chose 256, then changed to 1,024 after the round-1
   numbers (m6: 256 saves about 5 ms on a local edit but costs about 0.8% more size on every
   large write). Boundaries follow the m1 rule: cut where the row group changes, so sparse sheets
   still split (§2). Revision 3 (round 2 m4, Claude's call within this decision) makes the sheet
   header its own chunk and groups rows as `(N - 1) div 1024` (rows 1–1,024, 1,025–2,048, …), which
   are exactly the spike's cuts.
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
| m1 (sparse sheets do not split) | §2 boundary rule on a row-group change (revision 3: `(N - 1) div 1024` with a header chunk) |
| m2 (Stored, bit 11, `max_part_bytes`, callback) | §2 (Stored source excluded; size guard as a real path), §5 and D1 (bit 11, non-ASCII name test), §6 D1 (registration per content type) |
| m3 (level not in the key) | §4 key includes the level (revision 3 drops R, round 2 m3); D4 acceptance |
| m4 (readers) | §0 item 6, §6 reader checks (Excel VM, LibreOffice CI, SheetJS, ExcelJS) |
| m5 (reuse scope, S3 heading, how deflate time is measured) | S3 heading and note, Consequences, §6 "how to measure" |
| m6 (owner trade-offs) | §0 items 2, 3, 5; §3 threshold and concurrent-embedder note |
| n1 (determinism scope) | §1 "within one build"; D1 dependency line |
| n2 (ADR-0029) | §4 last bullets |

Round 2 (converged) and where revision 3 answers it. Claude decided the open choices (m4, m5, m7).

| Finding | Where revision 3 answers it |
|---|---|
| round 2 m1 (capacity 0 never finishes by doubling) | §1 retry capacity `max(bound, 2 × previous)`; D1 (5) goes through a crate-internal entry point that takes the initial capacity; level 1 may exceed the bound and only retries |
| round 2 m2 (D2 "reuse buffers" mutant cannot be killed; memory) | §1 rule restated as "the result does not depend on the output buffer"; per-worker scratch buffer allowed, chunk output copied out at its exact length; memory paragraph (wasm) in §1; D2 mutant replaced by "call `compress_vec` again on the same compressor instead of restarting" |
| round 2 m3 (D3 "drop `ptr_eq`" mutant cannot be killed; R not visible to core) | §4: correctness comes from the byte comparison with the table's source; `ptr_eq` and the detached check only narrow; R removed from the condition; D3 mutant replaced by "drop `ptr_eq` and compare with the current tree's source" |
| round 2 m4 (header in the first chunk; "same cuts as the spike" was wrong) | §2: the header is its own chunk (key `Header`), rows grouped by `(N - 1) div 1024`; About R corrected; D1 (8) asserts exact cut positions |
| round 2 m5 (small sheets were split too) | §2: a part is chunked only when its text is at least **1 MiB**; D1 (12) |
| round 2 m6 (registration on every `Package` path) | §2 registration in one place, a `fn` pointer; D1 (13) checks every construction path |
| round 2 m7 (threshold rule undecidable) | §3: the threshold is the smallest text size at which 8 workers save at least 50 ms (policy, not the bare crossover) |
| round 2 n1 (scan details) | §2 boundary rule: overflow / `0`, leading zeros, repeated keys, rows without `r` |
| round 2 n2 (`PartPlan::Bytes` tables) | §4 "What is kept": only `PartPlan::Tree` parts build a table |
| round 2 n3 (ADR-0029 status) | header: ADR-0029 is Accepted |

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

**About R.** The spike cut before rows with `N mod R = 1` (including row 1, so the sheet header
was its own chunk) and treated R = 256 as the main case. The decision is R = 1,024 with the header
as its own chunk and rows grouped by `(N - 1) div R` (§2, round 2 m4). On the spike's fixture every
row is present, so the two rules give the same cuts (99 chunks = header + 98 row groups), and the
R = 1,024 rows below (S2, Appendix B) are valid for the decided design. (Revision 2's `N div R`
rule would have put the header with rows 1–1,023 and was not the same cut.) Figures shown only for R = 256 (S3, part of S4) are the 256-row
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
- **Compression call rule (M1, round 2 m1/m2).** zlib (and zlib-rs) writes an extra 5-byte flush
  marker when a `Z_FULL_FLUSH` call returns with no output space left, so the bytes depend on the
  free space of the output buffer. The rule that removes this: **the result does not depend on the
  output buffer.** A chunk of `len` bytes is compressed by a fresh compressor with **one** call of
  `compress_vec(chunk, &mut out, FlushCompress::Full)` into an empty buffer whose spare capacity is
  at least the bound `len + (len >> 12) + (len >> 14) + (len >> 25) + 13 + 5`. After the call the
  writer checks that the whole input was consumed and that more than 6 bytes of space are left.
  If either fails, it discards the output and starts **from the beginning** with a fresh
  compressor and capacity `max(bound, 2 × previous capacity)`. It never calls `compress_vec` again
  on the same compressor. (Level 1 on zlib-rs uses fixed Huffman codes, where bytes ≥ 0x90 take
  9 bits, so it can exceed the bound; it then retries and finishes, which costs only time.)
  Because the bytes depend only on the input once a call ends with space left, the buffer may be a
  per-worker scratch buffer that is cleared and reused across chunks; the chunk's output is
  copied out at its exact length.
- **Memory.** Each chunk's compressed bytes (about 10% of its text at level 6, exact length) are
  held until the part is assembled, plus one scratch buffer of the largest chunk's bound per worker,
  plus the assembled stream. For the 37 MiB sheet that is about 4 MB of chunk outputs, one ~0.4 MB
  scratch on wasm (one worker) and the 4 MB stream. This matters on wasm, whose linear memory grows
  and does not shrink; holding bound-sized buffers per chunk (≈ the text size) is not allowed.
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
  xlsx sheet ops, whose method is `Deflated`) whose text is **at least 1 MiB** and that have **at
  least two chunks** under the rule below (round 2 m5). Below 1 MiB a part is one stream, as today:
  from S2 that is under about 18 ms at level 6 on one thread, so the most chunking could save is
  small, and the condition depends on the text alone (§1 holds). A part whose source entry was `Stored` stays `Stored` and is not chunked. Everything else
  is written exactly as today: small sheets, every other part, every docx/pptx part, and every part
  of the explicit export paths (`to_bytes_with_compression`, `to_bytes_with_deflate_level`, the
  string-storage and style exports). So no test with a sheet under 1 MiB sees new bytes (sparse
  sheets such as rows 1 and 1,048,576 only stay one stream).
- **Boundary rule** (xlsx, R = 1,024, round 2 m4): scan the serialized text for the literal bytes
  `<row r="` followed by decimal digits `N` and `"`. A match counts as a row only when `N` fits in
  a `u32` and is not 0 (leading zeros are read as the value); any other match is ignored. Cut
  before the first row found (the text before it, the sheet header, is its own chunk with key
  `Header`), and before each later row whose `(N - 1) div 1024` differs from the previous counted
  row's. Each row chunk's key is the `(N - 1) div 1024` of its first row. A row without `r`, or
  ignored, stays in the preceding chunk. The rule depends on the text alone, and sparse sheets
  (missing rows, only even rows) still split. Rows whose numbers go down, or repeat, are still cut
  deterministically; if two chunks get the same key, the reuse table keeps the first, and reuse
  stays correct because it compares bytes (round 2 n1). A sheet whose rows are all written with a
  prefix (`<x:row`) or with `r` not first has no boundaries and stays one stream. A false match (the same bytes inside a
  comment or CDATA) only moves a cut. Any cut gives valid DEFLATE, so correctness does not depend
  on the scan.
- **Registration.** The rule is in `ooxml-xlsx`. Core takes a boundary function per **content
  type**, registered once on the `Package` through a public but `#[doc(hidden)]` setter (the two
  crates are separate, so it cannot be crate-visible). Registering per content type covers sheets
  added later (`new_parts`, sheet copy) without a per-part step. Core knows nothing about rows.
  The value is a plain `fn` pointer, so `Package` keeps its `Clone` and `Debug`. Round 2 m6: the
  equality of a Journal save, a reopen + the same edit and `Workbook::to_bytes` depends on every
  xlsx `Package` having the function, so xlsx registers it in **one** place that every
  construction path goes through (`load_package` or its successor): `Workbook::from_bytes`,
  `from_bytes_allow_empty`, `from_package` (ADR-0029 outcome 2), creation from a template or from
  nothing, and the Journal's shadow and `recover`. D1 (13) tests each path.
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
  level 3 on one thread, while starting 8 scoped threads should cost well under 1 ms (not measured
  by the spike). The line keeps small saves of a server or a multi-threaded Python embedder from
  starting 8 threads per save; such an embedder saving large sheets concurrently can still have
  8 threads per save in flight, and can turn the feature off.
- **How the threshold is set (round 2 m7).** Policy, not the bare crossover: the threshold is the
  smallest amount of text to deflate, rounded up to a whole MiB, at which 8 workers make the
  deflate at level 6 at least **50 ms** shorter than inline on the D2 host (median of 3, load
  average recorded). The crossover where parallel first wins (likely about 1 MiB) is measured and
  recorded but not used: a gain under 50 ms does not pay for starting 8 threads per save in an
  embedder. From S2 (about 17.6 ms/MiB inline, 2.4 ms/MiB at 8 workers) the rule gives 4 MiB;
  D2 sets the constant to whatever the rule gives on its numbers.
- With the feature off, or on wasm, the same code runs on one thread. Output bytes do not depend on
  the feature or the threshold (§1). Wasm's first save costs what it costs today (S4); its later
  saves get the reuse.

### 4. Reuse (later saves of the same Journal only)

- **What is kept.** After a successful rebase (ADR-0024 §7.2 step 7), each re-rendered tree's parse
  source *is* the text that was just written, and the new archive *is* the output. The rebase
  keeps, per chunked part, a table with: the source `Arc<str>` the chunks were cut from, the Base
  archive's `Arc<[u8]>` (or the entry index in it), the level, and for each chunk its key,
  its range in that source, its range in the entry's compressed payload, and its CRC-32. No text
  or compressed bytes are copied; the `Arc`s keep them alive and are already held by the tree and
  the Base. Only `PartPlan::Tree` parts build a table (round 2 n2): a `PartPlan::Bytes` part
  (`Replaced`) becomes `Raw` after the rebase and gets a new `Arc` when parsed again, so a table
  would never be used; the same holds after `release_part` and `reset_part`.
- **What makes it correct (M2, round 2 m3).** The byte comparison with **the table's own source**
  (below). The copied compressed bytes are the compression of exactly that text, so whatever text
  is now under the part, a chunk is reused only if it equals the text those bytes encode. The level
  must also equal the table's (m3). R is not compared: it is a constant of the registered function
  that core cannot see (function pointers have no reliable equality in Rust), and the byte
  comparison makes it unnecessary.
- **When it is consulted (a narrowing, not the correctness rule).** A part's table is consulted
  only when `Arc::ptr_eq(table.source, plan.old_source())` and the part is not detached. This is
  the same check `rebase_after_save` already makes (`package/rebase.rs`). It only avoids comparing
  37 MiB against a table that cannot match: a registry plan's `staged` replacement
  (`PartState::Parsed(d)` with a new document), `set_part` (`Replaced`), `reset_part` and reparse
  (a new `Arc`, so no reuse, which is only slower), and `gone` removing a part (the table is
  attached to the part, not to a position).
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
| **D1** core writer | `ooxml-core`: `chunked` module with the deterministic writer (§1 call rule, full flush, `03 00`, CRC combine) and the one-entry raw zip helper; boundary function per content type (§2 registration); used by `write_with_compression(None, None)` and `to_bytes_rebasable` for fresh `Deflated` parts with ≥ 2 chunks; `flate2 = { default-features = false, features = ["zlib-rs"] }` and `crc32fast` as direct deps (no new crates in the lock). xlsx registers the §2 rule for the worksheet content type. | (1) Decompressed output equals today's for every fixture and the oracle generators; (2) `to_bytes_rebasable` bytes == `to_bytes` bytes on a chunked sheet; (3) an untouched reopen's `to_bytes` is byte-identical (S5); (4) calamine and `zip` read the chunked sheet; (5) **M1**: through a crate-internal entry point that takes the initial capacity, the same chunk compressed with initial capacity 0, exactly the compressed length, and 1 MiB gives the same bytes (0 and exact go through the restart path, which grows by `max(bound, 2 × previous)`; round 2 m1); (6) a `Stored` worksheet stays `Stored`; (7) header fields equal a `start_file` entry for an ASCII and a non-ASCII name (bit 11); (8) a sheet with only even rows and a sheet whose rows start at 1,500 split by the §2 rule, and the test asserts the **exact** cut positions and keys (header chunk, then `(N - 1) div 1024` groups; round 2 m4); (9) the size guard writes the old way; (10) R = 1,024 first-save size and single-thread time on the 100k fixture, native and wasm, recorded in the PR; (11) readers (below); (12) **round 2 m5**: a sheet just under 1 MiB with many row groups is one stream and its bytes equal today's writer, and one just over 1 MiB is chunked; (13) **round 2 m6**: on the `Package` of every xlsx construction path (§2 registration list; the PR lists them from a grep of where xlsx builds a `Package`), a ≥ 1 MiB sheet with two row groups is split. Mutants: drop the final `03 00` (read fails); take the CRC of the first chunk only (CRC check fails); start chunks with a shared dictionary (the reopen-equality test fails); compress in a loop that grows the buffer by small steps instead of the §1 rule (test 5 fails); cut on `N mod 1024 = 1` (the even-rows sheet of test 8 does not split); put the header in the first row chunk (test 8's positions fail); drop the 1 MiB minimum (test 12 fails); register only in `from_bytes` (test 13 fails). |
| **D2** parallel | `parallel-deflate` feature (default on), `std::thread::scope`, `min(8, available_parallelism, chunks)` workers, inline under the §3 threshold (4 MiB until D2 applies the round 2 m7 rule); wasm build unaffected (`cargo build -p ooxml-xlsx-wasm --target wasm32-unknown-unknown` in CI as today) | Bytes equal with the feature on and off and with 1, 2 and 8 workers (a test that forces the worker count and the threshold); 100k fixture, R = 1,024: deflate share of a first Journal save ≤ 150 ms at 8 workers (from 672); the crossover and the 50 ms point of §3 measured and recorded, and the constant set by the round 2 m7 rule; peak memory of the chunk outputs on the 100k fixture recorded (§1 memory). Mutants: assemble chunks in completion order; **when the output is short, call `compress_vec` again on the same compressor instead of restarting** (round 2 m2; with the forced-capacity test of D1 (5) run through workers, the bytes differ). |
| **D3** reuse | `ooxml-core` rebase keeps the per-part table (§4); the writer consults it under the §4 conditions; `ooxml-xlsx` needs nothing new beyond D1 | 100k fixture, R = 1,024, a later save of the same Journal after 10 local cells: deflate share ≤ 50 ms; the output equals a fresh `Journal::from_bytes(prev)` + the same edit, **byte for byte**; a declined rebase drops the table and the next save is still byte-equal; **M2**: after a rebase, replace the sheet's tree through a registry plan with a different document whose row groups contain the same text for some keys, save, and get bytes equal to a fresh compression of that text. Mutants: skip the byte comparison (a changed chunk reuses old bytes → content check fails); keep the table after a decline; **drop the `Arc::ptr_eq` check and compare against the current tree's source instead of the table's** (round 2 m3; the registry-plan test fails). The PR states that `ptr_eq` is a narrowing only (§4). |
| **D4** level | Public opt-in `Journal::set_deflate_level(u8)` (0–9; `Err(InvalidArgument)` otherwise, nothing changed), applies to fresh parts only (chunked or not), default 6; level stored in the reuse table (§4) | Bytes at 6 unchanged; level 3 on the 100k fixture ≤ 25 ms at 8 workers; a refused level leaves the next save byte-identical to one without the call; **m3**: a save after changing the level equals a reopen + the same edit at that level, byte for byte. Mutant: leave the level out of the table check (the m3 test fails). Record the API in a post-acceptance note. |

**Readers (D1 acceptance, m4).** A chunked 100k sheet (R = 1,024, level 6) is checked by:

- **Excel**: Claude opens it on the VM, with no repair prompt, and attaches the screenshot to the D1 PR.
- **LibreOffice**: a CI job runs `soffice --headless --convert-to csv` and compares the cell values.
- **SheetJS and ExcelJS**: the same CI job reads it with npm `xlsx` and `exceljs` in node (their own
  inflate code, not zlib) and compares the cell values.
- **openpyxl**: S5 repeated in CI with the python job if cheap.

### Post-acceptance note (2026-12-18, D1)

D1 is implemented as §1 and §2 say. What the implementation fixed that the text left open:

- **Core API** (all `#[doc(hidden)]`): `Package::set_chunk_boundaries(content_type, f)` with
  `ChunkBoundaries = fn(&[u8]) -> Vec<(usize, ChunkKey)>` and `ChunkKey { Header, Group(u32) }`
  (re-exported at the crate root). The function returns each chunk's start and key; a start not above the
  previous one or outside the text is ignored, and the first chunk starts at 0. Registering changes
  no content and does not bump the generation. `Package::fork` copies the registrations; the
  rebase keeps them (they live on the `Package`).
- **Which writes chunk:** `to_bytes`, `write_to`, `save` and `to_bytes_rebasable`, through one
  function (`package/chunked.rs`, `write_fresh`). `to_bytes_with_compression` and
  `to_bytes_with_deflate_level` never chunk. The xlsx export paths (string storage, without cell
  styles) without a compression option used to call `to_bytes`; to keep them "as before" (§2) they
  now call a new `#[doc(hidden)] Package::to_bytes_unchunked`.
- **Writer:** one scratch buffer reused across chunks (§1 permits it); each chunk's output is
  appended to the stream at its exact length, so D1 holds no per-chunk `Vec`. The CRC is the
  combination of per-chunk CRCs (`crc32fast::Hasher::combine`), as D3 will need. Level 6.
- **One-entry zip:** version needed 2.0, made by Unix 2.0, time 00:00 1980-01-01, external
  attributes `0o100644 << 16`, no extra field, bit 11 for a non-ASCII name: what `start_file` with
  `SimpleFileOptions::default()` writes in this build (zip without its `time` feature). The
  workspace now resolves `zip` 9.10.0, which still has no way to add precompressed bytes.
- **xlsx:** `sheet_chunks.rs` scans with a `regex::bytes` literal `<row r="([0-9]+)"` (an existing
  dependency); `Workbook::load_package` registers it for the worksheet content type, and every
  `Workbook` is built there (`open`, `from_bytes`, `from_bytes_allow_empty`, `from_package`,
  `new`/`new_at`, `new_empty_at`, the Journal's `open_shadow`, which replay and `recover` use).
- **Numbers** (D1 (10); release, 1 thread, median of 3; load average 10.02 → 9.22 native and
  5.69 → 5.93 wasm). The §7.3 fixture (`large_workbook(100_000)`, 38.8 MB of sheet text, 99 chunks):
  `Package::to_bytes` with the sheet text pre-serialized, 673.6 ms as one stream and 676.4 ms
  chunked; the rest of that save is 2.3 ms. The entry is 4,089,468 → 4,100,069 bytes (+0.26%).
  Wasm (node 26, `XlsxDocument.to_bytes` after one cell write on `--example chunked_sheet`'s
  base, 32.9 MB of text): 723.4–740.1 ms on `main`, 751.1–754.2 ms with D1 (two runs of 3); the
  entry is +0.43% on that sheet (ten numbers a row compress better as one stream). The wasm output
  is byte-identical to the native one.

### Post-acceptance note (2026-12-18, D2)

D2 is implemented as §3 says. What the implementation fixed that the text left open:

- **Feature:** `parallel-deflate` of `ooxml-core`, on by default. So an embedder can turn it off,
  the workspace now depends on `ooxml-core` with `default-features = false` and `ooxml-xlsx` has a
  default feature `parallel-deflate = ["ooxml-core/parallel-deflate"]` (docx, pptx and schema never
  chunk). The python binding and the wasm crates keep the default. On `target_family = "wasm"` the
  `cfg_select!` in `package/chunked.rs` takes the one-thread arm whatever the feature says.
- **Workers:** `std::thread::scope`, `min(8, available_parallelism(), chunks)` workers, chunk
  indexes from an `AtomicUsize`. Each worker has one scratch buffer and sends `(index, Vec)` over
  an `mpsc` channel; the receiver puts each output at its index. No new dependency. The calling
  thread is one of the workers, so `workers - 1` threads are started with
  `thread::Builder::spawn_scoped`; when one fails to start (`RLIMIT_NPROC`, a pids limit), no more
  are tried and the threads already running and the caller finish the part (down to the caller
  alone). The save does not panic and the bytes are those of one thread. `available_parallelism`
  is asked only for a part at or above the threshold.
- **Threshold:** applied per part, to the text of the part being written (D2 deflates every chunk of
  it; D3 will count only the chunks it does not reuse). §3's "the text of the chunks to deflate in
  one save" is read as per part: threads start per part, and a total over the save would start
  16 threads for a save of two 3 MiB sheets, which §3 meant to avoid. Under it, and on one thread, the D1 path
  runs unchanged (each chunk appended to the stream, no per-chunk `Vec`).
- **Numbers** (round 2 m7 rule; release, the writer's entry point alone on the rows of
  `large_workbook`, cut by the xlsx rule, level 6, median of 3; two runs, load average
  8.64 → 11.28 and 7.30 → 7.35 on the 32-thread host). Second run:

  | Text MiB | Chunks | Inline ms | 8 workers ms | Saved ms |
  |---|---|---|---|---|
  | 1.05 | 4 | 18.7 | 8.0 | 10.8 |
  | 2.03 | 7 | 36.0 | 8.2 | 27.9 |
  | 3.02 | 10 | 55.5 | 10.2 | 45.4 |
  | 4.04 | 13 | 71.2 | 13.4 | 57.9 |
  | 5.08 | 15 | 87.8 | 15.4 | 72.4 |
  | 6.04 | 18 | 103.4 | 15.9 | 87.6 |
  | 8.03 | 23 | 135.1 | 20.2 | 114.9 |

  The crossover is at or below 1 MiB (parallel already wins at the smallest chunked part). The
  50 ms point lies between 3.02 MiB (45.4 ms saved; 45.2 ms in the first run) and 4.04 MiB
  (57.9 ms); linear interpolation puts it at about 3.4 MiB, which the rule rounds up to
  **4 MiB**, so `INLINE_BELOW` stays `4 << 20`.
- **100k fixture** (38.8 MB of text, 99 chunks): the entry point takes 638.3 ms inline and
  **89.9 ms** on 8 workers (98.9 ms in the first run). `Package::to_bytes` with the sheet
  pre-serialized (the D1 ignored test) takes 144.3 ms with the default build against 697.0 ms as
  one stream (load 7.35 → 10.11); the rest of that save is 2.4 ms. The other ~52 ms
  (144.3 − 2.4 − 89.9) is what the entry-point measurement leaves out, read from the path and not
  timed apart: the xlsx boundary function's regex pass over the 38.8 MB of text (100k captures),
  the copies of the 4.1 MB stream into the one-entry zip and through `raw_copy_file`, and the
  different load of the two runs. The entry is 4,100,069 bytes,
  the same bytes as D1's single-threaded writer.
- **Memory** (§1): on workers every chunk's output is held until the stream is assembled:
  4,099,888 bytes of chunk outputs plus the 4,099,890-byte stream on the 100k fixture, and one
  scratch buffer per worker of its largest chunk's bound (about 0.4 MB each).

### Post-acceptance note (2026-12-18, D3)

D3 is implemented as §4 says. What the implementation fixed that the text left open:

- **Where the table lives:** a field of the part (`Part::deflated`, `package/chunked.rs`
  `ChunkTable`): the tree's source `Arc<str>`, the output `Arc<[u8]>` (the archive's own bytes),
  where the entry's data starts in it, the level, and per chunk its key, its range in the source,
  its range in the entry's data and its CRC-32. Nothing is copied. `to_bytes_rebasable` builds the
  tables into the `Rebase` (only for `PartPlan::Tree` parts that were written chunked, round 2 n2);
  `rebase_after_save` sets **every** part's table in its infallible tail, so a part the rebase
  does not re-render loses its table unless it is kept below. A refused rebase (`Err`, stale) and a
  declined one (no `Rebase`) install nothing; in the Journal (ADR-0029 R2) the save returns `Err`
  and `recover` replays onto the old Base, whose package has no table.
- **Kept parts:** a part the rebase keeps (`PartPlan::Keep`, a clean tree raw-copied) keeps its
  table, moved to the new output and the entry's new data offset, when the tree's source is still
  the table's (the §4 performance choice left to D3). So a save that touches only other parts does
  not lose the next save's reuse.
- **Who consults it:** the one writer of fresh parts (`write_fresh`), from both `to_bytes_rebasable`
  and `to_bytes`/`write_to`/`save` (a `to_bytes` after a rebase also reuses; equal bytes either
  way). A table is consulted only when `Arc::ptr_eq(table.source, tree.source)` and the part is not
  detached. **`ptr_eq` and the detached check are a narrowing only:** the correctness rule is the
  byte comparison of each new chunk with the table's chunk of the same key in the table's own
  source, plus an equal level (§4, round 2 m3). A repeated key uses the table's first chunk.
- **Threshold (D2):** the §3 inline threshold and the worker count count only the chunks that are
  deflated, not the reused ones.
- **Memory:** a reused chunk's bytes are copied once, from the output `Arc` straight into the new
  stream. `release_part`, `reset_part` and `set_part` drop the part's table, so the old source
  text is freed with the tree (PR #632 round 1 m3). Until the next rebase a stale table left by a
  registry plan still holds the old source and output `Arc`s; the next rebase drops it.
- **xlsx:** nothing new beyond D1. `Package::chunk_table_len` (`#[doc(hidden)]`) says whether, and
  with how many chunks, the next save of a part consults a table; the tests use it.
- **ADR-0029 outcome 2** (`full`, `Workbook::from_package`): the tables stay on the `Package` and are
  consulted by the next save (`a_full_rebuild_keeps_the_table`).
- **Numbers:** see the D3 PR.
  The whole save (`to_bytes_rebasable`) gains about 27 ms while the entry point gains about 80 ms;
  where the other ~50 ms goes is not measured (follow-up, PR #632 round 1 n2).

### Post-acceptance note (2026-12-19, D4)

D4 is implemented as §6 says. What the implementation fixed that the text left open:

- **Public API:** `Journal::set_deflate_level(level: u8) -> Result<()>`. 0–9, 6 until called; a
  level above 9 is `Err(InvalidArgument)` (no cell) and changes nothing, so the next save is
  byte-identical to one without the call (`the_deflate_level_of_a_journal`). The level is a
  setting of the Journal, not an op: it is not logged and `truncate` keeps it. It takes effect
  at the next commit and applies to every part that commit writes fresh, chunked or not;
  raw-copied parts keep their bytes (a commit with no op returns the Base). Plain `Workbook`,
  the export paths, the Python binding and the wasm crate do not get it (not in §6; left as a
  follow-up if asked).
- **Core** (`#[doc(hidden)]`): `Package::set_deflate_level(u8) -> Result<()>` (`Error::Package` above
  9); a field of the `Package`, copied by `fork`. The Journal keeps its own level and sets it on
  the shadow's package right before it serializes, so a shadow rebuilt by replay or by
  ADR-0029's full rebuild cannot lose it.
- **Level 0 and non-chunked parts:** zip's `start_file` refuses level 0 for `Deflated` (its range
  starts at `Compression::fast()`). So at a level other than 6 a fresh part that is not chunked
  is written as **one chunk** of the §1 writer (full flush, `03 00`, the one-entry zip), whatever
  its size; it builds no table. At 6 nothing changes: such a part still goes through
  `start_file` with the default options, and the bytes of every save are those of D3
  (`every_level_reads_back_and_six_is_the_default` compares with a package never given a
  level). Past the §2 size guard zip writes the level itself, and level 0 is written at 1 there
  (`the_size_guard_writes_every_level`). Memory: such a part (a large `sharedStrings.xml`, say)
  is now held deflated whole, then copied into the one-entry zip, so at level 0 the peak is about
  twice its text, as for a chunked part since D1; at 6 it is streamed through `start_file` as before.
- **Reuse (m3):** a table records the level its chunks were written at (`ChunkTable::new` takes
  it), and `reusable` reuses nothing at another level. The mutant `ChunkReuseAnyLevel` (the
  level left out of the check, the equivalent mutant D3 left alive) is killed by
  `a_table_is_reused_only_at_its_level`: after a level-6 save, a save at level 3 equals a reopen
  of the previous output with the same edit at level 3, byte for byte. The Journal test
  `a_level_change_writes_a_reopens_bytes` checks the same through the Journal, also across a
  failed save and its replay.
- **Numbers:** release, `tools/heavy.sh`, median of 3, the 32-thread host. The writer's entry point
  alone on the 100k fixture's rows (`chunked_level_time` in `ooxml-core`, 38.8 MB of text, 99
  chunks), three runs, load average 10.00 → 9.46, 9.63 → 9.09 and 9.09 → 9.21:

  | Level | Inline ms | 8 workers ms | Entry bytes |
  |---|---|---|---|
  | 1 | 50.3 / 49.2 / 51.0 | 9.4 / 9.4 / 10.1 | 6,688,274 |
  | 3 | 135.6 / 144.4 / 137.5 | 26.8 / 22.7 / 22.1 | 4,163,635 |
  | 6 | 643.9 / 648.5 / 643.0 | 97.2 / 90.5 / 89.8 | 4,099,890 |
  | 9 | 1,211.9 / 1,219.1 / 1,212.4 | 164.8 / 165.8 / 165.6 | 3,954,107 |

  Level 3 at 8 workers meets the D4 bound (≤ 25 ms) in the second and third runs and misses it
  by 1.8 ms in the first, whose level 6 was also 7% slower than the others. `Package::to_bytes`
  of the xlsx fixture with the sheet set afresh (`chunked_level_save_time`, the whole save; load
  9.21 → 9.21): level 1 69.2 ms (entry 6,688,489 bytes, +63%), 3 73.1 ms (4,163,814, +1.6%),
  6 141.8 ms (4,100,069, the D2/D3 bytes), 9 212.9 ms (3,954,286, −3.6%). The fixed part of the
  save outside deflate (about 50 ms, PR #632 round 1 n2) is why level 1 and 3 differ little there.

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
  empty; a sheet with only even rows never splits). Replaced by the row-group change rule (§2).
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
- Negative: an edited worksheet of at least 1 MiB with more than one 1,024-row group comes out about 0.24% larger, and
  its compressed bytes differ from what earlier versions wrote (once). A save of more than 4 MiB of
  sheet text (the §3 threshold) starts up to 8 threads on native by default. About 250 lines in core (writer, helper,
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
