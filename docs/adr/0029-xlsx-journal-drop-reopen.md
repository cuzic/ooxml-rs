# ADR-0029 — xlsx Journal: drop the Reopen save path

- Status: **Accepted** (revision 3, 2026-12-17)
- Review: [round 1](0029-opus-review-round1.md) found one Major (the declined save's error), fixed in revision 2;
  [round 2](0029-opus-review-round2.md) found one Major (the part-size check on copied parts), fixed in revision 3;
  [round 3](0029-opus-review-round3.md) converged. Its Minor m1 and nits n1–n3 are taken up by R1 and R2.
- Date: 2026-12-17
- Repository baseline: `469794ad` (main after PR #617). Main has since gained #618
  (`27073bc2`), which touches neither the save path nor the policy.
- Owner decision (2026-12-17): drop the Reopen save path. This ADR decides what replaces
  each of its two roles and how the change lands in PRs. The owner decided its open questions
  on the same day (§0).
- Review: round 1 (`docs/adr/0029-opus-review-round1.md`, Major 1, Minor 9, nit 3). Revision 2
  addresses all of them. The finding IDs are cited where the text changed. Round 2
  (`docs/adr/0029-opus-review-round2.md`, Major 1, Minor 5, nit 4); revision 3 addresses all of
  them and cites them as "round 2 M1", "round 2 m1" and so on.
- Depends on [ADR-0024](0024-xlsx-edit-journal.md): §7.2 step 7, §7.4 C6, §9.3, §10.1 and Q7. It
  also depends on these post-acceptance notes: J1a, C6b, C6c, C6d, C6e–C6j, the C6f follow-ups,
  and the save-path notes of 2026-12-16/17 (PR #611 and the `sst` activation).
  [ADR-0001](0001-lossless-round-trip-architecture.md) supplies `Err` ⇒ byte-identical and the
  fail-closed rule.
- Tracks [#606](https://github.com/cuzic/ooxml-rs/issues/606), which unit R2 closes.
- Spike: an uncommitted patch on the baseline (Appendix A). Revision 2 adds S5, which rests on
  a committed core test and the code. The figures are in "Spike results".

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

**Measured again by R1 (2026-12-17).** The table below replaces the provisional one: see the
post-acceptance note "R1" for the load of every row. The provisional figures follow it for the
record.

| | 10,000 rows | 100,000 rows |
|---|---|---|
| save + rebase (vouched path) | 2.49× / 2.39× | 2.29× / 2.26× |
| **save + rebase + full rebuild** (forced on both saves) | **4.29× / 4.21×** | **5.14× / 4.09×** |
| save + reopen | 6.14× / 6.01× | 5.97× / 5.84× |

(forward order / reverse order; first save, factor of a sequential `to_bytes`, median of 3.)

**Provisional (review m9).** `measure::rebase_cost` uses the §7.3 fixture with 2,000 ops, the
median of 3 runs, and factors of a sequential `to_bytes`. The load average was 7.1 at the
start and 18.1 at the end, and the order of the rows and each row's load were not recorded.
The reopen row agrees between the two runs within 3%, which shows the run repeats, but it does
not rule out a bias in the full rows, which ran later. The decision does not depend on these
figures within ±20%. R1 measures them again under recorded load (§6).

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

These are the gross figures. R1 adds four forced-full oracle runs of the same shape, so the
net saving is smaller (Consequences, review m8).

**Code, counted on the baseline (grep).**

| Where | What goes | Size |
|---|---|---|
| `journal/mod.rs` | `SavePolicy`, `DEFAULT_POLICY`, `initial_policy`, the field, `set_save_policy` | about 45 lines |
| `journal/commit.rs` | the `to_bytes` branch, the `sst` counts by policy, the old-order refresh for a save that will not rebase (#611's "paths that keep the old order"), the reopen branch, `SaveStep::Reopen`, the `NoReopen` mutant (a duplicate of `mutant_no_rebase_is_killed`) | about 30 lines; 26 lines name the policy |
| tests (`journal/tests/*`, `journal/state.rs`) | 4 Reopen-only proptests, 3 fixed `*_reopen` cases, `mutant_no_reopen_is_killed`, `PolicyGuard`, 56 `set_save_policy` calls, 30 policy guards, 19 loops over both policies, and the reopen rows of `measure.rs` (11 references) | 210 lines name the policy; about 250–350 lines go once the loops are flattened |
| #606 | the policy-only failure | closed: there is no policy left |
| added (R1) | `WorkbookRebase::full` and the full rebuild in `rebase.rs`, the counts in `try_rebase` | about 40 product lines and 60 test lines (the spike's patch: +113, −3, test hooks included) |

### S5. The metadata open gives the reopen's error (revision 2, review M1)

§4 builds the error of a declined save by opening the declined output's package metadata
(`Package::from_bytes_with` with the shadow's `ParseOptions`). The evidence that this gives the
error a reopen gives, by reason:

- **`PackageTooLarge`.** A committed core test already does this. In
  `crates/ooxml-core/src/package/rebase/tests.rs`,
  `an_output_over_max_package_bytes_is_declined_like_a_reopen_refuses_it` grows a part past a
  lowered `max_package_bytes`. It asserts that the core declines with `PackageTooLarge`, that
  the declined bytes equal `to_bytes()`'s, and that `Package::from_bytes_with(out, options)` of those bytes
  is `Err(PackageTooLarge { .. })`.
- **`StrictPackage`.** In `from_bytes_with`, the Strict check is the last metadata step and
  returns `StrictNotSupported(rel_type)` for the first Strict package relationship. `rebase_of`
  declines on the same condition. A reopen (`Workbook::from_bytes`) reaches this check before
  it reads any workbook part, so both report the same error. The xlsx test
  `a_strict_package_relationship_declines_the_rebase_and_the_reopen_refuses` covers the
  decline and the reopen's refusal today.
- **`RegistryUnreadable`, `OutputUnreadable`.** These are the same reads in the same order
  (`ContentTypes::parse`, `Relationships::parse`, the zip directory), so the metadata open
  fails where `rebase_of` declined, except for the count mismatch that §4 maps to `Malformed`.
- **`PartTooLarge`, `SpanLimit`, `DeferredNodes`.** The metadata open reads no workbook part,
  so it succeeds. §4 builds the error from the reason.

A test run of the Strict case through the Journal was prepared and not run: the shared machine's
heavy-command queue was held by another agent's full test run, with more waiting, and the
committed test above already shows the mechanism. R2's cross-check test (§6) runs that
comparison for `PackageTooLarge`, `StrictPackage` and the order case.

## Decision

### 0. Owner decisions (2026-12-17)

The owner decided the five open questions of revision 1 on 2026-12-17, after review round 1
(`docs/adr/0029-opus-review-round1.md`):

1. **An unvouched save** takes path 2: the core rebase, then the workbook's derived state built
   as `open` builds it (§1, outcome 2). Q1 (A).
2. **A failure in the middle of the rebase** fails the save, and `recover` replays the log from
   the **old** Base (§3). Q2 (A).
3. **Errors:** no new public type and no new `Error` variant. The error of a declined save is
   the error a reopen of the output reports, obtained as §4 states (review M1). Q3 (A).
4. **A save that writes a part above `max_part_bytes`** (1 GiB by default) fails. The core
   gains a decline reason for it (§4, unit R2). Q4 (A).

   The owner's words were "fail a save whose output holds a part above 1 GiB". Revision 1's Q4
   asked about a **re-rendered** part, and this ADR applies the decision to the parts the save
   writes (round 2 M1): the re-rendered trees and the parts written as bytes. A part that the
   save copies unchanged from the Base is not checked, for two reasons:
   - ADR-0024 §4.5: "an accepted Journal always saves". `Journal::open` accepts a Base whose
     large part it never reads (a media part, an OLE embedding, a chart no op touches). If the
     copied part were checked, every non-empty save of that Journal would fail, a retry would
     fail the same way, and no op could repair it. That is a failure without a bug, which §4.5
     does not allow.
   - It adds no risk. The copied part has the Base's bytes, and the next `Journal::open` of the
     output does not read it, for the same reason that the open of the Base did not. The output
     opens wherever the Base opened.

   If the owner wants such a Base refused, the refusal belongs in `Journal::open`, not in the
   save, so that an accepted Journal still always saves. That is not part of this ADR.
5. **Implementer and split:** a Claude subagent on Opus implements the units (n3 below). Two
   PRs, R1 and then R2, where R2 is revision 1's R2 and R3 together, as review m5 recommends
   (§6). Q5 (B).

**n3.** CLAUDE.md lets a Claude subagent, not Codex, implement ADR-0024 (the owner decision of
2026-11-25). That exception extends to this ADR, because ADR-0029 changes ADR-0024's save path.
The model for these units is Opus (owner decision 5). Task specs, review and merge follow
CLAUDE.md as for any unit.

### 1. One save path, three outcomes

After this ADR, step 7 of §7.2 has exactly three outcomes:

1. **Rebase** (unchanged): the core rebase, plus `rebuild_derived` with reuse (C6c–C6j).
2. **Rebase with a full rebuild** (new). It replaces the "cannot vouch" fallback. The core
   rebase runs on the shadow's package. The rebased `Package` is then moved out of the shadow
   and passed to `Workbook::from_package`, which is how `Workbook::from_bytes` builds a
   workbook after it has read the package (review m1). The derived state is therefore built by
   `load_package` itself, not by a list of fields to reset. The Base counts are then read as
   `Journal::open` reads them (`configure_shadow`, then `base_counts_and_memo`). Nothing is
   unzipped or parsed again: the package keeps the parsed trees with their rebased spans (S2).
   The allowed-part list of `unvouched_parts` and the `block`/`bx` test stay. They now choose
   between outcomes 1 and 2, and no longer decide whether a save rebases at all.
3. **`Err`.** This happens when the core declines, or when any step after serialization fails.
   The save returns `Err` and no output. The Base, the log and the commit mark stay unchanged.
   Inside the failed call, `save` calls `recover` (`journal/replay.rs`), which clears the stale
   mark and replays the log onto a shadow opened from the **old** Base. That is
   `Err` ⇒ byte-identical: a retry with no other change fails the same way, and `truncate`
   followed by a save works as it does after any failed save. §3 gives the cost.

No save opens its own output again.

**What `Ok` guarantees about reopening the output (review m2).** A reopen after a save also
checked the output as a side effect. The rebase does not parse the re-rendered trees again, so
the following checks do not run on them: `max_depth`, well-formedness, and the refusal of DTDs
and entities. They need not, because each such tree was parsed from the Base under those checks
and then written by the Layer 2 writer, and C6b's Layer 2 oracle shows that a rebased tree
equals a fresh parse of the output. C6b (e) names the differences that remain (empty and
adjacent text items, `\r` inside CDATA), and they now apply to chart and VML trees as well.
The size limits are checked by the core (`max_package_bytes` today; `max_part_bytes` from R2,
§4, on the parts the save writes; a part copied from the Base keeps the Base's bytes and opens
as it did in the Base, round 2 M1). The package metadata is checked by `rebase_of` as an open checks it. So "`Ok` ⇒ the output
opens again" rests on C6b's equivalence and on those limit checks, not on a parse.

Today's vouched path has the same property, so this is not a new gap. The evidence differs by
part, though. The 20,200 forced saves of S2 cover only the parts that the generators touch:
sheets, workbook, styles, `sst`, metadata, tables, comments and drawings. The parts that only
outcome 2 handles (worksheet charts, VML, backgrounds) have only S2's fixed sessions as
evidence. R1 widens those sessions (§6).

### 2. Each reason for leaving the rebase, before and after

"Today" is the default policy (`Rebase`, with the reopen as fallback). §4 gives the error of
each `Err` in the "After" column.

| Reason | Reachable through the public API? | Today | After |
|---|---|---|---|
| core `DeferredNodes` | **No.** No `ooxml-xlsx` code parses with `ParseOptions::defer`; only core tests and a bench do (C6b decision 3) | reopen, `Ok` | `Err`; a `debug_assert!` fires first in debug builds (n1) |
| core `SpanLimit` (a re-rendered tree longer than 2 GiB − 1) | Only through a part above `max_part_bytes` (1 GiB by default; `Journal::open` uses the default) | reopen: `Err` **only if the reopen reads that part** (census sheets, `sst`, `styles` and the other parts read at open); `Ok` for a part read lazily, such as a chart (review m3) | `Err` |
| core `PartTooLarge` (**new**, owner decision 4): a part **that the save writes** declares more than `max_part_bytes` | **Yes.** A session can grow a written part past 1 GiB | vouched rebase: `Ok`, with an output whose part `Journal::open` or a later read refuses; reopen: `Err` only if the reopen reads that part | `Err` |
| a part **copied from the Base** declares more than `max_part_bytes` (round 2 M1) | **Yes**, from input: `Journal::open` accepts a Base whose large part no open reads | `Ok` | `Ok`, unchanged: not checked, the output's part equals the Base's (§0, decision 4) |
| core `RegistryUnreadable` | **No**, except through a writer bug. The Base's registries were read at open, and Layer 1 raw-copies or re-renders them | `Err` from the reopen | `Err` |
| core `PackageTooLarge` | **Yes.** A session can grow the output past `max_package_bytes` (4 GiB, declared uncompressed) | `Err` from the reopen | `Err` |
| core `StrictPackage` | **No.** No public op writes a Strict package relationship. The test injects one with `set_part` | `Err` from the reopen | `Err` |
| core `OutputUnreadable` | **No**, except through a writer bug | reopen: `Err` for an unreadable zip; **`Ok`** for a mismatch that a reopen accepts, such as `new_archive.len() != parts.len()` without a duplicate name (review m3) | `Err` |
| cannot vouch: a re-rendered part | **Yes**: a worksheet chart that a rename or a structural op rewrites, header or footer pictures, a background picture, and any part added later without its own rule | reopen, `Ok`, 5.9–6.1× (S3, provisional) | **full rebuild, `Ok`, 3.8–4.0×** |
| cannot vouch: census `block` or `bx` | **Yes** for `bx`, from input: a `bx` formula does not block edits. A `block` refuses cell edits (`check_editable`), and R1 lists the ops that skip that check and can still reach a save | reopen, `Ok` | **full rebuild, `Ok`** |
| `sst` counts not derivable (`sst_after` is `None`) | Only when the active string registry's part is not an `sst`, which R4 would already have refused | reopen | the plan is upgraded to `full` before the serialization (R1, round 2 m3), and the full rebuild reads the counts as `open` does (`base_counts_and_memo`); if that read fails, `Err` |
| `Workbook::rebase_after_save` fails | Only through a bug (0 of 20,200 saves in S2, 0 in S1) | reopen, `Ok` | **`Err`**, plus a replay from the old Base (§3) |
| style refresh or `base_style_counts` fails after the rebase | Only where a reopen's activation of the same text fails too (the comment in `try_rebase`) | `Err` from the reopen | `Err` |

The saves that used to reopen and succeed now take the full rebuild and still succeed. Five
rows turn a save that succeeds today, in some or all cases, into an `Err`:

- `DeferredNodes`: unreachable.
- `SpanLimit`: when the reopen would not have read the part. This needs a part above 2 GiB − 1.
- `OutputUnreadable`: when the reopen would have accepted the mismatch. Only a writer bug gets
  there.
- a failed `rebase_after_save`: only a bug gets there.
- `PartTooLarge`: **reachable**. This is the refusal owner decision 4 asks for. A save is
  refused when it writes a part above `max_part_bytes`, which the next open or a later read of
  that part would refuse. A part copied unchanged from the Base is not checked (§0, decision 4;
  round 2 M1), so a Journal that `Journal::open` accepted still saves when its ops do not grow
  a part past the limit. An empty-log save still returns the Base bytes (step 1), because no
  rebase runs.

### 3. A failure in the middle of the rebase

Today, if the rebase fails after the core rebase changed the shadow, the shadow is poisoned and
the save reopens the output. The save then returns `Ok`.

After this ADR the save returns `Err`. This is the §9.3 row "save fails in steps 2–7",
unchanged: the Base and the log are untouched, and the output bytes are thrown away (they were
never returned). The half-rebased shadow is never used: `self.base`, `base_counts`, `base_sst`
and the memo change only at the swap, which a failed save does not reach.

**Cost of the failure (review m6).** `save` calls `recover` synchronously, inside the failed
call. `recover` opens the old Base again (about 2 s at 100,000 rows, ADR-0024's `open_cost`
note) and replays the whole log (a structural op costs about 1.5 s on that fixture). The stale
mark set at step 2 matters only if the save panics; then the next call's `settle` replays. The
reachable failures, `PackageTooLarge` and `PartTooLarge` on a part the save writes, pay the same
(for `PackageTooLarge` the reopen failed before this ADR, and `recover` ran the same replay; round 3
m1). The Journal breaks (`JournalBroken`) only when that replay fails, as for any
other call.

The reason is that the failure is a bug. §4.5 says "an accepted Journal always saves; a
Commit that fails anyway is a bug". A reopen that repairs the failure hides the bug. An `Err`
shows it, and leaves the session where it was.

### 4. Errors and the public API

- **No new public type, and no new `Error` variant** (owner decision 3). `SavePolicy` is
  crate-private. The core's `RebaseDeclined` keeps its shape. `RebaseDeclineReason`, which is
  `#[non_exhaustive]`, gains one variant, `PartTooLarge` (owner decision 4). The docs of both
  change from "the caller falls back to reopening" to "the caller fails the save". These
  changes touch `ooxml-core`, so the python-pptx oracle job applies to R2.
- A failed save reports `Error::JournalInternal { seq, source }`, as a failed reopen does
  today. The `source` of each failure is in the table below.

**The `source` of a declined save (review M1).** `RebaseDeclined` carries only the part and the
reason. It does not carry the numbers that the real errors hold: the declared size of
`PackageTooLarge`, the relationship type of `StrictNotSupported`, or the parse error of an
unreadable registry. The choice is to recover them without changing the core's types. When the
core declines, the save opens the **package metadata** of the declined output:

```rust
Package::from_bytes_with(output.clone(), shadow.pkg.parse_options())
```

This reads the zip directory (with the truncated-entry and duplicate-name checks), sums the
declared sizes against `max_package_bytes`, parses `[Content_Types].xml` and the package
relationships, and refuses a Strict package. It is the first half of a reopen, with the same
`ParseOptions`, and it parses no workbook part and builds no shadow. It reads only the small
metadata parts, and it runs only on a declined save. Its `Err` is the error a reopen of the
output would have reported first, because a reopen (`Workbook::from_bytes` =
`Package::from_bytes` + `load_package`) runs these same checks before anything else. S5 gives
the evidence for each reason, and R2's cross-check test confirms it.

| Decline reason | Metadata open | `source` of `JournalInternal` |
|---|---|---|
| `PackageTooLarge` | `Err(PackageTooLarge { size, limit })` | `Core(PackageTooLarge { size, limit })` |
| `StrictPackage` | `Err(StrictNotSupported(rel_type))` | `Core(StrictNotSupported(rel_type))` |
| `RegistryUnreadable` | `Err(` the parse error of `[Content_Types].xml` or `_rels/.rels` `)` | `Core(` that error `)` |
| `OutputUnreadable` | `Err(` the zip error, `TruncatedEntry` or the duplicate-name `Package` error `)` when the reopen refuses the zip | `Core(` that error `)` |
| `OutputUnreadable` | `Ok` (a mismatch that the reopen accepts) | `Malformed(declined.to_string())` |
| `PartTooLarge` (new), `SpanLimit` | `Ok` (no part is read) | `Core(PartTooLarge { part, limit })`, with `part` from `RebaseDeclined` and `limit` the shadow's `max_part_bytes`. This is what a reopen reports when it reads that part: `read_original_with_limit` refuses on the declared size first. A tree above the span limit is always above `max_part_bytes`, because the Journal never sets `max_part_bytes` above 1 GiB |
| `DeferredNodes` | `Ok` | `debug_assert!` in debug builds; `Malformed(declined.to_string())` in release. Whether the `debug_assert!` or the metadata open comes first is the implementer's choice: neither is reachable through the Journal (round 2 n4) |
| `PackageTooLarge`, `StrictPackage` or `RegistryUnreadable` | `Ok` (the core declined a check that the open passed; unreachable today, a core bug) | `Malformed(declined.to_string())`. This row makes the mapping total, so the implementer's `match` has no other arm (round 2 m2) |
| any reason | `Err` from a check that comes before the one the reason names | that `Err`. The metadata open decides the error whenever it fails, so a save that is both too large and Strict reports what a reopen reports first (`PackageTooLarge`) |

When more than one written part is above `max_part_bytes`, the core names the first in zip
order. A
reopen would name the first part it reads. Both are a `PartTooLarge`, and the tests assert the
variant and that the named part is above the limit, not which part is named.

The failures that are not core declines report their own error, unchanged: the error of
`rebase_after_save`, of `base_counts_and_memo`, of the deferred style refresh, or of
`base_style_counts`. A test fault reports the fault's error.

**Where the core checks part sizes (owner decision 4, round 2 M1 and m2).** `rebase_of` already
reads each output entry's declared size for the `max_package_bytes` sum. In the same loop it
**remembers** the first entry that the save **wrote** (`PartPlan::Tree` or `PartPlan::Bytes`)
and that declares more than `self.parse_options.max_part_bytes`. The declared size of a written
entry is its length. An entry copied from the Base (`PartPlan::Keep`) is not checked (§0,
decision 4). The loop does not decline. `rebase_of` declines with `PartTooLarge` for the
remembered entry only **after** the metadata checks (`PackageTooLarge`, the registries,
`StrictPackage`), which is the order of a reopen: it reads the metadata first and a part only
later. This order is visible only in the public `RebaseDeclined::reason`, because the Journal's
error comes from the metadata open either way; R2's core tests pin it. It holds for `PartTooLarge`
only: `SpanLimit` and `DeferredNodes` are declined by `serialize_for_rebase`, before `rebase_of`
runs (round 3 n2).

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

Two PRs, in this order (owner decision 5). Each one passes the AGENTS.md definition of done.
R2 also passes the python-pptx oracle, because it touches `ooxml-core`.

**R1 — the full rebuild (`ooxml-xlsx`: `rebase.rs`, `journal/commit.rs`, `journal/rebase.rs`,
`journal/tests/rebase.rs`).** `WorkbookRebase` carries `full`. `to_bytes_rebasable_against`
returns a plan whenever the core produced a `Rebase`. On a `full` plan the shadow runs the core
rebase, and its package then goes through `Workbook::from_package` (§1). How the package is
moved out of the Journal's shadow is the implementer's choice, with one rule: when
`from_package` fails, the save fails and `recover` replaces whatever the shadow holds, so no
placeholder outlives the call. `try_rebase` reads the counts with `base_counts_and_memo` on that
path. When `sst_after` is `None` and the core produced a `Rebase`, the plan is upgraded to
`full` before the serialization, so that save takes the full path and its counts come from
`base_counts_and_memo` too (round 2 m3). Reopen still exists in R1, so the new path is compared
with it one last time.

R1 changes no output bytes. It changes how the shadow is built after an unvouched save. The
checks that only a reopen ran (§1, "What `Ok` guarantees") no longer run on those outputs, as
they do not run on a vouched save today.

The test counter `outcomes()` keeps its meaning: `.0` counts the saves that rebased (vouched or
full) and `.1` the saves that reopened; the saves that still reopen after R1 are listed two
paragraphs below (round 3 n1). A new counter, `full_outcomes()`, counts the full rebuilds. The tests that call
`outcomes()` today, including those in `measure.rs` and the tests merged with #618, need no
change from this.

After R1 the save still reopens in these cases (round 2 n3): a core decline, a failed
`rebase_after_save` (including the `RebaseFails` fault), a failed style refresh or
`base_style_counts` after the rebase, and the Reopen policy. A save whose `sst_after` is `None`
no longer reopens (m3 above). R2 turns the remaining fallbacks into `Err`.

Acceptance:
- Each fallback fixed case of S1 takes the full path (the `full` counter is asserted), passes
  `check_shadow` and `compare` after every save, and writes Reopen's bytes. The fixed cases are
  the worksheet chart after a rename and after a structural op, a header or footer picture, a
  background picture, `bx`, `block`, a re-rendered calcChain, a metadata part that drops a
  block, and a sheet rels part outside the family. New end-to-end cases cover the ones that
  exist only as plan assertions today (header and footer, background, `bx`, `block`).
- **Each of those cases saves at least twice (review m2).** The second session edits the same
  unvouched part again: the second rename rewrites the chart again, the header picture is
  removed, the `bx` cell is written again, and so on. After each save the live Journal is
  compared with a fresh Journal opened on the previous output that runs the same ops (§5).
- **When the public API cannot build a case (round 2 m5).** The cases above assume public ops
  that this ADR has not checked: an op that rewrites a header or footer picture or a background
  a second time, and an op that reaches a save on a sheet with a census `block` (most ops call
  `check_editable` and refuse there). For each case where no public op exists, the PR says so
  and names the ops it looked at. It then substitutes: the plan assertion (the save is `full`,
  with the `full` counter) on an input that holds that part, plus a second save on the same
  sheet through another op that does reach the save, compared with a fresh Journal as above.
  A case that cannot be built even that way is listed in the PR as uncovered, with the reason;
  it does not stop R1.
- The 10 tests that assert a decline now assert `full` instead, and keep their negative
  halves.
- A test switch forces the full path on every save. Oracles 12, 12s, 13 and 13s pass under it
  in CI at the default count, and at 2,000 cases by hand (reported).
- **A hand mutant that the tests kill (review m7).** The mutant applies a `full` plan as a
  vouched one: it runs `rebuild_derived` with the census reuse (`CensusReuse`) and does not
  call `from_package`. The `bx` and `block` sessions are the expected killers, because their
  census is the state the vouched path cannot rebuild. The PR names the test that kills it, after
  running it. If no test kills it, R1 adds one or stops with an open question. The rename case
  is not a killer: the rename op already runs `rebuild_narrow`, so the sheet list is up to date
  before the save.
- `measure::rebase_cost` with the switch measures S3 again (review m9). Each row records
  `uptime` before and after, and the rows run twice, the second time in reverse order. If the
  load average rises above 16 during a row, that row is measured again, at most 3 times. If it
  is still above 16, the PR reports the figure with its load and marks it (round 2 n2). The PR
  replaces S3's provisional figures with these and notes it in this ADR.
- The generators' fallback tally is unchanged: 0 (S1).

**R2 — no fallback, no `SavePolicy` (`ooxml-xlsx`: `journal/commit.rs`, `journal/mod.rs`,
`rebase.rs`, the Journal tests, `journal/state.rs`; `ooxml-core`: `package/rebase.rs`,
`xml/node/rebase.rs` and their tests).** This is revision 1's R2 and R3 in one PR (review m5,
owner decision 5).

The no-fallback part:
- `Workbook::to_bytes_rebasable_against` keeps the core's `RebaseDeclined` instead of dropping
  it (a crate-private change).
- `try_rebase` returns `Result`. A core decline, a failed `rebase_after_save`, a failed count
  read and a failed refresh each fail the save, and the decline's error is made as §4 states.
  "A failed count read" is the failure of `base_counts_and_memo` on the full path, which is also
  where a save with `sst_after` `None` reads its counts (R1, round 2 m3). There is no reopen.
- In the core, `RebaseDeclineReason::PartTooLarge` and the check in `rebase_of`, on written
  parts only and after the metadata checks (§4).

The removal part:
- Remove the enum, `OOXML_SAVE_POLICY`, `DEFAULT_POLICY`, `PolicyGuard` and `set_save_policy`.
- `save_inner` gets one serialization (`to_bytes_rebasable_against`) and one refresh order: the
  deferred refresh, or, on the full path, none, with the memo taken as `open` takes it. The
  old-order refresh (`plan.is_none() || sst_after.is_none()`) goes: after R2 every save that
  reaches it has a plan, and a save with `sst_after` `None` has a `full` one (round 2 m3).
- The test counter: `outcomes().1` (the saves that reopened) would always be 0, so R2 removes it.
  `outcomes()` keeps only the count of rebased saves (vouched or full), and `full_outcomes()`
  stays. A test that asserted "the save did not fall back to a reopen" (`.1` unchanged) asserts
  instead that it stayed on the vouched path (`full_outcomes()` unchanged), which is what it
  meant (round 2 n1).
- Delete the Reopen-only tests (S4). Flatten the both-policy loops.
- Rewrite the "same bytes as Reopen" checks as comparisons with a fresh Journal (§5).
- Remove the reopen rows from `measure.rs`.

Acceptance:
- `Err` ⇒ byte-identical tests. In each, the Base and the log are unchanged after the failed
  save. A retry after a fault is removed, or after `truncate`, saves the reference bytes, where
  the reference is a fresh Journal that runs the same ops under the default limits. Each test
  checks the error **kind and its fields** with `assert_matches!` on the `source` (review M1).
  **The limit hooks are different (round 2 m4).** `SHADOW_MAX_PART_BYTES` and the new
  `max_package_bytes` hook are read by `open_shadow` and baked into the shadow's
  `ParseOptions`, and the failed save's `recover` builds the shadow again while the hook is
  still set. So for these cases the test asserts instead: a retry on the same Journal with the
  hook still set fails with the same `source`, and the Base is byte-identical; then, with the
  hook cleared, a **new** Journal opened on the same Base runs the same ops and saves the
  reference bytes. The cases:
  - **`PackageTooLarge`.** A test hook lowers the shadow's `max_package_bytes`, as
    `SHADOW_MAX_PART_BYTES` lowers `max_part_bytes`. The source is
    `Core(PackageTooLarge { size, limit })`, with `limit` the hook's value and `size > limit`.
  - **`StrictPackage`.** This is the existing test, made single-policy. The source is
    `Core(StrictNotSupported(t))`, where `t` is the injected relationship type.
  - **`PartTooLarge`, written part.** `SHADOW_MAX_PART_BYTES` is lowered below the size that a
    part reaches after the session writes it, for a part that no open reads, for example a
    comments part. **In the Base that part is at or below the lowered limit** (round 2 m4):
    otherwise the op that parses it (`parse_current`, under the same limit) fails first and the
    save is never reached. The session grows it above the limit. The source is
    `Core(PartTooLarge { part, limit })`, where `part` is that part and declares more than
    `limit`.
  - **A part copied from the Base above the limit is not refused (round 2 M1).** A Base holds a
    part above the lowered limit that no open reads, for example a media part. `Journal::open`
    succeeds, and a save after one cell edit is `Ok`. The output's copy of that part equals the
    Base's bytes, and a `Journal::open` of the output under the same hook succeeds. A second
    save on that Journal is `Ok` too.
  - **Order.** The package is both too large and Strict. The source is the metadata check that
    comes first (`PackageTooLarge`), as a reopen orders them. A second case has a written part
    above the limit in a Strict package and reports `StrictNotSupported`. In the Journal the
    metadata open decides both, so these cases do not pin the core's own order; the core tests
    below do (round 2 m2).
  - **Cross-check against the declined output (round 2 m1).** The save changes the shadow
    before it serializes (`finish_calc`, R4, `grow_dimension`, C7, `canonicalize_rows_cols`),
    so an output taken with `to_bytes_rebasable()` before the save is not the output the save
    declined, and its `PackageTooLarge { size, .. }` differs. Instead a test hook records the
    output the save serialized (at `save_fault_point(SaveStep::Serialize)`, a thread-local
    `Option<Arc<[u8]>>`). For the `PackageTooLarge`, `StrictPackage` and order cases the test
    opens those recorded bytes with `Package::from_bytes_with` and the shadow's `ParseOptions`,
    and asserts that the save's `source` equals that error, field for field.
  - **A once-only `RebaseFails` fault.** The source is the fault's error.
    `a_failed_rebase_is_a_reopen` becomes `a_failed_rebase_fails_the_save_and_changes_nothing`.
  - **A failed full rebuild (PR #623 n2).** A hook like `RebaseFails` fails just before `from_package`.
  - **A failed `sst` count (PR #623 n1).** A hook makes `sst_counts_after_compaction` fail (the `full` upgrade).
  - **In the core:**
    - a `PartTooLarge` decline for a written part (`Tree` and `Bytes`); the declined bytes
      equal `to_bytes()`'s, and `Package::from_bytes_with` of them reads the metadata but
      `read_part` of that part fails with `PartTooLarge`;
    - **no** decline for a copied part (`Keep`) above the limit: the rebase is `Ok` (round 2
      M1);
    - the order (round 2 m2): a Strict package with a written part above the limit declines
      with `StrictPackage`; a package above `max_package_bytes` with a written part above the
      part limit declines with `PackageTooLarge`.
- `DeferredNodes` gets no `Err` ⇒ byte-identical test (n1). It is unreachable through the
  Journal, and its `debug_assert!` fires before the `Err` in debug builds. A core test already
  covers the decline itself.
- A hand mutant: a decline that returns `Ok` and keeps the old shadow. The `Err` tests kill it
  (`mutant_decline_keeps_the_shadow_is_killed`; oracle 13 does not run a declined save). Oracle
  13's own check, that a kept old shadow is seen, runs `bisimulate` with `RebaseKeepsOldPackage`
  (`a_kept_shadow_is_not_a_fresh_open`, PR #629 m2). A third mutant: the core checks copied parts too (`Keep` included). The
  copied-part test kills it (round 2 M1). A second mutant: the metadata open is skipped and every decline reports
  `Malformed`. The `PackageTooLarge` and `StrictPackage` tests kill it.
- No code path calls `open_shadow` from the save (grep in `journal/commit.rs`). It stays in
  `Journal::open` and in replay.
- `grep -rn 'SavePolicy\|OOXML_SAVE_POLICY\|NoReopen\|set_save_policy\|PolicyGuard'` over the
  whole of `crates/` at R2's head returns nothing (n2). That covers every test merged before
  R2. #618 is merged at `27073bc2`, and its tests do not name the policy.
- **PR #619** (`test/xlsx-journal-read-counts`, pinned read counts) is expected on main before
  R2 (round 2 n1). Its `journal/tests/read_counts.rs` calls `set_save_policy(SavePolicy::Rebase)`
  and asserts `outcomes().1` unchanged ("the save fell back to a reopen"). R2 deletes the
  `set_save_policy` call and its `use` (the only path is the rebase), and rewrites the
  `outcomes().1` assertion as `full_outcomes()` unchanged (R2's counter bullet above), so the
  fixture still proves its saves take the vouched path. The pinned counts do not change: a
  vouched save reads what it read before. If R1 lands after #619, R1 checks that the fixture's
  saves stay vouched (a `full` save would count a `whole_load`). If #619 is not merged when R2
  starts, R2 does nothing for it, and #619 follows the grep rule above when it merges.
- No test loses its subject. Each deleted test is listed in the PR, together with the
  remaining test that covers the same rule under the single path.
- #606 is closed with a note: the test passes under the only path.
- A post-acceptance note in ADR-0024 records the change. It marks §7.2 step 7, §7.4 C6 ("Until
  C6 lands, the shadow is reopened") and Q7 (A′) as historical. It records the new `Err` cases
  of §2 and the new decline reason. It gives the time of the deleted tests and of the added
  forced-full runs, both from the PR's CI run (review m8).

R1 changes no output bytes. R2 changes the result of the saves listed at the end of §2. Each
PR can be reverted alone. Reverting R2 also brings back the policy.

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
- **(H) Add fields to `RebaseDeclined`** (the declared size, the relationship type, the parse
  error), so that the save builds the error without the metadata open (review M1, option (a)).
  `RebaseDeclined` is a public struct that is not `#[non_exhaustive]`, so this is a breaking
  change to a core type, against owner decision 3. The metadata open costs a few small parts
  on a save that fails anyway. Not chosen.
- **(I) Reset the derived state field by field** (Appendix A's `spike_full_rebuild`), or
  destructure the workbook without `..` (review m1, option (ii)). Both work, but the first
  depends on a list kept by hand, and the second adds a second list to maintain next to
  `load_package`. `from_package` is `load_package` itself. Not chosen.

## Consequences

- The save has one path. Each future save optimization is designed and tested once.
- Saves that reopen today become faster: 3.8–4.0× instead of 5.9–6.1× (S3, provisional until
  R1 measures it again). Their output bytes do not change.
- The results of the saves listed at the end of §2 change. One of them is reachable: a save
  that writes a part above `max_part_bytes` now fails, where the vouched path returned a file
  that `Journal::open` could refuse. A part above the limit that the save only copies from the
  Base is still saved (§0, decision 4). The other four need a bug or a part above 2 GiB.
- "`Ok` ⇒ the output opens again" rests on C6b's equivalence and the core's limit and metadata
  checks, not on a parse of the output (§1).
- A bug after serialization now fails the save (fail closed) where a reopen used to repair it.
- **CI time (review m8).** R2 deletes the four Reopen-only proptests: 389 s of thread time (S4).
  R1 adds four forced-full oracle runs of the same shape and count. A full save costs about
  2/3 of a reopen save (3.9× against 6× a `to_bytes`), and saves are only part of each test's
  time. So the net saving lies between about 0 s and 389 × (1 − 3.9/6) ≈ 135 s of thread time,
  and it is smaller than revision 1's 389 s. R2's PR measures both from its CI log. The aim of
  this ADR is the single path and #606, not CI time.
- #606 goes away.
- The full path is exercised only by fixed cases and the forcing switch, because the
  generators do not reach it. The switch run is part of R1's acceptance and of CI.

## Open questions for the owner

None. Revision 1's five questions were decided on 2026-12-17 (§0). For the record, the options
were:

1. The replacement for an unvouched save: (A) a full rebuild after the core rebase, **chosen**;
   (B) a lazy replay of the new Base; (C) `Err`.
2. A failure after the core rebase: (A) `Err`, and a replay from the old Base, **chosen**; (B)
   `Ok`, and a lazy replay from the new Base.
3. Errors of a declined save: (A) `JournalInternal` with the error a reopen would report, no
   new type, **chosen** (with §4's metadata open, review M1); (B) a new public variant.
4. The part-size check: (A) the core declines a part above `max_part_bytes`, in R2,
   **chosen**, applied to the parts the save writes (§0, round 2 M1); (B) not in this ADR.
5. Split and implementer: R1 and R2 (revision 1's R2 and R3 together), **chosen**; a Claude
   subagent on Opus implements them (§0, n3).

## Post-acceptance notes

- **R1: the full rebuild (2026-12-17).** (a) *What landed.* `WorkbookRebase` carries `full`;
  `to_bytes_rebasable_against` returns a plan whenever the core produced a `Rebase`, `full` when
  `can_rebase` is false (or under the test switch `crate::rebase::FORCE_FULL`). On a `full` plan
  `Workbook::rebase_after_save` runs the core rebase and then replaces the workbook with
  `Workbook::from_package` of its rebased package; the package is moved out behind a placeholder
  (the blank template's package), and on an error the workbook is poisoned so the placeholder is
  never edited or saved (the Journal then reopens, as before R1; R2 makes it an `Err`).
  `Journal::try_rebase` runs `configure_shadow` and reads `(counts, sst, memo, shared)` with
  `base_counts_and_memo`, as `Journal::open` does; the deferred style refresh is not run and the
  memo is the one `open` takes. Round 3 n3: the plan the serialization returned is marked `full`
  when `sst_after` is `None` (the serialization does not depend on `full`), and the old-order
  refresh now runs only when there is no plan. No public API or output byte changes. One result
  changes (PR #623 review m2): an unvouched save that writes a part above `max_part_bytes` was an
  `Err` under main's reopen and is `Ok` under R1. §6 accepts this, and R2's core check makes it an
  `Err` again.
  (b) *Tests.* Fixed two- or three-save cases, each compared under Reopen (same bytes), with a
  fresh open after each save (`check_shadow`, `compare`) and with a fresh Journal on the previous
  output running the same step: a worksheet chart after a rename and after a structural op (the
  chart sits on Sheet2: a structural op on a sheet whose drawing has an anchor is refused), a
  header picture, a background picture, `bx`, a census `block`, a re-rendered calcChain, a
  metadata part that drops a block, a sheet rels part outside the family. Round 2 m5: no public
  op rewrites a header/footer or background picture, so those cases replace the media part in the
  shadow; no op reaches a save on a workbook with a census block (probed: cell writes, rename,
  move, add/delete sheet, chart sheet, insert/delete rows, row height, zoom, gridlines, RTL,
  freeze panes, sheet state, sheet and workbook protection, row break), so that case sets the
  block on the shadow's census after the session's ops; the metadata case deletes the array's
  column first, since an output whose cell names a dropped block is census-blocked. The 10 rule
  tests that asserted a decline assert a `full` plan (`vouched()`). Forced-full oracles:
  `oracle12_with_the_full_rebuild_forced{,_with_structural_ops}` and
  `bisimulation_with_the_full_rebuild_forced{,_with_structural_ops}`. (c) *Mutant.*
  `SaveMutant::FullAsVouched` (a `full` plan rebuilt by `rebuild_derived` with the census reuse) is
  killed by `mutant_full_as_vouched_is_killed` (the `bx` session: `bx_any` is lost); the block
  session also sees it. (d) *Cost.* See S3; release, `--all-features`, `tools/heavy.sh`,
  `measure::rebase_cost` one row per process, forward then reverse. Load averages (1 min) before
  -> after each row, forward: rebase 10k 12.2 -> 12.2, full 10k 12.2 -> 11.7, reopen 10k 11.7 ->
  11.3, rebase 100k 11.3 -> 8.8, full 100k 8.8 -> 14.7, reopen 100k 14.7 -> 14.3; reverse: reopen
  100k 14.3 -> 9.0, full 100k 9.0 -> 7.0, rebase 100k 7.0 -> 6.1, reopen 10k 6.1 -> 6.3, full 10k
  6.3 -> 6.4, rebase 10k 6.4 -> 6.6. No row went above 16, so none was measured again. The
  forward full row at 100,000 rows (5.14×) ran while the load rose to 14.7; its second save
  (3.81×) and the reverse run (4.09×) agree with S3's provisional figure.
- **R2: no fallback, no `SavePolicy` (2026-12-18).** (a) *What landed.* The core gains
  `RebaseDeclineReason::PartTooLarge`: `rebase_of` remembers the first entry the save wrote
  (`PartPlan::Tree` or `Bytes`) that declares more than `max_part_bytes` and declines it after the
  metadata checks (§4); a `Keep` entry is not checked. `to_bytes_rebasable_against` keeps the core's
  `RebaseDeclined`; `save_inner` serializes once (`to_bytes_rebasable_against`), and a decline returns
  `Error::JournalInternal` with the source of §4's table (`Journal::declined_error`: the metadata open,
  then `PartTooLarge { part, limit }` for `PartTooLarge`/`SpanLimit`, `Malformed` otherwise, a
  `debug_assert!` for `DeferredNodes`). `try_rebase` returns `Result`: a failed `rebase_after_save`
  (full or vouched), count read or refresh fails the save, and `save`'s `recover` replays the log from
  the old Base. The old-order refresh is gone (`SERIALIZE_ONCE` off, a test switch, still refreshes
  before the serialization). `SavePolicy`, `DEFAULT_POLICY`, `initial_policy`, `set_save_policy`,
  `OOXML_SAVE_POLICY`, `PolicyGuard`, `SaveMutant::NoReopen` and `SaveStep::Reopen` (now `Rebase`) are
  removed; `outcomes()` counts rebased saves only. No public API changes. (b) *Tests.*
  `journal/tests/decline.rs`: `PackageTooLarge` (new hook `SHADOW_MAX_PACKAGE_BYTES`),
  `StrictPackage`, `PartTooLarge` on a written comments/VML part, a copied media part above the
  limit that still saves (and reopens), the order cases, a once-only `RebaseFails`, a failed full
  rebuild (`FullRebuildFails`, PR #623 n2), and a failed `sst` count (`SstCountsFail`, PR #623 n1: the
  plan becomes `full` and the save is `Ok`). Each `Err` asserts the source with `assert_matches!`,
  the Base and the log unchanged, the replayed shadow against a fresh Journal on the Base (oracle 13's
  `compare`), and the retry; the declines compare the source with the metadata open of the recorded
  output (`SERIALIZED`, round 2 m1). Core: `a_written_part_over_max_part_bytes_is_declined_like_a_read_refuses_it`
  (`Tree` and `Bytes`), `a_copied_part_over_max_part_bytes_is_not_declined`,
  `a_written_part_over_the_limit_declines_after_the_metadata_checks`. The both-policy tests compare
  each save with a fresh Journal on the previous output instead (`same_as_fresh`, §5).
  (c) *Mutants* (each kept as a switch with its killer): `DeclineKeepsShadow`
  (`mutant_decline_keeps_the_shadow_is_killed`), oracle 13's self-check `RebaseKeepsOldPackage`
  through `bisimulate` (`a_kept_shadow_is_not_a_fresh_open`, ledger J3c; PR #629 m2), `DeclineWithoutMetadataOpen`
  (`mutant_decline_without_the_metadata_open_is_killed`, by the `PackageTooLarge` and Strict cases),
  core `PartLimitOnKeep` (`package_mutants_are_killed`, by the copied-part test), and
  `NoSstFullUpgrade` (`mutant_no_sst_full_upgrade_is_killed`, PR #623 mutant C). (d) *Oracles.*
  Release, `--all-features`, `PROPTEST_RNG_SEED=7`, 2,000 cases each (`OOXML_J0_CASES`,
  `OOXML_J3C_CASES`): oracles 12, 12s, 13 and 13s, each also with the full rebuild forced, all
  pass (8 tests, 104 s, load average 7.1 before and 9.2 after on the shared 32-thread host).
  (e) *Tests whose subject moved.* `the_scan_of_a_rebased_tree_keeps_the_part_size_limit`
  (PR #611 m1) built a rebased tree above the limit, which the core now declines: it becomes
  `a_sheet_grown_past_the_part_size_limit_is_not_rebased`, and its hook `ScanSourceIgnoresLimit`
  is removed, and so is the scan's check, which nothing reaches (PR #629 m3). The core's
  `numbered_names_refresh_after_rebase_after_save` padded the replaced rels part above the limit;
  it now asserts that decline and checks the numbered names on a rebase within the limit. Within
  the limit the output's text reads back as the cached relationship targets did, so the
  `name_targets` invalidation in `rebase_after_save` no longer changes a result (an equivalent
  mutant, PR #629 m3); it stays as a safe default. The core's part-limit check is the read's
  (`declared > limit`): `a_written_part_of_exactly_max_part_bytes_rebases` pins the boundary (PR #629 m1). (f) *CI time.* CI times, from the "test, clippy, codegen --check" job's log (wall clock in a parallel run,
  start taken as the "running for over 60 seconds" line minus 60 s): the deleted reopen tests, last
  run on main `c9c9434e`'s CI (they cannot run in this PR's), took about 182 s
  (`oracle12_under_reopen`), 132 s (its structural twin), 115 s and 88 s
  (`bisimulation_after_a_reopened_save` and its structural twin), about 517 s in all; the
  forced-full runs in PR #629's CI (head `b2aa4eca`) took about 137 s and 110 s (oracle 12 and
  12s) and 88 s and 64 s (oracle 13 and 13s), about 399 s. The `ooxml-xlsx` lib suite took
  2,193 s on main `c9c9434e` and 1,544 s on PR #629; the job took 54 min and 40 min (the
  runners differ, so the difference is not all R2's).

## Appendix A. The spike patch

The patch was applied to `469794ad` and was not committed. R1 does not copy its
`spike_full_rebuild`: it uses `Workbook::from_package` instead (§1, review m1). The list of
fields below misses some that `load_package` sets (`style_registry_revision`,
`required_extension`, `from_template`, `template_sheet_taken`, and the three that
`configure_shadow` sets), which is why a list is not used. It added 113 lines and removed 3 in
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
