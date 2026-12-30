# PR #894 round 1 — ADR-0040 PR A (test-support gate)

Reviewed head: `3569c5dc`. Verdict: **converged** (no Blocker or Major).

## Checked
- D3.4 (no behaviour change): every `cfg(not(any(test, feature = "test-support")))` counterpart in
  `src/` (about 40 sites in `workbook.rs`, `rebase.rs`, `tables.rs`, `sheet_ops/`, `journal/`) yields
  the switch-off default (`false`, `None`, `display_name`, `ParseOptions::default()`, `Ok(())`) that the
  gated arm also yields while no test or `OOXML_MUTANT` turns a switch on. The extra work on the gated
  side (`removed_sheet_ids.clone()` in `commit.rs`, `old_cms` in `rebase.rs`) is allocation only.
- D3.2: `BarrierMutant` → `journal/mod.rs`, `SpliceMutant` → `splice.rs`, `StructuralMutant` and
  `shift_text` → `structural.rs`; `named_mutant!` file arguments follow them.
- `wasm_guard` treats the new gate as test-only, so `Instant::now` in profiling stays allowed only there.
- CI: the new step `cargo check -p ooxml-xlsx --lib` guards the featureless build (ADR §D4).
- Test count 1611 before and after (PR body).

## Minor (fix in PR B; no re-review)
- m1. `lib.rs` silences `dead_code`, `unused_imports` and `unused_macros` for the whole crate under
  `test-support` without `test`. Once `ooxml-xlsx-oracles` links the crate, remove it, or narrow it to
  the items still without a caller.
- m2. `journal/tests/{barrier,splice,structural}.rs` keep `pub(crate) use` shims for the moved enums.
  PR B rewrites the test paths and drops them.
- m3. PR B note: after PR B, any `cargo bench` or perf test run together with `ooxml-xlsx-oracles` links
  the library with the hooks compiled in. Keep perf measurements on `-p ooxml-bench` alone.
