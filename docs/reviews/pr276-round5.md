# PR #276 Opus review, round 5

The review was produced by Claude Opus via a read-only delegated job. Codex recorded the validated result.

- Reviewed commit: `d40e0fea43049f0c43daf6d018d591cc5005cb83`
- Base commit: `3f99e49694d952f5269d91612e94772059eccda5`
- Delegation job: `ccc88ae9-3d7e-40e5-9b13-cb1370243963`

PR #276 @ d40e0fea43049f0c43daf6d018d591cc5005cb83, base 3f99e496: Blocker 0 / Major 0 / Minor 0 / nit 1. Commit b6729474 preserves source-cell attribute spelling for copy_sheet only; the other strip callers keep their behaviour and the SST delta is unchanged. The main merge has an empty remerge diff and no interaction found. Source reading only; CI was pending. The three owner questions stay held. No merge endorsement.

## n2 (nit) — Deferred-policy strips do not keep attribute spelling

`crates/ooxml-xlsx/src/edit.rs`

Under CalcPolicy::Deferred, invalidate only plans the strip and records it; finish_calc_with later calls strip_cells(.., false), so r = 'B1' becomes r="B1". Latent: finish_calc_with is dead code outside tests and the Journal does not call copy_sheet. The ADR note reads as unconditional.

Say in the ADR note that this covers the strip done by copy_sheet itself, or carry the flag in the structural record when the Journal adopts copy_sheet.

## Verification

- PR head is d40e0fea; origin/main is 3f99e496; checkout clean
- b6729474 read in full; XLSX source changes from main read; main's PPTX and Python binding changes not reviewed
- CI at 2026-12-03T00:37:12Z: 3 pass (package types, openpyxl, python-docx); the other 6 pending
- The pre-fix failure of the regression is not reproduced
- Not run: build, tests, corpus, mutations, Excel
