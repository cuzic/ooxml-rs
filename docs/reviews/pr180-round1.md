# PR #180 review round 1 (Opus via herdr-cocla)

- base: main 59ea895f, head: 7446d017
- verdict: NO (new F1 Major; F2 Minor)
- job: 01a22aea-9adf-7c81-aafd-85c459c7f10e

SUMMARY: The compaction logic is right while the strings registry is active. But `compact_sst` does nothing when the registry is inactive, which is the state after every structural op (F1). The ADR note's claim that `refs` is "kept current by every structural op" is wrong.

## Areas
- Drop only unreferenced session si; Base items keep numbers and are never dropped: VERIFIED (registry active). Only `v` in `[base.entries, reg.entries)` is collected, and removal covers `si_at[base.entries..]` only. `base_items_are_never_dropped` passes.
- Canonical first-reference order: VERIFIED. Document order over `census_sheet_parts`; `canonical_order_runs_across_sheets` passes.
- `v` rewrite scope and census/index consistency: VERIFIED. Only session-range `v` are rewritten, via `set_text`, which moves no node.
- Reverse lookup and decoded cache rebuild: VERIFIED.
- `uniqueCount`/`@count` rules (absent stays absent, unparsable count reads as refs): VERIFIED.
- m1 Base-node return via `reset_part`, with refusals changing nothing: VERIFIED (registry active). The core `reset_part` tests pass.
- Bad, dangling or missing `v`: VERIFIED (`bad_v_cells_are_left_alone`).
- No change on the main path: VERIFIED (the new functions are `expect(dead_code)` outside tests).
- Running-delta exactness: NOT VERIFIED. Structural ops reset the registries; see F1.
- Claimed mutants, 8 of 10 run (out-of-tree): no-m1-reset, base renumbered, count recounted, uniqueCount always, no v rewrite, no reuse rebuild, no cache rebuild and ascending removal each fail their intended tests.

## F1 (Major)
**`compact_sst` does nothing when the strings registry is inactive, which is the case after every structural op, so session si items survive and m1 never fires**

Evidence: `crates/ooxml-xlsx/src/registry/strings.rs:339`, `let Some(mut reg) = self.registries.strings.take() else { return Ok(()) };`. `workbook.rs` `rebuild_with_empty` runs `self.registries = Default::default();` for every structural op.

Repro (out-of-tree, `base_one_string`): `set_string(A5, "gone")`, `delete_rows(4, 1)`, then `compact_sst(&counts)`. Expected: the sst is back to the Base bytes and the part is clean. Actual: `<sst count="1" uniqueCount="2"><si><t>a</t></si><si><t>gone</t></si></sst>`, `Parsed { dirty: true }`, and `registries.strings` is None before the call.

Fix: when the registry is None and the sst part exists, activate it (activation recounts refs fresh), then compact. Add the probe as a test and correct the ADR note.

## F2 (Minor)
**Release builds trust `reg.refs` for `@count` while the exact recount `counted` is already at hand**

Evidence: `strings.rs:474`, `debug_assert_eq!(counted, reg.refs, ...); ... let count = base_count + (reg.refs - base.refs);`. Use `counted` for both the m1 test and `@count`, and keep the debug_assert as a cross-check.

## Verdict
converged: **no** (Blocker 0 / Major 1 / Minor 1 / nit 0)
