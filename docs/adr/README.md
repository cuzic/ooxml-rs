# Architecture decision records

ADRs are proposed and reviewed in PRs. A review round's findings are committed next to the ADR
(`NNNN-opus-review-roundK.md`), and an ADR is marked Accepted once a round finds no Blocker or
Major issue. See [`docs/process.md`](../process.md).

The status column is the status **on `main`** as of 2027-01-01, taken from each ADR's `Status:`
line (post-acceptance notes are not repeated here). ADRs still in review live only on their PR
branch until it merges. Numbers 0025 and 0034 are not used on `main`.

| ADR | Title | Status on `main` | Reviews |
|---|---|---|---|
| [0001](0001-lossless-round-trip-architecture.md) | Lossless round-trip architecture for OOXML read/write/edit | **Accepted** (revision 3) | [r1](opus-review-round1.md), [r2](opus-review-round2.md), [r3](opus-review-round3.md) |
| [0002](0002-schema-driven-code-generation.md) | Schema-driven code generation for the typed lens | **Accepted** (revision 5) | [r1](0002-opus-review-round1.md)–[r4](0002-opus-review-round4.md) |
| [0003](0003-xlsx-phase1-formula-and-calc-state.md) | xlsx Phase1 — formula-aware edits and calculation state | **Accepted** (revision 5) | [r1](0003-opus-review-round1.md)–[r5](0003-opus-review-round5.md) |
| [0004](0004-docx-phase0.md) | Word Phase0: text edits and paragraph append in `document.xml` | **Accepted** (revision 4) | [r1](0004-opus-review-round1.md)–[r4](0004-opus-review-round4.md) |
| [0005](0005-pptx-phase0.md) | PowerPoint Phase 0 — text edits in existing shapes | **Accepted** (revision 3); revision 4 (Phase 0.1) Proposed | [r1](0005-opus-review-round1.md), [r2](0005-opus-review-round2.md), [r3](0005-opus-review-round3.md) |
| [0006](0006-xlsx-phase2-shared-strings-and-styles.md) | xlsx Phase2 — shared-string and style registries | **Accepted** (revision 3) | [r1](0006-opus-review-round1.md), [r2](0006-opus-review-round2.md) |
| [0007](0007-docx-phase1-template-filling.md) | Word Phase1: template filling | **Accepted** (revision 3) | [r1](0007-opus-review-round1.md), [r2](0007-opus-review-round2.md) |
| [0008](0008-pptx-phase1-deck-reading.md) | PowerPoint Phase 1 — read the whole deck | **Accepted** (revision 3) | [r1](0008-opus-review-round1.md), [r2](0008-opus-review-round2.md) |
| [0009](0009-xlsx-phase3-sheet-operations.md) | xlsx Phase3 — sheet operations on existing files | **Accepted** (revision 4) | [r1](0009-opus-review-round1.md), [r2](0009-opus-review-round2.md), [r3](0009-opus-review-round3.md) |
| [0010](0010-core-performance.md) | Core performance: compact Layer 2 tree, deferred subtrees, save and read paths | **Accepted** (revision 4) | [r1](0010-opus-review-round1.md), [r2](0010-opus-review-round2.md), [r3](0010-opus-review-round3.md) |
| [0011](0011-docx-phase2-structure.md) | Word Phase2: structure (new parts, new IDs, append-only registries) | **Accepted** (revision 4) | [r1](0011-opus-review-round1.md), [r2](0011-opus-review-round2.md), [r3](0011-opus-review-round3.md) |
| [0012](0012-pptx-phase2-slides-and-shapes.md) | PowerPoint Phase 2 — slides and shapes as units | **Accepted** (revision 3) | [r1](0012-opus-review-round1.md), [r2](0012-opus-review-round2.md) |
| [0013](0013-pptx-phase1b-tables-and-smartart.md) | PowerPoint Phase 1b — table structure and SmartArt text | **Accepted** (revision 4) | [r1](0013-opus-review-round1.md), [r2](0013-opus-review-round2.md), [r3](0013-opus-review-round3.md) |
| [0014](0014-xlsx-phase4-range-features.md) | xlsx Phase4 — range features on existing worksheets | **Accepted** (revision 3) | [r1](0014-opus-review-round1.md), [r2](0014-opus-review-round2.md) |
| [0015](0015-docx-phase3-review-features.md) | Word Phase3: review features (comments, notes, tracked changes, content controls, fields, effective formatting) | **Accepted** (revision 4) | [r1](0015-opus-review-round1.md), [r2](0015-opus-review-round2.md), [r3](0015-opus-review-round3.md) |
| [0016](0016-pptx-phase3-formatting-and-links.md) | PowerPoint Phase 3 — formatting writes and links | **Accepted** (revision 5) | [r1](0016-opus-review-round1.md), [r2](0016-opus-review-round2.md), [r3](0016-opus-review-round3.md) |
| [0017](0017-xlsx-phase5-objects.md) | xlsx Phase5 — drawing-layer and object features | **Accepted** (revision 3) | [r1](0017-opus-review-round1.md), [r2](0017-opus-review-round2.md) |
| [0018](0018-xlsx-phase7-structural-edits.md) | xlsx Phase7 — structural edits | **Accepted** (revision 4) | [r1](0018-opus-review-round1.md)–[r4](0018-opus-review-round4.md) |
| [0019](0019-pptx-phase4a-modern-comments.md) | PowerPoint Phase 4a — writing modern comments | **Accepted** (revision 4) | [r1](0019-opus-review-round1.md), [r2](0019-opus-review-round2.md) |
| [0020](0020-alternatecontent-rank.md) | Inserting next to `mc:AlternateContent` (the AC-rank rule) | **Accepted** (revision 4) | [r1](0020-opus-review-round1.md), [r2](0020-opus-review-round2.md), [r3](0020-opus-review-round3.md) |
| [0021](0021-xlsx-browser-js-compatibility.md) | Browser XLSX APIs compatible with SheetJS CE and ExcelJS | **Accepted** (revision 4) | [r1](0021-adversarial-review-round1.md) |
| [0022](0022-rust-sheet-projection-and-js-adapter-generation.md) | Rust worksheet projection and generated JavaScript adapters | **Accepted** (revision 3) | [r1](0022-opus-review-round1.md), [r2](0022-opus-review-round2.md) |
| [0023](0023-xlsx-range-io-and-python-binding.md) | xlsx range reads and writes at workbook scope, and the Python binding policy | **Accepted** (revision 8) | [r1](0023-opus-review-round1.md)–[r5](0023-opus-review-round5.md) |
| [0024](0024-xlsx-edit-journal.md) | xlsx Edit Journal — immutable base, typed journal, view, shadow commit | **Accepted** (revision 7) | [r1](0024-opus-review-round1.md)–[r10](0024-opus-review-round10.md), [m2ops r1](0024-opus-review-m2ops-round1.md), [m2ops r2](0024-opus-review-m2ops-round2.md), [m2ops r3](0024-opus-review-m2ops-round3.md) |
| [0026](0026-pptx-slide-advance-triggers.md) | PowerPoint slide advance triggers | **Accepted** (revision 4) | [r1](0026-opus-review-round1.md), [r2](0026-opus-review-round2.md) |
| [0027](0027-pptx-bar-chart-cache.md) | Read saved PowerPoint bar-chart data | **Accepted** (revision 4) | — |
| [0028](0028-pptx-template-fill-wasm.md) | PowerPoint templates filled from JSON, in the browser | **Accepted** (revision 6) | [r1](0028-opus-review-round1.md)–[r5](0028-opus-review-round5.md) |
| [0029](0029-xlsx-journal-drop-reopen.md) | xlsx Journal: drop the Reopen save path | **Accepted** (revision 3) | [r1](0029-opus-review-round1.md), [r2](0029-opus-review-round2.md), [r3](0029-opus-review-round3.md) |
| [0030](0030-deterministic-chunked-deflate.md) | Deterministic chunked DEFLATE for re-rendered worksheets | **Accepted** (revision 3) | [r1](0030-opus-review-round1.md), [r2](0030-opus-review-round2.md) |
| [0031](0031-xlsx-journal-more-ops.md) | xlsx Journal: defined names, print references, tab colour, table renames and `copy_sheet` as Journal ops | **Accepted** (revision 3) | [r1](0031-opus-review-round1.md), [r2](0031-opus-review-round2.md), [r3](0031-opus-review-round3.md) |
| [0032](0032-xlsx-memos-by-source-and-revision.md) | xlsx derived-state memos keyed by source and revision | **Accepted** (revision 2) | [r1](0032-opus-review-round1.md) |
| [0033](0033-xlsx-deferred-row-moves.md) | xlsx row ops: move the derived state instead of rebuilding it | **Accepted** (revision 6) | [r1](0033-opus-review-round1.md)–[r5](0033-opus-review-round5.md) |
| [0035](0035-pptx-slide-size.md) | PowerPoint slide size | **Accepted** (draft 3) | [r1](0035-opus-review-round1.md), [r2](0035-opus-review-round2.md) |
| [0036](0036-pptx-layout-creation.md) | Creating slide layouts | **Accepted** (draft 3) | [r1](0036-opus-review-round1.md), [r2](0036-opus-review-round2.md) |
| [0037](0037-pptxgenjs-compatible-api.md) | A PptxGenJS-compatible JavaScript API over ooxml-pptx | **Accepted** (owner decision 2026-12-26) | [r1](0037-opus-review-round1.md)–[r5](0037-opus-review-round5.md) |
| [0038](0038-docxjs-compatible-api.md) | A `docx`-compatible JavaScript API over ooxml-docx | **Accepted** (2026-12-27) | [r1](0038-opus-review-round1.md)–[r4](0038-opus-review-round4.md) |
| [0039](0039-openpyxl-compatible-api.md) | An openpyxl-compatible Python API over the xlsx Journal (`ooxml_rs.openpyxl`) | **Accepted** (2026-12-27) | [r1](0039-opus-review-round1.md), [r2](0039-opus-review-round2.md), [r3](0039-opus-review-round3.md), [m3 r1](0039-opus-review-m3-round1.md), [m3 r2](0039-opus-review-m3-round2.md) |
| [0040](0040-xlsx-oracle-tests-crate.md) | Move the xlsx Journal oracle tests into `ooxml-xlsx-oracles` behind a `test-support` feature | **Accepted** (2026-12-30) | — |
| [0041](0041-xlsx-move-range.md) | Move a block of cells (`move_range`, ADR-0024 P6) | **Accepted** (2026-12-30) | [r1](0041-opus-review-round1.md)–[r8](0041-opus-review-round8.md) |
| [0042](0042-xlsx-row-writer.md) | An append-only row writer for new workbooks (`RowWriter`) | **Accepted** (2027-01-01) | [r1](0042-opus-review-round1.md)–[r3](0042-opus-review-round3.md) |

Reviews of implementation and core PRs that have no ADR of their own are in
[`docs/reviews/`](../reviews/), for example `pr16-round*.md` (core depth limit),
`pr21-round*.md` (O3 workflow), `pr24-round*.md` (benchmark) and `xlsx-phase0-impl-round*.md`.
