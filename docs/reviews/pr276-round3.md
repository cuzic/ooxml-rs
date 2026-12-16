# PR #276 Opus review, round 3

The review was produced by Claude Opus via a read-only delegated job. Codex recorded the validated result.

- Reviewed commit: `a858bb29d33a58f63855f24edf91710cf599eaa1`
- Base commit: `470fd2c04ffd266fe24f4082dcf7209ef565df00`
- Delegation job: `033b347c-55c3-4ad2-ae42-1ef8671b7aae`

PR #276 @ a858bb29d33a58f63855f24edf91710cf599eaa1, base 470fd2c0: Blocker 0 / Major 0 / Minor 2 / nit 1. M4 is closed. m8 is only partly fixed: an empty textlink, which every shape in the vendored fixtures has, still counts as a reference. m7 is mostly closed. No Blocker or Major remains in the code, but this is not a merge endorsement: m2, m3 and m5 still need owner decisions, and CI was pending. Source reading only.

## m8 (Minor) — An empty textlink still counts as a reference, so the fix misses Excel-style shapes

`crates/ooxml-xlsx/src/locations.rs`

<xdr:sp macro="" textlink=""> containing mc:AlternateContent refuses with StructureBlocked, because matches_copy_node only checks that the attribute is present. All 17 xdr:sp elements in the vendored xlsx fixtures have textlink="". The new test uses a shape with no textlink attribute. Safe over-refusal; no fixture has been shown to hit it.

In registered_element, ignore an attribute row whose value is empty after trimming. copy_blocker can stay presence-based. Add a textlink='' case to the allowed shape test.

## m7 (Minor) — Remaining evidence gaps

`crates/ooxml-xlsx/tests/copy_sheet.rs`

No test shows a structured textlink (e.g. Sales[[#Totals],[Q]]) being rewritten to the copy's table; the only textlink in copy_sheet.rs is the refusal case. The PR body has no corpus run at a858bb29 and no mutation for the new guards (M3, M4, m8).

Add the textlink rewrite test for xdr:sp and cdr:sp. Rerun the corpus at the final head and report one mutation per new guard.

## n1 (nit) — StructuralCalc's contract does not mention copy_sheet

`crates/ooxml-xlsx/src/sheet_ops/mod.rs`

The doc lists the row/column ops and four sheet ops as producers and says removes_calc_chain means a formula moved or deleted. copy_sheet now produces a record, drops new-sheet strips, and sets removes_calc_chain because formulas were added.

Add copy_sheet and those two rules to the doc comment.

## Verification

- PR head and local HEAD both a858bb29; checkout clean; diff 4b7598fd..a858bb29 read in full
- Counted textlink in the vendored xlsx fixture drawings with a read-only script: 17 empty, 0 set, 0 absent
- CI at 2026-12-03T00:24:22Z: XLSX package types passed; the other 8 pending
- Not run: build, tests, corpus, mutations, Excel
