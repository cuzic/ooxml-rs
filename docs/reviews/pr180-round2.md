# PR #180 review round 2 (Opus via herdr-cocla)

- range: 7446d017..2299eea3
- verdict: YES (optional nit G1)
- job: 01a22b00-0fc0-7c46-8dcc-8cc1bea32127

SUMMARY: F1 and F2 are fixed. The two mutants round 1 did not cover were run, and both are caught. The doc comment and the ADR note are accurate.

## Round 1 findings
- F1, FIXED. `compact_sst` activates an inactive registry first (on Err it returns Ok). Tests: `structural_op_does_not_strand_session_items` (the round-1 repro: sst back to the Base bytes, part Raw) and `surviving_items_renumber_after_structural_op`. Mutant "activation removed" fails `numbers_only_session_keeps_bytes`, `removals_without_string_writes_update_count`, `structural_op_does_not_strand_session_items` and `surviving_items_renumber_after_structural_op`. Mutant "Err propagated" fails `unusable_sst_without_writes_keeps_bytes`.
- F2, FIXED. Both the m1 test (`counted == base.refs`) and `@count` (`base_count + (counted - base.refs)`) use the recount; the debug_assert remains as the cross-check. The revert mutant (count from `reg.refs`) passes every test. It is equivalent by construction: refs is exact across writes and restores and recounted on re-activation, and the debug_assert is the guard.
- Round 1 leftover mutants, both caught. Core reset no-op fails `reset_part_forgets_edits_and_raw_copies`. Append-order numbering (`order.sort_unstable()`) fails 4 tests.
- Doc comment and ADR note: ACCURATE. A structural op resets the registries, compact re-activates, and the recount is what ships.

## G1 (nit, optional)
**The `Err(_) => Ok(())` arm relies on an argument, not a check**

Evidence: `strings.rs:343`. It is sound today: string writes activate through `Workbook::strings()`, which propagates activation errors (`edit.rs:561`). But a future path that appends si without activating would be stranded silently. Suggestion: on Err, debug_assert that the part's si count is at most `base.entries`.

## Verdict
converged: **yes** (Blocker 0 / Major 0 / Minor 0 / nit 1)
