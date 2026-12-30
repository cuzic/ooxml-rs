# ADR-0040 — Move the xlsx Journal oracle tests into `ooxml-xlsx-oracles` behind a `test-support` feature

- Status: **Proposed** (draft 1)
- Date: 2026-12-30
- Repository baseline: `368530fb`
- Tracks [#852](https://github.com/cuzic/ooxml-rs/issues/852). The owner decisions of 2026-12-29 recorded there
  fix the scope: (1) move the heavy oracle tests to a new crate and leave the library whole; (2) expose
  internals and mutant switches only under a new `test-support` feature, `#[doc(hidden)] pub`, absent from
  default and release builds and not a stable API; (3) shrinking `ooxml-schema` is a separate issue;
  (4) Claude writes this ADR, the owner confirms it, a Sonnet subagent implements it (ADR-0024 line rule).
- Depends on [ADR-0024](0024-xlsx-edit-journal.md) (the Journal and its oracles), #753 / `tools/mutation-parity.sh`
  (named mutants), #739 / PR #815 (`OOXML_FULL_ORACLES`).

## Context

`cargo test -p ooxml-xlsx --lib` builds one binary that holds the whole library compiled again under
`cfg(test)` plus every unit test. CI timings from PR #828 (opt-level 1, `line-tables-only`):

| Build unit | Time |
| --- | --- |
| `ooxml-xlsx` lib test binary | ~185 s |
| `ooxml-schema` lib | ~176 s |
| `ooxml-xlsx` lib | ~96 s |

So about 89 s of the 185 s is test code. Facts on `368530fb`:

- `src/` holds 120,157 lines; `src/journal/tests/` alone is 40,645 lines (34%).
- Any edit under `journal/tests/` rebuilds the 185 s unit. Test-only PRs are common on the Journal line
  (#870 and #872 on 2026-12-30), and the openpyxl line pays 185 s for each edit to a non-Journal module,
  although it never runs the Journal oracles.
- The tests reach far inside the crate. `journal/tests` names `crate::…` paths 700-odd times
  (`journal::op` 112, `workbook` 78, `journal::ids` 77, `mutant_hooks` 58, `sheet_ops` 44, …) and uses
  private items of `journal` as a child module may.
- The coupling also runs the other way. Library code reads mutant enums that `journal/tests` defines:
  `BarrierMutant` (10 sites), `SpliceMutant` (6) and `StructuralMutant` (11), plus helpers such as
  `tests::structural::shift_text`. Six inline test modules elsewhere in `journal/` (`replay`, `project`,
  `read_range`, `public`, `state`, `extent`) import fixtures from `journal::tests`.
- About 600 `#[cfg(test)]` attributes outside test modules gate mutant switches, counters
  (`read_counts`, `registry::styles::activation_count`, `PROF`) and `thread_local!` probes.
- `OOXML_MUTANT` handling (`mutant_env`) is `cfg(test)`, so it exists only in the lib test binary of
  this crate.
- `tools/ci-affected-crates.sh` follows dev-dependency edges, so a crate that dev-depends on `ooxml-xlsx`
  is already tested whenever `ooxml-xlsx` changes.

## Decision

### D1. A test-only crate

Add `crates/ooxml-xlsx-oracles` (`publish = false`). Its `src/lib.rs` starts with `#![cfg(test)]`, so
`cargo build` makes an empty library and `cargo test` builds one unit-test binary. It takes the library
as a **dev-dependency**:

```toml
[dev-dependencies]
ooxml-xlsx = { workspace = true, features = ["test-support", "fault-injection"] }
```

Under resolver 2, features of dev-dependencies are only switched on when test targets are built. So
`cargo build --workspace` and `cargo build --release` never compile `test-support`. A
`cargo test --workspace` run unifies the features, and every crate's tests link the one library built
with `test-support`. With `OOXML_MUTANT` unset, that library behaves like the default build.

Module paths are kept, with `journal::tests::X` becoming `journal::X` in the new crate. A test-name
filter changes from `-p ooxml-xlsx --lib journal::tests::bisim::` to
`-p ooxml-xlsx-oracles journal::bisim::`.

### D2. What moves and what stays

Moves, with `git mv` so `git log --follow` keeps history:
- all of `src/journal/tests/` (including `oracle1/`, `history/`, the generators, `skip_in_pr`,
  `case_count` and `full_run`);
- the six inline test modules in `journal/` that import from `journal::tests` (listed in Context).
  If one of them also tests private details that cannot be reached through D3, its private part stays
  in place and only the fixture-dependent tests move. The PR lists each split.

Stays in `ooxml-xlsx`:
- all other inline `#[cfg(test)] mod tests` (lexer, translate, comments, `sheet_chunks`, …);
- `named_mutant!`'s `all_variants_are_listed` test, which `include_str!`s the defining file;
- `tests/*.rs` integration tests (they use only the public API).

### D3. The `test-support` feature

```toml
[features]
# ADR-0040: internals and mutant switches for ooxml-xlsx-oracles. Not a stable API; never in a release build.
test-support = []
```

1. **Gate.** Every `#[cfg(test)]` that gates a mutant switch, counter or probe in library code becomes
   `#[cfg(any(test, feature = "test-support"))]`. `#[cfg(test)] mod tests` attributes are not changed.
   `mutant_env` and `mutant_hooks` are gated the same way, so `OOXML_MUTANT` works in the oracles binary.
2. **Mutant enums the library reads move into the library.** `BarrierMutant`, `SpliceMutant`,
   `StructuralMutant` and the helpers that library code calls (`shift_text`, …) move next to the code that
   reads them, in the module whose switch they are, gated as in 1. Their `named_mutant!` registration moves
   with them, and the `"file.rs"` argument names the new file.
3. **One door.** The library gets
   `#[cfg(feature = "test-support")] #[doc(hidden)] pub mod test_support`, which `pub use`s what the
   oracles need. Rust refuses to re-export a `pub(crate)` item, so each such item is widened from
   `pub(crate)` to `pub`. Its module stays private, so `test_support` is the only path in from outside.
   Private struct fields the tests read get `#[doc(hidden)]` accessor methods gated by `test-support`.
   Fields are not made `pub`.
4. **No other behaviour change.** No `cfg(feature = "test-support")` branch may change what a public API
   returns or writes. The feature adds items and arms the switches; switches stay off unless a test or
   `OOXML_MUTANT` turns one on.

Not in scope: merging `fault-injection` into `test-support`, which stays a separate feature (the CI step
"tests compile without fault-injection" is unchanged); the Python binding (a separate workspace, never
built with `test-support`); `ooxml-schema` (#852, decision 3).

### D4. Tools, CI and docs

- `tools/mutation-parity.sh` runs both lib test binaries, `ooxml-xlsx` and `ooxml-xlsx-oracles`. A mutant
  counts as killed if either binary kills it. `docs/testing/mutation-parity.md` is regenerated.
- AGENTS.md: the `OOXML_FULL_ORACLES=1` example uses the new filter (D1).
- `.github/workflows/ci.yml`: the `xlsx` path filter adds `crates/ooxml-xlsx-oracles/**`. No other job
  changes, because the affected-crate script already picks the crate up through its dev-dependency edge.
- Add a CI step in the check job: `cargo check -p ooxml-xlsx --lib` without features must compile.
  This guards against `test-support` items leaking into ungated code.
- ADR-0024 gets a post-acceptance note pointing here, because its test paths change.

### D5. Delivery

Two PRs, each of them mechanical:

1. **PR A, the gate (no file moves).** Adds the feature, the D3.1 gates, D3.2 (the mutant enums into the
   library) and an empty `test_support`. Tests stay where they are. No speed change is expected.
2. **PR B, the move.** Adds the crate, the D2 `git mv`s, path rewrites, D3.3 widening and accessors, and D4.
   Land it when few PRs touch `journal/tests`. The implementer lists the open PRs that do, and Claude tells
   their sessions to merge main afterwards. Git's rename detection carries most of their changes across;
   the others are hand-moved, and each merge commit says so (AGENTS.md).

## Expected effect (estimate; PR B measures it)

| Local loop | Today | After |
| --- | --- | --- |
| edit a Journal test, run it | lib test binary ~185 s | oracles ~70–90 s, library untouched |
| edit a non-Journal lib file, `-p ooxml-xlsx --lib` | ~185 s | ~100–120 s |
| edit a lib file, run the oracles | ~185 s | lib ~96 s + oracles ~70–90 s (about the same) |

A cold CI build does about the same total work, but its wall time can drop because the two test binaries
compile in parallel. The estimate assumes compile time scales with lines; PR B measures it.

**Stop rule.** PR B reports `cargo build --timings` for the three units on CI, before and after. If the
`ooxml-xlsx` lib test binary is not at least 25% faster, PR B is not merged, and Claude reports back to the
owner.

## Alternatives

- **`tests/` integration tests in `ooxml-xlsx`.** They get the same visibility problem as a new crate, and
  every `tests/*.rs` file is its own binary that links the library. A new crate groups the oracles into one
  binary and keeps them out of `-p ooxml-xlsx` runs. Rejected.
- **Split the library** (e.g. `ooxml-xlsx-journal`). The owner ruled it out (decision 1).
- **Keep the tests and only gate them** (`cfg(all(test, feature = "oracles"))`). This saves time only when
  the feature is off, so CI and anyone running the oracles still pay 185 s, and an edit to a test file still
  rebuilds the library. Rejected.

## Acceptance criteria

1. The same tests run before and after PR B. Compare the merged `--list` output of both binaries with the
   one binary before, after the `journal::tests::` → `journal::` rename. Any difference is explained in the
   PR.
2. Mutation parity: `tools/mutation-parity.sh` gives the same kill set, 186/190 in PR and full mode, with
   the same four survivors (`RowVmCellsKept`, `CensusKeepsSpill`, `R1SkipGroup`, `RestoreKeepsDirty`).
3. `cargo check -p ooxml-xlsx --lib` without features compiles, and `cargo doc -p ooxml-xlsx` shows no
   `test_support`.
4. The stop rule passes.
5. The AGENTS.md completion gates pass, with `OOXML_FULL_ORACLES=1` run on the moved `bisim` module as the
   example.

## Open questions

- Q1. **When PR B lands.** It touches every file under `journal/tests/`. Recommended: Claude picks a moment
  when no open PR edits `journal/tests` beyond the ones the implementer lists, then tells their sessions.
  The alternative is for the owner to set a freeze window.
- Q2. **Stop-rule threshold.** 25% on the `ooxml-xlsx` lib test binary (185 s → ≤139 s) is a guess from the
  line counts. The owner may prefer a different number, or no gate at all.
