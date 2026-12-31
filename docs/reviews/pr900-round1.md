# PR #900 round 1 — ADR-0040 PR B (move the Journal oracles)

Reviewed head: `d4afe2c6` (+ `8312183b`, the self-test fix below). Verdict: **converged** (no Blocker or Major).

## Checked
- Stop rule: the `ooxml-xlsx` lib test rebuild has a median of 61.1 s on main and 34.0 s on this PR (−44%), measured
  alternately three times each at load 9.6–12.1. That passes the 25% bar. An edit to a moved test file gains only 10%
  (62.5 s → 56.5 s), less than the ADR's estimate. Recorded in the ADR note.
- Test list: 1638 = 470 + 1168, identical after the path mapping.
- Mutation parity: no mutant that main kills survives. The survivor set differs from the ADR's list only by
  random-seed kills (`CensusKeepsSpill`), which did not repeat in isolated reruns.
- `ledger.rs::caught()` now recognises panics from `ooxml-xlsx-oracles/src/`. Without this, every mutant test would
  report "survives".
- No API leak: the widened items sit in private modules and are reachable only through the
  `#[cfg(feature = "test-support")] #[doc(hidden)] test_support` door. `images` is `pub(crate)`. CI's featureless
  `cargo check -p ooxml-xlsx --lib` covers the default build.

## Fixed by the reviewer
- CI `Self-test affected crate selection` failed: `tools/ci-affected-crates.sh --self-test` expected the old crate set.
  The new output, which includes `-p ooxml-xlsx-oracles`, is the intended one, so the expectations were updated
  (`8312183b`).
- The ADR note said "about 40" widened items. The diff widens about 600 `pub(crate)` items, so the note was corrected.

## Nit
- n1. `ooxml-xlsx-oracles` declares its own empty `fault-injection` and `parallel-deflate` features so that the moved
  `cfg(feature = ...)` lines keep compiling. They do not forward to `ooxml-xlsx`, which the dev-dependency always
  builds with `fault-injection` and the default features. This is harmless but surprising; a later cleanup can drop
  those cfgs from the moved tests.
