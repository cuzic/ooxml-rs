# PR #774 review — round 1

Reviewed head: `03c36eb6`. Scope: one new test in `crates/ooxml-xlsx/tests/copy_sheet.rs` (Fixes #608, `docs/reviews/pr276-round6.md` n1). No library change.

## Verdict

converged: yes — Blocker 0 / Major 0 / Minor 0 / nit 1.

## Checks

- The test builds sheet → drawing → chart → chartUserShapes with two `cdr:sp/@textlink`: one on the source sheet (`Data!A1`), one on another sheet (`Other!B2`). After `copy_sheet`, it checks the copied user shapes part by exact text (only `Data!A1` → `Copy!A1`), the `report.rewritten` entry for that part, that the copy owns a new part (`assert_ne!`), and that the source sheet, drawing, chart and user shapes are byte-identical. This covers what #608 asks: the copy points to the copy, the original chart is unchanged.
- The author's mutant (dropping the `ChartShapes` row of L46 in `locations.rs`) fails the new test with `Data!A1` left in the copy. The exact-text comparison also catches over-rewriting (`Other!B2`).
- Path: the rewrite goes through the per-part `refs.apply`, which U3/U4/U6a did not change; the Journal `copy_sheet` calls the same `Workbook::copy_sheet`.

## nit

- n1: the mutant that stops reading `textlink` in `references.rs` (the read side) was not tried. The exact-text assertion would catch it the same way; no action.
