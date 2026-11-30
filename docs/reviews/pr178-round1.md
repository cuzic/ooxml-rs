# PR #178 review round 1 (Opus via herdr-cocla)

- base: main 1b88f43, head: edc10f8
- verdict: NO (new A1 Major; A2 Minor)
- job: 01a22aa9-c112-78e6-adf7-d9c931d13254

SUMMARY: PR #178's own change is correct: both round-5 M1 probes pass, the per-style-seed design matches sequential, all 5 claimed mutants fail their intended tests, and the ADR note matches the code. Probing array results found a Major that has been on main since #175 (A1). It belongs in this follow-up because it is the same exclusion contract. A2 (Minor) asks the contract to pin `written` keys to the seeds.

## Verification of the PR's claims

- (1) M1 probes, VERIFIED. `cached_write_then_style_keeps_cache` and `cached_write_then_input_then_style_strips` pass in both the plain and CELL-sensitive variants, byte-equal to sequential, with value and flag checked.
- (2) Style-seq design, VERIFIED. Each style walk drops the seed's own formula and cell and keeps results, which mirrors `plan_writes`' `(!style_only || (f.sheet, f.at) != (sheet, at))` filter. A style seed joins `strip_later` only when its append seq is later than the cached cell's seq. `sensitive_style_order_decides_session_cache`, `covering_style_writes_strip_per_seed`, `style_self_keep_on_self_cycle` and `union_deps_dedupes` pass.
- (3) Five mutants, VERIFIED. Each was applied by hand in an out-of-tree copy:
  - no self-exclusion: `style_self_keep_on_self_cycle` fails;
  - style-later filter made unconditional: `sensitive_style_order_decides_session_cache` fails;
  - style dependents dropped from `strip_later`: `covering_style_writes_strip_per_seed` and `sensitive_style_order_decides_session_cache` fail;
  - no dedup in `union_deps`: `union_deps_dedupes` fails;
  - style seeds evict `cached`: `cached_write_then_style_keeps_cache` fails.
- (4) ADR note, VERIFIED. The round-5 contract-fix note matches `finish_calc`'s code and doc comment.

## A1 (Major, on main since #175)
**A cached array anchor written after its input is stripped through the result-rect path, which the exclusion set does not cover**

Evidence: `crates/ooxml-xlsx/src/edit.rs:1305`, `let strip = self.plan_strip(&deps, &exclusion)?;`. `plan_strip` checks `written` only for `deps.formulas`; `for &(fid, r) in &deps.results { if !results_stripped { ... } }` ignores it, and `strip_positions` strips every cell in the rect, the anchor included.

Repro (out-of-tree probe on `cached_pair`): `set_number(Z1, 1)`, then `set_array_formula_with_result(H2, "Z1+2", H2:I3, false, Number(3))`; then `finish_calc(seeds=[Z1,H2], written=[(Z1,1),(H2,2)], cached=[H2], formula_set_changed=true)`. Sequential gives H2=3.0; Deferred gives H2=Empty, and `assert_eq` on `to_bytes` fails. This is the same class as #175 round 1 M1 (the Journal strips more than sequential, which breaks oracle 1).

Fix: drop the `deps.results` entries whose anchor is in `exclusion` before `plan_strip`. Test both orders.

## A2 (Minor)
**The contract does not say whether R2-restored cells belong in `written`, and the flag depends on it**

Evidence: `crates/ooxml-xlsx/src/edit.rs:1236`, `let others = deps.cells.iter().any(|k| !written_keys.contains(k));`. `restored_written_cell_strips_and_flags` emulates a restore by dropping B1 from `written`.

Take an uncached Base dependent (no `<v>`) that is written away, restored, and then its input written. If J1 lists it in `written`, it is neither "others" nor stripped, so no `fullCalcOnLoad` is set, while sequential flags it. Fix: state that the keys of `written` are exactly the content-changed seeds, and add a `debug_assert!`.

## Verdict
converged: **no** (Blocker 0 / Major 1 / Minor 1 / nit 0)
