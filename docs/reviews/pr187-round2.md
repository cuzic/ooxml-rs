# PR #187 review round 2

Claude Opus reviewed head `ef9288b2` under ADR-0020 U2. This record is transcribed from the validated, read-only herdr-cocla review.

Round 2 of PR #187 at ef9288b2 (diff f14fb321..ef9288b2) has no new Blocker or Major findings. Round-1 m1 is fixed: check_calculation_properties is now shared by the public setter, set_full_calc_on_load and its callers (plan_writes/apply_writes, apply_writes_with_insertion, finish_calc, grid edit_grid, sheet_ops invalidate). Scratch probes show that a workbook with a direct calcPr plus a wrapped calcPr, or with only a wrapped calcPr, is refused byte-identically for set_number, insert_rows and delete_rows. Round-1 m2 is fixed: the PR body now separates the 4 U2 regressions from the 4 U1 lock-in tests. One actionable Minor remains: no committed test covers the structural paths, so reverting grid.rs to an unchecked get_or_insert passes the whole ooxml-xlsx suite. GitHub CI on ef9288b2 was still IN_PROGRESS at review time.

## Findings

### m3 (Minor)

crates/ooxml-xlsx/src/sheet_ops/grid.rs:1038 and crates/ooxml-xlsx/src/sheet_ops/mod.rs:472; crates/ooxml-xlsx/tests/alternate_content_rank.rs:237

The new test implicit_recalculation_refuses_direct_and_wrapped_calc_properties covers set_number, set_formula and add_table (the registry-staged path), but no structural path. A scratch mutation that restored grid.rs's old direct get_or_insert+set_attr passed the full ooxml-xlsx test run with 0 failures, so the grid.rs change is unguarded. The same gap likely applies to invalidate in mod.rs (rename/move/delete sheet), but I did not mutate that path. The behaviour is correct today: a scratch probe at ef9288b2 showed insert_rows and delete_rows on the direct-plus-wrapped calcPr shape returning UnresolvedSibling with byte-identical output, and AlreadyPresent for the wrapped-only shape. Suggested fix: add insert_rows or delete_rows, and one invalidate-path operation, to the new test's edit list. Minor; CI pass is enough to close it.

## Verification

- git log: ef9288b2 = 1d2b8786 (docs/reviews/pr187-round1.md) + ef9288b2 (m1, m2). Read the full diff f14fb321..ef9288b2.
- Read the code: set_full_calc_on_load refuses through check_calculation_properties before the lens insert. The ordinary path stages workbook.xml before poisoning. The registry path refuses while folding, before Package::apply. edit_grid and invalidate call it on Change clones before apply_registry_edit. finish_calc (still test-only, dead code) now stages before strip_cells and before census or shared-string edits.
- The explicit setter still refuses clearing (enabled=false) when a branch holds calcPr, and refuses setting when a direct calcPr has a wrapped peer, even when the flag already matches.
- Scratch probe at ef9288b2, 3 shapes x 4 operations. Direct-plus-wrapped: insert_rows, delete_rows and set_number gave UnresolvedSibling with byte-identical output. Wrapped-only: the same operations gave AlreadyPresent with byte-identical output. Control with only a direct calcPr: Ok, fullCalcOnLoad set. rename_sheet in this probe triggered no recalculation, so it did not exercise invalidate.
- Mutation 1: check_calculation_properties made to return Ok. cannot_clear_a_recalculation_flag_in_a_branch and implicit_recalculation_refuses_direct_and_wrapped_calc_properties failed, so the mutation is relevant.
- Mutation 2: grid.rs reverted to an unchecked get_or_insert. Every ooxml-xlsx test binary shown passed (output capped at 30 lines, no FAILED seen), which is the basis for m3.
- PR body reviewed: it distinguishes the U2 regressions from the U1 lock-in tests, explains the 62629 Report legacyDrawing, and records the mutation evidence.
- gh pr view 187: head ef9288b2; all 7 CI checks were IN_PROGRESS at review time, so the merge gate is pending green CI.
- Scratch exports and build target deleted. Worktree, GitHub and project files untouched.
