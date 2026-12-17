# ADR-0029 — xlsx Journal: drop the Reopen save path

- Status: **Proposed** (revision 1, 2026-12-17)
- Date: 2026-12-17
- Repository baseline: `469794ad` (main after PR #617)
- Owner decision (2026-12-17): drop the Reopen save path. This ADR decides what replaces
  each of its two roles and how the change lands in PRs.
- Depends on [ADR-0024](0024-xlsx-edit-journal.md): §7.2 step 7, §7.4 C6, §9.3, §10.1 and Q7. It
  also depends on these post-acceptance notes: J1a, C6b, C6c, C6d, C6e–C6j, the C6f follow-ups,
  and the save-path notes of 2026-12-16/17 (PR #611 and the `sst` activation).
  [ADR-0001](0001-lossless-round-trip-architecture.md) supplies `Err` ⇒ byte-identical and the
  fail-closed rule.
- Tracks [#606](https://github.com/cuzic/ooxml-rs/issues/606), which unit R3 closes.
- Spike: an uncommitted patch on the baseline (Appendix A). The figures are in "Spike results".

## Context

After a save (§7.2 step 7) the Journal's shadow must equal a fresh open of the output, which is
the new Base. Today two mechanisms can do that. The crate-private `SavePolicy` in
`crates/ooxml-xlsx/src/journal/mod.rs` chooses between them:

- **Rebase** (C6) has been the default since C6d. `Package::rebase_after_save` makes the output
  the package's original and every re-rendered tree's parse source, using the span walk. Then
  `Workbook::rebase_after_save` (`crates/ooxml-xlsx/src/rebase.rs`) rebuilds the derived state
  that reads a re-rendered part and keeps the rest.
- **Reopen** (Q7 (A′), J1a): `Journal::open_shadow(output)` builds a new shadow, and
  `base_counts_and_memo` reads the Base counts again.

Reopen has two roles:

1. **A policy.** Tests select it with `OOXML_SAVE_POLICY=reopen`, the `rebase::policy` guard
   or `Journal::set_save_policy`. Product code never selects it. Several suites run their cases
   under both policies, and four proptests run under Reopen only.
2. **The fallback for Rebase.** `Journal::try_rebase` returns `None`, and the save reopens,
   in five cases:
   - The core declines. `RebaseDeclineReason` has six values: `DeferredNodes`, `SpanLimit`,
     `RegistryUnreadable`, `PackageTooLarge`, `StrictPackage` and `OutputUnreadable`.
   - The workbook layer cannot vouch for the result (`can_rebase`). Three things cause this: a
     re-rendered part outside `unvouched_parts`' allowed set, a census `block`, or a `bx`
     formula.
   - The new `sst` counts cannot be derived from R4 (`sst_counts_after_compaction`).
   - `Workbook::rebase_after_save` fails after the core rebase, which leaves the shadow poisoned.
   - The deferred style refresh, or `base_style_counts`, fails after the rebase.

Keeping both mechanisms costs the following:

- **Two code paths in the save.** `save_inner` serializes with either `to_bytes` or
  `to_bytes_rebasable_against`, and derives the `sst` counts according to the policy. It also
  keeps PR #611's old order of the style refresh (refresh, then serialize the edited parts
  again). That old order serves Reopen and any Rebase save that will not rebase. Each later
  optimization of the save had to state its behaviour under Reopen and keep Reopen working:
  #609's delta, #611, and the `sst` activation notes of 2026-12-17.
- **Failures under one policy only.** #606:
  `table_display_name_mutant_is_killed_by_generated_cases` kills 6 of the required 10 mutants
  under `OOXML_SAVE_POLICY=reopen` only. The default path passes.
- **Test time.** CI runs the Reopen-only proptests on every PR (S4).
- **A fallback that hides gaps.** A save that the rebase cannot vouch for still succeeds
  through the reopen. That costs about 6× a sequential `to_bytes` (C6d–C6j, S3), and the
  output does not show that it happened. The generators no longer reach this path at all (S1),
  so only fixed cases test it.

Opening a Base is not the issue. `Journal::open` and replay (§3.2, §9.3, §10.3) build a shadow
from Base bytes, and both stay. The thing this ADR removes is the reopen *after a save*, as a
policy and as a fallback.

## Spike results

Every run used release, `--all-features`, `tools/heavy.sh` and the generators of the baseline,
with `PROPTEST_RNG_SEED=7` and 2,000 cases per generator. The host is a shared 32-thread
machine. Load averages are given with the timings.

### S1. What falls back today

These are the test-only tallies of `journal/rebase.rs` (`OOXML_REBASE_TALLY=1`) on the
baseline:

| Generator | Saves rebased | Saves that fell back to the reopen |
|---|---|---|
| oracle 12 | 4,137 | 0 |
| oracle 12, structural | 4,126 | 0 |
| oracle 13 | 5,944 | 0 |
| oracle 13, structural | 5,993 | 0 |

All five fallback reasons are at 0. C6j already reported 0 for its own generators, and that
result still holds. The saves that still reopen come only from inputs and operations that the
generators do not draw. C6j lists them, and the fixed cases in `journal/tests/rebase.rs`
confirm the list:

- a worksheet chart that the save re-renders, for example after renaming a sheet that the
  chart's series reference (`a_part_outside_the_whitelist_falls_back_to_the_reopen`);
- header or footer pictures (the VML drawing's relationships and its media), and a background
  picture's media;
- a census `block` or a `bx` formula;
- any other re-rendered part that is not on the allowed list. Examples are a re-rendered
  calcChain, a metadata part that drops a block the census read, and a sheet rels part that
  gains a relationship outside the family (`the_rebase_declines_what_it_cannot_vouch_for`,
  `the_rebase_vouches_a_sheet_rels_part_only_for_hyperlink_relationships`).

### S2. A full rebuild after the core rebase equals a fresh open

The spike adds a third outcome. When `can_rebase` is false but the core produced a `Rebase`,
the core rebase still runs, so the package and the trees become the output's. Then all of the
workbook's derived state is rebuilt the way `Workbook::load_package` builds it:
`Loaded::load(pkg, …, None)`, with contexts, indexes, the graph, the registries and the
memos reset to an open's values. The Base counts are then read the way `Journal::open` reads
them (`base_counts_and_memo`). Nothing is unzipped or parsed again, and the parsed trees keep
their rebased spans. C6b's oracles show that a rebased tree equals a fresh parse at Layer 2.
Appendix A shows the patch.

| Run | Saves | Result |
|---|---|---|
| oracles 12, 12s, 13 and 13s, 2,000 cases each, **full rebuild forced on every save** (`SPIKE_FULL=always`) | 4,137 + 4,126 + 5,944 + 5,993 = 20,200 | all pass: white-box `workbook_diff` against a fresh open after each save, oracle 13's bisimulation, and oracle 12's live save equal to a replay |
| `bx` session (a `bx="1"` formula in the Base; two saves, then a fresh Journal on the first output saving the same second session) | 3 saves, all full | `check_shadow` and `compare` against a fresh open pass after each save, and the second outputs are byte-identical |
| sheet rename with a worksheet chart (the case of `a_part_outside_the_whitelist_falls_back_to_the_reopen`, same shape as the row above) | 3 saves, all full | the same checks pass |
| the same two sessions without the patch (today's reopen) | 3 + 3 fell back | pass, so the cases do reach the fallback today |
| `journal::tests::rebase::*` with the full rebuild in place of the fallback | 76 tests | 66 pass. The 10 that fail assert only that a save is *declined* (`plan.is_none()`, outcome `(0, 1)`). None of them fails on a state or byte comparison. |

### S3. Cost

`measure::rebase_cost` uses the §7.3 fixture with 2,000 ops, the median of 3 runs, and
factors of a sequential `to_bytes`. The load average was 7.1 at the start and 18.1 at the
end. The reopen row agrees between the two runs within 3%.

| | 10,000 rows | 100,000 rows |
|---|---|---|
| save + rebase (today's vouched path) | 2.30× (second session 33 µs/op) | 2.19× (216 µs/op) |
| **save + rebase + full rebuild** (new path for the unvouched saves) | **3.95×** (81 µs/op) | **3.83×** (433 µs/op) |
| save + reopen (today's fallback) | 5.91–5.93× (77–80 µs/op) | 5.93–6.08× (483–499 µs/op) |

The full rebuild costs about 1.6× a `to_bytes` more than the vouched rebase, and about 2× less
than the reopen. The next session pays to rebuild the dependency graph, as it does after a
reopen. These figures are an upper bound for the rebuild: on this fixture every save takes the
full path. Only the saves that today fall back pay it, and S1 counts 0 of those in the
generators.

### S4. What dropping Reopen deletes

**Test time.** The CI job `test, clippy, codegen --check` took 39 minutes on main at the
baseline (run of 2026-12-17). The `ooxml-xlsx` lib tests took 1,522 s of it. The four
Reopen-only proptests took 92, 64, 133 and 100 s of thread time there, 389 s in total. The
times are taken from the CI log: the "over 60 seconds" mark gives each start, and `ok` gives
the end.

| Test | CI thread time |
|---|---|
| `bisim::bisimulation_after_a_reopened_save` | 92 s |
| `bisim::bisimulation_after_a_reopened_save_with_structural_ops` | 64 s |
| `oracle1::oracle12_under_reopen` | 133 s |
| `oracle1::oracle12_under_reopen_with_structural_ops` | 100 s |

These tests run in parallel with others, so the wall-clock saving is smaller. On a 4-vCPU
runner it is about 389 s / 4 ≈ 1.5–2 min of the 25-minute xlsx step, an estimate that was not
measured. Locally, in debug, the 16 tests whose names contain `reopen` take 123 s wall. Some of
them stay: their names say "equals a reopen", but they compare against a fresh `open` and not
against the policy. The `*_under_both_policies` fixed tests take 1 s.

**Code, counted on the baseline (grep).**

| Where | What goes | Size |
|---|---|---|
| `journal/mod.rs` | `SavePolicy`, `DEFAULT_POLICY`, `initial_policy`, the field, `set_save_policy` | about 45 lines |
| `journal/commit.rs` | the `to_bytes` branch, the `sst` counts by policy, the old-order refresh for a save that will not rebase (#611's "paths that keep the old order"), the reopen branch, `SaveStep::Reopen`, the `NoReopen` mutant (a duplicate of `mutant_no_rebase_is_killed`) | about 30 lines; 26 lines name the policy |
| tests (`journal/tests/*`, `journal/state.rs`) | 4 Reopen-only proptests, 3 fixed `*_reopen` cases, `mutant_no_reopen_is_killed`, `PolicyGuard`, 56 `set_save_policy` calls, 30 policy guards, 19 loops over both policies, and the reopen rows of `measure.rs` (11 references) | 210 lines name the policy; about 250–350 lines go once the loops are flattened |
| #606 | the policy-only failure | closed: there is no policy left |
| added (R1) | `WorkbookRebase::full` and the full rebuild in `rebase.rs`, the counts in `try_rebase` | about 40 product lines and 60 test lines (the spike's patch: +113, −3, test hooks included) |

## Decision

### 1. One save path, three outcomes

After this ADR, step 7 of §7.2 has exactly three outcomes:

1. **Rebase** (unchanged): the core rebase, plus `rebuild_derived` with reuse (C6c–C6j).
2. **Rebase with a full rebuild** (new). It replaces the "cannot vouch" fallback. The core
   rebase runs. Then the workbook's derived state is rebuilt as `load_package` builds it, and
   the Base counts are read as `Journal::open` reads them (S2). The allowed-part list of
   `unvouched_parts` and the `block`/`bx` test stay, but they now choose between outcomes 1
   and 2. They no longer decide whether a save rebases at all.
3. **`Err`.** This happens when the core declines, or when any step after serialization fails.
   The save returns `Err` and no output. The Base, the log and the commit mark stay unchanged.
   The stale mark set at step 2 is still there, so the shadow is rebuilt by replay from the
   **old** Base (§9.3, fifth row; `recover`). That is `Err` ⇒ byte-identical: a retry with no
   other change fails the same way, and `truncate` followed by a save works as it does after
   any failed save.

No save opens its own output again.

### 2. Each reason for leaving the rebase, before and after

| Reason | Reachable through the public API? | Today | After |
|---|---|---|---|
| core `DeferredNodes` | **No.** No `ooxml-xlsx` code parses with `ParseOptions::defer`; only core tests and a bench do (C6b decision 3) | reopen, `Ok` | `Err` (`JournalInternal`) plus a `debug_assert!` |
| core `SpanLimit` (a part longer than 2 GiB − 1) | Only through an output part above `max_part_bytes` (1 GiB by default, and `Journal::open` uses the default). The reopen refuses that part when it reads it | `Err` from the reopen | `Err` with the part-size error that a reopen gives |
| core `RegistryUnreadable` | **No**, except through a writer bug. The Base's registries were read at open, and Layer 1 raw-copies them or re-renders them | `Err` from the reopen | `Err` |
| core `PackageTooLarge` | **Yes.** A session can grow the output past `max_package_bytes` (4 GiB, declared uncompressed) | `Err` from the reopen | `Err` with the same error (`PackageTooLarge`) |
| core `StrictPackage` | **No.** No public op writes a Strict package relationship. The test injects one with `set_part` | `Err` from the reopen | `Err` (`StrictNotSupported`) |
| core `OutputUnreadable` | **No**, except through a writer bug | `Err` from the reopen | `Err` |
| cannot vouch: a re-rendered part | **Yes**: a worksheet chart that a rename or a structural op rewrites, header or footer pictures, a background picture, and any part added later without its own rule | reopen, `Ok`, 5.9–6.1× | **full rebuild, `Ok`, 3.8–4.0×** |
| cannot vouch: census `block` or `bx` | **Yes** for `bx`, from input: a `bx` formula does not block edits. A `block` refuses cell edits (`check_editable`), and R1 lists the ops that skip that check and can still reach a save | reopen, `Ok` | **full rebuild, `Ok`** |
| `sst` counts not derivable | Only when the active string registry's part is not an `sst`, which R4 would already have refused | reopen | the full rebuild reads the counts as `open` does; if that read fails, `Err` |
| `Workbook::rebase_after_save` fails | Only through a bug (0 of 20,200 saves in S2, 0 in S1) | reopen, `Ok` | **`Err`**, plus a replay from the old Base (§3) |
| style refresh or `base_style_counts` fails after the rebase | Only where a reopen's activation of the same text fails too (the comment in `try_rebase`) | `Err` from the reopen | `Err` |

Every `Err` above is an `Err` today as well, except two rows: the unreachable `DeferredNodes`
row and the bug-only `rebase_after_save` row. No ordinary save gains a refusal. The saves that
used to reopen now take the full rebuild.

### 3. A failure in the middle of the rebase

Today, if the rebase fails after the core rebase changed the shadow, the shadow is poisoned and
the save reopens the output. The save then returns `Ok`.

After this ADR the save returns `Err`, and `recover` replays the log onto a shadow opened from
the old Base. This is the §9.3 row "save fails in steps 2–7", unchanged: Base and log are
untouched, and the stale mark covers a panic as well. The output bytes are thrown away; they
were never returned. The Journal breaks (`JournalBroken`) only when that replay fails, as for
any other call.

The reason is that the failure is a bug. §4.5 says "an accepted Journal always saves; a
Commit that fails anyway is a bug". A reopen that repairs the failure hides the bug. An `Err`
shows it, and leaves the session where it was.

### 4. Errors and the public API

- **No public type changes.** `SavePolicy` is crate-private. The core's `RebaseDeclineReason`
  and `RebaseDeclined` keep their shape; only their docs change ("the caller fails the save"
  instead of "falls back to reopening"). That doc change touches `ooxml-core`, so the
  python-pptx oracle job applies.
- A save that fails reports `Error::JournalInternal { seq, source }`, as a failed reopen does
  today. Its `source` is the error a reopen of the output would give: `PackageTooLarge`,
  a part-size error, `StrictNotSupported`, or `Malformed` for a writer bug. **No new error
  variant.**
- **Two new `Err` cases**, both unreachable or bug-only: `DeferredNodes`, and a failed
  `rebase_after_save`. Each gets an `Err` ⇒ byte-identical test (unit R2). They are recorded in
  ADR-0024's post-acceptance note.

### 5. Tests without a Reopen reference

Reopen was also a reference: "Rebase writes what Reopen writes". The reference that remains
lives in the tests and is unchanged. Open a fresh `Journal` on each output and continue the
session there. Oracle 13 (bisimulation), oracle 12 (the live save equals a replay) and
`check_shadow`/`compare` (`workbook_diff` against a fresh open) already use it. A fixed test
that compares two policies instead compares the live Journal with a fresh Journal on the
previous output that runs the same remaining ops. The spike's `bx` and chart sessions have this
shape.

Because the generators reach neither the fallback nor the full path (S1), the full path needs a
test switch that forces it on every save. With that switch the S2 run is repeatable: oracles
12/13 under the switch at the default case count in CI, and at 2,000 cases by hand.

### 6. Units of implementation

Three PRs, in this order. Each one passes the AGENTS.md definition of done. Unit R2 also passes
the python-pptx oracle, because it touches core docs.

**R1 — the full rebuild (`ooxml-xlsx`: `rebase.rs`, `journal/commit.rs`, `journal/tests/rebase.rs`).**
`WorkbookRebase` carries `full`. `to_bytes_rebasable_against` returns a plan whenever the core
produced a `Rebase`. `rebase_after_save` with `full` rebuilds as `load_package` does.
`try_rebase` takes the counts from `base_counts_and_memo` on that path. Reopen still exists in
R1, so the new path is compared with it one last time. Acceptance:
- Each fallback fixed case of S1 takes the full path (the counter is asserted), passes
  `check_shadow` and `compare` after every save, and writes Reopen's bytes. The fixed cases are
  the worksheet chart after a rename and after a structural op, a header or footer picture, a
  background picture, `bx`, `block`, a re-rendered calcChain, a metadata part that drops a
  block, and a sheet rels part outside the family. New end-to-end cases cover the ones that
  exist only as plan assertions today (header and footer, background, `bx`, `block`).
- The 10 tests that assert a decline now assert `full` instead, and keep their negative
  halves.
- A test switch forces the full path on every save. Oracles 12, 12s, 13 and 13s pass under it
  in CI at the default count, and at 2,000 cases by hand (reported).
- A hand mutant: the full path skips `Loaded::load` and keeps the old derived state. The chart
  rename case kills it, because the sheet name is stale.
- `measure::rebase_cost` with the switch reproduces S3. Load averages are reported.
- The generators' fallback tally is unchanged: 0 (S1).

**R2 — no fallback (`journal/commit.rs`; core docs only).** `try_rebase` returns
`Result`. A core decline, a failed `rebase_after_save`, a failed count read and a failed
refresh each fail the save. There is no reopen. Acceptance:
- `Err` ⇒ byte-identical tests: `PackageTooLarge`, with a test hook that lowers the shadow's
  `max_package_bytes` as `SHADOW_MAX_PART_BYTES` lowers `max_part_bytes`; `StrictPackage` (the
  existing test, which becomes single-policy); and a once-only `RebaseFails` fault. In each
  test the save is `Err` with the source a fresh `Journal::open` of the reference output
  reports, the Base and the log are unchanged, and a retry after the fault (or after
  `truncate`) saves the reference bytes. `a_failed_rebase_is_a_reopen` becomes
  `a_failed_rebase_fails_the_save_and_changes_nothing`.
- A hand mutant: a decline that returns `Ok` and keeps the old shadow. The `Err` tests and
  oracle 13 kill it.
- No code path calls `open_shadow` from the save (grep). It stays in `Journal::open` and in
  replay.

**R3 — remove `SavePolicy` and the Reopen tests.** Remove the enum, `OOXML_SAVE_POLICY`,
`DEFAULT_POLICY`, `PolicyGuard` and `set_save_policy`. `save_inner` gets one serialization
(`to_bytes_rebasable_against`) and one refresh order: the deferred refresh, or, on the full
path, none, with the memo taken as `open` takes it. Delete the Reopen-only tests (S4). Flatten
the both-policy loops. Rewrite the "same bytes as Reopen" checks as comparisons with a fresh
Journal (§5), and remove the reopen rows from `measure.rs`. Acceptance:
- `grep -rn 'SavePolicy\|OOXML_SAVE_POLICY\|NoReopen\|set_save_policy'` returns nothing in
  `crates/`.
- No test loses its subject. Each deleted test is listed in the PR, together with the
  remaining test that covers the same rule under the single path.
- #606 is closed with a note: the test passes under the only path.
- A post-acceptance note in ADR-0024 records the change. It marks §7.2 step 7, §7.4 C6 ("Until
  C6 lands, the shadow is reopened") and Q7 (A′) as historical, and gives the removed and kept
  test times (from the PR's CI run against S4's figure).

R1 changes no behaviour. R2 changes behaviour only for bug-only and unreachable saves. R3
deletes code and tests. Each can be reverted alone.

## Alternatives considered

- **(B) Lazy replay instead of the full rebuild.** After an unvouched save, make the output the
  Base, empty the log, and set the stale mark. The next call's `settle` then replays the empty
  log, which is `open_shadow(new Base)`. This uses no new code, but it is the reopen under the
  recovery path's name: the same 6× cost, deferred, and a saved Journal that a caller drops
  never pays it. It also breaks a read right after a save if the output cannot be opened, and
  today that read is never reached. Not chosen, because S2 shows the full rebuild is correct
  and cheaper. It stays available if R1 finds a state the full rebuild cannot rebuild.
- **(C) `Err` for an unvouched save.** This refuses saves of ordinary workbooks, for example
  renaming a sheet that a chart references. Rejected.
- **(D) Refuse the op at append** (a rename that would re-render a worksheet chart, a
  header/footer picture, a `bx` workbook). This is a new refusal for ops that work today, and
  it moves the save's knowledge into every op. Rejected.
- **(E) Seal the Journal after an unvouched save** (a new `JournalError` that asks the caller
  to open the output again). This moves the reopen into every binding (Python, Wasm) and makes
  transactions harder. Rejected.
- **(F) Keep Reopen as the fallback and delete only the policy.** This removes the test
  duplication, but it keeps the two save paths in `save_inner` (the old-order refresh, the
  counts by policy) and a 6× path that only fixed cases exercise. It is not what the owner
  decided.
- **(G) Widen the allowed list instead** (the C6f–C6j way: give worksheet charts, VML media and
  backgrounds their own rules). Each rule is cheaper on the saves it covers (2.3× instead of
  3.9×). But each needs its own derived-state analysis, and some part will always be left over,
  so a residual path is needed anyway. The full rebuild is that residual. Rules can still be
  added later as optimizations.

## Consequences

- The save has one path. Each future save optimization is designed and tested once.
- Saves that reopen today become faster: 3.8–4.0× instead of 5.9–6.1×. No ordinary save
  changes its output or its result.
- A bug after serialization now fails the save (fail closed) where a reopen used to repair it.
- CI saves about 389 s of thread time per run (S4), and #606 goes away.
- The full path is exercised only by fixed cases and the forcing switch, because the
  generators do not reach it. The switch run is part of R1's acceptance and of CI.

## Open questions for the owner

1. **The replacement for an unvouched save.** (A) A full rebuild after the core rebase (§1,
   outcome 2; recommended; S2, S3). (B) A lazy replay of the new Base (Alternative B). (C) `Err`
   (Alternative C).
2. **A failure after the core rebase** (bug-only). (A) The save returns `Err` and the shadow is
   replayed from the old Base (§3, recommended: `Err` ⇒ byte-identical and fail closed). (B)
   The save returns `Ok` with the output, and the shadow is replayed from the **new** Base on
   the next call. That is a lazy reopen, and it keeps the current `Ok`.
3. **Errors of a declined save.** (A) `JournalInternal` with the error a reopen would report
   (§4, recommended, no new variant). (B) A new public variant, for example
   `Error::SaveNotRebased { part, reason }`.
4. **The part-size check.** The rebase keeps a re-rendered part larger than `max_part_bytes`
   (1 GiB) that a reopen of the output would refuse. Today's default path already accepts such
   a save, and the result is a file that `Journal::open` refuses. Should the core rebase also
   decline it (`Err` under §1), so that "the output opens again" holds for every successful
   save? (A) Yes, in R2 (recommended). (B) Not in this ADR.
5. **Unit split and implementer.** (A) Three PRs R1 → R2 → R3, implemented by Codex
   (recommended). (B) R2 and R3 together. Who implements: Codex, or a Sonnet subagent as for
   ADR-0024's line (the CLAUDE.md exception)?

## Appendix A. The spike patch

The patch was applied to `469794ad` and was not committed. It added 113 lines and removed 3 in
`rebase.rs`, `journal/commit.rs` and `journal/tests/rebase.rs`:

- `WorkbookRebase` gains `full: bool`. `to_bytes_rebasable_against` keeps a plan when the core
  produced a `Rebase` and `can_rebase` is false, and marks it `full`. Behind `SPIKE_FULL=1`
  this applies to unvouched saves only; behind `SPIKE_FULL=always` it applies to every save.
  Without the variable the behaviour is the baseline's.
- `Workbook::rebase_after_save` with `full` runs the core rebase. It then runs
  `spike_full_rebuild`, which uses `Loaded::load(pkg, …, None)` and resets the fields
  `load_package` initializes: comment GUIDs and the VML high mark, the shared-string index, the
  scalar guard cache, contexts, indexes, the graph, the registries, parked strings,
  `style_sensitive`, `structural_calc`, removed sheet ids, the table registry and objects. It
  then loads the first visible sheet's context. On failure the workbook is poisoned, as
  `rebuild_derived` does.
- `Journal::try_rebase` on a `full` plan calls `configure_shadow`, reads `(counts, sst, _,
  shared) = base_counts_and_memo()` and sets `sst_scan = shared`. There is no deferred
  refresh, so the next save reads every part's styles, which affects performance only.
- `spike_fallback_sessions_equal_a_fresh_open`: the `bx` and chart-rename sessions of S2.
