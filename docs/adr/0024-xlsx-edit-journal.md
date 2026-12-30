# ADR-0024: xlsx Edit Journal — immutable base, typed journal, view, shadow commit

- Status: **Accepted** (revision 7; Opus review rounds 1–6, owner decisions 2026-11-25);
  revision 8 (Commit = serialization of the shadow, §7) **Accepted** (owner confirmed Q7 as
  (A) reached through (A′), 2026-11-25): amended after Opus review
  rounds 7 (1 Blocker, 5 Major), 8 (6 Major) and 9 (2 Major), then **spike-verified**: instead
  of a tenth review round the owner had the spike run revision 8's rules, and the four rule
  wordings that failed there are corrected (Appendix B.2). Opus review round 10 checked the
  document against the spike and converged (0 Blocker, 0 Major; its 5 Minor and 6 nit are
  applied). The owner confirmed Q7 on 2026-11-25, so revision 8's sections are the decision
  and revision 7's compiled Commit (Appendix A) is a rejected alternative, kept as a test-only
  second reference for oracle 1 until J2 (Q7's side question).
- Date: 2026-11-25
- Repository baseline: `f88d02c` (main after PR #140). The spike of revision 8 builds against
  the same crates (PR #153 changed only this ADR).
- Depends on:
  - [ADR-0001](0001-lossless-round-trip-architecture.md): Layer 1–3, T1/T1b/T2 (locality),
    `Err` ⇒ byte-identical output, fail closed.
  - [ADR-0003](0003-xlsx-phase1-formula-and-calc-state.md): census, plan → validate → apply with
    poisoning (§3.1), the multi-cell write plan (§3.1a), dependents and cache strips (§3.2,
    §3.3), shared-group hand-off (§4.2), calcChain (§4.3), guards (§5).
  - [ADR-0006](0006-xlsx-phase2-shared-strings-and-styles.md): shared strings and styles,
    `sst/@count`, append-only registries.
  - [ADR-0009](0009-xlsx-phase3-sheet-operations.md): sheet operations, one `RegistryPlan` per
    operation (§2), `sheetId` and names for new sheets (§3).
  - [ADR-0014](0014-xlsx-phase4-range-features.md): range features and the allowed-diff data
    table (§2).
  - [ADR-0017](0017-xlsx-phase5-objects.md): object plans (§2.1), id allocators (§2.2).
  - [ADR-0018](0018-xlsx-phase7-structural-edits.md): structural edits, the reference model
    (§3.2), the location registry (§2.2), the cache rule (§3.7), in-place apply and the
    rejected clone (§2.1), performance (§3.8).
- Related, **not on `main`** (uncommitted ADRs on their plan branches):
  - **ADR-0021** (browser XLSX APIs compatible with SheetJS CE and ExcelJS) and **ADR-0022**
    (Rust worksheet projection and generated JavaScript adapters), branch
    `plan/xlsx-js-compat`. This ADR replaces parts of them (§13.3).
  - **ADR-0023** (xlsx range reads and writes at workbook scope, and the Python binding
    policy), branch `plan/xlsx-rpa-foundation`. It is rewritten on this basis now that this
    ADR is accepted (owner decision Q4, §13.4).
- Evidence: the annotated bibliography compiled for this ADR (67 entries, 58 verified against
  a primary source) is not in the repository. Entries cited here are listed in
  [Sources](#sources) under the same numbers (`[2-6]`, `[3-12]`, …). ExcelJS 4.4.0 behaviour
  is cited from its source (`lib/doc/worksheet.js`) and a probe run for review round 1.
  Revision 8 rests on the spike in [`spikes/xlsx-edit-journal/`](../../spikes/xlsx-edit-journal/README.md):
  commit `cb57de4` (the compiled Commit, J0/J1 keyed slice) and commit `ad74d32` (Commit =
  shadow serialization with the four rules of §7.1). Its findings are cited as F1–F14. Review
  round 7 showed that part of that evidence is weaker than revision 8 first claimed (Appendix B.1,
  "What the spike does not show"). Commits `5eb021d`..`6339047` then ran revision 8's rules,
  with a mutant for each, on shared and array formulas, row and column structural ops and a
  second session (spike README, section "Revision 8 verification"; Appendix B.2).
- Review: [round 1](0024-opus-review-round1.md), [round 2](0024-opus-review-round2.md),
  [round 3](0024-opus-review-round3.md), [round 4](0024-opus-review-round4.md),
  [round 5](0024-opus-review-round5.md), [round 6](0024-opus-review-round6.md); revision 8:
  [round 7](0024-opus-review-round7.md), [round 8](0024-opus-review-round8.md) and
  [round 9](0024-opus-review-round9.md) (none converged; all addressed below); then the spike
  verification of revision 8 (Appendix B.2) in place of a tenth round.

## Revision history

Section numbers in the entries for revisions 1–7 refer to the layout of their time. Revision 8
moved revision 7's §4.2 `start`, §4.4, §7, §7.1, §7.2 and the Commit-time part of §9.2 to
[Appendix A](#appendix-a-unimplemented-alternative--the-compiled-commit) (mapping in its entry).

- **Revision 1**: initial draft. Decides the open design items 4–7 of the research notes
  (§4.5, §10, Test oracle 1, §5.1/§5.6). Leaves the formula-cache policy, the bias table and
  the hidden-information table to the owner with defaults (Q1–Q3).
- **Revision 2** (Opus review round 1: B1–B3, M1–M5, m1–m6, n1). The main change is a
  **shadow workbook** (§3.2): each accepted op is applied at once to a `Workbook` through the
  sequential API, which is the validation ground and the source of normalized reads. Commit
  still compiles the normal form from the Base bytes on a fresh working copy.
  - **B1:** formula text crosses a structural op only through ADR-0018's own rewriter: at
    append on the shadow, at Commit on the working copy. A formula entry is written in its
    birth-epoch coordinates and never mapped by a step map (§5.3, §7 step 4, §8.1). Oracle 1
    has the double-shift case; oracle 9 has the mutant.
  - **B2:** the Journal is a log; nothing folds at append. Folding happens only inside
    `normalize`, on a copy, at Commit. The View's key index is derived from the log (§4.3).
    Oracle 8 truncates across repeated writes to one key.
  - **B3:** style writes are patches, composed by a rule; only a full replacement drops
    earlier patches (§4.4). Commit builds batches in which a cell appears once; a content
    write and one style patch share a cell's write; any further patch opens a new batch
    (§7.1). Oracle 1's generator has content + style on one cell and patch chains.
  - **M1:** §4.1 splits ops into part A (sequential API on `main`) and part B (needs a new
    Rust operation, listed as Delivery prerequisites; refused with `Unsupported` until then).
    Under Q2 (A) a splice is delete + insert + writes, all part A, so it is in oracle 1 now
    (§8.2).
  - **M2:** the validation ground is the shadow workbook: an op is refused iff the sequential
    API refuses it on the shadow, by construction. A structural op costs one ADR-0018
    operation at append and one at Commit; no dry run, no replay per append. ExcelJS
    `insertRow`/`insertRows`/`duplicateRow` all call `spliceRows`, so structural ops are
    frequent; their cost is measured in J0 (§4.5, Test oracle 10).
  - **M3:** oracle 1 compares a projection with fixed inclusion and exclusion rules. Each
    exclusion is replaced by a validity predicate checked on both sides (calc state, unused
    registry entries, calcChain). Oracle 5 is about the Journal alone and no longer conflicts
    (Test oracle 1).
  - **M4:** no `Arc`-shared copy-on-write. The working copy is `Workbook::from_bytes(Base)`.
    The shadow is dropped before the working copy opens, so at most one parsed copy is alive.
    The relation to ADR-0018's 289 ms / 2× clone figure is in §7.2.
  - **M5:** `truncate` below the last Commit is refused (`TruncateBeforeCommit`). Whether a
    transaction may contain a save is Q5 (§10.3).
  - **m1:** ExcelJS 4.4.0 `spliceRows` facts replace "unverified" (§8.2, Q2).
  - **m2:** keeping a supplied formula result is a separate option, Q1 (D), that changes
    ADR-0003 §3.1a.
  - **m3:** ids are logical positions of the session's first Base; vectors, not the file,
    give current positions. Ids pushed off the sheet by an insert die (§3.1, §5.2).
  - **m4:** the read set of N3 is replaced by a conservative rule on what may move (§4.4 N3,
    N7).
  - **m5:** a row or cell without `r` has the implicit position's id (the claim that keyed
    writes work there was wrong; corrected in revision 3, m4).
  - **m6:** a refused op in a buffered flush keeps the accepted prefix (§11; replaced in
    revision 3, M5).
  - **n1:** the item mapping in revision 1's entry is corrected (§5.1/§5.6).
  - `CommitInternal` is renamed `JournalInternal`, because it also covers flush, replay and
    a poisoned shadow (§12).
- **Revision 3** (Opus review round 2: M1–M5, m1–m4, n1). Commit's three reorderings (N3,
  N1, §7.1 merging) now read the key's **start state**, recorded from the shadow (§4.2); a
  call is atomic on the shadow however many operations it runs (§4.5).
  - **M1:** N3 (iv): an entry on a cell that held a formula at the start of its epoch, on any
    sheet, never moves; the claim "wider than ADR-0018 reads" is replaced by the read set.
    Oracle 1 gets 3-D, sheet-edge and `delete_sheet_strict` fixtures and fixed cases; oracle 9
    the mutant.
  - **M2:** N1 is "an unconditional full write drops earlier content ops"; `remove_formula`
    (also in `write_cells`) is conditional, drops nothing and compiles after its predecessor
    (§4.4 table, §7.1). Oracle 1 fixed case.
  - **M3:** a content op that creates a cell writes no `s`. Such a content entry is written
    before every patch on that cell; a chain starting on a missing cell with a patch does not
    move across a structural op (§4.4, §7.1). Generator: missing cells in formatted rows/cols.
  - **M4/M5:** a call (one op, a splice, a `write_cells`, a flush) is all-or-nothing:
    on a refusal the log, counters and shadow return to before the call, the shadow by replay
    (§4.5). A failed flush also **breaks** the Journal until truncate or reload (§11,
    `JournalBroken`); new Q6. Oracle 3 cases for both.
  - **m1:** registry indices read from the View are valid until the next Commit only; the
    Reload law excludes them (§6.1).
  - **m2:** P is a listed model, h1 and sheet views included; every unmodeled part is
    compared byte-for-byte; `dimension` and `app.xml` have explicit rules (Test oracle 1).
  - **m3:** "echo ended" is stored as the ending `seq` and cleared by truncation (§6.1, §6.3);
    oracle 2 has the rollback case.
  - **m4:** writes to rows or cells without `r` are refused, as by the sequential API (§3.1).
  - **n1:** `JournalInternal { seq, source }` everywhere.
- **Revision 4** (Opus review round 3: M1, M2, m1–m3, n1).
  - **M1:** an op of a two-half call (`set_datetime`, `*_with_format`) is outside folding:
    it is never dropped, drops nothing, and no fold reaches across it; the base of a missing
    cell is decided by the key's first op in `seq` order before folding (§4.4, §7.1). Oracle 1
    has both orders on a missing cell in a styled column; oracle 9 the mutant.
  - **M2:** the metadata part is modeled by its referenced blocks; its presence, relationship,
    content type and unused blocks are excluded with a predicate (Test oracle 1). §4.4 lists
    the workbook-scoped side effects of content ops against the exclusions. Oracle 1 fixed case.
  - **m1:** a flush refused part-way returns `JournalInternal` with the refusal as `source`;
    oracle 3 compares the internal state, not reads (§4.5, §11).
  - **m2:** a call's rollback lists what it restores (log, key index, `seq` counter, vectors,
    tombstones, echo ends, shadow); the id counter is not restored, ids the call took are
    discarded (§4.5, §9.3).
  - **m3:** `dimension` is in P: Commit sets each sheet's `dimension/@ref` to the shadow's
    (§7 step 4). A formula cell's value and `t` belong to the cache exclusion (Test oracle 1).
  - **n1:** oracle 9 list indentation.
- **Revision 5** (Opus review round 4: M1, M2, m1–m3, n1, n2).
  - **M1:** a style patch never merges into the write of a conditional content op
    (`remove_formula` skips the whole write, style included, on a cell without a formula); no
    later item for the conditional op's cell joins its batch (§7.1). Oracle 1 fixed cases; oracle 9 mutant.
  - **M2:** revision 4's "copy the shadow's `dimension`" is withdrawn. The working copy keeps
    `dimension` by the sequential API's own rule over the writes it performs, so a skipped
    no-op grows nothing; `dimension` moves to P's exclusions with predicates, and the Reload
    law gets a `!ref` exception (§6.1, §7, §9.2, Test oracle 1). Oracles 1, 4, 5 now hold
    together; fixed case: `dimension` `A1`, the Base value 7 written back to `C3`.
  - **m1:** the metadata predicate "adds no part" applies to the Journal side only.
  - **m2:** the base of a missing cell skips a conditional first op (it creates nothing).
  - **m3:** a two-half op joins a batch only when its cell is not yet in it (§7.1).
  - **n1/n2:** §12 `JournalInternal` includes a refused flush; §7 step 2 records nothing
    from the shadow any more, so a stale shadow needs no replay there.
- **Revision 6** (Opus review round 5: M1, m1–m3, n1).
  - **M1:** §9.2 skips an entry only when its cell **exists** in the working copy and its
    content and resolved `xf` equal the cell's; an entry on a missing cell is never a no-op,
    so it creates the cell as sequentially. P models an empty `c` as a cell (Test oracle 1).
    Oracle 1 fixed case: `set_style_index(0)` on missing `B5` under a bold `col/@style`;
    oracle 9 mutant: no-op test on a missing cell. `dimension` grows for such a write on both
    sides, as the predicate expects.
  - **m1:** the metadata predicate is weakened: on both sides a part or block no `c`
    references may remain (N4 drops only what op `k+1` kills); every `cm`/`vm` resolves, and a
    new part needs a `set_dynamic_formula` in the side's log. Fixed case: review's
    `SEQUENCE(B30)`, `insert_rows(20, 1)`, `delete_rows(5, 1)`.
  - **m2:** a "written cell" includes cells written by barrier ops (`set_hyperlink` with
    `text`, `merge_clearing`'s hidden cells); "Base bytes" means the `dimension` element's
    (§7 step 4, Test oracle 1).
  - **m3:** the stale-`dimension` fixed cases use a range (`A1:A2`), which SheetJS reads as
    `!ref`; the differential harness writes back a Base cell outside a stale range (§14).
    §6.1 says "every cell Commit wrote", not "changed".
  - **n1:** revision 5's M1 entry now matches §7.1's table.
- **Revision 7** (owner decisions 2026-11-25: Q1–Q6 all (A); Opus review round 6: m1–m3, n1).
  Status set to Accepted; round 6 converged (Blocker 0, Major 0), so no further round.
  - **Owner decisions:** Q1–Q6 are decided as their recommended option (A); the text that
    said "default" or "awaits the owner" now states the decision. P7 and P8 are not planned
    (§4.1, §8.2, §8.3, §10.3, §13.4, Open questions).
  - **m1:** P1 on a missing cell creates nothing, as in ExcelJS 4.4.0 and as Q3's "clear
    keeps h2" requires; P1 moves to N1's conditional row (§4.1, §4.4). Oracle 1 fixed cases when P1 lands.
  - **m2:** a written cell is one a call's plan targets; a cell a conditional op skips is not
    written, so it does not count for `dimension` (§7 step 4, Test oracle 1).
  - **m3:** P models metadata as a map from each `c` with `cm`/`vm` to its block's content,
    not as a set of blocks (Test oracle 1).
  - **n1:** a `set_dynamic_formula` entry compiles as its own call, outside the batches
    (§7 step 4, §7.1).
- **Revision 8** (spike `cb57de4` + `ad74d32`, findings F1–F14; owner direction 2026-11-25 on
  the save cost, recorded as Q7 for confirmation). Status: revision 7 stays Accepted; this
  revision is Proposed until its review converges and the owner confirms Q7.
  - **Commit = serialization of the kept shadow** (F6, F9). The compiled Commit saved in
    8.1–8.6× a sequential `to_bytes` (with the §10.1 reopen; 6× without), against
    ADR-0018 §3.8's 2× target; serializing the shadow under four rules saved in 1.6–1.8×.
    Revision 7's Alternative 9 becomes the decision (§7), with the four rules normative
    (§7.1): **R1** no-op judgment at append, after validation (F13); **R2** a cell back in its
    snapshot state is restored to the original node; **R3** calc state (Q1 (A)) deferred to
    the save and applied once over the changed set; **R4** session `sst`/`xf` items collected
    and numbered canonically after the Base's. The shadow is kept after a save; the §10.1
    reopen is not done (§10.1).
  - **Moved to Appendix A** (unimplemented alternative): revision 7's §4.2 `start` (A.1),
    §4.4 normalization N1–N7 (A.2), §7 compilation (A.3), §7.1 batches (A.4), the Commit-time
    no-op of §9.2 (A.5), §7.2 cost (A.6), oracle 1's `normalize` idempotence and the
    compile-only mutants (A.7). F1, F4, F5, F7 (and F2, F6) are recorded as that design's
    issues (A.8). The projection P stays in the body (oracle 1).
  - **New oracles** (F10) 11 (history independence, byte-identical), 12 (replay equality), 13
    (bisimulation after a save), 14 (`truncate_fast` = replay). The View, Reload and
    `Err` ⇒ byte-identical oracles stay. Oracle 1 compares the sequential reference with the
    Commit of §7 (no normalization step); the acceptance criterion "sequential = normalize, then
    apply" is replaced by history independence (oracle 11, Delivery).
  - **F3:** echoes end per style group (`numFmt`, `font`, `fill`, `border`, `alignment`,
    `protection`); the key index holds one style key per group (§4.1, §4.3, §6.1).
  - **F4/F5:** oracle 1's `sst/@count` and `fullCalcOnLoad` predicates are stated per side
    (§7.1 makes them exact on the Journal side; `main`'s sequential side keeps the weaker
    forms the spike checked) (Test oracle 1, A.8).
  - **F8:** part B ops are outside oracle 1 (i); P2 is "`set_style_index(i)` with `i` at or
    above the Base's `cellXfs` count" (§4.1, Test oracle 1).
  - **F11:** the shadow equals the sequential workbook **up to P**, not in bytes; its nodes
    depend on their write history; R2 needs `restore_cell` in core (§3.2, §7.4, Appendix B).
  - **F12:** session `xf` and `sst` indices are not exposed in the View before a save numbers
    them (§6.1).
  - **F14:** §9.3 for a failed save of the kept shadow.
  - **Core APIs** the spike stands in for are listed in §7.4 (C1–C5, C6–C8 after round 7) and
    become Delivery prerequisites; the spike's text layer is evidence, not design (Appendix B).
  - Other text follows: §2, §3.2, §4.2–§4.5, §5.3–§5.5, §6, §8.1, §8.3, §9, §10, §13.2,
    Consequences, Alternatives 9, 11 and 12, Open questions Q7.
  - **Amended after Opus review round 7** (B1, M1–M5, m1–m7, n1–n3). The spike's code is not
    changed; where it was weaker than claimed, Appendix B and §7.3 say so, and the rules are
    corrected with fixed cases and mutants for J1/J2.
    - **B1:** R3's strip set subtracts only the cells whose **content** differs from their
      snapshot, not the whole changed set: a formula cell restyled while an input changed is
      stripped (§7.1). The spike had the bug, and its oracle 1 cache predicate implemented only
      the first half ("a kept `v` is the Base's"), so its 20,000 cases do not cover this
      (Appendix B, §7.3). J0 must implement the whole predicate (Delivery); oracle 1 fixed case,
      oracle 9 mutant.
    - **M1:** new **C6 `rebase_after_save`**: the serialization records the new spans, the
      shadow's parse source and the package's original become the output, and every dirty flag
      is cleared. Without it a snapshot taken in a second session is a dirty node whose spans
      point into the first Base, and a restore would copy pre-save bytes (§7.2 step 7, §7.4,
      §10.1). Oracles 12 and 13 fixed case; oracle 9 mutant.
    - **M2:** snapshots and the changed set cover every cell a call's plan **targets**, the new
      master of a shared-group hand-off included (§4.4). R1's "invisible" claim excludes shared
      and array members (§7.1); oracle 11's noise is restricted to cells R2 can restore. Oracle 1
      fixed cases (write to a shared master and back; a shared member's own text).
    - **M3:** under `CalcPolicy::Deferred` a structural op returns its ADR-0018 §3.7 strip set
      (ids) and whether it moved or deleted a formula cell; the Journal records both and R3
      uses them (C3, §4.2, §7.1). Conservative, to be verified in J2; J2 fixed cases.
    - **M4:** `truncate_fast` re-applies only the cell's ops after its current snapshot was
      taken (§10.3). Oracle 14's generator cuts across a kept structural op (J3).
    - **M5:** the spike's text layer canonicalized cells that were not reverted (`s="0"`,
      self-closing form) and restored the cache of a formula whose content came back under a new
      style, which C1–C5 do not provide. **C2** now restores content with the current style, and
      new **C7** writes changed cells in a canonical form; §7.4 tables which API removes each
      F11 trace. Oracle 11 gets a style round trip after F's content ops.
    - **m1:** R1 is "C1's plan is the identity on the cell under §4.4's state equality" (both
      halves of a two-half op); absent `s` equals `s="0"` (§4.4, §7.1).
    - **m2:** `sst/@count` subtracts the `t="s"` cells a structural op deleted (R4; J2).
    - **m3:** C5 is one rule: Journal writes never touch `dimension`; structural ops rewrite it;
      the save grows it from the changed set.
    - **m4:** the shadow is marked stale before step 2 (§7.2, §9.3); a replay that fails is
      `JournalBroken` (§12).
    - **m5:** sections rewritten in revision 8 are headed "(proposed, revision 8)"; Q7 states the
      facts the owner needs and asks whether the compiled Commit stays as a test-only reference.
    - **m6:** §7.4's table covers the snapshot read, state reads, `restore_cell(None)`, a dry-run
      strip query and the registries' reverse lookups (C1–C8).
    - **m7:** a normalized read asks the strip question per cell; oracle 10 measures alternating
      setters and getters (§6.1).
    - **n1–n3:** F10 cited; oracle 11/13 scopes defined; §9.3's first save row is "before
      step 2".
  - **Amended after Opus review round 8** (M1–M6, m1–m6, n1–n4). Several round-7 fixes had
    opened new holes; the corrections prefer conservative rules and fallbacks to new machinery.
    No spike code changed; the spike README notes what it does not show.
    - **M1:** R1 is judged by §4.4's state equality plus "changes nothing a later validation
      reads" (reported by C1), and never skips a write on a shared-group or array cell. Revision
      8's R1-by-P skipped a shared member's own text, so the shadow's group stayed whole while the
      sequential one split, and a later batch was refused on one side only. R1 is now an
      optimization: output and refusals are the same with it off (§4.5, §7.1, Consequences).
      Oracle 1 fixed case (member written back, then master and member in one `write_cells`);
      oracle 9 mutant.
    - **M2:** a snapshot holds the cell's derived state (census entry, dependency edges, `vm`,
      row index) and `restore_cell` puts it back (§4.4, R2, C2). Oracle 12 compares the shadows'
      derived state white-box; oracle 1 and oracle 14 fixed cases; oracle 9 mutant.
    - **M3:** changed-set membership is a sticky **carried mark** from earlier epochs plus the
      current-epoch difference; a restore ends only the latter (§4.4, R2, §6.1, §7.2 step 4,
      §9.1, §9.2, oracle 4). The Journal-side `dimension` predicate also covers every targeted
      cell that differs from its Base cell, independently of the changed set. J2 fixed case
      (`F20` across `insert_rows`); oracle 9 mutant.
    - **M4:** C6 records the output span of **every** node of each re-rendered part (clean
      nodes move too), with a named fallback (reparse the part and rebuild its census) to be
      chosen in J1; until C6 lands, Q7 (A′) reopens the output. Oracle 12 fixed case
      (`A1`/`A3` then `A5` in a second session); oracle 9 mutant; cost in oracle 10.
    - **M5:** `truncate_fast` falls back to replay when a cut or re-applied op belongs to a call
      with more than one target or targets a shared-group or array cell (§10.3). Oracle 14
      generator case (hand-off cut, J3); oracle 9 mutant.
    - **M6:** oracle 1's cache predicate gains a **structural direction**: every cell the
      sequential side's structural ops stripped (white-box record, by id) that still holds `f`
      in the Journal's output has no cache there. The generator draws position-dependent
      formulas, whole-column references, named ranges and 3-D ranges (J2); fixed cases; the
      "structural strip records dropped" mutant is now caught by generated cases.
    - **m1:** `StructuralCalc.strips` is the op's own ADR's strip set (ADR-0018 §3.7 or ADR-0009
      §12 per sheet op); `formula_moved` is renamed `removes_calc_chain` and covers
      `delete_sheet` (§4.2, R3, oracle 1); J2 fixed case with `move_sheet` and a 3-D range.
    - **m2:** `would_strip(cell)` is defined as membership in R3's strip set, with no conditions
      of its own (§6.1).
    - **m3:** C2 is a J0 prerequisite; §10.1's minimal part moves to J1; oracle 10 measures
      §7.2 steps 2–7 (Delivery).
    - **m4:** §10.2 says the spike's second session rests on the text layer, not C6; §7.3 says
      C6 and C7 are in the save J0 measures, not in the spike's figures.
    - **m5:** C7 stays in `ooxml-xlsx` (an empty-element node for a childless changed `c`), so
      Layer 2's default output is unchanged; C2 and C6 change `ooxml-core` and must pass every
      format's ADR-0001 tests and the python-pptx oracle (§7.4, Q7).
    - **m6:** Q7 adds that (B)'s spike evidence uses the same half cache predicate, the size of
      C1–C8 by crate and invariant, that R1 is optional, and option **(A′)** ((A) with a reopen
      after each save until C6 lands).
    - **n1–n4:** R1 now uses §4.4's state equality and requires the rest of the node (h1,
      `cm`/`vm`) unchanged, so the partial list of what P models is gone; `sst/@count` is defined when the Base's
      `sst` or its `@count` is absent; R4 says what can reference a session item; "carried
      strip" is replaced by "a strip made by a save (`f` without `v`)".
  - **Amended after Opus review round 9** (M1, M2, m1–m5, n1, n2). Both Majors were stale caches
    with `Ok` from a rule stated on state that disagreed with the sequential history; both are
    fixed by the simpler, more conservative rule the review proposed. No spike code changed.
    - **M1:** **every** structural op (row/col or sheet op) closes **every** open snapshot of the
      workbook, not only those of its own sheet and of the formulas whose text it rewrites. A
      snapshot on another sheet survived `insert_rows`, so R2 put back the Base formula with its
      pre-op cache and derived state in a later epoch (`A!X = MATCH(7,B!A:A,0)`, a constant,
      `insert_rows` on `B`, the text written back). A snapshot is taken at a cell's first write
      while it has no open snapshot (the "in an epoch" wording is gone; §2, §4.4). Oracle 1's
      structural direction gains a clause independent of the sequential side's record (a
      structures-only probe run); J2 fixed cases; oracle 9 mutant.
    - **M2:** R3 no longer subtracts the content-changed cells: it strips every cell of the strip
      set that holds both `f` and `<v>` at the save, which is what the sequential `plan_strip`
      does. A hand-off's new master is content-changed (new `ref` and text) but keeps its Base
      `<v>`, so it was never stripped when its input changed (§2, §4.4, §6.1, R3). Oracle 1 fixed
      case; oracle 9 mutant.
    - **m1:** C4 returns a registry part whose session items all dropped (counts back to the
      Base's) to its Base node, clean, so R2's "Layer 1 raw-copies a reverted part" holds for
      `sharedStrings.xml` and `styles.xml` too.
    - **m2:** row/col property ops are in §9.1's allowed diff and make `truncate_fast` fall back to
      replay (§10.3).
    - **m3:** C7 applies to every changed cell whose node is not the Base's, a cell restored to a
      later epoch's snapshot included.
    - **m4:** J0's oracle 1 compares the unsaved shadow with the sequential workbook (P and
      refusals); the save-side predicates, the cache predicate in full included, move to J1 with
      the Commit; the save cost is measured in J1.
    - **m5:** `truncate` cuts only at call boundaries; R1 skips a multi-cell call only as a whole
      (§10.3, §7.1).
    - **n1:** C7's `xf` 0 rule depends only on the snapshot and the final state.
    - **n2:** Q7's facts add that M1 and M2 are errors only (A) can have.
- **Revision 8, spike-verified** (spike commits `5eb021d`..`6339047`; Appendix B.2). Instead of
  a tenth review round the owner had the spike run revision 8's rules, with a mutant for each
  rule and each round 7–9 detail, on shared and array formulas, row and column structural ops
  and a second session. Each rule is now stated as the spike runs it. Status unchanged:
  Proposed until the owner confirms Q7.
  - **R3, strip test:** also strips a result cell of an array (or spill) anchor in the strip set
    that holds `<v>` (`set_number(A2, 99)` under `G2:G3 = {A2:A3*2}` left `G3`'s cache) (§7.1,
    §6.1).
  - **R3, seeds:** "content-changed" is decided as P compares content (a shared member's text
    expanded, value, type; group attributes ignored); §4.4's raw equality stays for R1 and R2
    (`set_formula(E3, "$A3+E$1")` then `write_cells([D2: 1, E3: 2])` stripped a dependent of the
    hand-off's new master on the Journal side only) (§4.4, §7.1). With this seeding round 7's
    subtraction and "nothing subtracted" are equivalent (an equivalent mutant); the simpler
    statement is kept.
  - **R3, calcChain:** removed when the formula-cell set, counted by id with dead ids included,
    differs from the Base's (`A5` was `=1+1`, `set_number(A5, 5)`, `delete_rows(4, 1)` kept the
    Base's calcChain) (§4.4, §7.1, oracle 1).
  - **§4.4, missing cells:** a missing cell's content is empty; a cell created by a style patch
    is a style-only change (`set_font` on missing `B!A7` stripped a whole-column reader).
  - **Oracle 1:** the cache predicate's second half reads "differs in content", not "differs in
    P" (a style-only input change strips nothing on `main`); an array result cell's `<v>` is a
    cache; fixed cases for the four findings.
  - **R1** stays off until C1: the spike's R1 before validation accepted writes the sequential
    API refuses (`MergedCell`, `ArrayResultCell`); the cost of R1 off is 25 instead of 8 µs/op on
    a write-back-heavy second session (§4.5, Q7).
  - **Oracle 11:** byte-identical within an epoch; across one, P-equal (259 of 385 spanning
    blocks byte-identical), as §4.4 says (§7.1, oracle 11).
  - **Measurements** (§7.3): save (A) 2.01× in one run (was 1.6–1.8×; the extra is the epoch
    support in the text layer), so the 2× target is reached only within noise, only with the kept
    shadow, and depends on C6; J1 must show it on C2–C8 (oracle 10). (A′) 4.64× for save and
    reopen, measured (replaces the ~4× estimate in Q7), plus the dependency-graph rebuild the next
    session pays (81 vs 25 µs/op, about 1.7× a `to_bytes` at 2,000 ops); append 49.8 µs/op; `truncate_fast` 43 vs replay
    307 ms; `insert_rows` through the Journal 799 vs 149 ms bare (stand-in overhead).
  - **Verified now**, moved out of the open lists (§4.2, §4.4, §4.5, R3, R4, §10.2, §10.3, Q7,
    Appendix B.2): the full cache predicate, shared and array hand-off, R1 narrowing and refusal
    equivalence, structural strip records, workbook-wide snapshot closing and carried marks,
    `dimension`, `sst/@count` after deletes, calcChain on a moved formula, `truncate_fast` with
    its fallbacks, the second session under (A) and (A′). **Still unproven**: sheet ops and their
    records, splice, barrier ops, P1, the round 8 M5 hand-off cut, the white-box derived-state
    comparison of oracles 12 and 14, a real C6 span walk, style-sensitive workbooks, 1.1M-cell
    measurements; `set_dynamic_formula` (spill result cells, the metadata predicate, `vm` as derived state; the fixtures have no dynamic arrays); rich runs and shared rich strings (C8); the row and column property ops (§10.3); call-boundary truncation (`TruncateInsideCall`, review round 9, m5); the return of a registry part to its Base node (C4; the text layer compares texts); a second session after a session with a structural op under (A) (the spike always reopens after such a save); the white-box comparison of a real `Deferred` op's record (C3); `fullCalcOnLoad` for a structural op whose formulas hold no cache (`needs_full_calc`, R3; review round 10, m3). Appendix B.2 lists how the spike stands in for
    C1–C8.
  - **Oracle 9** gains the `adr_*` mutants and records the two equivalent mutants.
- **Revision 8, Opus review round 10** (converged: 0 Blocker, 0 Major, 5 Minor, 6 nit; all
  applied, `0024-opus-review-round10.md`). The 2× target is stated as reached within noise
  (2.01×, one run) and the `ad74d32` "meets 2× at both sizes" as historical (m1); (A′)'s cost
  includes the next session's dependency-graph rebuild, and the §7.3 rows say whether they
  include the reopen (m2); R3 sets `fullCalcOnLoad` when a structural op meets its ADR's
  condition, recorded as `StructuralCalc.needs_full_calc`, and oracle 1 checks the flag in both
  directions (m3); the still-unproven lists are completed (m4); C6 is a prerequisite of (A), not
  of J1, which may ship under (A′) (m5); nits n1–n6.
- **Revision 8, owner decision** (2026-11-25). Status: **Accepted**. Q7 is decided as (A)
  reached through (A′): J1 may ship with the reopen after each save, and C6 then switches the
  save to the kept shadow under oracles 12 and 13. Q7's side question is decided yes: the
  compiled Commit (Appendix A, in the spike) stays a test-only second reference for oracle 1
  until J2, then is dropped unless it found a bug the sequential reference did not. Sections
  headed "(proposed, revision 8)" lose that mark; no rule changes.

## Post-acceptance notes

- **Equivalent XF indices and R3 style seeds (#319; owner decisions 8 and 9,
  2026-12-03).** (8) R3 compares the resolved cell XF: a change to an
  equivalent XF is not a style seed (§4.4 and §7.1 R3 say so). (9) The #278
  chart-cache allowance (written and reverted, owner decision 4) is extended
  to an equivalent XF left in place, not reverted, and only to an equivalent
  XF: the Journal's chart is still compared strictly against the chart built
  on `save(prefix)`, and a non-equivalent XF gets no allowance. Selecting an
  equivalent index preserves caches in the Journal and preserves the selected
  index in the saved cell. Differences that cannot be resolved keep the
  conservative seed. Creating a cell through a style write changes presence,
  including when the index matches a row default. The carried mark preserves
  Base presence across epochs. Save, normalized reads and AddChart share this
  comparison. The ordinary Workbook keeps its per-call policy.

- **R3 clarifications (C3a, PR #175 round 1).** (a) "Nothing is subtracted"
  holds only for writes without a cache: a written cell whose last write
  supplied a cache is stripped when one of its inputs was written later
  (per-cell last-write order); style-only and restored cells strip like any
  other dependent. (b) The flag is set when dependents beyond the written
  cells exist or anything was actually stripped, i.e. one-batch-equivalent:
  a multi-call session flags less than sequential's sticky per-call flag.
  (c) Style seeds are filtered by append-time sensitivity (the save-time
  workbook state must not decide, or the save over-strips).
- **R3 contract fix (C3a, PR #175 round 5).** (a) above reads "last write";
  it must read "last *content* write": a style-only write neither supplies
  a cache nor advances the cell's seq, so `written` maps content-written
  cells to content seqs and `cached` is decided by the last content write.
  The style write's own append seq still travels in `style_seeds`: a
  sensitive style write on a precedent strips a session cache when the
  style write is later. Each style seed is walked separately, minus its
  own cell (as one sequential style write is).
- **R3 exclusion fix (C3a follow-up, PR #178 round 1).** The exclusion set
  also covers result ranges: an excluded array anchor keeps its whole
  range (sequential keeps a later cached array write whole). The keys of
  `written` are exactly the content-changed seeds: a cell restored to the
  Base is dropped from `written` (or the flag would miss it), as is any
  style-only write.
- **C3b: `Workbook::style_sensitive()` is public** (J1's View seeds style writes by append-time sensitivity).
- **C3b: `would_strip(cell)` runs R3's own rule restricted to the cell's backward cone** (PR #197 round 1 M1/M2): the deciding formulas are the cell's formula, the anchors covering it and the formulas/anchors at those anchors' positions; walks inside the cone equal the whole-set walks, and precedents are found through a writer index cached on the graph. Cost is the cone (a 20,000-formula chain: about 15 µs for a near cell, about `pending_strips` for the far end). The strip validity is checked only on the sheets the question touches, so when `pending_strips` is `Err` because of another sheet, `would_strip` for a cell elsewhere may answer `Ok` (m1); the View treats the save-time `Err` as the authority.
- **J1 open question (PR #178 round 2, B1).** R2 restores a formula whose
  state equals its snapshot's (§4.4; the cache is not compared), dropping a
  supplied cache (`set_number` then `set_formula_with_result` with the same
  text): with a changed input, `finish_calc` then strips it while
  sequential keeps it (conservative, but oracle 1's subset clause fails);
  without one, the snapshot's cache is kept instead of the supplied one
  (oracle 1 passes). J1 decides whether R2 compares a supplied cache when
  the op carries one, and covers it with an oracle-1 fixed case. (Two
  `finish_calc` tests pass such writes as seeds anyway — a same-text
  rewrite with a new cache
  (`written_cache_survives_unless_an_input_was_written_later`) and one with
  an empty result (`identical_rewrite_sets_no_flag`) — inputs J1 cannot
  produce under current R2.)
- **J1b: oracle 1 save-side predicates (PR #206).** Owner decision
  (2026-12-01): a call that supplies a cache is `Unsupported` in the J1
  Journal, so `finish_calc`'s `cached` is empty and the B1 question above is
  closed by refusing; the oracle-1 fixed case "`set_number` then the
  same-text `set_formula` keeps the snapshot's cache" (fixed_48) holds the
  Journal side to the snapshot's `<v>`. The predicates are pure functions in
  `journal/tests/predicates.rs` (Base, output, side record), run on both
  sides by `Pair::finish`. Readings of the
  oracle text the sequential reference fixed: (a) "the side's cell writes
  changed its formula-cell set" is per call on the sequential side (a
  formula set and then removed still sets `fullCalcOnLoad`), any
  dynamic-array write counts, over a formula cell too (`plan_cell_writes`),
  and "a cache of a cell the side did not write was stripped" is, on
  `main`, "a call had a dependent it does not write", cached or not, judged
  per call (a style-only write does not make a cell written, and a cell
  rewritten by a later call does not take the flag back); the Journal side is
  decided over the net content-changed cells (§4.4: a cell restored to its
  Base is not one) and the bytes; (b) a cell's own style change does not make its kept `<v>` stale (a
  style-only write exempts the written cell); input style changes count
  only when the workbook was `style_sensitive()` at that call; (c) a strip is a cache cell
  with `<v>` in the Base that is still a cache cell, without `<v>`, in the
  output (array result cells included); (d) a clause of a predicate the Base itself
  fails (a stale `uniqueCount` in a third-party Base) is waived, that clause
  only; `dxfs` are append-only and outside R4, so the unreferenced-item check
  does not count them (round 1, M2); (e') oracle 1 saves a replay of the
  accepted ops on a fresh Journal, not a Journal that went through injected
  faults and recovery: that save is left to J1g (round 1, m4).
  Oracle rule for a cell the Base lacks (round 2, M1): it is a style-only
  change when a style call that found the workbook style-sensitive (decided
  per call on the sequential side's state, C3a (c); a session formula can
  make it so) changed it (a call that leaves the cell's state as it is,
  which R1 skips, is no seed) and it differs from the Base and it is present in the output (C3b (d); existence is a
  difference, §4.4), whatever its `s`: `StyleIndex(0)` and `StyleIndex(1)` on
  a missing cell in a styled row both make it a style seed (both sides strip
  and flag). A cell a value write created and a `ClearValue` emptied, with no
  style call, is not one: the Journal keeps its dependents' caches. R3's
  "style-only changed cells" could also be read as "present in the output but
  not in the Base"; the oracle takes C3b (d), which the product implements
  (open question for the owner).
  **Journal side wired (J1a merged).** `fullCalcOnLoad` is held to R3's
  clause (set iff the Base had it, a cache of a cell the log did not write
  was stripped or a dependent beyond the net content-changed cells exists
  (C3a (b)), or the net formula-cell set changed), and the sequential flag must be set
  whenever the Journal's is (the sequential side may flag more). Two
  findings: (1) `Journal::save` ran `finish_calc` with no seed, which strips
  every `Everything` (volatile) formula's cache and sets the flag; a row
  property alone stripped 195 caches of a POI workbook (fixed in `commit.rs`:
  no seed, style seed or formula-set change, no `finish_calc`; fixed_56).
  (2) "Journal strips ⊆ sequential strips" does not hold for a
  value-preserving `remove_formula`: R3 seeds the cell (P sees a formula
  lost) and strips its dependents, `main` keeps the value and strips none
  (xlookup.xlsx, one op). The predicate allows exactly the dependents of
  such a cell; the ADR should say "content-changed" excludes a formula
  removal that keeps the value, or the subset clause should name this case.
  (e) "no unreferenced session item" assumes R4 numbers the Base's items
  first, so an entry past the Base's count is a session item.
- **R4 `sst` implementation (C4a).** `@count` is the Base's `@count` plus
  the change in `t="s"` cells, counted over every sheet (the oracle's own
  formula); the running `refs` — exact across writes and restores, but a
  structural op resets the registries — is cross-checked, not trusted
  (round 1, F2). Compact re-activates an inactive registry (round 1, F1),
  so session items cannot survive a structural op; activation fails only
  on a part no session write could have used, and then nothing compacts.
  The m1 Base-node return additionally requires the Base's `uniqueCount`
  to agree with its item count — but only when the session appended
  (round 5, K1): like `main`, which rewrites `uniqueCount` only on
  append, a session that appended nothing leaves a stale Base alone. An
  unparsable `uniqueCount` counts as inaccurate (round 5, K2), unlike
  `@count`. The non-m1 path likewise rewrites `uniqueCount` only after
  an append (round 5, K3): the J1 oracle holds a side that appended
  nothing to its Base value.
  No `main`-path behavior changes: the only divergence from what `main`
  writes is on stale-`@count` bases, where the sequential side is not
  held (F4). `uniqueCount` is the item count but stays absent when the
  Base lacks it (mirroring `main`, which never adds it); an unparsable
  `@count` reads as the Base's refs (as if well-formed: the sequential
  side repairs it on write). Canonical order is document order over the
  sheets in workbook order, which equals `(sheet, row, column)` order for
  well-formed files; the J1 oracle must traverse the same way. The
  Base-node return uses the new `Package::reset_part` (which refuses
  replaced and detached parts, changing nothing).
- **R4 `styles` implementation (C4b).** Session `cellXfs`/font/fill/border/
  custom-`numFmt` items drop unless a `c/@s`, `row/@s` (however
  `customFormat` reads) or `col/@style` references them, scanned in document
  order over the sheets in workbook order (`col`s first, then each row's `s`
  before its cells); the J1 oracle must traverse the same way. Survivors
  append after the Base's in first-reference order; fonts, fills, borders
  and `numFmt`s order by their first referencing `xf`. Custom `numFmt` ids
  reassign from the Base's `first_session_numfmt` (owner decision
  2026-11-30: renumber per R4, not just reorder — otherwise numeric-format
  noise burns ids and shifts later formats), skipping the Base's custom ids
  and every `dxf` `numFmt` id (Base and session) — except that a survivor
  may share the id of a `dxf` carrying its own code (round 1, m1;
  `dxf_num_fmt` already reuses a cell id for the same code at write time):
  `dxf` codes are self-contained but share the namespace. Each table's
  `@count` becomes its
  item count, but only for tables the session appended to, and only when the
  Base had `@count` — or the table is new with survivors — mirroring `main`,
  which rewrites `@count` only on append and never adds it; a new table left
  empty is removed. A stale or unparsable Base `@count` on an appended table
  re-renders repaired (as C4a's K1/K3); a session that appended nothing
  leaves a stale Base alone. The m1 Base-node return additionally requires
  no session `dxf` (which stays append-only) and accurate Base `@count`s on
  every appended table; it uses `Package::reset_part`, and the registry is
  then rebuilt by re-activation so the shadow keeps the output's numbering
  (oracles 12, 13). Reserved leading entries (`xf` 0 when the Base has no
  `cellXfs`, font 0, border 0, fills 0/1) are pinned at the head while their
  table survives, however they were referenced (round 2, M1): like Base
  entries they keep their numbers and sit outside the canonical order, since
  a missing `s` means `xf` 0, without `cellStyleXfs` the default is `xfs[0]`,
  and fills 0/1 carry reserved meanings. Entry ordinals are mapped to child
  positions on every access (round 1, B1): with whitespace or comment
  children (an indented Base) the two differ, so Base entries keep their
  numbers and bytes. Survivors append at the end of the table's children,
  where `main` appends (round 2, M2): reorder histories then agree
  byte-for-byte with canonical ones, whose session entries already trail.
  `dxfs` are never compacted (§4.4): the remaining oracle-11 diff is a
  `dxf`-side `numFmt` id only — a barrier `dxf` op never joins the noise,
  so the same `dxf` op in F and L can still take different ids when F's
  noise consumed ids first, while the cell side (`numFmts` and `cellXfs`
  bytes) agrees.
- **Style derivation base for s-less cells (J0, oracle 1 seed `14c6073e…`,
  owner decisions 2026-11-30 and 2026-12-01; rewritten in PR #182 round 1).**
  Three rules.
  1. A value write that *creates* a cell (a setter or `write_cells`, with no
     style of its own) writes the row's or column's default as `s`
     (`missing_cell_style`: the row's `s` under `customFormat`, else the
     covering `col/@style`); a default of 0 writes nothing. Like Excel and
     ExcelJS. The rule lives in `plan_cell_writes`, so the Journal's
     sequential and shadow sides, which share the planner, agree. An
     explicit style (`set_style_index`, a patch, a styled `write_cells`)
     is applied as before, and a write to an existing cell never changes
     its `s`.
  2. An existing cell without `s` shows xf 0 (as Excel does), for reads
     (`effective_cell_style_index`, `cell_font`, `cell_fill`,
     `number_format` and the rest) and for the base of a preserving op
     (`EnsureDate`, a patch).
  3. The row/column default is read only when no cell element exists (a
     missing cell reads as missing, and a preserving op that creates it
     starts from the default).
  This reverts the incidental change `e9b7138d` made to
  `registry_cell_state`. Oracle 1's fixed case "`set_number(5)` then
  `set_datetime(d)` gives numFmt 14 with the default font" now holds only
  where the row or column has no default: under a default, `set_number`
  already wrote it as `s`, so `set_datetime` keeps the default's font (the
  oracle compares the sequential side with the shadow, which agree).
  Covered by `fixed_46` to `fixed_50` and the M4/M4b/M1 integration tests;
  the wasm ExcelJS/SheetJS compatibility layer follows the same rules
  (tests restored to read the row/column style for cells created after it).
  The read-API change is public; the wasm adapters inherit it with no code
  change. `reset_merge_follower_styles` also treats an existing s-less
  follower as xf 0 (PR #182 round 1, M2).
- **J1a Commit under (A′) (owner decisions 2026-12-01).** (a) The Journal
  has no call that supplies a cache (`set_formula_with_result`,
  `set_array_formula_with_result`, `set_table_column_total_with_result`, …):
  such a call is `Unsupported` in J1, as P7 is. `finish_calc`'s `cached` is
  therefore always empty (`debug_assert!` in `calc_inputs`), which settles
  the open question above: R2 restores a formula whose state equals its
  snapshot's and the snapshot's cache **stays** (`set_number` then the
  same-text `set_formula` leaves the Base's `<v>`; with a changed input
  `finish_calc` strips it, as it strips any dependent). The oracle-1 fixed
  case for it is J1b's; J1a's test is
  `set_number_then_the_same_set_formula_keeps_the_snapshot_cache`.
  (b) J1 ships under Q7 (A′): the save serializes the shadow, then reopens
  it from the output (`open_shadow(output)`), so the shadow's parse source,
  spans and census are the new Base's; C6 replaces the reopen later. The
  save cost against sequential `to_bytes` is reported (oracle 10), not a
  gate. (c) `set_calc_policy` is `Unsupported` in the J1 Journal; manual mode
  is read from the Base's `calcPr` at `finish_calc`. (d) The shadow runs
  `CalcPolicy::Deferred`; R3's seeds are tracked at append: `content_seq` is
  the seq of the last content write while the cell's content differs from
  its snapshot **as P compares it** (`state::p_content`: storage is not a
  type, a shared member's text is expanded from its master at that time,
  group attributes ignored, caches and phonetics not compared), cleared by a
  full or content restore; `style_seqs` holds the seqs of style writes made
  while `style_sensitive()` was true when the call was appended (judged
  before the call applies, as the sequential plan does) and is cleared by a
  full restore. A style seed is passed when the cell still differs.
  `formula_set_changed` is a seed whose formula-ness differs from its
  snapshot's. (e) After a save the log, the key index and the snapshots are
  emptied and the commit mark is the last `seq`; echo records are J1d's.
  An empty log returns the Base bytes; a log of R1-skipped ops goes through
  the steps and (oracle 5) yields the Base bytes too.
- **Canonical attribute order (J1e-1 / J1e-2, oracle 11; PR #217).** Oracle 11
  requires byte-identical outputs for histories with equal final state, but an
  attribute's position followed the op that set it first. At save, exactly
  these nodes are written with attributes in schema (XSD) order:
  (a) surviving session `xf` (`CT_Xf`: `numFmtId fontId fillId borderId xfId
  quotePrefix pivotButton applyNumberFormat applyFont applyFill applyBorder
  applyAlignment applyProtection`) and session `numFmt` (`numFmtId
  formatCode`), by `compact_styles` (C4/R4); (b) changed cells' `c`
  (`CT_Cell`: `r s t cm vm ph`), by `canonicalize_cells` (C7); (c) rows and
  cols whose own tag is dirty (created, attribute edited, or a self-closing
  Base node that gained a child, which is re-rendered anyway), by
  `canonicalize_rows_cols` (`CT_Row`: `r spans s customFormat ht hidden
  customHeight outlineLevel collapsed thickTop thickBot ph`; `CT_Col`: `min
  max width style hidden bestFit customWidth phonetic outlineLevel
  collapsed`). The registry reuses an `xf` by its rendered bytes, so two
  entries that differ only in attribute order can both exist; `compact_styles`
  merges survivors that are equal once their attributes are in canonical
  order into the first-referenced one and rewrites the sheets' `s` to it.
  A surviving session `xf` that equals a Base `xf` (same attributes in any
  order, same children) maps to the Base's lowest equal number and its
  session entry is dropped (the Base's bytes do not change). Fonts, fills and
  borders are built from content in one attribute order and have no such
  freedom. The reorder moves the existing attribute entries as parsed
  (`LensMut::sort_attrs_by_key`, a new ooxml-core method that no existing
  path calls), so it cannot fail or panic and values such as `&#1;` are not
  re-checked. A node the session touched (a changed cell, a row or col with
  a dirty own tag, a surviving session `xf`/`numFmt`) is ordered by one rule:
  with no Base counterpart, or with an attribute set or values that differ
  from the Base node's, in schema order, the schema attributes first and then
  every other attribute (unknown, extension, namespaced such as
  `x14ac:dyDescent`) by namespace URI
  then local name; with the same attribute set and values as the Base node
  (an attribute removed and set again, a row that only gained or lost
  children), in the Base open tag's order, so the tag is byte-identical to
  the Base's. A Base node whose open tag cannot be read is left as it is.
  Base items, Base cells and untouched Base rows/cols keep
  their bytes, so locality holds. Known limit: a tag that core re-renders
  writes a non-Char attribute value (`&#1;` in the input) as the raw
  character, as it did before this note. Not covered: other elements that
  Row/Cols or cell ops touch, and rows shifted by structural ops (J2 must say
  whether a shifted Base row counts as changed). Implemented in ooxml-xlsx
  plus that one additive ooxml-core method; Layer 2's default rendering (docx,
  pptx) is unchanged.
- **J1d: echo View and F12 reads (PR #248).** (a) An echo ends per style
  group (§4.3): a later write to one group does not end the echo of another.
  The echo records, their key index and the raw inputs are cleared at save
  (§10.1's "echo survives save" is J3a's). (b) A barrier op is not
  echoed. It ends the `Content` echo of a cell whose state it changed (for
  example `merge_clearing`, or `add_table` over a header cell); a cell it did
  not change keeps its echo. (c) View reads (`echo`, `style_index`,
  `resolved_style`, `dimension`) refuse a Broken Journal and settle a stale
  shadow first, as `read_normalized` does; a sheet index out of range is
  `Op(NoSuchSheet)`, not a panic. (d) A session `xf` index reads as `Session`
  until saved, never as a number; a session style equal to a Base `xf` reads
  as `Base(i)`, consistent with the save-time dedup.
- **J2a: row and column structural ops in the Journal (no calc).** The four ops
  (`insert_rows`, `delete_rows`, `insert_cols`, `delete_cols`) are logged as
  `Op::Structural { sheet, step: StepMap, fresh }`, with `fresh` the one `New` run
  the op drew from the counter; a replay starts from the id maps of the commit
  mark (kept in the Journal, replaced at every save: ids keep their names) and
  re-applies each op with its own logged ids, so the counter is never drawn in a
  replay. The shadow's ADR-0018 operation validates and applies the op (a refusal
  is `Op(..)` and changes nothing, the counter included: ids are drawn after
  acceptance); the vectors take the step map; no step map touches formula text.
  The epoch is one counter for the workbook (`born` is the epoch the payload is
  written in, so a structural op is born before its own bump); a save resets it to 0.
  **Every** structural op closes every open snapshot of the workbook. The carried
  marks are a separate map `Journal.carried`
  (`Carry { content_seq, base_formula, style_seq, base_s }`: the seq of the last
  content write while the content differed, whether the Base cell was a formula,
  the seq of the last sensitive-at-append style write while the cell differed, and
  the Base's `s` or `None` for a missing Base cell, which the net style rule compares against), not a field of
  `Tracked`: a closed cell has no snapshot. A closed cell that
  differed keeps (or gets) a mark with the seq of its last content write; a restore
  in a later epoch does not clear it; a save clears all. Carried cells are in
  `changed_by_sheet` (so in `dimension` and C7) and in `calc_inputs` as content
  seeds when they carry a content mark. `dead_fx_changed` records, before the op
  runs, whether a cell the op kills (the deleted band, or the lines an insert
  pushes off) had a formula-ness different from the Base's; `calc_inputs` ORs it
  into `formula_set_changed`. `input_of` returns `StaleHandle { id }` for an id not
  on its axis (a killed row or column, or a sheet). Tombstones (`Journal.dead`) are
  kept for the oracle and for J3's compaction. The table row/column ops stay
  `Unsupported` (owner decision; reasons reworded). Left for later slices:
  `StructuralCalc` and its save conditions (J2b: `nothing_written` in `commit.rs`
  must count a structural op, and the hook in `accept_structural` reads
  `take_structural_calc()` before the vectors move), echo ends by id death and by a
  rewritten session formula (J2d), sheet ops (J2c), splice (J2d).
- **C3c: the structural part of C3 (J2 slice 1).** (a) `Workbook::take_structural_calc()
  -> Option<StructuralCalc>` (`pub(crate)`) hands back the record of the last successful
  structural op (the four row/column ops, `add_sheet`, `add_chart_sheet`, `move_sheet`, `rename_sheet`,
  `delete_sheet*`), under every policy; the public `StructuralEditReport` is unchanged. A
  refused call, a no-op call (`move_sheet(i, i)`, a rename to the same name) and the next
  structural call all leave `None`. Table renames call the same `invalidate` and record
  nothing. (b) `strips` are `(sheet, cell)` in the coordinates **before** the op (sheet
  indices included; `delete_sheet` leaves out the deleted sheet's own cells); the Journal maps
  them to ids with the vectors from before the op. Under plain `KeepStaleCaches` (no
  `validate_strips`) no strip is planned, so `strips` is empty there. `needs_full_calc` is the
  raw condition (any dependent formula, cached or not; ADR-0018 §3.7, ADR-0009 §12); manual
  mode and an already-set flag are applied at the save. `removes_calc_chain` is "a formula
  cell moved or deleted" for row/column ops and always true for `delete_sheet`.
  `sst_cells_removed` counts the `t="s"` cells the op deleted (the cells of a deleted sheet;
  the grid's deleted cells), not the cells a strip cleared: C4a counts directly, so round 7's
  `mutant_no_sst_removed` is "not applicable (C4a counts directly)". (c) Under `Deferred`
  every structural op runs `plan_strip` for validity (and for the record) and applies
  nothing, so it refuses exactly where the sequential op does; `edit_grid` and `invalidate`
  planned only under `StripDependentCaches` before. (d) `CalcInputs` gains `structural`,
  `structural_full_calc` and `structural_chain` (set with `with_structural`; `new` is
  unchanged), consumed by `plan_calc_strips`, `would_strip` and the new
  `finish_calc_with(&inputs, formula_set_changed)` (`finish_calc` calls it). `structural` is
  the live recorded cells in current coordinates: a cell holding a formula is a strip
  candidate (the strip test keeps those with a cache), and a recorded cell with no formula
  takes its covering anchors' result ranges (array and spill results). After
  `finish_calc_with` the output equals the sequential op's, bytes included (tests: the 14
  ops over 14 oracle and POI fixtures, row/column ops on the second sheet included).
  (e) Round 1, M1: each `structural` entry is `(sheet, cell, seq)` with the append seq of the
  op that recorded it, and joins the strip-later rule of R3: a `cached` cell is excluded from
  the strip only if no structural op that strips it (the formula at the entry, or the anchor
  covering a recorded result cell) came after its cached write. One rule for `finish_calc_with`,
  `pending_strips` and `would_strip`. Both orders are fixed cases. (f) Round 1, m1: under
  `Deferred` the planned strip's `t="s"` count still forces the shared-string read the sequential
  op makes, so an unreadable part refuses under both policies. (g) The caller must take the
  record after every structural op (last-record semantics).
- **J3a: echo records and the rest of §10.1 (oracle 7).** (a) A save leaves an
  `EchoRecord { seq, api, value }` for each key whose echo is live, holding an
  owned value for that key (the key's `write_cells` item, not the whole call);
  an ended echo is dropped, an older record whose echo is still live is carried
  over. After a save the key index is seeded from the records (one `seq` per
  key, no ends), so a later write or end finds the record's `seq` like any
  other, and a replay seeds it the same way (records change only at a save, so
  no copy of them is kept in the commit-mark maps). An echo whose `seq` is at or
  below the commit mark reads its record. (b) §6.1's "for the session formula
  ops since the commit mark" is corrected (owner decision, 2026-12-02): a
  structural op that rewrites a formula's text ends the echo of a **record**
  too, since a record's formula is the text the Base holds. (c) A save clears
  the tombstones `dead` and `dead_sheets` (the vectors and the counter keep ids
  unissued). (d) Oracle 7 is generated over `case_s` and `structural_case_s`
  (`OOXML_J3_CASES`, 256 in CI): two saves are byte-equal, every echo live
  before the save reads the same after it, after the second save and after a
  replay, and every key resolves to the same index. Mutants:
  `FoldOriginsAtCompaction`, `SaveKeepsEndedRecord`, `ReplayDropsRecords`.
- **J3d: `truncate_fast` (§10.3, oracle 14).** (a) `truncate(seq)` takes the fast path
  itself; there is no second public entry. Eligibility is **judged at append** and kept
  with the logged op (`Fast { eligible, style_sensitive, cells }`): one cell of a plain
  keyed call (`OpKind::Cell` except a dynamic formula, or a `write_cells` of one cell), no
  staged header rename, no shared-group or array cell (so no hand-off), a snapshot taken;
  or a call R1 skipped (nothing to undo). Structural, sheet, splice, barrier, row and column
  property ops and multi-cell calls are never eligible. The cut replays when any cut op, or
  any kept op it would apply again, is not eligible, or when a cut cell has no tracked
  snapshot. (b) `Tracked` gains `since`, the seq of the op that took the snapshot. For each
  cell a cut op touched: `restore_cell` to the snapshot; the tracked entry goes when
  `since > seq`, else its marks are reset and the kept ops of the cell from `since` on are
  applied again through `accept` and `r2` in `seq` order (their keys are already in the
  index, so `push_key` is quiet meanwhile; R3's style seeds use the sensitivity recorded at
  append, not the workbook's now). The cut ops' keys are popped from the key index, ends and
  raw input are cut as in the replay path, and the records are untouched (a save is the only
  thing that changes them), so the echoes are restored exactly as a replay restores them.
  (c) A failure inside the fast path (an `Err`, a poisoned shadow, a kept op deciding
  differently) falls back to replay, never breaks the Journal; a panic leaves the stale mark
  and the next call replays. (d) Shared strings added by a fast cut can remain until the
  save's R4 drops them. Oracle 14 compares shared strings and styles through output bytes
  (designer decision 8); the census, the row indexes, `tracked`, the key index and the ends
  are compared directly. Style growth makes a cut replay as described in (g). (e) Oracle 14 is generated over `case_s` and
  `structural_case_s` (`OOXML_J3_CASES`; 256 in CI, 2,000 by hand): fast and replay agree,
  then the cut ops are taken again on both and the results, the states and the saves agree.
  Mutants: `FastKeepsKeys`, `FastKeepsEnds`, `FastSkipsOneRestore`, `FastSkipsReapply`,
  `FastKeepsTracked`, `FastNoGenerationBump`, `FastTakesIneligible`, `FastNoFallback`
  (`the_fast_path_mutants_are_killed`). (f) *Round 1 (PR #302, M1/M2/M3).* The cells are
  restored **newest snapshot first** (a snapshot sees the ancestors the writes before it
  left dirty or created; restoring the older ones last lets an ancestor go clean), and
  `restore_cell` drops an empty session row only when its own snapshot saw no row. Oracle 14
  also saves right after the cut, on Journals of their own (the further-ops phase still
  runs on unsaved ones), compares each sheet part's dirty flag and the whole row index, and
  runs over a ragged Base (single quotes, `<sheetData />`, empty rows) with a keyed-ops
  generator. Mutants `FastRestoresOldestFirst` (M1) and `Hook::DropSeenRow` (M2), killed by
  `oracle14_kills_the_m1_and_m2_mutants` and the fixed cases
  `m1_two_cells_in_one_empty_container_leave_nothing_dirty`,
  `m2_a_row_a_snapshot_saw_stays`. The reviewer's random comparison is kept as the ignored
  `random_cuts_agree_with_replay`. (g) *Style registry growth (owner decision 2026-12-03,
  PR #302 question 1; settles m2 and m3).* A cut that **grew a style table** replays. `Fast`
  gains `grew_styles`, judged at append and stored with the logged op. The mark compares
  the registry's table sizes before and after the call (`Styles::growth_mark`: numFmts,
  fonts, fills, borders, cellXfs, dxfs and the codes a `dxf` took). SST growth is not
  observable through an op and is not included. Replay runs the same marking logic
  without replacing the append-time mark in the log. The fast path defensively falls
  back if re-applying a kept op grows a table. The reviewer found no normal input that
  reaches this case. Rejected alternative: restoring the table lengths after a
  fast cut (needs a registry truncate with reverse lookups, `@count` and dirty flags; the
  existing `compact_styles` walks every cell). Oracle 14's further-ops phase no longer
  stops at a raw `StyleIndex`. Mutants: `FastNoGrowthMark` (killed by
  `a_cut_that_created_an_xf_replays_and_its_index_is_refused_alike`, via
  `the_growth_mark_mutants_are_killed`); `OnlyCellXfsMark` is killed by a workbook whose
  missing fills table must be populated even though the write reuses an existing xf
  (`a_cell_xfs_only_mark_misses_reserved_fill_growth`). The oracle counts successful
  immediate save comparisons, including those that took the fast path. Its random probe
  compares errors as well as successful save bytes. Before #324, the first keyed write after a
  structural op could rebuild the style registry even for a value-only write. The round 2
  release probe measured 101 ms versus 5.5 ms without the growth mark on a 10,000-row
  sheet, recording a separate performance follow-up. In #324, the actual cell write plan
  identifies calls that can install style changes. Those calls compare all seven
  counts from the active registry. Value-only plans leave the registry lazy.
  The fast path checks the growth result of every re-applied call and still
  replays on growth, without replacing the original logged marks.
  A later style write or save may still activate the style registry, and
  shared-string writes retain their separate registry activation.
- **J3e-b: truncate and echo-record follow-ups (2026-12-03).** Text fixes and tests; no
  product change. (a) §10.3 said the shadow is "marked stale (rebuilt by replay on the next
  read or append)". That was the draft's lazy plan. J3b made the replay **eager**
  (designer decision 2, 2026-12-02): `truncate` returns only when the shadow is rebuilt, so
  a replay failure reaches the caller of `truncate` and the Journal is `Broken { at }` with
  `at` the commit mark, recoverable by `truncate(at)`. §10.3 now says so. (b) §12's table
  lacked `TruncatePastEnd { seq, last }` (owner decision 3, 2026-12-02) and the broken
  Journal's rule for `truncate`; both are added (`TruncateInsideCall` was there; it is not
  reachable until a flush exists, `call_end(seq) = seq`). (c) New tests: `cut_everywhere`
  asserts that every call is accepted and that the sheet ops' calc records are dropped
  (PR #284 round 2b m1); an echo record keeps the `api` of its call through a save, a
  second save and a replay (PR #285 round 2 m1); the style growth mark after a panicked, a
  failed and a refused call and after a replay (a value-only cut stays fast, a cut of a
  growing call replays); and a fast path whose replay also fails leaves the Journal
  broken, refused with `Broken { at }` above the mark and recovered by `truncate(at)`
  (PR #302 round 2, unverified points). The J3 mutant ledger is in
  `tests/ledger_j3.rs`.
- **J3 acceptance (J3e-c, 2026-12-05).** (a) *Runs* (release, `--all-features`, by hand, one
  run each of one build of the merged tree `967c74aa` plus this PR's test-only changes; all
  14 processes ran at once on a shared 32-core host whose load average was 4.7 at the start,
  about 15 at the peak and 5.7 at the end, so the durations are upper bounds). Oracle 7
  (`OOXML_J3_CASES=20000`): keyed generator 569 s, structural generator 346 s, no failure.
  Oracle 8 (`oracle8_20k`, `oracle8_structural_20k`): 594 s and 418 s, no failure. Oracle 13
  (`OOXML_J3C_CASES=20000`): over oracle 1's generator 606 s, over the structural generator
  485 s, no failure. Oracle 14: the first 20,000-case runs (8f04533c) still had the skip of the
  #430 `ArrayResultCell`/`TableRange` difference, which was removed afterwards (ee32e5d9), so they
  are superseded: on the head after PR #513 round 1 (`OOXML_J3_CASES=20000`, no skip) keyed
  1,004 s, structural 662 s and the ragged-Base generator `oracle14_ragged_2k` at 20,000, 274 s
  (ran together with the 2,000-case checks below, load 15.7 at the start and 6.3 at the end), no
  failure. J2 again on the
  merged tree (the J2e measurements predate #285 and #294): oracle 1 over `case_s`, which draws
  structural and sheet ops (`oracle1_20k`, 966 s), over the structural generator
  (`oracle1_with_structural_ops`, 796 s) and over the style-sensitive workbook
  (`oracle1_sensitive_20k`, 1,036 s) pass; oracle 11 across structural ops
  (`history_across_structural_20k`): 19,999 compared, 1 skipped (variant 4's group-storage
  refusal), 13,918 byte-asserted, 6,081 P-only of which 4,149 byte-equal, 54,546 blocks closed in
  one epoch, 4,772 spanning, 29,512 accepted structural ops, cases by variant
  5,955 / 5,912 / 5,939 / 2,193, 197 s, no failure. Re-run on `24c534d4` with the scoped `dimension` bound (its record now lists the sheets of the logged structural ops and splices): 19,999 compared, 1 skipped, 13,889 byte-asserted, 6,110 P-only, 190 s, no failure. **One failure, since resolved:** oracle 1 with chart sheets
  (`oracle1_with_chart_sheets`) failed after 4,064 cases (213 s) with `sequential side: [cache/deps]
  cache: Sheet2!A1 keeps a <v> but Sheet1!C2 changed in content`, on the *sequential* side after a
  dynamic-array spill: #464, seed `f0f196839cf7d14a5bdbce94614f3309ed313f385956fe86638d50835a44a8cf`
  (a 15-op `Group` case that starts with a chart sheet and ends with `SEQUENCE(3)` in `A4` and a
  `TwoHalf`). Fixed by PR #515 (see "A shared-formula hand-off master is not a style seed"), which
  commits the seed; on `24c534d4` (main with #515) `oracle1_with_chart_sheets` (`OOXML_J2B_CASES=20000`) passed 20,000 cases in 1,374 s, no failure (host load average 63 at the start, 32 at the end). The chart-sheet draw of the structural generator
  (`oracle1_with_structural_chart_sheets`) has the body and generator of
  `oracle1_with_structural_ops` (the test name only says that the structural generator draws
  chart sheets among its sheet ops); it was run on its own at 20,000 as well, 786 s, no failure.
  Environment of every oracle 1 run: `OOXML_J1_CASES=20000` (`oracle1_20k`,
  `oracle1_sensitive_20k`), `OOXML_J2B_CASES=20000` (`oracle1_with_structural_ops`,
  `oracle1_with_chart_sheets`, `oracle1_with_structural_chart_sheets`), with `OOXML_J2_CASES`,
  `OOXML_J3_CASES` and `OOXML_J3C_CASES` also 20000 in the same environment (read by other tests
  only). Oracle 1's predicate on `dimension` now also bounds the *upper* extent
  of a sheet with changed cells (PR #510 nit): the range may not exceed the Base's grown by the
  changed set, the cells that differ and the cells the epochs carried (not checked on a
  sheet a structural op ran on, `structural_sheets`, nor on a sheet a sheet op affected; PR #513
  round 1 m3: it was first skipped for every sheet of a case with a structural op); the mutant
  that widens every grown range by one column fails four generated oracle 1 tests, structural
  and chart-sheet ones included, and oracle 1 (`sequential_equals_shadow`,
  `oracle1_with_structural_ops`, `oracle1_with_chart_sheets`) passes at 2,000 cases with the clause
  (the first 20,000-case oracle 1 runs above predate the scoping and held with the wider skip; the structural-chart-sheet run used it). (b) *Mutant
  ledger* (`tests/ledger_j3.rs`): 29 rows, 20 distinct killing tests, each run once, 0 survivors: the 14
  `TruncMutant` (`KeepsEndsAboveT` is synthetic, see below), `Hook::DropSeenRow` and
  `Hook::OnlyCellXfsMark`, the four J3a `SaveMutant` rows, `NormMutant::OldCacheKey` through the real
  `truncate`, oracle 13's `NoReopen` and the dropped-L2-op switch, and the six oracle 13 `SaveMutant`s
  of J3e-a (`DirtyNonSheetParts`, `StaleCensusPosition`, `StaleGraphEdge`, `StaleSstLookup`,
  `StaleRemovedSheetIds`, `ReversedSheetIds`; PR #513 round 1 m2); the `LINES` tests
  (`replay_failure_breaks`, `a_panic_during_replay_leaves_the_journal_broken`) were run too (each asserts that it passes
  unmutated and fails with the switch). The ledger now also checks that the body of
  the named test names the mutant (PR #439 round 1 n2); it still does not run the test, so
  that the test really uses the switch is the test's own assertion, which is the limit of that check.
  Corrections of PR #439 round 1 (J3b/J3d notes): `KeepsEndsAboveT` is a *synthetic switch*, but the
  line it stands for is **not** an equivalent mutant: the replay path rebuilds `echo_ends`,
  the fast path does not, and `truncate`'s `echo_ends.retain` is the only line there that removes the
  ends of the cut ops (deleting it fails `a_cut_op_leaves_no_echo_end`, the fast-path mutant test and two
  oracle 14 tests). `calcs.split_off` is equivalent (only structural and sheet ops have calc records and
  they are never fast). Of the `broken = true` lines, `replay()`'s `mem::replace(&mut self.broken, true)`
  is the one that matters (a panic during the replay does not reach the `Err` arms; killed by
  `a_panic_during_replay_leaves_the_journal_broken`); the two in `rebuild()` and `recover()` are
  equivalent to it. The table of these lines is `ledger_j3::LINES`. (c) *Owner decisions that shaped J3*
  (2026-12-02): U8 is unblocked at J3b (it needs only `truncate(seq)` and `current_seq()`); a
  structural op that rewrites a formula's text ends pre-save echo records too; `truncate` past the
  last op is refused by `TruncatePastEnd { seq, last }` and changes nothing. Designer decisions: `next_seq`
  rolls back and the id counter never does; the replay on truncate is eager; a broken Journal accepts
  only `seq <= at`; records hold a value per key; tombstones are cleared at the save; the fast path's
  eligibility is judged at append; oracle 14 compares the census, indexes, `tracked` and keys directly and
  registries through output bytes; a failing fast path falls back to replay. 2026-12-03: the
  chart-cache difference after a net-zero edit is allowed (4), oracle 11 requires P equality only for noise
  that does not overlap a chart's sources or their precedents (5), `truncate_fast` replays when a
  cut op grew a style table (7), R3 compares the resolved XF and the allowance extends to an equivalent
  XF left in place (8, 9; see the first note). 2026-12-04: a converged PR is re-merged with main only
  when main's new changes touch the journal, a file the PR touches, generated code, codegen, the
  manifests or CI; J3e-c waited for the green main after the oracle 1 `dimension` fix (#510).
  (d) *Limits recorded* (PR #336 round 3, PR #322 round 5): the chart allowance
  (`chart_cache_allowed`) looks only at the `numCache` points of value series. Categories (`strRef` against
  `numRef`) and series-name `strCache` points also differ under owner decision 4, but the generators draw
  value series only (`Series::values`), so nothing generated reaches them; widening the allowance
  and drawing categories and names is left open. A chart sheet *inserted ahead of* its source sheet is not
  generated either (the generators append it, `position: n`), and the origin lookup
  (`range_origin`, by the model's position) is not tested for it. The note of owner decision 4
  now says it is extended by decision 9, and the negative case of
  `an_equivalent_xf_left_in_place_is_allowed_a_non_equivalent_one_is_not` uses a non-equivalent XF that
  changes `CELL("format")` (numFmt 14: `"D4"` instead of `"G"`). Oracle 11 across epochs
  still runs P alone on spanning cases (caches and `dimension` are not compared there; oracle 1's
  predicates cover them for single epochs: PR #270 round 1 m1). (e) *Remaining known differences and
  open issues.* #464 (resolved by PR #515); #442 (the cost of repeated resolved-XF
  comparisons in R3's `calc_inputs`; open, performance only); #430 (an `add_table` over an array result cell: closed; oracle 14's skip of exactly that
  `ArrayResultCell`/`TableRange` difference and its counter are removed in J3e-c, and oracle 1 and
  oracle 14 pass at 2,000 cases in release without it) and #454 (per-sheet loosening of the `dimension`
  clause; closed, with the `loosened_sheets` scope in oracle 1). The J1 differences
  stay (J1e-3; variant 4's group-storage refusals). C6 may proceed.
- **A shared-formula hand-off master is not a style seed (#464, PR #515).** The 20,000-case run of
  oracle 1 with chart sheets found a stale cache that the sequential workbook kept after a
  dynamic-array spill. Cause: a shared-group hand-off (a write over a group's master hands the group
  to a new master) was counted as a style seed by the Journal's `write_back` and by oracle 1's `Pair`.
  The hand-off rewrites only the new master's `f`, never its `s`, so it is not a style seed: R3 (C3a
  (c)) seeds only a style write ("only a style write seeds"), and a cell whose style is untouched has
  no style input to strip from. The hand-off master is a *content* change (its group text), judged by
  R3's content rule as before.
- **C6b: `rebase_after_save` in `ooxml-core` by the span walk (2026-12-07).** (a) *Choice.* The
  span walk is chosen over the reparse fallback. The fallback (C6a, PR #516) saves about 10%: save +
  rebase 5.46x (10k rows) / 5.49x (100k) of a sequential `to_bytes`, against save + reopen 6.05x /
  6.10x, because it reparses the one re-rendered sheet. The spike (PR #531) measured the walk at
  save + rebase 3.02x / 2.77x (2.30x / 2.00x without re-reading the Base counts, decision 1) and the
  second-session append at 32 / 168 us/op (reopen with #530: 84 / 463). C6b is the `ooxml-core`
  half; the xlsx half (derived state equal to a fresh open, `SavePolicy::Rebase`, oracles 12/13
  forced, the end-to-end measurement) is C6c. (b) *Designer decisions (2026-12-07).* 1.
  `base_sst_counts` is maintained incrementally from R4, not re-read per save (C6c). 2. A detached
  part (`stage_part`) is tested in C6b. 3. Deferred nodes are **declined**: a re-rendered tree that
  was parsed with `ParseOptions::defer` and had an element deferred makes `to_bytes_rebasable`
  return the ordinary bytes and `Err(RebaseDeclined)`; the caller falls back to the reopen (no
  product format defers; only a bench and core tests do). 4. The old source is released after the
  swap (repointed, not kept). (c) *API (`ooxml-core`).* `Package::to_bytes_rebasable(&self) ->
  Result<(Arc<[u8]>, Result<Rebase, RebaseDeclined>)>` writes the same bytes as `to_bytes` and
  records, per re-rendered tree, one entry per re-rendered node and text and one per copied clean
  subtree root (its new start; the rest of its spans move by that delta): about 20 bytes x (re-rendered
  nodes + clean roots), 2.5 MB at 100k rows, no per-node table. `Package::rebase_after_save(&mut self,
  Rebase) -> Result<()>` then makes the output the package's original (one allocation shared with the
  caller's bytes), every re-rendered tree's parse source with its spans, clears every dirty flag, count
  and attribute-spelling preference, repoints or copies every source-backed value so the old source is
  freed, makes replaced and detached parts ordinary entries, re-indexes the parts, re-reads the
  content types and package relationships from the output, forgets the session's removed names and
  relationship ids, recounts a tree's census, and gives each rebased tree a new identity (a same-part
  copy taken before is refused with `WrongDocument`). Parsed trees of clean parts are kept, but a tree
  the rebase does not walk (clean) still has its attribute-spelling preferences dropped (round 1, M1:
  `LensMut::preserve_attribute_spelling` sets one without dirtying the tree, and a reopen has none).
  Atomicity: recording is `&self`, and `rebase_after_save` checks the package id, the generation and
  each tree's source before it changes anything, so an `Err` (a stale rebase) leaves the package as
  it was; after the checks nothing can fail. `to_bytes_rebasable` returns `Err` only where `to_bytes`
  does (round 1, m1, the open question 1 of PR #533: a decline, not an `Err`, when a registry part
  of the output cannot be read, so the caller keeps its bytes and falls back to the reopen, which
  reports the same error). It also declines what a reopen of the output would refuse: parts that
  add up to more than `max_package_bytes` (m2, `PackageTooLarge`), a Strict package relationship, an
  output zip that does not match the parts (`RebaseDeclineReason` is `non_exhaustive`). Nothing in `serialize`, `write_node` or
  `Package::to_bytes` changed, so docx and pptx output is unchanged by construction; the new walker
  mirrors `write_node` and its output is compared with `serialize()` on every tree of the oracles.
  (d) *Verification.* The Q2 oracle at Layer 2 (4,000 + 2,000 random documents x 4 rounds: output ==
  `serialize()`; the rebased tree == a fresh parse, every span word, flag, count, census and
  `AlternateContent` hint; no value borrows the old source and its `Arc` is freed; the same further
  edits on the rebased and the reparsed tree serialize identically) and the package oracle (every
  fixture of the three formats x seeds x 3 rounds of tree edits, `set_part`, `stage_part`,
  `add_part`/`remove_part`; the rebased package equals one opened from the output in state, trees and
  the bytes of every later save). Hand mutants, each killed by a named test: the Layer 2 half by
  `rebase_equals_reparse` (`layer2_mutants_are_killed`); the package half by
  `package_rebase_equals_reopen_on_fixtures`, `removing_an_original_part_renumbers_the_zip_indexes`,
  `detached_replaced_and_added_parts_become_ordinary_parts_of_the_new_original`,
  `numbering_after_a_rebase_is_a_reopens`, `registries_are_read_from_the_output`,
  `a_stale_rebase_is_refused_and_changes_nothing` and
  `a_registry_plan_made_before_a_rebase_is_stale_after_it` (`package_mutants_are_killed`). Round 1 added
  `a_spelling_preference_on_a_clean_kept_part_does_not_survive_a_rebase` (and, at Layer 2,
  `a_spelling_preference_on_a_clean_tree_does_not_survive_a_rebase`),
  `an_unreadable_registry_part_declines_and_changes_nothing`,
  `an_output_over_max_package_bytes_is_declined_like_a_reopen_refuses_it` and
  `a_rebased_part_has_the_compression_of_the_output` (n1: a part held with a method the writer does
  not use; without `part.compression = compression` it keeps the old one), each with a mutant. (e) *Known
  divergences from a reopen* (bytes agree; the spike's findings ii and iii stay): an empty or
  adjacent text item made by a lens edit stays in the rebased tree where a reparse has one item or
  none; a CDATA value with `\r` keeps it. A copied subtree keeps its `AlternateContent` hint (only a
  re-rendered node's is made exact). (f) *Cost* (release, `measure_rebase_cost` in `xml/node/rebase/tests.rs`, one process = median of 3,
  run 3 times; a `large_workbook`-shaped sheet, 2,000 edited cells; Layer 2 only, no zip). 10,000
  rows: `serialize` 1.1-2.1 ms, `serialize_for_rebase` 6.2-6.7 ms, `apply_rebase` 4.9-5.1 ms, so
  recording + swap cost about +10 ms over a plain serialize. 100,000 rows: 4.8 / 52.4-53.5 /
  43.3-43.9 ms, about +92 ms; 33,642 / 125,712 records of 20 bytes (0.7 / 2.5 MB). The spike's
  figures were +2.7 / +70 ms: this walker is slower because it repoints every source-backed value
  (one `Arc` swap per attribute and text, so the old source is freed: decision 4), recounts the
  census and makes the output's `Arc<str>` (one copy of the part, 33 ms at 100k); the swap is
  memory-bound (about 20 ns per node of 2.3M). Against a sequential `to_bytes` (67 / 659 ms in the
  spike) that is +15% / +14%, so save + rebase is expected near 2.4x / 2.05x once the Base counts
  are no longer re-read (decision 1); C6c measures it end to end.
- **C6c: the xlsx rebase after a save, behind `SavePolicy` (2026-12-07).** (a) *API (`ooxml-xlsx`, crate-private).*
  `SavePolicy::{Reopen, Rebase}` on the Journal (default `Reopen`; `set_save_policy`; tests force `Rebase`
  with `OOXML_SAVE_POLICY=rebase`). `Workbook::to_bytes_rebasable` wraps `Package::to_bytes_rebasable`;
  `Workbook::rebase_after_save` makes the output the package's original and brings the derived state to a
  fresh open's. `Journal::save` under `Rebase` rebases in place and falls back to the reopen when the core
  declines (decision 3), when a part other than a sheet, the workbook part and its rels, `[Content_Types]`,
  the package rels, `styles` or `sharedStrings` was re-rendered, when the census has a block or a `bx`
  formula, or on any error while rebuilding (the poisoned shadow is replaced at the swap, never kept; an
  `Err` of the reopen is the save's `Err`, byte-identical Base and log). (b) *Derived state.* Kept, because
  the edits maintain it against a tree the rebase does not change: every parsed tree, each sheet's context
  and row index, the census of every sheet no edit removed or added an entry of (`Census::disturbed`),
  with `results_stripped` cleared (a scan reads false: the spike's finding), the registries (R4's
  `compact_sst` and `compact_styles` leave them a fresh activation of the output) and, while no census slice
  was scanned again, the dependency graph. Rebuilt from the output as at open: the sheet list, names, calc
  state and calcChain name, the census slice of a sheet an edit removed or added an entry of (a restored
  formula has a later id than the cells after it) or whose bytes were replaced, the shared-string cache when
  `sst` was re-rendered. Reset: comment, table and object bookkeeping, deleted sheet ids, the
  `style_sensitive` memo. Decision 1: the new Base's `sst` counts come from R4 (`sst_counts_after_compaction`:
  the registry's running `t="s"` count and the part's root), the style counts from the kept registry; no
  sheet is scanned. (c) *Verification.* `workbook::state_diff` compares every `Workbook` field (exhaustive
  destructuring) with a fresh open after each save in oracles 12 and 13, on all 58 committed xlsx fixtures
  and in the fixed cases; memos (graph, registries, `style_sensitive`) are compared against their
  activation. The style registry is refreshed after C7 (`refresh_styles_registry`), so the kept registry equals a scan of the output with no exception. Oracles 12 and 13
  with `Rebase` forced, 2,000 cases of each generator in release, and the whole journal suite with `Rebase`
  forced: 0 failures (the spike had 14). Mutants (each killed by a named test in `journal/tests/rebase.rs`):
  no rebase (`mutant_no_rebase_is_killed`), a re-rendered sheet skipped, a stale census entry, a kept dirty
  flag, the old package kept, a kept `results_stripped`, a disturbed sheet copied, a stale graph, a stale
  shared-string lookup, a stale `sst` count; the StrictPackage decline is
  `a_strict_package_relationship_declines_the_rebase_and_the_reopen_refuses`. (d) *Cost* (release, the §7.3
  fixture, 2,000 ops, median of 3, `measure::rebase_cost`): 10,000 rows, sequential `to_bytes` 68 ms; save,
  no rebase 2.17x; save + reopen 6.35x; **save + rebase 2.30x**; second-session append 33 us/op (reopen 85),
  second save 2.01x. 100,000 rows: 654 ms; 1.94x; 6.32x; **2.05x**; 178 us/op (reopen 458). The 2x target is
  met at 100k within noise and missed at 10k by what the save alone costs (2.17x without any rebase); the
  rebase adds 0.13x / 0.11x.
- **C6 (rebase after save) is the default (C6d, 2026-12-07).** (a) *Method.* A save leaves the shadow
  rebased onto the output by the **span walk** (C6b, `Package::rebase_after_save`; C6c, the xlsx derived
  state), not by the fallback. The fallback (C6a, PR #516: reparse the re-rendered parts, rebuild their
  census and indexes) was not enough: it reparses the one re-rendered sheet and saved about 10% (save +
  rebase 5.46x / 5.49x of a sequential `to_bytes` at 10k / 100k rows, against save + reopen 6.05x /
  6.10x), so the 2x target stayed out of reach; the walk records the output's spans while serializing
  and repoints the trees, which costs +10 ms / +92 ms. (b) *Default.* `SavePolicy::default()` is
  `Rebase`; `Reopen` stays selectable (`Journal::set_save_policy`, crate-private; tests use
  `OOXML_SAVE_POLICY=reopen|rebase` or the `rebase::policy` guard) as the escape hatch and as what a
  rebase falls back to. Q7 is **(A) by default**: the kept shadow is the product of the save, and
  **(A') is the fallback** for the saves the rebase cannot vouch for. (c) *Measured* (release, the §7.3
  fixture, 2,000 ops, median of 3 per run, 3 runs; `measure::rebase_cost`). 10,000 rows, sequential
  `to_bytes` 67.1-68.5 ms: save with no rebase 2.14-2.19x; save + reopen 6.02-6.34x; **save + rebase
  2.27-2.30x**; second-session append 34-36 us/op (reopen 83-84); second save 1.97-2.02x (reopen
  5.62-5.75x). 100,000 rows, 652-665 ms: 1.88-1.91x; 6.01-6.13x; **2.02-2.04x**; 163-177 us/op (reopen
  457-459); second save 1.97-1.99x (reopen 5.90-6.06x). The 2x target is met at 100k within noise and
  missed at 10k by the save itself (2.14-2.19x with no rebase at all): the rebase adds 0.11-0.13x.
  (d) *Designer decisions* (2026-12-07, C6b, unchanged): 1. `base_sst_counts` comes from R4, not a
  re-read per save. 2. A detached part (`stage_part`) is tested. 3. A deferred node makes the core
  decline and the save reopens. 4. The old source is released after the swap. (e) *Verification under
  the default.* The whole journal suite, default features and all features; oracles 12 and 13 (both
  generators) at 2,000 cases in release, under the default policy and under `Reopen`; oracles 1, 7, 8,
  11, 14 at their default counts; each in the same run as the mutants of C6c. The 2,000-case runs found
  two differences in what the tests compare, neither in an output: `state_diff` compared the lazily
  loaded `table_names` memo with a fresh open's (a save that changes nothing keeps the shadow and its
  memo: the missing side now loads it); and the structural test's "replay rebuilds the shadow" compared
  unsaved bytes, in which a registry kept active over a rebased save has already counted a string
  overwritten by a number in the `sst` `@count` where a replayed shadow's inactive registry leaves the
  Base's count until R4 (the saves agree; the check ignores that one attribute). It also found a
  save-side bug unrelated to the policy, present under `Reopen` too (see the follow-ups). (f) *Fallbacks
  to the reopen* (2,000 cases, release; test-only tally by reason): every one is "cannot vouch": a part
  the rebase does not know was re-rendered (the allowed set is the sheets, the workbook part and its
  rels, `[Content_Types]`, the package rels, `styles`, `sharedStrings`), or the census has a block or a
  `bx` formula. The core never declined, no `rebase_after_save` failed, no count could not be derived.
  Oracle 12: 893-948 of about 4,150 saves (22-23%) and 416 of 4,099 (10%) over the structural
  generator; oracle 13: 807 of 5,957 (13.5%) and 603 of 6,006 (10%). By part (the
  reviewer's probe, 300 cases of oracle 12, release): `xl/metadata.xml` from dynamic-array formulas (a content
  op, not a barrier) about 35%; the chart-sheet bundle about 25%; sheet rels for hyperlinks only about 19%;
  images about 8%; comments and vml about 6%; tables about 5%. (g) *Follow-ups.*
  1. Widen the allowed part set (`metadata.xml` is covered since C6e, below; the sheet rels (hyperlinks) are covered since C6g, and the comment parts since C6h, the table parts since C6i and the worksheets' drawings and media since C6j, below), then the chart-sheet
  bundle, images, comments and tables (each needs its derived state in `rebase.rs` and a `state_diff`
  field), if the fallback rate matters in use; today it costs the reopen's 6x on those saves only. 2. Python binding tests (U8 transactions) run in CI's `python` job.
  3. A save-side bug, not C6: oracle 12's default generator at 2,000 cases failed once with `dimension:
  sheet 0: no cell differs, yet "A1:B2" is not the Base's "A1:A2"` for `Case { fx: Oracle("A1:A2"),
  ops: [Style(Sheet2(0, 0), Font(false)), Barrier(Link { r: 8, kind: 0, text: 1 })] }`, under `Reopen`
  as well; the seed is not committed (it would turn every default run red) and is for its own issue.
  4. A second save-side bug, also under `Reopen`: oracle 1 over the structural generator failed once with
  `fullCalcOnLoad: true in the output, expected false` for `Case { fx: Position, ops: [Content(Grid(0, 3),
  Revert), Groups([(Earlier(0), Iso("2024-01-02T03:04:05.000Z"))])] }` (seed not committed, same reason). *Resolved (#537): not a product bug. The case writes a `t="d"` cell (`IsoDate`); P keeps such a cell's raw `t` and `v` (§4.4), so R3 seeds it, and the sequential path strips the `Everything` formulas and sets the flag too. The predicate's `Doc` dropped the raw value, read the cell as empty and expected no flag; `BaseCell` now carries it and the content comparison includes it. Fixed case in `oracle1.rs`.*
  5. The #516 and #531 drafts are superseded. 6. (M2, upgraded from m2; fixed in C6d) After a fast truncate back to the commit mark, the shadow was not
  a fresh open of the Base (a cell restore rewrote the `sst` `@count` from `refs`, the string cache kept the
  cut ops' items, the registry stayed active), and a save with an empty log kept it as it was. This was
  **not output-neutral** as m2 first said: the output was always the Base bytes (§7.2 step 1; §10.3), but the
  kept shadow could later disagree with a fresh open under `Reopen` too (reproduced: a string written then
  overwritten by a number, truncate to the mark, empty-log save: the string cache holds the session items).
  Fix: `Journal` records that a fast truncate restored the shadow (`shadow_restored`); an empty-log save
  replays the (empty) log, which is a fresh open of the Base, when the flag is set (a replay truncate and any
  re-rendering save clear it), then returns the Base bytes. Decided by §7.2 (an empty log saves the Base,
  and the shadow it keeps must be the Base's) and §10.3 (replay is the truncation; the fast path is a
  shortcut to it), not by loosening a comparison. Tests: `an_empty_log_save_after_a_truncate_to_the_mark_is_a_clean_base`
  (both policies, with and without a prior save, fast and replay, a string case and a structural case) and
  the mutant `EmptyLogKeepsRestoredShadow`. The public test `transaction_round_trip_restores_the_entry_state`
  that failed on PR CI was a separate flake: it built its two Journals from two `base()` calls, and
  `Workbook::new` stamps `docProps/core.xml` with the wall clock to the second (about 2.5% of runs); it now
  uses one Base.
- **C6e: the rebase covers `xl/metadata.xml` (2026-12-08).** (a) *Derived state that reads the part.* One
  thing: the census's `dynamic` flag of each formula entry, and the census block `UnknownCellMetadata`, are
  decided by a `cm` value against the part's `XLDAPR` blocks with `fDynamic="1"` (`dynamic_array_cms`, read in
  `formula_census`). Nothing else keeps a copy: the registries (strings, styles), the graph (it reads
  `FCell::dynamic`, which is the census's), the sheet indexes and contexts, the Journal's Base counts and the
  oracle predicates do not. The census now records the block set it was read against
  (`Census::dynamic_cms`, compared by `state_diff` as "census dynamic-array cm blocks"). (b) *Rule.*
  `xl/metadata.xml` joins the allowed set when it, or the workbook rels that name it, was re-rendered **and**
  every block in `Census::dynamic_cms` is still a dynamic-array block of the part as the output will hold it
  (a subset: the edits only append blocks; a block that was removed or collapsed, a part that does not
  parse, or a removed relationship declines, and the save reopens). Then each kept slice's `dynamic`
  flags are what a scan of the output reads, and a rescanned slice (a sheet an edit removed or added an entry
  of, such as the new anchor) reads the output's part, so the new block resolves. The part named by the
  workbook's first `sheetMetadata` relationship only (an orphan metadata part stays unvouched). After the
  rebase the census is rebuilt from the output as at open, so `dynamic_cms` is a fresh open's. (c) *Tests*
  (`journal/tests/rebase.rs`). `dynamic_arrays_across_saves_are_rebased`: a SEQUENCE spill, a second spill and
  a row insert, a session cut back to the commit mark (empty-log save), a last session, on a workbook with no
  metadata part and one with a block; every save is rebased, the outputs are `Reopen`'s, the white-box
  comparison with a fresh open stays strict (no new exception: one new compared field),
  oracle 13's `compare` agrees; `the_rebase_declines_a_metadata_part_that_drops_a_block_the_census_read`.
  Mutants, each killed by a named test: a stale cm index (the census keeps the old block set;
  `mutant_rebase_keeps_a_stale_cm_index_is_killed`), no metadata rebuild (a rescanned sheet reads `cm` against
  the old blocks; `mutant_rebase_skips_the_metadata_rebuild_is_killed`), and the check skipped
  (`mutant_rebase_skips_the_metadata_check_is_killed`). (d) *Fallbacks* (oracles 12 and 13, 2,000 cases of each
  generator, release, `PROPTEST_RNG_SEED=7`, same cases before and after; saves that fell back, of which
  re-rendered `xl/metadata.xml`): oracle 12 929 (351) -> 642 (0); 12 structural 402 (62) -> 348 (0); oracle 13
  795 (277) -> 557 (0); 13 structural 565 (96) -> 479 (0). Saves with other unvouched parts beside the
  metadata still fall back (the totals do not drop by the whole metadata count), and saves per run are unchanged.
  The breakdown of what remains, by part (test-only tally `unvouched_count`): the chart-sheet bundle, the sheet
  rels (hyperlinks), images, comments and tables. (e) *Cost* (release, the §7.3 fixture, 2,000 ops plus 20
  SEQUENCE writes, median of 3 per run, 3 runs; `measure::rebase_cost_dynamic`). 10,000 rows, sequential
  `to_bytes` 67-70 ms: save + reopen 6.0-6.3x; **save + rebase 6.1-6.5x before (it fell back) and
  3.1-3.2x now**; second session 54 us/op (reopen 98-103), second save 2.0x. 100,000 rows, 674-682 ms: save +
  reopen 6.1x; **save + rebase 5.95-6.13x before, 3.0x now**; second session 208-227 us/op, second save
  1.9-2.0x. The rebase of such a save costs about 0.8-0.9x more than one without dynamic arrays (2.3x / 2.05x):
  the sheet the new anchor disturbs is scanned again for its census.

- **J2d: splice, echo ends, oracle 11 across epochs.** (a) *Splice* is
  `OpKind::Splice { axis, at, delete, values }` (`values[i]`: the new line `i`'s
  `(index on the other axis, value)` pairs, values only: no styles or heights),
  logged as one `Op::Splice { sheet, steps }` under one `seq`; the steps are
  `Structural { step, fresh }` (delete, then insert, each as `accept_structural`
  runs it: one epoch each, so a splice of both bumps the epoch twice and is
  `born` before both) and `Write { cells, applied }` (one `write_cells` by id,
  through the ordinary accept and R2). A call with `delete = 0` and no values is
  logged with no steps. Replay runs the structural steps with their logged `fresh`
  runs and re-derives the writes' input from the log (`splice_input`). The
  sequential reference (`apply_seq`) is the same three calls. (b) *Atomicity:* a
  refusal of the first sub-step changes nothing; one of a later sub-step undoes
  the call by `recover` (replay from the commit-mark maps), then returns the
  refusal as `Op`; log, key index, `seq`, vectors, tombstones, echo ends,
  snapshots and shadow are as before, the id counter has only grown. (c) *Echo
  ends* (§6.1) are stored as the ending op's `seq` and rebuilt by replay: by id
  death (every key whose row, column or sheet-line id is in a dead run of the
  step: cell, row and column keys) and by a structural op after which the
  shadow's text of a session formula (a live `Content` echo from `set_formula`,
  `set_dynamic_formula`, a `*_with_format` formula, a `write_cells` or splice
  formula) differs from its text just before the op; a splice is one op, so the
  net text after both its steps is judged once (a delete and an insert that
  cancel leave the echo live; round 1, m1).
  The ends are computed in `accept_structural`, so every structural step (and
  J2c's sheet ops, which must call the same two hooks) ends them. `generation`
  needs no extra bump: every append and every replay already bumps it, and an
  end changes no calc input. (d) *Oracle 11 across epochs* (`tests/splice.rs`):
  noise is a block of two keyed ops on a Base constant cell, named by its Base
  ids, that F never writes and whose id survives F; F has row and column
  inserts and deletes and splices. A block whose change and write-back are in one
  epoch is byte-identical; a block that spans a structural op is P-equal (and
  byte-equal in 80 of 159 such cases in the 400-case run: 241 byte-asserted,
  159 P-only). Oracle 1's predicates by id are J2h's, the strips a structural
  op records are J2b's; this harness compares P, which excludes caches.
- **J2c: sheet ops in the Journal.** (a) `OpKind::Sheet(SheetCall)`: `Add` (`add_sheet`,
  `add_sheet_with_id`), `AddChart` (`add_chart_sheet`), `AddWorksheet` (always refused on an
  opened file, never logged), `Delete { mode: Lenient | Strict | AllowEmpty }`, `Rename`, `Move`
  (`OpInput::sheet` is the sheet moved). Logged as `Op::Sheet { call: SheetLogged, fresh }` with
  the sheet by `SheetId`; replay turns the id back into today's index and name. (b) *Ids:* a new
  sheet draws one `New` id for the sheet and one `New` run per axis (`[sheet, rows, cols]`, logged
  as `fresh`, reused by replay); rename and move keep the id; `delete_sheet` kills it
  (`Journal.dead_sheets`, part of the commit-mark maps; the sheet's vectors leave the maps). A
  logged op that names a dead sheet is `StaleHandle`, so a delete's own logged op is stale once it
  ran (replay resolves ops in order). (c) *Epoch:* every sheet op closes every open snapshot and
  bumps the one epoch counter; a no-op call (`move_sheet(i, i)`, a rename to the byte-identical name) runs the
  sequential validation and leaves no trace: not logged, no seq, no epoch, no marks (§9.2; round 1,
  m1; `append` returns the previous op's seq, 0 if none). A deleted sheet's cells whose formula-ness
  differs from the Base's set `dead_fx_changed`. (d) *Echo ends* call J2d's hooks: every key of a
  deleted sheet ends (`end_dead_sheet_echoes`), and `end_rewritten_echoes` runs for every sheet op.
  (e) *Records:* each op's `StructuralCalc` (`take_structural_calc`) is stored in `Journal.calcs`
  by `seq` as a `LoggedCalc` (strips named by id with the vectors from before the op; chain, full
  calc and `sst` count as recorded); a replay rebuilds them, a save clears them. `// TODO(J2b)`
  in `sheets.rs` marks the consumer: J2b applies them in `save_inner` and adds the row/column
  ops' records beside them. The round 8 m1 mutants are tests of the stored record. Sheet-op
  fixed cases (3-D ranges, calcChain, strict delete, rename) compare P with the sequential
  calls and the refusals byte for byte. Round 1, M1: `delete_sheet`'s registry plan leaves `sharedStrings.xml` detached (no original bytes), and R4's Base-node return (`reset_part`) refused it, so a save after a session string on a deleted sheet failed `Internal`; `compact_sst` now takes its ordinary compaction for a detached part (new `Package::is_detached`), which keeps `Err => byte-identical` and m1's semantics for attached parts. The strip and flag outputs are J2b's and oracle 1's.
- **J2b: structural ops in the Commit, oracle 1 with them (PR #268).**
  (a) *Records.* A row/column op's `StructuralCalc` is taken (`take_structural_calc`)
  in `accept_structural` before the vectors move, mapped to ids (`IdCalc`) and logged
  in the op (`Op::Structural.calc`, `SpliceStep::Structural.calc`: a splice logs one
  per structural sub-step); a sheet op's stays in `Journal.calcs` by seq (J2c). A
  replay re-derives them. (b) *Save.* `calc_inputs` maps the records' strips to live
  ids (a dead id is dropped), each with its op's seq, ORs `needs_full_calc` (raw;
  manual mode is `finish_calc_with`'s) and `removes_calc_chain`, and `finish_calc_with`
  runs when the log holds a structural record even with no seed (`nothing_written`
  counted none before). `dead_fx_changed` joins `formula_set_changed` as in J2a.
  Normalized reads pass the same records to `would_strip`. (c) *R4.* `sst_cells_removed`
  is summed and, in test builds, cross-checked at the save over a log that writes no
  cell (`t="s"` cells now = the Base's minus the sum); C4a still counts directly, so
  round 7's `mutant_no_sst_removed` is not applicable. (d) *Decision 7.* A Base row a
  structural op shifted differs from its Base open tag by `r` alone and is not changed
  for attribute order (`attr_rule_ignoring`): it keeps the Base's order; columns are
  unchanged. (e) *C5, C7.* The changed set already holds carried cells (J2a), so a
  cell written in an earlier epoch stays in `dimension` and is canonicalized by C7.
  (f) *Oracle 1.* `STRUCTURAL_OPS` is on; the Journal side's record is keyed by id
  (the changed set, targets and carried content marks through the test-id encoding),
  its calcChain and `fullCalcOnLoad` conditions are the Journal's own logged
  records (asserted equal to the sequential side's, and the sequential strips a
  subset of the logged ones). Two predicate rules were made explicit: a carried content
  mark seeds R3 though the cell is back at its Base (§4.4), so the `fullCalcOnLoad`
  predicate counts it among the content-changed cells; and a formula cell a structural
  op deletes is not a write that changed the formula-cell set (only a dead id whose
  last write changed its formula-ness is, `dead_fx_changed`), so it does not by
  itself set the flag; the sequential side's formula-set diff at a structural op is
  dropped for the same reason. The test-side model keeps the first 16,384 rows of a
  touched axis (the cost of 2^20 entries per op bounded the case count in a debug
  build). (g) *Tests and mutants* (`tests/structural_calc.rs`, `sheets.rs`):
  round 7 M3 `ChainKept`, round 8 M6 `StructuralStripsDropped` and `CalcDropped`
  (record not logged), `DeadMarkDropsFx`, round 7 m3 `C7SkipsCarried`,
  `NothingWrittenIgnoresStructural`, `Hook::ShiftedRowIsChanged`,
  `NormMutant::NoStructural`, and J2c's `SheetMutant::NoStrips` and
  `DeleteKeepsChain` now at the save; round 7 m2 is not applicable. J2d's
  `NoR2`-across-epochs kill holds with a structural op on another sheet (oracle 11's
  generator now draws them): a structural op on the noise cell's own sheet strips
  its dependents in both runs and hides the mutant there (round 1, m1).
  `DeadMarkDropsFx` and `C7SkipsCarried` are killed by fixed cases only (J2e records
  it). The generator's coverage floors for the
  keyed families run on a keyed-only case strategy; the structural generator has its
  own floor test.
- **J2e validation.** PR #278 closes chart-sheet acceptance once merged with
  green CI. Generated chart-sheet coverage remains a J3e follow-up. (a) *Runs* (release, `#[ignore]`d, by hand, one run each;
  these measurements predate #285 and #294;
  durations on a shared 32-core host with the workspace tests running beside the first):
  oracle 1 with structural ops and sheet ops (`oracle1_20k`, `OOXML_J1_CASES=20000`: P,
  both sides' predicates by id, the structural direction and the probe, the live Journal's
  save equal to a replay's, injected faults) 20,000 cases in 866 s, no failure (the run that first found the chart-sheet difference, (d), ran with chart sheets drawn; it was excluded from the generator before these runs);
  oracle 11 across structural ops, all four variants (`history_across_structural_20k`,
  `OOXML_J2_CASES=20000`, `tests/history/across.rs`): 19,998 cases compared and 2
  skipped (variant 4's group-storage refusal difference, as in J1g), 13,924 byte-asserted
  (every noise block inside one epoch; variants 1-3) and 6,074 P-only (a block spanning a
  structural op, or variant 4), 3,957 of those P-only cases also byte-equal; 55,370 blocks
  closed in one epoch, 4,752 spanning; 29,414 accepted structural ops and splices in F;
  cases by variant 5,893 / 5,858 / 6,001 / 2,246; 174 s, no failure. The same over the style-sensitive workbook (`oracle1_sensitive_20k`): 20,000 cases in 992 s, no failure.
  (b) *Harness changes.* Oracle 11's across-epochs harness names a noise cell by its Base id and finds
  its position when the block runs (the Journal's vectors answer; the test supplies no
  position), splits a block's change and write-back over F's ops, drops a cell F kills or
  touches (by `tracked` / `carried` / keys, first touch per F op), draws a formula cell's
  write-back only before F's first structural op (a structural op rewrites its Base text, so
  writing it back is no longer a write-back), and runs variant 2's `Pre` only where F's own run
  accepted the op. Oracle 4's allowed-diff walk is not run there (its expectation is
  computed by sequential calls, which have no structural family). Oracle 1's generator draws
  sheet ops (one in four of the structural slot): `add_sheet` (appended), `delete_sheet`
  of an appended sheet (all three modes) and `rename_sheet` of any sheet; sheet ops
  record their `StructuralCalc` on the sequential side, are compared by id like the
  row/column ops, and run in the probe. `Doc` compares formula text with sheet names put
  back (a rename rewrites text, not content). The dedicated #329 generator draws
  `move_sheet` with a Base sheet-id map. Base sheet deletion stays with J2c's fixed
  cases. PR #257 round 2 m1: oracle 4's
  `SHEET_RELS_MAY_APPEAR` is now one row per relationship `Type` of the family
  (`rels_may_appear`), with a negative test (an unrelated hyperlink relationship under an
  image op fails; the old row passes it). (c) *Ledger* (`tests/ledger.rs`, `ledger_j2.rs`).
  The J2 rows, each killed by the named fixed case unless it says otherwise:
  J2a `ReplayDraws` `mutant_a_replay_that_draws_ids_again_is_caught`; `NoCounterAdvance`
  `mutant_ids_issued_twice_are_caught`; `OwnSheetOnly` `mutant_closing_only_the_own_sheet_is_caught`
  and (sheet ops) `mutant_closing_only_the_own_sheet_misses_a_sheet_op`; `RestoreClearsCarried`
  `m3_round_8_f20_stays_in_the_dimension`; `StepMapOnText`
  `mutant_step_map_on_text_is_caught_by_replay`; `NoRecover`
  `mutant_a_shadow_kept_after_a_failure_is_caught`; `DropCarriedStyleSeeds`
  `m1_mutant_dropping_carried_style_seeds_is_caught`. C3c's record mutants (empty record,
  `needs_full_calc` dropped, `delete_sheet`'s `removes_calc_chain = false`)
  `record_matches_sequential_on_fixtures`, `uncached_formula_still_needs_full_calc`,
  `delete_sheet_removes_calc_chain`. J2b `ChainKept`
  `mutant_calc_chain_kept_after_a_moved_formula_is_killed`; `StructuralStripsDropped`
  `mutant_structural_strip_records_dropped_is_killed`; `CalcDropped`
  `mutant_unlogged_calc_is_killed`; `NothingWrittenIgnoresStructural`
  `mutant_nothing_written_ignoring_structural_is_killed`; `ShiftedRowIsChanged`
  `mutant_a_shifted_row_counted_as_changed_is_killed`; `NormMutant::NoStructural`
  `mutant_a_normalized_read_without_the_structural_records_is_killed`; `DeadMarkDropsFx`
  `mutant_dead_mark_drops_fx_is_killed` and `C7SkipsCarried`
  `mutant_c7_skipping_a_cell_restored_to_a_later_epoch_is_killed` (**fixed cases only**: 0 of
  1,600 cases of a write-then-structural generator and 0 of 400 of the general one). J2c `NoStrips`,
  `DeleteKeepsChain` `mutant_sheet_ops_without_strips_or_chain_removal_are_killed_at_the_save`;
  `ReuseDeadId` `mutant_a_dead_sheet_id_reused_is_caught`; `EchoKeptOnDelete`
  `mutant_an_echo_not_ended_on_sheet_deletion_is_caught`. J2d `PartWayKeepsSteps`,
  `EchoKeptOnDeath`, `EchoKeptOnRewrite`, `PerStepRewrite` (`tests/splice.rs`
  `mutant_part_way_refusal_keeping_a_step_is_killed`, `mutant_echo_kept_on_death_is_killed`,
  `mutant_echo_kept_on_text_rewrite_is_killed`, `mutant_per_step_rewrite_check_is_killed`);
  `NoR2` across epochs `mutant_r2_removed_is_killed_across_epochs`. Round 7 m2
  (`mutant_no_sst_removed`) is not applicable (C4a counts directly). *Generated cases*
  (`ledger_j2::the_generated_structural_cases_kill_these_mutants`, 400 cases each, by hand):
  `ChainKept` 145, `StructuralStripsDropped` 300, `NothingWrittenIgnoresStructural` 123,
  `CalcDropped` 316, `ReplayDraws` 2 (of 400); `NoR2` across structural ops is killed by
  oracle 11's generated cases (`the_generated_cases_catch_no_r2_across_structural_ops`);
  0 for `DeadMarkDropsFx`, `C7SkipsCarried`, `StepMapOnText`, `OwnSheetOnly`,
  `RestoreClearsCarried`, `DropCarriedStyleSeeds` (they are replay, snapshot and `dimension`
  checks that oracle 1's predicates do not make; fixed cases only). (d) *Remaining known
  differences.* A chart sheet added after a structural op built its `numCache` from cached
  `<v>`s that the sequential op stripped and the Deferred shadow had not, so P differed in
  `xl/charts/chartN.xml`; PR #278 closes this blocker (the chart reads the R3 inputs
  immediately before its operation; the owner decisions of 2026-12-03 are in the "J2e
  chart-sheet cache validation" note below), and
  `a_chart_sheet_after_a_structural_op_matches_the_sequential_call` is no longer
  `#[ignore]`d; the generator still leaves chart sheets out (`CHART_SHEETS`, J3e); the J1 differences
  (J1e-3; variant 4's group-storage refusals). (e) *Deferred to J3 and J4:* `truncate`
  and `truncate_fast` across an epoch (J3), the echo records' rest of §10.1, the id-addressing
  handles (`StaleHandle` callers, raw barrier coordinates by id; J4), Oracle 1 coverage
  of Base sheet deletion, and oracle 4 across structural ops. Move uses the sheet-id map
  described in the #329 note below.
- **J2e generated Move coverage (#329).** A dedicated Oracle 1 generator
  maps reordered worksheets to Base sheet IDs while keeping line IDs with
  their sheet. It checks the sequential workbook, Journal shadow and saved
  replay, including cache predicates and moves mixed with keyed and axis
  edits. The default is 64 cases. Increase `OOXML_ORACLE1_MOVE_CASES` for a
  longer run.
- **J2e chart-sheet cache validation (PR #278; closes the J2e chart-sheet blocker).** Under the R3
  rules, a chart sheet reads cells as of its operation's input prefix. One
  strip plan is shared by all series, categories and name reads. An invalid
  strip on a different sheet falls back to checking the referenced cells.
  Errors constructing the projection or validating a referenced strip are
  internal Journal failures. Existing chart definition refusals remain
  operation errors.
  A masked cache is never decoded, and the worksheet is not modified by
  this projection. A replay excludes structural records at or after the
  chart operation. The masking and prefix mutants are covered by
  `keyed_write_then_chart_sheet_masks_array_and_formula_cache_reads` and
  `chart_sheet_rebuild_masks_only_records_before_its_operation`. Sequential
  parity across normalized net-zero writes is not exact; the allowed difference
  and the oracle 11 rule for chart-input overlap follow.
  **Allowed difference (PR #278 M1, owner decision).** When an input (a
  value or a style seed) is written and reverted before the chart, the
  Journal's net rule (R3) keeps the Base caches while the sequential side
  stripped them at the first write. The chart's cache may then differ, but
  only where the sequential side has no point and the Journal's equals the
  Base cache of a cell whose content and inputs are back to Base (oracle 1's
  cache predicate, "Journal strips are a subset of sequential strips"). Whether
  a point is stale is judged at the time of AddChart, not on the final output:
  the Journal's chart parts equal, byte for byte, the chart a plain sequential
  `Workbook` builds when it opens `save(prefix)`, where `prefix` is a fresh
  Journal that ran exactly the ops before the chart (and whose own save is held
  to the sequential run by oracle 1's predicates). Against the real sequential
  run the difference is then only the points described next. The comparison is structural and strict: the only
  permitted difference is a `c:pt` of the exact form
  `<c:pt idx="i"><c:v>v</c:v></c:pt>` that the Journal's `numCache` has and the
  sequential one lacks; `ptCount`, `formatCode`, a point with another
  attribute or child, anything after the run of points, and every other byte of
  the chart are equal, and the `idx` of the points of each cache are strictly
  increasing on both sides, `idx` is written canonically (no `00`) and lies inside the referenced range. Tests (`journal/tests/sheets.rs`):
  `a_chart_after_an_input_written_and_reverted_may_keep_the_base_caches`,
  `a_chart_after_a_style_written_and_reverted_may_keep_the_base_caches`,
  `the_chart_allowance_is_exact` (the comparison rejects a value that is not the
  Base cache, an extra point, a changed sequential point, duplicate or reordered
  points, an extra `c:pt` attribute, trailing content, a changed `ptCount`, and
  any other chart difference),
  `the_stale_cache_mutant_fails_the_prefix_comparison` (the stale-cache mutant
  is rejected for an input not reverted, one put back only after the chart, a
  style input, and an unreverted style on a cell absent from the Base read by
  `CELL("format",B9)`),
  `a_write_straddling_the_chart_has_the_stated_caches_on_both_sides` and, for
  owner decision (2), `noise_straddling_a_chart_makes_f_and_l_differ_in_the_chart_only`
  (F and L differ in the chart part only; both caches are stated).
  **Owner decisions (2026-12-03).** (1) M1: the difference is allowed; R3's net
  semantics stay and the product is unchanged; the comparison accepts exactly the
  case above, **extended by owner decision 9 (2026-12-03, #319) to an equivalent XF
  left in place and not reverted** (post-acceptance note "Equivalent XF indices and R3
  style seeds"; test `an_equivalent_xf_left_in_place_is_allowed_a_non_equivalent_one_is_not`,
  whose negative side is a non-equivalent XF that changes `CELL("format")`). The ignored regression `chart_sheet_after_a_reverted_input_matches_sequential`
  became the passing allowance tests. (2) Oracle 11: P equality of F and L is
  required only for noise that does not overlap a chart's source cells or their
  precedents. The oracle 11 generator (`tests/history.rs`) does not draw chart
  sheets on this branch, so the rule is not generated here (to be assigned to
  J3e); overlapping noise is covered by the fixed-order test
  `noise_overlapping_a_chart_source_is_net_zero_in_both_outputs` (noise on a
  precedent and on a source cell, before and after the chart, written back to its
  Base content: F and L are equal in P).
- **J3e-a: stronger oracles (PR #336).** Oracle 13 compares every parsed part's dirty
  state, the whole census, dependency graph, shared-string reverse lookup, Base counts,
  `removed_sheet_ids` and the sheet-id vectors; oracle 1 draws chart sheets (with
  structural ops) and applies owner decisions 4 and 9 through one allowance. The chart
  allowance looks the Base cache up through the case's structural and sheet ops, so it
  stays exact after a row or column op (round 1 M1: after a chart sheet, neither side
  refreshes the chart's points on a structural op, and the Journal's extra point is the
  Base cache of the original cell).
- **J1 acceptance (J1g).** (a) *Runs* (release, `OOXML_J1_CASES=20000`,
  `#[ignore]`d, by hand): oracle 11 (history independence, all four variants,
  with oracle 4 and part-writing barrier ops in F) 20,000 cases in 155 s;
  oracle 1 with the save (`oracle1_20k`: P, both sides' predicates and the
  live Journal's save equal to a replay's, injected faults included)
  20,000 cases in 518 s. The same run over the style-sensitive workbook
  (`oracle1_sensitive_20k`) found one oracle-side question, (c). (b) *Found
  and fixed in J1g* (each has a regression test, a hand mutant where code
  changed): oracle 11's variant 4 ran noise on a shared member after F had
  written it (generator, fixed); variant 4's F and L can refuse differently
  because a sequential API refuses by group storage (`SharedFormulaMaster` for
  `merge_clearing` over a split group), so only a difference in that kind is counted and
  skipped, any other refusal difference fails (a known difference); a barrier op that wrote a shared group's master (a hyperlink's
  text over a hand-off master, `merge_clearing`, `add_table`) did not snapshot
  the new master, which was then rewritten outside the changed set (oracle 4
  caught it): `Journal::barrier_targets` now adds every member of a targeted
  master's group (a superset; unchanged members restore to themselves); and
  `calc_strip_deps` ran an empty content walk that returned the `Everything`
  formulas, so a style write on `E1 = CELL("format", A1)` stripped `E1`'s own
  cache (sequential keeps it): no content seed, no content walk. (c) *Style seeds are net:* a reverted style write is not a seed (§4.4,
  §7.1 R3). Oracle 1's Journal side therefore expects a strip only for the cells a
  sensitive style call targeted whose final resolved style differs from the Base's
  (`E1 = CELL("format", A1)` overwritten, `A1`'s font written and reverted, font
  again: the Journal keeps `C1`'s Base cache, which is right); the sequential side
  stripped at the first call, an allowed direction. Seed `4d9f914f…` is the
  regression test `a_reverted_style_write_is_not_a_style_seed`. (d) *Oracle 4* now judges the part-writing barrier ops: from the op list it
  allows, per kind of op, the parts it adds, changes and removes by name (notes:
  `xl/comments*`, `xl/drawings/vmlDrawing*`; images: `xl/media/`,
  `xl/drawings/drawing*`; tables: `xl/tables/`; threads: `xl/threadedComments/`,
  `xl/persons/`; their bytes are P's business), the `[Content_Types].xml` overrides and
  defaults by `PartName` and `Extension`, the sheet relationships (and, for a thread, the
  workbook's person relationship) by `Type`, and the sheet elements that point
  at them (`legacyDrawing`, `drawing`, `tableParts`, the sparkline `extLst/ext`),
  and the cells `add_table` writes; oracle 11's F draws them (a threaded-comment
  fixture included). (e) *View and save:* a generated check (oracle 1's
  generator, faults included) that `dimension` reads what the next save
  writes and that reading changes nothing. (f) *Oracle 10* (no gate), save
  cost under (A′) against a sequential `to_bytes` (2,000 ops, release): 10,000
  rows 67.7 ms sequential, 410.9 ms Journal (6.07x), 146.1 ms without the
  reopen (2.16x); 100,000 rows 672 ms, 4,127 ms (6.14x), 1,267 ms (1.88x). The
  reopen is the whole excess over the 2x target (the spike's 4.64x was lower
  than this build's); C6 removes it. (g) *Mutant ledger* (every switch is a
  `#[cfg(test)]` field of `Journal` or a thread-local hook in
  `mutant_hooks.rs`; `tests/ledger.rs`). A kill counts only when an oracle or a test assertion
  fails (a panic whose location is in the Journal tests or the p4 judge), not an internal
  `debug_assert!` of the code under test (round 1, M1):

  | # | Mutant (ADR source) | Switch | Caught by |
  | --- | --- | --- | --- |
  | 1 | R1 removed (§7.1; oracle 9) | `SaveMutant::NoR1` | `ledger::mutant_no_r1_is_killed` (oracle 5 white-box: a skipped op is not applied and leaves no dirty node) |
  | 2 | R1 judged before validation (round 5 F13) | `R1BeforeValidation` | `ledger::mutant_r1_before_validation_is_killed` (merge follower and array result cell, oracle 1 refusal equivalence) |
  | 3 | R1 (b) dropped: skip on shared/array cells (round 8 M1; `mutant_r1_skip_group`, `mutant_r1_group_cells`) | `R1SkipGroup` | **Equivalent in J1**: `ledger::mutant_r1_skip_group_is_equivalent_in_j1` (six fixed cases) and 0 of 1,500 generated cases tell it from the rule |
  | 4 | R1 skipping part of a `write_cells` (round 9 m5) | `R1AnyCell` | `ledger::mutant_r1_any_cell_is_killed` |
  | 5 | R1 (a) dropped: no-op on a missing cell whose `xf` equals the default (round 5 M1) | `R1MissingAsNoop` | `ledger::mutant_r1_missing_as_noop_is_killed` |
  | 6 | `dimension` grown by a skipped cell (§4.4 / C5) | `SkipGrowsDimension` | `ledger::mutant_skip_grows_dimension_is_killed` (oracle 1 dimension predicate) |
  | 7 | `dimension` grown by a restored cell (C5) | `DimensionByTracked` (also "dimension grown by the shadow's writes", C5: every cell the shadow wrote is tracked, so the mutant is the same code) | `commit::mutant_dimension_by_restored_cell_is_killed`, `saved::mutant_dimension_by_tracked_is_killed_by_the_dimension_predicate`, `history::mutant_dimension_by_restored_cell_is_killed`, `view::mutant_dimension_grown_by_a_restored_cell_is_killed` (and the View's generated check) |
  | 8 | R2 removed | `NoR2` | `history::mutant_r2_removed_is_killed` (oracle 11) |
  | 9 | `restore_cell` keeps the dirty flags (C2) | `Hook::KeepDirty` | `ledger::mutant_restore_keeps_dirty_flags_is_killed` |
  | 10 | `restore_cell` does not put back the derived state (round 8 M2) | `Hook::NoDerived` | `ledger::mutant_restore_without_derived_state_is_killed` (oracle 1's `has_cache` fixed case) |
  | 11 | R3 removed | `NoR3` | `commit::mutant_no_r3_is_killed`, `saved::mutant_no_r3_is_killed_by_the_cache_predicate` |
  | 12 | R3 subtracting the whole changed set (round 7 B1) | `R3SubtractChanged` | `ledger::mutant_r3_subtract_changed_set_is_killed` (`A1` 5, `set_font(C1)`: the style-only changed `C1` is a seed and an excluded written, cached cell, as revision 8 did; the full cache predicate fails `[cache/deps] C1 keeps a <v> but A1 changed`; no internal assertion is involved) |
  | 13 | R3 subtracting a hand-off's new master (round 9 M2) | `R3HandoffSeeded` | `ledger::mutant_r3_hand_off_new_master_seeded_is_killed` (strip subset); 17 of 1,500 generated cases |
  | 14 | R3 seeded by raw equality (`adr_r3_seed_raw`) | `R3SeedRaw` | `ledger::mutant_r3_seed_raw_is_killed` (`fullCalcOnLoad` predicate); 25 of 1,500 generated cases |
  | 15 | A cell a style patch created counts as content (`adr_missing_is_content`) | `R3MissingIsContent` | `ledger::mutant_r3_missing_is_content_is_killed` (strip subset, `set_font` on missing `B!A7`) |
  | 16 | R3's strip test without array result cells (`adr_r3_formula_only`) | `Hook::FormulaOnly` | `ledger::mutant_r3_formula_only_is_killed` (`G2:G3`; the hook is on only around the Journal's save, so the Journal side's cache predicate kills it) |
  | 17 | "Subtract the content-changed cells" (`mutant_r3_subtract_content`) | none | **Equivalent** (ADR §9 item 9): J1's `written` already is the content-changed set, so there is nothing to mutate |
  | 18 | R4 removed | `NoR4` | `commit::mutant_no_r4_is_killed`, `saved::mutant_no_r4_is_killed_by_the_unreferenced_session_item_predicate`, `history::mutant_r4_removed_is_killed` |
  | 19 | C4 leaves a reverted registry part dirty (round 9 m1) | `Hook::NoSstReset` | `ledger::mutant_c4_keeps_a_reverted_sst_dirty_is_killed` |
  | 20 | C7 off | `NoC7` | `commit::mutant_no_c7_is_killed`, `history::mutant_c7_off_is_killed` |
  | 21 | C7 keeps `s="0"` on a created cell (`mutant_c7_created_keeps_s0`) | `Hook::C7KeepsS0` | `ledger::mutant_c7_created_keeps_s0_is_killed` |
  | 22 | Snapshots for the op's own cell only (round 7 M2) | `OwnCellSnapshots` | `ledger::mutant_snapshots_for_the_ops_own_cell_only_is_killed` (oracle 4 on the hand-off) |
  | 22b | A recovery (replay) that drops the last logged op (follow-up (b)) | `RecoveryDropsLastOp` | `ledger::mutant_recovery_drops_the_last_op_is_killed` (`P differs` after a rebuild) |
  | 23 | Stale mark set after step 2 (round 7 m4) | `StaleAfterStep2` | `commit::mutant_stale_mark_after_step_2_is_killed` (oracle 3) |
  | 24 | Output published before serialization succeeds | `PublishEarly` | `commit::mutant_publish_before_serialization_is_killed` |
  | 25 | No `rebase_after_save` (round 7 M1; under (A′): no reopen) | `NoReopen` | `commit::mutant_no_reopen_is_killed` (oracle 12 white-box: the shadow is a fresh open of the output); the byte-level cases M1/M4 hold with the mutant too and need C6 to bite |
  | 26 | Strip made by a save dropped by a later style-only write (round 7) | none under (A′) | Not applicable: the shadow is the output, there is no strip record to lose (`commit` M1/M4 cases) |
  | 27 | Echo ended per cell, not per group (F3) | `mutant_echo_per_cell` | `view::mutant_echo_ended_per_cell_is_killed` |
  | 28 | Session `xf` index exposed (F12) | `mutant_expose_session_xf` | `view::mutant_session_xf_index_exposed_is_killed` |
  | 29 | Barrier ops: no targets, first hidden cell dropped, link target last, no key, canonical range text on replay, table without targets, unsalted password, echo kept | `BarrierMutant::*`, `mutant_barrier_keeps_echo` | `barrier::mutant_*_is_killed` (5), `barrier2::mutant_*` (3), `view::mutant_barrier_keeps_echo_is_killed` |
  | 30 | Normalized reads: stale cache key, no settle, ignored strip, dropped restored cache, no style seeds | `NormMutant::*` | `normalized::each_normalized_mutant_breaks_the_reload_law` and the panic probes |

  **Equivalent** (nothing in J1 tells it from the rule): R1 (b) dropped
  (`mutant_r1_skip_group`, `mutant_r1_group_cells`; six fixed cases and 0 of
  1,500 generated cases), and "subtract the content-changed cells" (J1's
  `written` already is that set). **Not applicable under (A′):** "a strip made
  by a save dropped by a later style-only write" and "no `rebase_after_save`"
  as byte-level cases (the reopen is the rebase; `NoReopen` is caught by the
  white-box comparison, and M1/M4 hold with it too until C6). **Deferred**
  (they need J2-J4; J2b has taken the rows marked "J2b" in its note below:
  `adr_dead_mark_drops_fx`, structural strip records, the calcChain after a
  moved formula (round 7 M3), C7 skipping a cell restored to a later epoch's
  snapshot, sheet ops recording no strips or not removing calcChain, and
  round 7 m2 as not applicable): a structural op closing only
  its own sheet's snapshots (round 9 M1), sheet ops recording no strips and
  `delete_sheet` not removing calcChain (round 8 m1), a restore that clears the
  carried mark (round 8 M3), C7 skipping a cell restored to a later epoch's
  snapshot (round 9 m3), `sst/@count` not decremented by a structural delete
  (round 7 m2), folding at append or at compaction, reusing a dead id, mapping
  session formula text through step maps, keeping the shadow after a part-way
  refusal (J2); every `truncate_fast` mutant (round 7 M4, round 8 M5, round 9
  m2, "re-applies without restoring first"), a `truncate` inside a call
  (round 9 m5) and truncating below the commit mark (J3); C6's span walk
  (round 8 M4) (C6). **Oracle clauses deferred:** truncate rollback, the
  splice and flush part-way refusals, oracle 3's structural fault points
  (J2-J3). **Known differences left in J1:** J1e-3 (a cell the Base lacks keeps
  an empty `c` after a write and a clear, ADR §4.4; decided: excluded from oracle 11's
  noise by design, which only touches R2-restorable cells; the ignored test `a_cell_the_base_lacks_is_not_restored_to_missing`);
  variant 4 skips cases whose refusals differ; the save cost is 6x under (A′).

- **Array result caches during table validation (#430, §4.5).** When planning a table
  total or calculated-column write, the Journal tests the occupancy of a cached array
  result against the ordinary API's prefix from the current Base. It reconstructs that
  prefix only on such a read, using accepted caller inputs before the current call,
  including R1 skips and writes that were later reverted. The ordinary API's refusals
  are dropped as in oracle 1. The table plan retains its existing validation order,
  so a later occupied literal can still refuse before array ownership is checked.
  R3 continues to decide saved caches from net changes. A subsequent session starts
  its ordinary comparison from the saved output, which becomes the new Base.

- **ADR-0033 R1: a row op moves the edited sheet's derived state (2026-12-20).** After
  `insert_rows`/`delete_rows` the narrowed rebuild (C6f follow-up 5) moves the edited sheet's census
  slice and row index by the band and updates the entries the apply wrote from the plan
  (`Narrow::rows`), instead of a whole rebuild; the other sheets the apply wrote are scanned, the
  rest carried. The Journal's shadow, replay and `truncate`'s replay take it through `edit_grid`;
  the Journal's model, save and rebase are unchanged. At 100,000 rows the Journal's `append` of a
  row op goes from 1.16–1.58 s to 0.78–1.07 s, first and second op alike. Details, tests, mutants
  and the measurements: ADR-0033's post-acceptance note.
- **A table rename keeps the Base spelling of nodes edited before it (#674, 2026-12-27; owner
  choice A).** `rename_table`/`rename_table_column` re-parse each worksheet whose formulas they
  rewrite from its serialization. A `col`, `row` or `c` the session had re-rendered (an edited
  open tag, or a self-closing Base node that gained children) then had the rendered text as its
  source: its Base quotes and spaces and its attribute-spelling preference
  (`preserve_attribute_spelling`, which a shift or a cell write sets) were gone, so the save
  depended on where the rename came (PR #672 round 1 probes: 24/50/6 of 1,000). Under
  `CalcPolicy::Deferred` (the Journal's shadow, and a sequential caller that chose `Deferred`
  through `set_calc_policy`, who then gets the restore and its cost too; under the other
  policies the call is unchanged; PR #718 m2) the rename now
  writes each such node's Base open tag back into the text before it parses it (keeping the
  node's self-closing form; a Base close tag is copied when the node lost its children), then
  sets the node's attributes and their order to the ones it had, marks it own-dirty (a write
  and back when its attributes equal the Base's), and sets the spelling preference if the live
  node had it. The tree is then the one the rename would leave without re-parsing that node, so
  C7's Base tags (#665, #669) and the serializer see the same node in either order. Nothing
  here refuses: a node keeps the re-parsed text when its Base tag cannot be read, an attribute
  repeats, or an attribute outside the schema list (prefixed such as Excel's `x14ac:dyDescent`,
  unknown, a declaration) is not in both the Base tag and the node with the same value (such an
  attribute is left as the Base tag spells it, PR #718 m1), and if the restored text does not parse or a write-back fails
  the call keeps its plain re-parse; both are deterministic, so a replay gives the same tree.
  The restore runs before the call stages its parts, inside its plan → apply, so a refusal
  after it still changes nothing (`Err` ⇒ byte-identical). Locality: only the restored nodes'
  open tags change, from the rendered text back to the Base text; every other byte is the
  re-parse's. ooxml-core gains one read-only accessor, `RawNode::preserves_attribute_spelling`
  (it was `pub(super)`); no edit API. Fixed test
  `tables::a_table_rename_keeps_the_base_spelling_of_nodes_edited_before_it` (cols, rows and a
  `t='n'` cell; a shift with a re-rendering edit in both orders, a col set back to its Base
  attributes, values set back after a shift; the rename at every position, both renames, and
  a save after the rename against a reopen; a Base row with `x14ac:dyDescent`), and
  `rename_spelling::tests::a_node_that_cannot_be_written_back_is_skipped_alone` (a skipped node
  leaves the others restored, PR #718 m3). Hand mutants (removing the restore, the preference
  write-back, the own-dirty mark, or the per-node check) each fail one of them.
- **Multi-op public calls record their extent (PR #746 M1, 2026-12-28).** A public call that logs
  several ops (the ADR-0039 G-W1 style batches over a cell list) records its first and last seq
  (`Journal::begin_call` / `end_call`, `pub(crate)`; nothing is recorded for a call that was rolled
  back or logged one op). `call_end(seq)` is the end of the call holding `seq`, so `truncate` inside
  one is refused with `TruncateInsideCall` (§10.3) and changes nothing; the commit mark and the end
  of a call stay accepted, `truncate` drops the records past its cut, and a call below the commit
  mark no longer matters. The ledger's "not applicable" item for `TruncateInsideCall` is now a real
  check (`truncate_inside_a_multi_op_call_is_refused`).
- **One op for ADR-0039 M3 RT: `set_rich_string_declared` (2026-12-30).** Part A
  `CellMut::set_rich_string_declared(&[(Option<DeclaredFont>, &str)])` writes a rich string whose runs
  carry only the declared run-font fields (G-W5 `DeclaredFont`); Journal op `CellCall::RichStringDeclared`.
  It is a content op, unconditional full, with the same rules as `RichString` (§4.1, N1): `fields()` =
  CONTENT, replay re-runs the Part A method, oracle 1 and POI draw it. Reads use `declared_rich_text`.

- **Three ops for ADR-0039 M2: row/column style, named-style add, static array write (2026-12-29;
  revised after `0024-opus-review-m2ops-round1.md`).**
  ADR-0039 § "M2 scope" units 6 (D), 7 (N) and 9 (A-write) each need an op the Journal does not
  have; a thin `journal/public.rs` method over existing ops is not enough (the unit D and N
  investigations, and §4.1's tables). Each follows the existing pattern: a **Part A sequential
  method first** (so the Journal's shadow applies it, replay re-runs it, and Test oracle 1 (i)
  compares the two sides with the refusal-equivalence rule), then the Journal op that logs it by
  id, then the public method and the binding. Session `xf` and `cellStyleXfs` indices are never
  taken or returned by a public call (F12). Every refusal is `Err` ⇒ byte-identical. The op
  generator of oracle 1 draws each new op (run with `OOXML_FULL_ORACLES=1`), and each op and
  each rule below gets a hand mutant that a fixed case catches.
  (a) *Row and column style (D).* Part A: `Worksheet::set_row_style(row, &LineStyle)` and
  `set_column_style(first, last, &LineStyle)`, where `LineStyle` is one style-only patch, the
  groups a cell patch takes (number format, `Font` or `DeclaredFont`, `Fill`, `Border`,
  `Alignment`, `Protection`); no named style, no index. The patch is planned as a `StyleRequest`
  against the line's current `xf` (a row's `s` when `customFormat` is set, else 0; each column
  of `first..=last` its own `style`, so a range over columns with different styles yields
  different `xf`s and `<col>` splits as `set_column_style_index` already splits it), then written
  with the existing index setters (row: `s` and `customFormat="1"`). Existing cells are **not**
  restyled (upstream openpyxl writes only the dimension; Excel's own column format does restyle
  them, a different call not added here); a cell created later takes the row/column default by
  the existing `missing_cell_style` rule (row before column), on both sides. Journal:
  `RowCall::Style(Box<LineStyle>)` and `ColCall::Style(..)`, logged with the patch by content,
  applied through the Part A method in the live shadow and in replay; keys
  `RowProp::Style(StyleGroup)` / `ColProp::Style(StyleGroup)`, one per group the patch sets (as
  §4.3 keys a cell patch). Like the other row and column ops, no cell is a target, so R2 restores
  nothing; R3 takes no seed from them, as the sequential `set_row`/`set_columns` strip nothing.
  §7.1 R4's sentence "no part A op sets `row/@s` or `col/@style`" no longer holds: these ops
  do, and C4 already scans both (the sentence's own provision), so a session `xf` referenced
  only by a line survives the save. Reads: `row_style(row)` and `column_style(col)` return the
  resolved groups as `cell_styles` does (View, by content), or `None` when the line has no
  style; never the index.
  (b) *Named-style add (N).* Part A: `Workbook::add_named_style(&NamedStyleSpec)` with a name, an
  optional `builtinId`, `hidden`, and the groups of (a) plus the `apply*` flags. It appends one
  `xf` to `cellStyleXfs` (its font, fill, border and number format interned as a cell patch
  interns them) and one `cellStyle name xfId [builtinId] [hidden]` to `cellStyles`, and updates
  both counts; nothing else in `styles.xml` moves. Refusals: an empty name; a name equal under
  the registry's case folding (`Planner::named`) to an existing `cellStyle` (upstream:
  `ValueError`, "Style … exists already"); a Base whose `cellStyleXfs` or `cellStyles`
  table is missing or has no readable entry (`count="0"` included; `NotExpressible`, with an
  `Err` ⇒ byte-identical fixed case for the empty table: a first entry would become index 0, the parent of every
  existing `xf` with `xfId` 0 or none, and change how existing cells look; no generated or
  Excel-written file lacks them, so creating a Normal entry first is not worth its rules); a
  table the registry cannot append to (in `mc:AlternateContent` or with extension content:
  `NotExpressible`); the combined `cellXfs`+`cellStyleXfs` limit (`StyleTableFull`). Applying
  it to cells is the existing `set_named_style(name)` (`CellCall::NamedStyle`), whose lookup
  (`named`, `csx_infos`) must see the session's added entries. Journal: a workbook-scoped
  **barrier** op `BarrierCall::AddNamedStyle(spec)`, as `add_differential_format` is (ordered,
  never folded, keyed by `seq`; listed in `workbook_scoped()` so `accept_inner` checks no sheet
  index). Truncation cuts only the log's tail, so a kept `set_named_style` never outlives its add.
  *Registry changes the add needs* (R4/C4 do not know `cellStyleXfs` today): (i)
  `BaseStyleCounts` gains `cell_style_xfs` and `cell_styles`, and a content-form session `xf`
  (P2, `CellCall::StyleXf`) whose `xfId` is at or above the captured `cell_style_xfs` is checked
  against the current count when applied (`content()` today copies `xfId` verbatim among
  `attrs`); (ii) C4 treats every session `cellStyleXfs` entry (index ≥ the Base's count) as a
  root: they are walked first, in table order, before the sheets' references, so their fonts,
  fills, borders and `numFmt`s come first in canonical order and survive; their ids are rewritten
  with the same maps as `cellXfs`'s; the entries themselves are never compacted or reordered, so
  an `xfId` naming one is the same in the live shadow, in every replay and after the save; (iii)
  a `styles.xml` whose `cellStyleXfs` or `cellStyles` count exceeds the Base's is not put back to
  its Base node (today only a session `dxf` vetoes it); (iv) R4's text says so. Fixed cases with
  their mutants ("not a root", "no veto"): add and save without use; two session fonts used in
  the reverse of their add order; apply then restyle the cells away, then save. Reads:
  `cell_style_name(cell)` (the name of the `cellStyle` whose `xfId` is the cell's; `None` when
  none points at it) and `named_style_names()`. Built-in styles (`"Good"`, `"Percent"`, …): their
  definitions are upstream data (`openpyxl/styles/builtins.py`, MIT), so the ADR-0039 Python
  layer holds them and calls `add_named_style` with the `builtinId` on first use, as upstream
  does; Rust has no built-in table.
  (c) *Static array write (A-write).* Part A already has it: `CellMut::set_array_formula(text,
  range, dynamic = false)` (anchor must be the range's first cell; refused over a merge, another
  array or spill, a formula inside the range, a shared master). Its checks that live in the
  method and not in `plan_writes` (`MissingReference` for implicit references, the range's end in
  bounds, the anchor) move into one planning function that both the method and the Journal call,
  as `plan_dynamic_formula` is shared. The Journal logs `CellCall::ArrayFormula { text, rows,
  cols }`: a keyed cell op on the **anchor id** with the range's extent **relative to the
  anchor**, not by corner ids: every op replays on the same prefix in the coordinates of the
  epoch it was logged in (§3.2), where the relative extent is exactly the logged range; what a
  later structural op does to the array (shift, grow, `ArrayFormulaSplit`) is the shadow's
  ADR-0018 work, as for a Base array. Target, key and changed set: the **anchor only**, as the
  plan reports it (§4.4 unchanged; the result cells' nodes do not change, a later write to one is
  refused with `ArrayResultCell`). R1 never skips it (`content_style_same` is false for an array
  write). R2 restores none of it (array anchors are outside R2). `truncate_fast` is not used for
  it (`Fast.eligible = false`); truncation replays. Two rules follow from the result cells not
  being targets: (i) the save's `dimension` (C5, and J1d's read) extends over the
  `result_range()` of an anchor whose content this session's array write changed (not a Base
  array anchor with a style-only change), as the sequential call extends it to
  `range.last`; (ii) R3: a content seed that is an array anchor in the census also seeds its
  `result_range()` rectangle (the current census, so the range is right after structural ops;
  one helper for both R3 walks, the strip set and the strip-later walk),
  as the sequential `plan_writes` seeds `anchor..range.last`; oracle 1's cache predicate counts
  the result cells of a content-changed static array (or data-table) anchor as cells whose
  content differs (dynamic arrays stay as they are until #845). Fixed case for
  (ii): Base `A1 = X1+1` (cached), `A2 = 5`, `C1 = A2*2` (`<v>10</v>`);
  `set_array_formula(A1, "X1:X2+1", A1:A2)` strips `C1` on both sides; the mutant "seed
  `Rect::cell` only" fails it. Dynamic arrays (sequential seeds anchor to the sheet's end) have
  the same seed gap today; that is #845, not this op. The Journal supplies no cache
  (J1a (a)), so the `with_result` form stays `Unsupported`; constants already in the result
  cells stay while neither the array's inputs nor its range change in the session, and read as
  the array's cached results until Excel recalculates. If an input was written in the session
  before the array, the save and the normalized read strip them (R3 sees the new anchor in the
  final census as a dependent of that seed; the sequential call, which wrote the input before the
  anchor existed, keeps them; writing the input after the array makes the sequential call strip
  too: history independence). ADR-0039 § 10 lists it.
  (#878) The result cells of a written array anchor are changed cells for R3's `fullCalcOnLoad`
  clause too: a dependent or strip that is one of them (an array whose formula reads a cell of its own range) is not
  "beyond the written cells". The sequential call flags per call, so the Journal flags less there
  (R3, C3a (b)); mutant `ArrayResultsStripCounts` (`array_write.rs`).
  Order of work: the ADR-0039 M2 units D, N and A-write each land their Part A method, Journal
  op, registry or calc changes above, oracle 1 generator entry, public method and binding in one
  PR; D and N in parallel, A-write after either (they share `op.rs`).

- **Move within a sheet (ADR-0041, owner Q2 (A), 2026-12-30).** P6 is split: a move of a block of
  cells within one sheet (`move_range`, ADR-0041) leaves Part B; copying cells or rows and cut/paste
  across sheets stay in Part B. Q3 gets a row **"move within a sheet (ADR-0041)"**: h1 keep, h2 keep,
  h3 drop for formulas (the cached `<v>` and `t` that ADR-0003 strips for a formula write), keep for
  constants, h4 keep, h5 notes and hyperlinks move with the cell and DV/CF membership stays with the
  position, h6 drop (written as own formulas). `cm`/`vm` (h3) do not arise: ADR-0041 refuses a
  move whose block holds a `vm` cell or a `cm` (array) formula. Q3's reason holds:
  the source positions outside the destination are emptied, so no hidden data is duplicated into a
  second identity. §5.6 gets a row **"move within a sheet: as copy + clear at the source positions
  outside the destination; row and column ids unchanged"**. The op is epoch-closing (ADR-0041 § 3)
  because it rewrites references anywhere in the workbook (ADR-0041 § 2, owner Q1 (B)).

## Context

ADR-0021 and ADR-0022 built the SheetJS CE 0.20.3 and ExcelJS 4.4.0 compatible adapters on a
**state-based** mutation model:

- ExcelJS: every setter reopens the last committed bytes, applies one Rust edit and
  serializes a candidate (ADR-0021 "Mutation and ownership"). ADR-0022's implementation notes
  measured the cost on a 26,165-byte sparse workbook, ten scalar updates: Chromium medians
  68.8 ms reopening the snapshot, 2.9 ms writing, 9.1 ms serializing; Firefox 750, 28 and
  60 ms. "Reopening the snapshot dominates this workload."
- SheetJS: `write` diffs the caller's mutable objects against a baseline and replays the
  change set on a disposable workbook (ADR-0021 "Mutation and ownership").
- Handles, pending table edits and row splices are tracked by coordinates in the adapter and
  reconciled at each commit (ADR-0022 notes on table handles, row splices and zero-sheet
  workbooks).

The per-item compatibility work exposed four defects of that model. The labels are this ADR's:

| | Defect | Example |
|---|---|---|
| (a) | **No provenance.** A value read back cannot say whether it came from the file or from a setter in this session. | ExcelJS echoes a session value as assigned, but returns the normalized form after a reload [7-2]. A state-based model has only one form. |
| (b) | **Cost per edit, not per save.** Each edit pays reopen + serialize across the Wasm boundary. | The 68.8 ms / 750 ms reopen above, paid per setter. |
| (c) | **Atomicity is bolted on.** Native apply failures poison the workbook, and poison "cannot be treated as successful rollback" (ADR-0021 "Rust changes and transaction choice", after its review B1). Each consumer builds its own snapshot: byte snapshots (ADR-0021), `Workbook::fork()` per transaction (ADR-0023 §11.2). | |
| (d) | **Coordinates move.** After a structural edit, pending edits, handles and hidden per-cell information keyed by coordinates must be re-aligned by guesswork. | ADR-0022's row-splice notes clear and rewrite shared groups and arrays in two plans to move them. |

Diskin et al. [4-4] name the root cause: a state-based bidirectional transformation has to
*guess* the correspondence between old and new states, and misaligns. A **delta-based** design
keeps the edits themselves as the primary data. On 2026-11-25 the owner decided:

- xlsx adapters (and other consumers of the editing API) are designed on an **Edit Journal**:
  an immutable **Base** (the opened file), a typed **Journal** of edits with provenance, a
  **View** = Base ⊕ Journal, and a **Commit** that saves atomically (revisions 2–7: by
  compiling the Journal into Rust edit plans; revision 8: by serializing the shadow under four
  rules, Q7);
- the name is "Edit Journal";
- the per-item SheetJS/ExcelJS compatibility loop **stops** and is not resumed. Compatibility
  gaps are measured again after this design is implemented, with a differential harness
  (a follow-up, §14).

The demand is unchanged: browser applications (ADR-0021) and PAD/UiPath migration (ADR-0023)
need lossless, Office-free editing with the error behaviour of a familiar API.

### Prior art in one table

| Idea | Source | Used for |
|---|---|---|
| Read-only original + append-only edit layer | piece table [1-1], LSM tree [2-6], overlayfs whiteouts [2-8] | Base / Journal / View (§3, §4, §6) |
| Edits, not states, as the source of truth | delta lens [4-4], edit lens [4-3] | the Journal is the delta; Commit is `put` (§7) |
| Position maps across structural edits | ProseMirror `StepMap` [3-12] | id vectors updated per structural op (§5) |
| Logical rows/cols as a permutation of stable ids | Fluid `PermutationVector` [3-13]; order-statistic position maps [6-2] | id vectors (§5.2) |
| Reference rewriting as part of the structural transform | Google [3-15], Apple [3-16] | §8 |
| Commutation of patches | darcs [5-1] | normalization of the compiled Commit (Appendix A.2) |
| Proving transforms by machine, not by hand | Imine et al. [3-5] | the proptest oracles (Test oracles 1, 11) |
| Red-green trees; memoizing red nodes costs about 2× memory | Roslyn [1-6], rowan [1-7] | View facades (§6.2) |
| Demand-driven incremental computation | Adapton [6-7]; rebuilder taxonomy [6-5] | derived indexes (§6.3) |
| Copy-on-write commit by root switch | shadowing [2-7], MVCC [2-4] | atomic Commit (§9) |
| Hidden information follows a key, not a position | resourceful lens [4-2]; the InteropGrabBag copy leak [7-8] | Q3 |

## Decision

### 1. Scope

In scope:

- the Rust core of the Edit Journal in `ooxml-xlsx`: Base, shadow, Journal, View, Commit,
  compaction and truncation, for workbooks opened from bytes and for new workbooks (whose
  Base is the template package of `Workbook::new`, or ADR-0022's zero-sheet template);
- the core APIs Commit needs (§7.4, C1–C8);
- the **part A** operations of §4.1 (those with a sequential API on `main`) as journal ops.
  **Part B** ops join when their Rust operation exists (Delivery prerequisites); until then
  they are refused at append with `Unsupported { op }`;
- the contract that the Wasm adapters (ADR-0021/0022) and the Python binding (ADR-0023) build
  on.

Out of scope:

- **docx and pptx** (paragraphs or slides as a permutation). The model may generalize, but
  that is future work with its own ADR;
- concurrent writers, merging two Journals, collaborative editing: the Journal is one linear
  history of one writer, so only TP1-like properties are needed, never TP2 [3-2, 3-3];
- undo/redo as a feature (truncation, §10.3, is the only history operation);
- formula evaluation (ADR-0003's policy stays);
- the streaming read and write primitives of ADR-0022: they hold no Base;
- per-item compatibility fixes for SheetJS/ExcelJS (owner decision above).

The existing per-call Rust API (`Worksheet::set_*`, `write_cells`, `insert_rows`, …) stays. It
is the **sequential reference** of Test oracle 1, the engine of the shadow (§3.2), and the
API of native callers that want today's behaviour.

### 2. Model and vocabulary

```text
 Base bytes (immutable) ──open──► Shadow (Workbook, kept)  ◄── each accepted op: validate,
        │                           │                            R1 no-op test, apply,
        │                           │                            R2 snapshot / restore
        │                           ▼
        │                Journal: log of ops (seq, origin, epoch) + key index ──► View
        │                           │                                      (echo / normalized)
        │                           ▼ Commit (§7): R3 finish_calc → R4 compact_registries →
        │                             dimension → canonical cells → serialize once → swap
        └───────────────────────────────────────────────────── output bytes = new Base
                                                     (shadow kept and rebased on it, no reopen)
```

| Term | Meaning |
|---|---|
| **Base** | The opened package bytes, `Arc<[u8]>`. Never mutated (§3.1). |
| **Shadow** | A `Workbook` opened from the Base, with every accepted op applied by the sequential API under §7.1's rules. Serialized at Commit and kept after it; rebuildable from Base + Journal (§3.2). |
| **Op** | One typed journal operation: a keyed write, a barrier op or a structural op (§4.1). |
| **Log** | The Journal's ops in `seq` order. Truncation cuts it; nothing folds it (§4.3). |
| **Key index** | `key → [seq]`, derived from the log, for echo reads (§4.3, §6.1). |
| **Epoch** | The interval between two structural ops. Epoch `k` lies after structural op `k`. |
| **Id** | `SheetId`, `RowId`, `ColId`, `ObjectId`: stable identities, never reused (§5). |
| **Dead** | An id removed by a structural op; entries keyed on it are tombstones (§5.5). |
| **Snapshot** | A cell's node as it was before the first applied call that targets it while it has no open snapshot; every structural op closes every open snapshot (§4.4, R2). |
| **Changed set** | The cells (by id) that carry a mark from an earlier epoch of this session or whose state differs from their snapshot; what R3, `dimension` and locality are computed from (§4.4). Its **content-changed** part (content differs, not only `s`) is what R3's strip set starts from (with style-only changes when style-sensitive). |
| **Session item** | An `sst` item, `cellXfs` entry, font, fill, border or custom `numFmt` the shadow added since the Base (§4.4, R4). |
| **View** | The shadow's state plus the log's provenance, as adapters and native readers see it (§6). |
| **Commit mark** | The largest `seq` folded into the Base by the last successful Commit (§10). |
| **echo / normalized** | The two read modes: the caller's input as given, or the form a reload would give (§6.1). |

### 3. Base and shadow

#### 3.1 Base and Base ids

- The Base is the input bytes, behind an `Arc<[u8]>` (`Workbook::from_bytes` takes one). It is
  **never mutated**. An empty Journal saves it as is (GetPut, §6.1).
- **Base ids.** `RowId::Base(r)` names the row at logical position `r` (1-based) of the
  **first** Base of the session; likewise `ColId::Base(c)`. A row or cell without `r` has the
  implicit position Excel gives it, but the census blocks edits to such a sheet
  (`EditBlock::MissingReference`), so writes there are refused on the shadow, as by the
  sequential API, and so are structural ops (ADR-0018 §2.4; 15 corpus sheets, ADR-0018
  Context). A Base sheet is `SheetId::Base(sheetId)`, the `sheet/@sheetId` (ADR-0009 §3).
- After a Commit the Base is the output file, but ids keep their names: the current position
  of any id is its index in the vector (§5.2), never the number in its name.
- Every row of the grid (1..1,048,576) has an id, stored as one run (§5.2), so writing to an
  empty row needs no allocation.

#### 3.2 Shadow (revision 8)

- The shadow is `Workbook::from_bytes(Base)`. An op is **accepted** iff its sequential API
  call returns `Ok` on the shadow (validation first, then §7.1's R1; §4.5). An accepted op that
  R1 does not skip has then also been applied by that call.
- It is the only validation ground (§4.5), the only source of normalized reads (§6.1) and,
  since revision 8, the **source of the output** (§7). There is no second implementation of
  guards, and no step map applied to formula text: the shadow's ADR-0018 operation rewrites
  it.
- **It equals the sequential workbook of Base + log up to P (Test oracle 1), not in bytes**
  (F11). Two causes:
  - §7.1's rules change the state on purpose: R1 skips no-ops, R2 restores reverted cells, R3
    runs `CalcPolicy::Deferred` (no strips at write), R4 drops unused session items at save.
  - A sequential call leaves traces that depend on the cell's history, not only on its final
    state. The spike found six: `set_style_index(0)` writes `s="0"` where the direct write has
    no `s`; `set_formula` drops the Base cache, so a formula written away and back loses it; a
    node that lost its children serializes as `<c …></c>` where a parsed one stays `<c …/>`; a
    strip made by an earlier save must survive a later style-only write; a garbage session
    `xf` can be revived by dedupe and renumber later items; `fullCalcOnLoad` is not monotone
    under `KeepStaleCaches` (Appendix B).

  R2 removes these traces only for a cell that is **back** in its snapshot state. The others
  need more than R2 (review round 7, M5): §7.4's table "F11 traces" names the core API that
  removes each one (C2, C3, C4, C6, C7). In the spike a text layer did all of it at save,
  including canonicalizing cells that were not reverted, which C1–C5 alone would not have
  done. That the result is history-independent is an oracle (11), not an argument.
- It is a cache of Base + log. It is rebuilt by replaying the log on `from_bytes(Base)`:
  after a truncation that `truncate_fast` does not cover (§10.3), after a failed Commit that
  changed it (§9.3), after a call refused part-way (§4.5), and when an op poisons it (ADR-0003
  §3.1: an internal failure). Replay runs the ops through the same rules (validation, R1, R2),
  so a replayed shadow makes the same decisions; it re-applies only ops that were accepted on
  the same prefix, so a refusal during replay is `JournalInternal`. Structural ops record the
  `New` ids they allocated, and replay reuses them. Replay equality is Test oracle 12.
- Memory: the shadow is today's sequential `Workbook`; the Journal adds the Base bytes, the
  log, the vectors and one snapshot per touched cell (about 300 bytes each in the spike). It is
  not dropped at Commit; C6 rebases it on the output (§7.2 step 7, §7.3).

### 4. Journal

#### 4.1 Operations

| Class | Ops (sequential API on `main` = part A) | Key / ordering |
|---|---|---|
| Cell content | `set_number`, `set_string(_inline)`, `set_rich_string`, `set_rich_string_declared`, `set_bool`, `set_error`, `set_datetime`, `set_formula`, `set_dynamic_formula`, `remove_formula`, `write_cells` (one op per cell) | `(SheetId, RowId, ColId, Content)` |
| Cell style patch | `set_format`, `set_num_format`, `set_font`, `set_fill`, `set_border`, `set_style_index`, `set_named_style`; the style half of `*_with_format` and of `set_datetime` (`EnsureDate`) | `(SheetId, RowId, ColId, Style(group))`, one key per style group the patch sets (§4.3) |
| Row / column property | `set_row_height`, `set_row_hidden`, `set_row_outline`, `set_column_width`, `set_column_hidden`, `set_column_outline` | `(SheetId, RowId \| ColId, Prop)` |
| **Barrier** (ordered) | merges (`merge`, `merge_clearing`, `unmerge`), hyperlinks, validations, conditional formats, autofilter, sparklines, notes, threaded comments, images, tables, breaks, panes, sheet view/state/protection, workbook protection, `add_differential_format`, `set_calc_policy` | `seq`; ids anchor ranges (§5.4) |
| **Structural** (ordered) | `insert_rows`, `delete_rows`, `insert_cols`, `delete_cols`; splice under Q2 (A) (§8.2); `add_sheet`, `add_worksheet`, `delete_sheet(_strict)`, `rename_sheet`, `move_sheet` | `seq`; one ADR-0009/0018 operation each, a splice up to three, atomic as one call (§4.5) |

**Part B** (no sequential reference on `main`; refused with `Unsupported { op }` until the
prerequisite lands, Delivery). Part B ops are outside Test oracle 1 (i) (F8):

| Id | Op | Needs |
|---|---|---|
| P1 | clear a cell's value and formula, keeping its style (ExcelJS `cell.value = null`); on a **missing** cell it creates nothing, so the row/col default stays (ExcelJS 4.4.0 keeps it too; review round 6, m1) | a public write over the existing `CellOp::Clear` that skips a missing cell, as `RemoveFormula` skips a cell without a formula (`edit.rs` L419-421) |
| P2 | `set_style_index(i)` with `i` at or above the Base's `cellXfs` count, that is, an `xf` created in this session (F8, F12) | an `xf`-by-content style request (§6.1) |
| P3 | copy sheet | ADR-0018 §4 (P7d) |
| P4 | rename a table or table column | ADR-0018 §5–§6 |
| P5 | add, change or remove a defined name | a new ADR |
| P6 | move or copy cells or rows; cut/paste across sheets | a new ADR (reference semantics of a move) |
| P7 | formula with a supplied result | not planned: Q1 is decided (A) |
| P8 | splice that does not rewrite cell formulas | not planned: Q2 is decided (A) |

The sequential API accepts P2's indices (they are in range on a workbook that created them), so
"refused iff the sequential API refuses" cannot hold for part B; oracle 1's generator draws
`set_style_index` only from Base indices and from indices out of range on both sides.

#### 4.2 Ops and `Origin`

```rust
struct LoggedOp {
    seq: u64,             // global append counter, allocated only on acceptance
    origin: Origin,
    born: Epoch,          // the epoch whose coordinates the payload's text is written in
    applied: bool,        // false: a no-op skipped by R1 (§7.1); logged for echo and origin
    op: Op,               // typed payload; formula text kept as text (§8.1)
    calc: Option<StructuralCalc>, // structural ops only (C3, §7.1 R3, R4)
}
struct StructuralCalc {
    strips: Vec<CellId>,  // the cells the op's own ADR strips sequentially: ADR-0018 §3.7 for
                          // row/col ops, ADR-0009 §12's row for each sheet op (add, delete,
                          // rename, move); computed before the edit, recorded by id
    removes_calc_chain: bool, // the op meets its ADR's condition for removing calcChain.xml
                          // (ADR-0018 §3.7: a formula cell moved or deleted; ADR-0009 §5/§12:
                          // delete_sheet)
    needs_full_calc: bool, // the op meets its ADR's condition for fullCalcOnLoad (ADR-0018
                          // §3.7: any formula among the op's dependents, cached or not; not
                          // in manual mode). `strips` alone cannot carry it: a formula without
                          // `<v>` is stripped of nothing (review round 10, m3)
    sst_cells_removed: u64, // `t="s"` cells the op deleted (R4's `sst/@count`)
}
enum Origin {
    Base,                                       // never stored: absence of an op means Base
    Session { seq: u64, api: Api },
}
enum Api { Native, Python, SheetJs, ExcelJs }
```

`raw_input` (the caller's value exactly as given) is part of the origin conceptually, but it
is **stored by the adapter**, keyed by `seq` (a JS `Map` or a Python dict). Rust stores the
typed payload only. That keeps foreign values off the Wasm boundary (§11) and lets the
adapter echo values whose shape Rust does not model. (The spike keeps it in Rust; nothing
depends on where it lives.)

Revision 7's `start` field (the key's start state for normalization) is not needed by the
Commit of §7; it belongs to the compiled Commit (Appendix A.1).

`calc` is what a structural op returns under `CalcPolicy::Deferred` (C3; review round 7, M3,
m2; review round 8, m1 for sheet ops): at save the pre-edit census, names and tables are gone,
so the op's own strip decision (ADR-0018 §3.7, or ADR-0009 §12 for `add_sheet`'s 3-D and
`SHEET()`/`SHEETS()` seeds, `move_sheet`'s 3-D membership change, `rename_sheet`'s newly
resolving names, `delete_sheet`'s dependents) must be kept from when it ran. Replay re-runs the op on the same prefix and records the same value
(oracle 12); truncation drops it with the op. The spike verified the record for row and
column ops (Appendix B.2: it runs the op on a copy and records the cells whose cache it removed,
whether it moved or deleted a formula cell, and the `t="s"` cells it deleted;
`mutant_drop_records` fails 10 tests). The record of a real `Deferred` op is not compared
white-box, and sheet ops are not run: those parts stay **to be verified in J2**.

#### 4.3 Log and key index (revision 8)

- The log is the **history**: every accepted op, in `seq` order, including those R1 skipped.
  Nothing is folded, replaced or removed at append. `truncate` cuts it (§10.3).
- The key index is the **View's** structure: `key → [seq]`, newest last. It is derived: an
  append pushes, a truncation pops what it cut.
- **Style keys are per group** (F3): `numFmt`, `font`, `fill`, `border`, `alignment`,
  `protection`, as ExcelJS echoes them (after `cell.font = F; cell.fill = X`, `cell.font` is
  still `F`). A partial patch pushes the key of its group (`set_num_format` → `numFmt`,
  `set_font` → `font`, …); a full patch (`set_format`, `set_style_index`) and
  `set_named_style` push every group's key; the style half of a two-half op pushes the groups
  it sets (`EnsureDate` → `numFmt`). A content op pushes only the `Content` key, so a style
  patch never ends a value echo. The granularity is in the key index, not in each adapter, so
  both adapters and the Python binding share one rule.
- A clear (P1) is an op like any other (a whiteout [2-8]).
- No folding exists in the body. Revision 7 folded a copy of the log at Commit (N1); that is
  Appendix A.2.

#### 4.4 Snapshots and the changed set (revision 8)

- **Targets.** A call's **targets** are the cells its plan targets (passes `plan_target`), the
  "written cells" of review round 6, m2: the op's own cell; every cell of a `write_cells`; the
  cells a barrier op writes through the same plan (a hyperlink with `text`, the hidden cells
  `merge_clearing` clears); and the cell a shared-group **hand-off** turns into the new master
  (ADR-0003 §4.2, `plan_handoff`), although no op names it (review round 7, M2). C1 reports them
  with the plan. A cell a conditional op skips is not a target.
- **Snapshot.** Before the first call that R1 does not skip and whose plan targets a cell
  **that has no open snapshot**, the cell's node is stored as it was (`snapshot_cell`, C2: a clone with its spans and
  dirty state; `None` for a missing cell). In epoch 0 that is the Base's node (after a save, the
  new Base's, by C6); after a structural op it is the node as that op left it. A snapshot lives
  until the next Commit or until the next structural op, which closes it (below); the cell's
  next write then takes a new one (review round 9, M1: "the first call in an epoch" read
  literally would also take a new snapshot without closing the old one, so no carried mark). For a formula cell whose
  cache a save stripped (the node has `f` and no `v`), or that has a pending structural strip
  (§4.2 `calc`), the snapshot's cache is "none" (a restore never brings that cache back).
  The snapshot also holds the cell's **derived state** in the shadow: its census entry (kind,
  text, range, `has_cache`, `results_stripped`, `volatile`, `dynamic`), its dependency edges,
  its `vm` entry and its row-index entry; `restore_cell` puts these back with the node (C2;
  review round 8, M2).
- **Back in its snapshot state** means: the same content and the same `s`. Content is the value
  with its type and the rich runs (C8; a rich and a plain string with the same text differ), or
  the formula text, kind and every `f` attribute (`t`, `ref`, `si`, `ca`, `aca`, …, read by C8).
  A missing `s` equals `s="0"` (review round 7, m1). A formula's cached value is not compared
  (R2 restores it). "Content back, `s` different" is a **content restore** (C2 with the current
  `s`; review round 7, M5). This raw equality is R1's and R2's; R3 compares content as P does
  (below).
- **A missing cell's content is empty.** For content, a `None` snapshot compares as a cell with
  no value and no formula, so a style patch that creates an empty `c` is a **style-only** change,
  not a content change; the created `c` still differs from `None` in presence, so it is in the
  changed set and R2 does not remove it (spike verification: `set_font` on missing `B!A7` read as a content change stripped
  `A!A1 = MATCH(7,B!A:A,0)`, which the sequential side keeps; `adr_missing_is_content`).
- **R3 compares the resolved cell XF** (owner decision 8, 2026-12-03). For R3's seeds a cell is
  **style-only changed** when the cell XF its `s` selects, resolved (the `xf`, its numFmt code,
  font, fill and border, the `cellStyleXfs` entry and the style name), differs from the snapshot's,
  or when its presence differs (a cell a style write created). A change to an equivalent XF, a
  different index that resolves the same, is **not** a style seed. What cannot be resolved stays
  unequal (a conservative seed). The raw `s` equality above is still R1's and R2's.
- **Changed set.** Each cell has two parts of membership, kept separately (review round 8,
  M3):
  - a **carried mark**, set when a structural op closes the cell's snapshot while the cell is
    not back in its snapshot state (with a **carried content mark** if its content differed).
    A carried mark is sticky: nothing in the session clears it but the cell's death; a save
    clears all marks (§10.1);
  - a **current difference**: the cell's current state is not its snapshot state in the
    current epoch.

  The changed set is the cells with either part. Every target is a cell like any other: it
  takes a snapshot and joins the set if it differs, a hand-off's new master included. A cell
  whose id dies leaves the set (its row is the structural op's allowed diff); only whether its
  formula-ness differed from the Base's is kept, for R3's calcChain test. The
  **content-changed** cells are those with a carried content mark or whose content (not only
  `s`) differs from their snapshot now, **content as P sees it**: value with its type and rich
  runs, formula text and kind with a shared member's text expanded to its own; the `f` attributes
  of a group (`t="shared"`, `ref`, `si`) are ignored. A carried content mark is set by the same
  comparison. They are where R3's strip set starts (their dependents); R3 subtracts nothing
  (review round 9, M2). The raw equality above is not used here (spike verification: seeded
  from raw `f` attributes, a hand-off's new master is content-changed and **its** dependents
  are stripped, which the sequential side does not do: `set_formula(E3, "$A3+E$1")` on the group
  `C2:E3`, then `write_cells([D2: 1, E3: 2])`, strips `Sheet2!A1 = Sheet1!C2*2` on the Journal
  side only, against oracle 1's "Journal strip set ⊆ sequential"; `adr_r3_seed_raw`). A hand-off's
  new master is therefore content-changed only if its expanded text changed; it is still in the
  changed set (its `f` attributes changed) and still stripped as a dependent of a changed input
  (R3). A restore (R2) ends only the current difference; a
  carried mark stays, so a cell written in epoch 0, closed by a structural op and written back
  to its epoch-1 snapshot stays in the changed set and keeps growing `dimension` (the epoch-1
  snapshot is not the Base's state).
- **Epochs close snapshots.** **Every** structural op (`insert_rows`, `delete_cols`, …, a
  splice, and every sheet op: `add_sheet`, `delete_sheet`, `rename_sheet`, `move_sheet`) closes
  **every open snapshot in the workbook**, on every sheet, whatever the cell holds now. A closed
  cell that is not back in its snapshot state gets its carried mark (and carried content mark if
  its content differs); a cell that is back was already restored by R2 and gets none. Its next
  write takes a new snapshot. So R2 restores only within an epoch (review round 9, M1: revision 8
  closed only the snapshots of the op's own sheet and of the formulas whose text it rewrote. A
  cell on another sheet, `A!X = MATCH(7,B!A:A,0)` with a cache, written to 9, then
  `insert_rows(B, 3, 1)`, then its text written back, was restored to its Base node with the
  pre-insert cache and derived state, and nothing recorded a strip for it, since it was a
  constant when the op ran; `add_sheet`, `move_sheet`, `rename_sheet` and `delete_sheet` change a
  formula's meaning on another sheet without rewriting its text in the same way). What is lost is
  R2 across epochs on cells the structural op did not touch; such a write-back is compared up
  to P, which oracle 11 already does. A write-back that
  spans a structural op is compared up to P, not in bytes (Test oracle 11's scope). The node an
  op leaves still holds a cache §3.7 strips; that strip is recorded by the op (§4.2 `calc`) and
  applied at the save whatever later happens to the cell's style (R3). The spike verified this
  rule for row and column ops (Appendix B.2: the three round 9 M1 cases, `mutant_close_own_sheet`,
  `mutant_restore_clears_mark`; oracle 11 across epochs: byte-identical within an epoch, P-equal
  across one, 259 of 385 such blocks byte-identical, the others differing by the carried mark).
  Sheet ops (`add_sheet`, `move_sheet`, `rename_sheet`, `delete_sheet`) are not run and stay
  **to be verified in J2**.
- **Session items.** The `sst` items, `cellXfs` entries, fonts, fills, borders and custom
  `numFmt`s the shadow added since the Base. R4 keeps those a cell references at save and
  drops the others. `dxfs` are not session items: a `dxf` a barrier op added stays (append-only,
  ADR-0006 §5.8 reuse-or-append), and its index is the shadow's.
- **Workbook-scoped side effects of content ops**, each matched to a rule: string writes
  append `sst` items (R4); two-half calls and patches append `xf`s and their font, fill, border
  and `numFmt` entries (R4); `set_dynamic_formula` creates or extends the metadata part (kept;
  oracle 1's metadata exclusion); formula and value writes strip caches, set
  `fullCalcOnLoad` and remove `calcChain.xml` (deferred to the save by R3); writes outside
  `dimension` grow it on `main`, but not on the Journal's shadow (C5: decided at the save from
  the changed set, §7.2 step 4).

#### 4.5 Validation (revision 8)

- **At append, on the shadow.** An op is validated by the sequential API's own checks on the
  shadow, plus the adapter's own argument checks (ADR-0021 "scalar validation"). `Err` → that
  error is returned and the **Journal and shadow are unchanged** (ADR-0001 `Err` ⇒
  byte-identical for the shadow; no `seq`, no id allocated; Test oracle 3). `Ok` → R1 decides
  whether the op is applied (§7.1); either way it is appended. Refusal equivalence with the
  sequential API (Test oracle 1 (i)) holds by construction for part A **because R1 skips only
  ops that leave unchanged every state a later validation reads** (census kind and group,
  dependency edges, merges, tables, arrays, `cm`/`vm`; §7.1 R1). An op that would change any of
  it is applied, as sequentially, so the shadow and the sequential workbook validate later ops
  on the same state (review round 8, M1: revision 8 first let R1 skip a shared member's own text
  written back, which left the group whole on the shadow while the sequential call split it, and
  a later `write_cells` of the master and that member was refused only on the Journal side).
- **Validation comes before the no-op judgment** (F13). A skipped no-op must still return the
  refusal the sequential call gives, for example the same value written to a non-anchor cell
  of a merge (`MergedCell`). With the plan-only API (§7.4 C1), the order is: plan (validates
  and resolves the style request) → `Err` is the refusal → `Ok` and a no-op is skipped →
  otherwise apply the plan. Until C1 lands, R1 is **off**: every accepted op is applied, and R2
  removes what a no-op left, except on a shared or array cell, where the write splits the group
  and R2 cannot restore it (§7.1, review round 7, M2); R1 never skips such a write either, so
  both sides split the group in every case. The spike verification confirms it (Appendix B.2):
  the spike's earlier R1, judged before validation (`r1_unvalidated`), accepts `set_number(B6, 5)`
  on a merge's non-anchor cell holding 5 and `set_number(G3, 4)` on an array result cell holding
  4, which the sequential API refuses (`MergedCell`, `ArrayResultCell`). With R1 off, refusals,
  GetPut and the history oracles hold (R2 removes the write-backs). The cost of R1 off was
  measured on a second session made mostly of write-backs: 25 µs per op appended against 8 µs
  with R1 (§7.3).
- **Structural ops** are validated and applied by their one ADR-0009/0018 operation on the
  shadow, whose state already contains every earlier op. If an earlier write makes the
  operation refuse (a write into a cell that would become a non-empty merge anchor, a
  formula whose reference would be deleted, `ReferenceDeleted`), the op is refused. No dry run
  and no replay is needed.
- **Cost.** A keyed op costs its sequential call on the shadow, plus the no-op test, the
  snapshot at its cell's first write and the revert check: 2–3 µs per op (5%) at 110k cells,
  below the noise at 1.1M (spike `ad74d32`, with R1 on). While R1 is off (until C1), a
  write-back-heavy session pays 25 µs per op instead of 8 (§7.3). No reopen, no serialize. A structural op costs one
  ADR-0018 operation (linear in the rows at or after `p` plus the rewritten formulas,
  ADR-0018 §3.8), once: Commit does not run it again. Structural ops are not rare: ExcelJS
  4.4.0's `insertRow`, `insertRows` and `duplicateRow` all call `spliceRows`
  (`lib/doc/worksheet.js` L423, L429, L469). The cost of `k` inserts on a large sheet is
  measured in J0 (Test oracle 10); no figure is claimed here.
- **A call is atomic.** One call may run several operations on the shadow: a splice (up to
  three, §8.2), a flush (§11). (`write_cells` is one sequential call, atomic by itself.) If
  any of them refuses, a splice returns that error, and a flush returns
  `JournalInternal { seq, source }` with the refusal as `source` (§11). Either way the call
  is undone: the log, the key index, the `seq` counter, the vectors (§5.2), the tombstone set
  (§5.5), the echo ends (§6.1), the snapshots and the shadow are as before the call. The **id
  counter is not restored**: ids the call allocated are discarded unissued, so "never reused"
  (§5.1) holds. The shadow is restored by **replay** from the Base (§3.2): `main` has no
  inverse operations and no `Workbook` snapshot, and a snapshot taken before every splice
  would be the clone ADR-0018 §2.1 rejected. A call of keyed ops only, within `truncate_fast`'s
  fast-path conditions (§10.3), may be undone by its cell restore instead, with the same result
  (Test oracle 14).
  Replay costs the ops since the commit mark, on the refusal path only; it is measured in J0
  (oracle 10). Oracle 1's sequential reference of such a call is the same operations with the
  reference workbook restored (from its bytes) on a refusal.
- **Later ops never invalidate earlier ones**: each op was accepted on a state containing all
  earlier ops, so there is no write skew [2-5].
- **Invariant: an accepted Journal always saves.** A Commit that fails anyway is a bug:
  `Err(JournalInternal { seq, source })`, no output, Base and Journal unchanged (§9.3).
  Test oracle 3 asserts it over generated Journals.

### 5. Ids, epochs and position maps

#### 5.1 Id spaces (decided)

- `SheetId::{Base(u32), New(u64)}`, `RowId::{Base(u32), New(u64)}`, likewise `ColId`,
  `ObjectId`. `New` ids come from one monotonic counter per Journal, **never reused**, not
  even after truncation (§10.3), a call undone part-way (§4.5) or compaction (§10). Fluid reuses physical ids [3-13]; here
  reuse would let a new row inherit a dead row's tombstones and origins.
- Row and column ids are **scoped by sheet**: a key always includes its `SheetId`.
- A sheet is identified by `SheetId`, never by name. Rename changes the id → name map; the
  shadow's ADR-0009 operation rewrites formula texts that name the sheet.

#### 5.2 Permutation vectors

Per sheet and axis, the Journal holds the logical order of ids as a **counted B-tree of runs**
(order-statistic tree, [6-2]; piece-tree style [1-3]):

- a Base sheet starts as one run `Base(1)..=Base(1048576)` (16,384 for columns);
- `insert(p, n)` splits a run and adds a run of `n` `New` ids; the last `n` ids are pushed off
  the sheet and **die**. They can hold no content: ADR-0018 §3.2 refuses the insert
  (`ShiftOffSheet`) when the last `n` rows hold a `row` element or an object with content, and
  the shadow has every session write as such an element;
- `delete(p, n)` kills `n` ids and appends `n` `New` ids at the end, so the vector keeps the
  grid's length;
- index → id, id → index, insert and delete are O(log R) for R runs. R grows with the number
  of structural ops, not with the sheet size [6-2].

#### 5.3 Step maps

Each structural op records a `StepMap` (axis, kind, `p`, `n`) [3-12]. It is used to update the
vectors only. **No step map is applied to formula text**, in the View or at Commit (§8.1).
Keyed writes need no mapping: their ids are what makes them immune to structural edits.
(Appendix A's N3 (ii) also read the step map.)

#### 5.4 Id-anchored ranges

A range a barrier op names (a merge, a DV `sqref`, a table) is stored by its corner ids,
not by coordinates, so a stale handle can be detected (§5.5) and replay can apply the op at the
coordinates of its epoch (§3.2). The range's current extent is read from the shadow, whose
ADR-0018 operation applies §3.2's rules; the corner ids give the same answer (Test oracle 6).

#### 5.5 Dead ids

- A structural delete kills its ids. The shadow's ADR-0018 operation removes their cells; a
  write to a deleted cell is gone with it, as ProseMirror drops a step whose position was
  deleted [3-12]. The cell's snapshot is dropped and it leaves the changed set (§4.4).
- A later op that names a dead id (a stale handle) is refused at append (`StaleHandle { id }`).
- References in **formula text** to deleted cells are not dropped: they become `#REF!` or
  refuse, by ADR-0018's rules on the shadow (§8, Q2).
- Dead ids stay in a tombstone set until compaction (§10); the counter never reissues them
  (tombstones and GC separated, as Yjs does [3-9]).

#### 5.6 Copies and moves of ids (decided)

| Operation | Ids |
|---|---|
| rename sheet, move (reorder) sheet | same `SheetId` |
| delete sheet | `SheetId` dead |
| insert / delete rows or cols | surviving ids keep their identity; inserted rows get `New` ids; deleted ids die |
| splice (Q2 (A), §8.2) | as its delete + insert: deleted ids die, inserted rows get `New` ids |
| copy sheet (P3) | new `SheetId`; its vectors start as a copy of the source's vectors at that epoch (same row/col id values, new sheet scope) |
| copy rows or cells, within or across sheets (P6) | **new** ids at the target; content copied as new entries with the copying op's origin |
| cut/paste across sheets (P6) | copy + clear at the source |

### 6. View

#### 6.1 Reads and the two laws

- **normalized** (native, Python, and any reader that wants what the file will say): the
  shadow's read at the id's current position (vector index), with two save-time rules applied
  ahead of the save, so that the read is what a reload of the next output gives:
  - a formula cell (or array result cell) in the **pending strip set** (R3 for the current state) reads with no cached
    value. A read asks this **per cell** (`would_strip(cell)`, C3), defined as "the cell is in
    R3's strip set (§7.1) for the current state", every condition taken from R3 and nowhere
    else (seeds compared as P compares content, style-only dependents when `style_sensitive()`,
    holding `f` and `<v>` or a result cell of an array (or spill) anchor in the strip set
    holding `<v>`, nothing
    subtracted; review round 8, m2; review round 9, M2; Appendix B.2), not
    by computing the whole set: the spike computed the whole set after
    each append (2.0 ms at 110k cells and 5.5 ms at 1.1M for ~1,500 content changes), which an
    ExcelJS-style setter/getter alternation would pay per getter (about 8 s for 1,500 pairs at
    1.1M cells; review round 7, m7). The per-cell cost and the alternating load are measured in
    J1, with C3 (Test oracle 10);
  - a formula cell restored by R2 reads with its original cache (`restore_cell` puts it back),
    unless it is in the pending strip set.
- **echo** (adapters): if the key index has a live `Session` op for `key` whose echo has not
  ended, the adapter returns `raw_input[seq]`; otherwise the normalized read in the
  reference library's projection (ADR-0021 "Cell and range projection"). An op R1 skipped
  echoes like any other.
- An echo **ends** when its key is written again (per style group, §4.3), its id dies, or a
  structural op changes the shadow's text of that session formula (checked, after each
  reference-rewriting structural op, for the session formula ops since the commit mark). The
  end is stored as the ending op's `seq`; `truncate(t)` clears every end with `seq > t`, so the
  echo returns.
- **Session registry indices are not exposed** (F12). Before a save, a session item has no
  stable index: R4 numbers the survivors only at the save, and the spike found a garbage `xf`
  revived by dedupe that renumbers later items. So:
  - a style read returns the **resolved** format (numFmt code, font, fill, border, alignment,
    protection), which is all ExcelJS needs; `style_index()` returns the index only when it
    names a Base item (below the Base's `cellXfs` count) and otherwise says that the style is
    a session style without an index;
  - `sst` indices are never part of a read (strings are resolved);
  - after a save, the items are Base items in the new Base's numbering, and the shadow uses
    the same numbering (R4 compacts the shadow, §7.1), so `set_style_index(i)` takes `i` in
    Base numbering with no translation; an `i` at or above the Base's count is P2;
  - a `dxf` index returned by `add_differential_format` is the shadow's and the output's (dxfs
    are not compacted, §4.4).
- **`dimension` (`!ref`)** in the View is the one the next save writes (§7.2 step 4): the
  Base's element grown by the changed set and rewritten by structural ops. A write-back that
  R1 skips, or that R2 restores on a cell without a carried mark (§4.4), grows nothing. It need
  not cover a Base cell outside a stale Base
  `dimension` that the session only wrote back, or that a structural op moved (the sequential
  path behaves the same for the latter).

The lens laws [4-1] hold in this weakened form, stated separately:

- **View law** (PutGet in session): `get(append(j, set(k, x))) = echo(x)`, for every accepted
  `set`, until the echo ends.
- **Reload law** (PutGet across a save): `get(load(save(j)), k) = normalize(echo(x))`, where
  `normalize` is the adapter's projection of the saved value. It also holds for normalized
  reads: before a save, a normalized read equals the same read after the save and a reload
  (Test oracle 13). Session style indices are outside it, since they are not exposed.
- **GetPut**: `save(load(b))` with an empty Journal is `b` (ADR-0001 Layer 1), and a Journal
  whose ops are all skipped by R1 or restored by R2 changes no byte (§9.2).

#### 6.2 Facades

Cell and row facades handed to adapters are built on demand from the shadow and the vectors,
and are invalid after the next op. They are **not memoized**: rowan dropped memoization
because it about doubled memory [1-7]. An adapter that needs object identity (ExcelJS
handles, ADR-0021) caches its own JS objects by id, not by coordinate, so a handle survives
structural edits.

#### 6.3 Derived indexes

| Index | Rebuilder |
|---|---|
| index ↔ id | the vectors (always current) |
| key → `[seq]` | pushed at append, popped at truncation (§4.3) |
| echo ended | the ending `seq`, set by the triggers of §6.1, cleared by truncation |
| snapshots, changed set | at append (R2), for every target of a call (§4.4); snapshots dropped by a Commit, a closing structural op or a replay that rebuilds them; carried marks set by a closing structural op and dropped only by the cell's death, a Commit or a replay that rebuilds them |
| pending strip set | asked per cell from the changed set and the recorded structural strips (C3 `would_strip`); the whole set only at the save (R3) |
| census, merges, arrays, tables, `!ref`, `sst` reverse lookup | the shadow's own (today's sequential machinery) |

### 7. Commit = serialization of the shadow (revision 8; Q7)

Commit writes the shadow out once. It does not open the Base again, does not compile the log,
and does not reopen its output. What makes the output equal to what a careful compilation would
write is four rules on the shadow, R1–R4, plus the canonical cell form of C7; since the owner confirmed Q7 (2026-11-25) each is a
**normative** part of this ADR. Revision 7's compiled Commit is Appendix A.

#### 7.1 The four rules (revision 8; normative)

| Rule | When | Statement |
|---|---|---|
| **R1** no-op at append | append, **after** validation (§4.5, F13) | An accepted op is logged (origin and echo kept, `applied = false`) but not applied when (a) every cell it targets **exists** (`c` is present), (b) **no target is a shared-group cell (master or member) or an array cell**, and (c) C1's plan for it leaves every target **in its current state under §4.4's state equality** (content with its type, rich runs, formula text, kind and every `f` attribute; `s`, a missing `s` equal to `s="0"`), leaves every other part of each target's node as it is (h1, `cm`/`vm`; review round 8, n1), and changes nothing else a later validation reads (census kind and group, dependency edges, merges, tables, arrays, `cm`/`vm`; C1 reports it). A two-half op (`set_datetime`, `*_with_format`) is a no-op only if both halves are, and a call with several ops (a `write_cells` of several cells, a splice's writes) is skipped only as a **whole**, when every op of it is a no-op; otherwise every op of it is applied, so the shadow never runs a part of a call the sequential side ran whole (review round 9, m5). So a plain string written over a rich string with the same text is applied (the plan drops the runs), and a shared member's own text written back is applied, splitting the group as the sequential call does (review round 8, M1: revision 8 judged R1 by P, which skipped that write and left the shadow's group shape, the input of later validation, different from the sequential one). Condition (b) is deliberately coarse: whether a write on a group cell leaves the group's shape unchanged is not worth deciding, since R1 only saves cost. An op on a **missing** cell is never a no-op, whatever the row/col default: the sequential call creates the cell (with `s`, or without it for a content op), and that `c` changes how the cell is formatted (review round 5, M1: `set_style_index(0)` on a missing cell under a bold `col/@style`). A conditional op on a missing cell is applied and does nothing there, as sequentially. |
| **R2** restore | append, after each applied call, for each of its targets | If a target is back in its snapshot state (§4.4), it is **restored**: `restore_cell` (§7.4 C2) puts the snapshot node back (the parsed `c` with its spans, its cache and its own dirty state as snapshotted; for a `None` snapshot it removes the `c`) **together with the cell's derived state** (census entry, dependency edges, `vm` entry, row index; review round 8, M2), clears an ancestor's dirty flags only when no other descendant is dirty, and the cell's **current difference** ends. A carried mark from an earlier epoch (§4.4) is **not** cleared: such a cell stays in the changed set, content-changed if its carried mark says so (review round 8, M3). If only its **content** is back (`s` differs), `restore_cell` puts the snapshot node and derived state back with the current `s` (a content restore): the cache comes back, and the cell stays in the changed set as a style-only change, so R3 still strips it when an input changed (review round 7, M5). Because C6 rebases the shadow on every output, a snapshot's spans point into the current Base, so a restored cell serializes as its bytes there and Layer 1 can raw-copy a part whose every write was reverted, in the first session and in every later one (review round 7, M1); for the registry parts this relies on R4's return to the Base node (review round 9, m1). |
| **R3** calc state at the save | Commit (§7.2 step 2) | The shadow runs `CalcPolicy::Deferred` (C3): no cache strip, no `fullCalcOnLoad`, no calcChain change at write, by keyed, barrier **or structural** ops. At the save, `finish_calc` applies Q1 (A) **once**, as if the session were one edit. **Seeds**: the **content-changed** cells (§4.4: content compared as P compares it, a shared member's text expanded, group attributes ignored; a carried content mark counts; a missing cell's content is empty, so a cell a style patch created is style-only); plus the style-only changed cells when the workbook is style-sensitive (`style_sensitive()`, made public by C3); **style-only changed means the resolved cell XF differs from the snapshot's (or presence differs), so a change to an equivalent XF is no seed** (§4.4; owner decision 8). The **strip set** is the ADR-0003 dependents (transitively) of the seeds, plus every live id of the session's structural strip records (§4.2 `calc`: ADR-0018 §3.7 or ADR-0009 §12 per op). **Strip test**: every cell of the strip set that holds both `f` and `<v>` at the save, **and every result cell of an array (or spill) anchor in the strip set that holds `<v>`** (`Workbook::dependents` lists them), is stripped; each loses `v`, `t` and an `is` (ADR-0003 §3.3 item 1). **Nothing is subtracted.** This is the sequential `plan_strip`'s own rule (strip every dependent that has a cache; `edit.rs` L740-747): the cells it skips, those the same plan writes, get new content there, a formula without a cache (ADR-0003 §3.1a) or a constant without `f`, and on the Journal side a cell whose last write was such content holds no `f`+`<v>` either, so it is left alone by the same test. A style-only changed cell, a content-restored cell, an R2-restored cell and a hand-off's new master are stripped like any other dependent (review round 7, B1: revision 8 first subtracted the whole changed set, so a formula cell restyled while its input changed kept a stale cache; review round 9, M2: after `set_number(D2, 1)` handed a group off to `C2`, `set_number(A2, 99)` must strip `C2`, which keeps its Base `<v>`, `edit.rs` L809-822 (iv)). With the seeds compared as P compares them, round 7's "subtract the content-changed cells" gives the same output as subtracting nothing: a content-changed cell's last write left it without `f`+`<v>`, and a hand-off's new master is no longer content-changed (the spike's `mutant_r3_subtract_content` is an equivalent mutant; it fails only together with raw seeding). The ADR keeps the simpler statement, nothing subtracted. Spike verification (Appendix B.2) found two wordings of revision 8 that failed and are fixed above: the strip test without array result cells (`set_number(A2, 99)` under `G2:G3 = {A2:A3*2}` stripped `G2` and left `G3`'s `<v>4</v>`; `adr_r3_formula_only`), and seeds compared by §4.4's raw equality (§4.4; `adr_r3_seed_raw`). `fullCalcOnLoad` is set when the strip set has a cell, the session's cell writes changed the set of formula cells (a content-changed cell, dead ids included, gained or lost a formula), **or** a session structural op met its ADR's `fullCalcOnLoad` condition (`calc.needs_full_calc`: ADR-0018 §3.7 sets the flag when any formula is among the op's dependents, **cached or not**, `sheet_ops/grid.rs`), and in no other case (the Base's flag is kept) (ADR-0003 §3.3 item 2, manual mode excepted). The structural clause is needed because a formula with no `<v>` (as openpyxl writes one) is stripped of nothing, so it is in no strip record, yet the sequential op sets the flag for it (review round 10, m3). The spike does not record `needs_full_calc`; it sets the flag whenever the session removes calcChain instead (it counts `chain_removed` as a formula-set change). That is not the same condition: it misses an uncached formula that only shifts with no formula cell moved, and it is stronger than `main` for an op that deletes formula cells no surviving formula reads (`main` removes calcChain there without setting the flag). The spike's oracle 1 checked the flag in one direction only, so neither difference showed; this clause is first run in J2 (Appendix B.2). `calcChain.xml` is removed when the **formula-cell set, counted by id with dead ids included, differs from the Base's** (a cell whose content change gained or lost a formula counts even after a structural op killed its id; ADR-0003 §4.3) **or** a session structural op met its ADR's calcChain condition (`calc.removes_calc_chain`: ADR-0018 §3.7 for a moved or deleted formula cell, ADR-0009 for `delete_sheet`; review round 7, M3; review round 8, m1). A dead id counts with the formula-ness its last write gave it; a Base formula cell deleted by a structural op is covered by `removes_calc_chain` (so oracle 1's "a Base formula cell whose id died is a difference" and this count give the same result; review round 10, n2). (Spike verification: `A5` was `=1+1`; `set_number(A5, 5)`, `delete_rows(4, 1)`: the op deletes no formula, since `A5` is a constant by then, and `A5`'s change died with its id, so revision 8's "a content-changed cell gained or lost a formula" kept the Base's calcChain, which lists `A5`; `adr_dead_mark_drops_fx`.) The structural part is conservative (it strips every recorded cell that still holds a formula, which is what the sequential path did at the op); the spike verified it for row and column ops, and sheet ops stay **to be verified in J2**. A strip made by a save stays: it is in the tree (C3 edits the shadow, C6 rebases it), so the stripped node (`f` without `v`) is the new Base's and a later style-only write to that cell does not bring the cache back. |
| **R4** registries at the save | Commit (§7.2 step 3) | `compact_registries(base_counts)` (C4) keeps the session items (§4.4) that something in the shadow references and drops the others. In part A only a `c/@s` or a `c/@v` of a `t="s"` cell can reference a session item: no part A op sets `row/@s` or `col/@style` (until ADR-0039 D's `set_row_style`/`set_column_style`, post-acceptance note "Three ops for ADR-0039 M2", which also makes session `cellStyleXfs` entries roots), and Base rows and columns reference Base items only (review round 8, n3); C4 still scans `row/@s` and `col/@style` so a later op that sets them needs no change. Survivors are appended after the Base's items in **canonical order**: cells in (sheet order, row, column) order, each item at its first reference, and a `cellXfs` entry's font, fill, border and `numFmt` at their first referencing `xf`. Base items keep their numbers. The shadow's `s` and `v` attributes are rewritten to the new numbers, and its reverse lookups (`sst` text → index, `xf` content → index) are rebuilt (C4), so the shadow keeps the output's numbering after the save. A registry part (`sharedStrings.xml`, `styles.xml`) whose session items were all dropped and whose counts are back to the Base's is put back to its Base node, clean (C4; review round 9, m1: `main`'s string write appends an `si` and sets `sst/@count` on every write, `registry/strings.rs` L240-246, so without this a write-and-revert Journal re-renders the part); a part that keeps a session item is in the allowed diff (§9.1). `sst/@uniqueCount` is the item count; `sst/@count` is the Base's count plus the change in the number of `t="s"` cells (the Base's count is its `@count`; if the Base's `sst` has no `@count`, the output has none either; if the Base has no `sst` part, the Base's count is 0; review round 8, n2): the shadow keeps that change as a running delta (each applied write and restore adds its cell's change; a structural op subtracts the `t="s"` cells it deletes, `calc.sst_cells_removed`), so cells removed by `delete_rows`, `delete_cols` or `delete_sheet` are counted (review round 7, m2; verified by the spike for row deletes, `mutant_no_sst_removed`; `delete_sheet` is to be verified in J2). |

Consequences of the rules, each an oracle:

- **History independence** (Test oracle 11). For keyed ops within an epoch, on cells R2 can
  restore (not shared or array members, nor cells with `f` attributes `set_formula` does not
  write), the output depends only on each cell's final state, not on the writes that led to
  it: a write-back is free, an overwritten value leaves nothing, a style round trip leaves
  nothing (C2's content restore, C7), and registry numbering is canonical. Across a structural
  op the output is equal in P, not in bytes: a cell written before the op and written back after
  it keeps its carried mark (`dimension`, and a strip the epoch-0 history did not need). The
  spike measured both (Appendix B.2).
- R1 is invisible in the output and in later refusals once R2 exists (a write of the same value
  is a revert of length one): it skips only what R2 would restore, and never a write on a
  shared or array cell, which splits the group on both sides (R2 cannot restore that, because
  the `f` attributes differ; review round 7, M2; review round 8, M1). What R1 buys is cost: no
  snapshot and no dirty part for a pure write-back. So R1 is an optimization, not a rule the
  output depends on: R1 off (the state until C1) gives the same output. Its "removed" mutant is
  caught only by a white-box test (oracle 5); its "skips on a group cell" mutant (`mutant_r1_skip_group`, judged on P) by oracle 1's
  fixed case of a shared member written back and then written with its master (§4.5).
- **Canonical cell form** (C7, at the save): every changed cell whose node is not the Base's
  (that is, not restored to its epoch-0 snapshot; a cell with a carried mark that R2 restored to
  a later epoch's snapshot is included, review round 9, m3) is written in one form whatever its
  history: an `s` that resolves to `xf` 0 is absent if the cell's Base node has no `s` or the
  cell has no Base node, and `s="0"` otherwise, whatever `s` the Base node had (review round 9,
  n1); a childless element is self-closing. Without it `set_number(9)`, `set_font(bold)`, `set_style_index(0)`
  on a cell without `s` writes `s="0"`, while `set_number(9)` alone writes none (review round 7,
  M5). The spike's text layer did this; C1–C5 did not.
- A missing rule is never silent: each rule has a mutant that a test catches (oracle 9; in
  spike `ad74d32` all four "rule removed" mutants are caught, R2–R4 by oracles 5, 11 and 12, R1
  by oracle 5's white-box test). A rule stated **wrongly** is a different matter: the spike's
  R3 subtracted the whole changed set (B1) and no test caught it, because the spike's oracle 1
  cache predicate was only its first half. Oracle 9 therefore also lists mutants of the
  rules' details (the B1, M1, M2, M4 and M5 mutants of review round 7). The spike verification
  of revision 8 (Appendix B.2) ran a mutant for each rule and each detail fixed in rounds 7–9;
  every one is caught except two equivalent ones (round 7's subtraction under P-compared seeds;
  R1 (b) in a spike whose R1 never judges a group cell), and it found four wordings that failed
  or were ambiguous, each now kept as a mutant (`adr_*`, oracle 9).

#### 7.2 Save steps

1. **Empty log** since the commit mark: return the Base bytes (GetPut).
2. **Mark the shadow stale** (before anything changes it, so a panic in a later step leaves the
   mark; review round 7, m4), then **R3**: `finish_calc` on the shadow (C3).
3. **R4**: `compact_registries(base_counts)` on the shadow (C4).
4. **`dimension`** (C5): the shadow's writes never touch `dimension`; only structural ops
   rewrite it (ADR-0018 §3.2). Here each sheet's `dimension/@ref` (the Base's, as structural ops
   rewrote it) is grown to cover every cell of the changed set on that sheet, carried marks
   included (§4.4). A cell R1 skipped, a cell R2 restored that has no carried mark, or a cell a
   conditional op left alone (`remove_formula` on a cell without a formula, P1 on a missing
   cell) grows nothing. On a sheet with no changed cell and no
   structural op, the `dimension` element keeps its Base bytes. A sheet without `dimension`
   stays so.
5. **Canonical cells** (C7): each changed cell is put in the canonical form of §7.1.
6. **Serialize the shadow once** (`to_bytes`, recording the new span of every node of each
   re-rendered part for C6): Layer 1
   raw-copies every part with no dirty node; Layer 2 re-renders only dirty nodes (ADR-0001), so
   each changed part is "original byte spans + replaced pieces", as a rope [1-8].
7. **Swap**: `rebase_after_save` (C6) makes the output the shadow's parse source and the
   package's original, and clears every dirty flag; then the stale mark is cleared, the output
   is returned and made the new Base, and §10.1 follows. Only when every step succeeded is the
   output returned. On a failure (or panic) in steps 2–7 the stale mark stays and the shadow is
   rebuilt by replay from the old Base (§9.3).

Commit **reuses** the sequential API, its plans and their tests; there is no second editing
engine and no second run of a structural op. What it adds is the four rules, the canonical
cell form, the one-shot serialization and the rebase.

#### 7.3 Cost and memory (spike `ad74d32`; revision 8 rules, `6339047`)

Synthetic sheet (columns A–J numbers, K `=A{r}*2` with a cache), 2,000 random ops (half
numbers, a quarter strings, a quarter `set_font`/`set_fill`), AMD EPYC 7313P, rustc 1.99.1,
release, single thread, two runs per size:

| | 10,000 rows (110k cells) | 100,000 rows (1.1M cells) |
|---|---|---|
| save, no reopen | 116–122 ms | 1,148–1,198 ms |
| sequential `to_bytes` | 67–69 ms | 690–714 ms |
| **save / sequential `to_bytes`** | **1.68–1.80×** | **1.61–1.74×** |
| compiled save (Appendix A: open of the Base + apply + serialize + reopen), same runs | 8.3–8.6× | 8.1–8.3× |
| append per op (no-op test + snapshot + revert check) | 49.5–51.5 µs (+2–3 µs, 5%) | 362–363 µs (within noise) |
| peak heap during the save | +20.8 MiB | +260 MiB |
| `truncate` to 1,000 of 2,000 ops: `truncate_fast` vs replay | 19–22 vs 305 ms (14–16×) | 116–121 vs 3,210 ms (27–28×) |

- At `ad74d32` (historical; the revision 8 table below supersedes it) the save met ADR-0018
  §3.8's 2× target at both sizes. The term over `to_bytes` is the
  spike's text layer (inflating the Base part, two linear scans; Appendix B), which stands in
  for C2–C8. With them in core the shadow is edited before serializing, and that term goes; the
  260 MiB peak is the layer's part-sized buffers.
- At most **one parsed workbook** is alive: the shadow, before, during and after the save. No
  working copy, no reopen. No worksheet is cloned (ADR-0018 §2.1 rejected a staged clone, 289 ms
  for a 200k-formula sheet with the tree's memory doubled).
- Measured again in J1, with the Commit, against core APIs, not the text layer (Test oracle 10;
  review round 9, m4). C6 (rebase) and
  C7 (canonical cells) add work the spike did not do at all; they are included in the save J1
  measures (§7.2 steps 2–7), not in the figures above (review round 8, m4). C6 is linear in
  the nodes of each re-rendered part (§7.4), not only in the re-rendered nodes.
- **What these numbers do not show** (review round 7). They are the cost of the spike's rules
  at `ad74d32`, and those rules were not all correct: its R3 subtracted the whole changed set
  (B1), and the 20,000 oracle 1 cases that passed checked only the first half of the cache
  predicate. It also ran keyed ops only, one epoch, no shared formulas or arrays, and R1 before
  validation (Appendix B.1). The table below is the remeasurement with revision 8's rules.

**Revision 8 rules** (spike `6339047`: R1 off, R3 as corrected above, epochs and structural ops
supported in the text layer; 10,000 rows, same fixture, ops and machine; **one run** per row;
Appendix B.2):

| | revision 8 rules | `ad74d32` (above) |
|---|---|---|
| append per op (2,000 ops) | 49.8 µs | 49.5–51.5 µs |
| save, kept shadow (Q7 (A)) | 135 ms = **2.01×** a sequential `to_bytes` (calc 2.3, registries 2.3, sheets 60, zip 67 ms) | 116–122 ms (1.68–1.80×) |
| save, reopen after each save (Q7 (A′)) | 155 ms + reopen 158 ms = 313 ms = **4.64×** (save and reopen; the dependency-graph rebuild on the reopened shadow is paid by the next session's appends, below) | — |
| second session (the same ops reversed, mostly write-backs), (A) | append 25 µs/op (R1 off: each write-back is applied, then restored by R2), save 129 ms (1.91×) | 8 µs/op with R1, 107–112 ms |
| second session, (A′) | append 81 µs/op (includes the dependency-graph build on the reopened shadow: about 112 ms over 2,000 ops more than (A)'s 25 µs/op, about 1.7× a `to_bytes`), save 142 ms (2.11×; save only, reopen not included) | — |
| `truncate` to 1,000 of 2,000: `truncate_fast` vs replay | 43 vs 307 ms (7×) | 19–22 vs 305 ms |
| `insert_rows(0, 1)` through the Journal | 799 ms per op; the same op on a bare `Workbook`: 149 ms | — |

- **The 2× target is reached only with the kept shadow, and only within noise** (2.01×, one
  run): the spike does not show it is met. The rise from 1.7× to 2.0× is the epoch support in
  the text layer (Base-node lookups by id for C7, R3's per-candidate cache test), a term that
  goes when C2–C8 are in core; J1 must show the target on C2–C8 (oracle 10). (A′) reopens the
  output (one `from_bytes`, about 2.3× a `to_bytes`) and costs 4.64× for save and reopen,
  measured (Q7 used an estimate of about 4×), plus the dependency-graph rebuild the next
  session pays on the reopened shadow (81 vs 25 µs/op, about 1.7× a `to_bytes` at 2,000 ops).
  So the target depends on C6 (or its reparse fallback limited to the re-rendered parts);
  without C6, (A′) meets correctness, not the target.
- **R1 off costs append time, not output.** A write-back-heavy session pays 25 instead of
  8 µs per op until C1 lets R1 back on (§4.5).
- **The structural figure bounds the spike, not the design.** The 799 ms are the stand-ins
  (serialize the shadow, splice the restored cells back, reopen it, run the op on a copy for
  its record): 5.4× the bare op. In core C2 restores in the tree and C3 returns the record
  from the op itself, so the design's cost is the bare op (§4.5).
- Not measured: 1.1M cells with revision 8's rules, a real C6 span walk, C1–C8 in core
  (all J1).

#### 7.4 Core APIs required

The spike uses `ooxml-xlsx` through its public API only and stands in for each of these with a
substitute (Appendix B). C1–C5, C7 and C8 are Delivery prerequisites of J1's Commit (C2 of J0,
C3's structural part of J2). C6 is a prerequisite of Q7 (A), not of J1: J1 may ship under (A′),
reopening the shadow after each save, before C6 lands (review round 10, m5).
C6–C8 and the extensions of C2–C4 were added after review round 7 (M1, M3, M5, m6).

| Id | Needed in `ooxml-xlsx` / `ooxml-core` | Rule | The spike's substitute | Can the substitute stand in? |
|---|---|---|---|---|
| **C1** | **plan without apply**: validate an op and resolve its style request to an `xf` without changing the workbook (F2), so that the no-op test runs after validation; the plan reports its **targets**, a hand-off's new master included (§4.4), whether a target is a shared-group or array cell, and whether it changes any target's §4.4 state or any state a later validation reads (census kind and group, dependency edges, merges, tables, arrays, `cm`/`vm`) (R1; review round 8, M1) | R1, §4.4, §4.5 | content: R1's content test on a read (plain values and plain formulas only); style: `set_style_index` only, other patches applied and restored by R2; judged **before** validation; in the verification (B.2), R1 off and `handoff_target` (before a content write on a shared master, the first member in (row, column) order, as `plan_handoff` picks it, is snapshotted and tracked) | No for R1: a skipped no-op hides a refusal (F13, shown by the spike: `MergedCell`, `ArrayResultCell`). Until C1, R1 is off (§4.5). Targets: yes for shared groups (`mutant_no_handoff_target` is caught), not for barrier ops. |
| **C2** | **`snapshot_cell(sheet, at)`**: a clone of the `c` node with its spans, cache and dirty state, or `None` for a missing cell. The snapshot also holds the cell's **derived state**: its census `FCell` (kind, text, range, `has_cache`, `results_stripped`, `volatile`, `dynamic`), its dependency edges, its `vm` entry and its row-index entry. **`restore_cell(sheet, at, snapshot, style)`**: put that node back, with `style` = the snapshot's `s` (full restore) or the current `s` (content restore, §4.4), **and put the derived state back** (replace the census entry and dependency edges, the `vm` entry and the row index; drop the `style_sensitive` cache; review round 8, M2: without it a restored formula keeps `has_cache: false` and R3's strip skips its restored cache, or a constant restored to a formula is missing from the census and later refusals differ); restore its own dirty state and clear an ancestor's `own_dirty`/`subtree_dirty` only when no other descendant is dirty (`XmlDocument` needs a count of dirty descendants). With `None` it removes the `c`, and a `row` element the session created for it if that row then has no `c` and no attribute the session set; otherwise the row stays (and is in the allowed diff) | R2, §10.3 | text layer at save: the Base's bytes for restored cells, the Base's bytes with `s` set for content restores (`Act::BaseStyle`), View cache override, carried pins; at an epoch boundary (verification, B.2) `materialize`: the shadow is serialized, restored cells are spliced back as their snapshots' bytes, `dimension` is set back to the epoch's, and the shadow is reopened from that | Output: yes, by the tests (keyed ops, shared and array formulas, row and column ops across epochs). Shadow: no; its nodes stay history-dependent (F11), so the layer carries pins across saves. The layer never touched the shadow's census, so the derived-state restore is untested. |
| **C3** | **`CalcPolicy::Deferred`** + **`finish_calc()`**: no strip, flag or calcChain step at write, structural ops included; one plan at the save (§7.1 R3); a structural op under `Deferred` **returns** its ADR-0018 §3.7 strip set by id, whether it moved or deleted a formula cell, whether it met its ADR's `fullCalcOnLoad` condition (`needs_full_calc`: any formula among its dependents, cached or not), and the `t="s"` cells it deleted (§4.2 `StructuralCalc`); a per-cell **`would_strip(cell)`** and a dry-run `pending_strips()` that do not change the shadow (§6.1); a public **`style_sensitive()`** (today `pub(crate)`, `edit.rs`) | R3, R4, §6.1 | `KeepStaleCaches` + its own decision through `Workbook::dependents` + a text strip; `fullCalcOnLoad` added to the Base's `calcPr` text; calcChain by `Package::remove_part`; the View masks pending strips (whole set after each append) | At `ad74d32`, no for the strip set: the spike subtracted the whole changed set (B1). In the verification (B.2) the spike runs R3 as §7.1 states it; the structural record is taken by running the op on a copy of the materialized shadow under `StripDependentCaches` (only cells holding a cache are recorded, as `plan_strip` does), so the record of a real `Deferred` op is not compared; `needs_full_calc` is not recorded (the spike sets `fullCalcOnLoad` whenever calcChain is removed instead, §7.1 R3). Style-only changes strip nothing in the spike (no style-sensitive workbook). |
| **C4** | **`compact_registries(base_counts)`**: drop session `sst`/`xf`/font/fill/border/`numFmt` items no cell references and renumber the survivors canonically, in the shadow, rewriting the `s`/`v` of the cells that use them, and **rebuild the reverse lookups** the shadow uses for dedupe (`sst` text → index, `xf` content → index); a part left with no session item and with `count`/`uniqueCount` (and the other registries' counts) equal to the Base's is replaced by its Base node (after C6, the current Base's) and its dirty flags cleared (review round 9, m1) | R4, §6.1 | text layer at save + carried shadow → Base index maps + translation for `set_style_index` and the View | Output: yes. View: no; an unsaved session `xf` has no stable index (F12). |
| **C5** | **`dimension` at save**: in a Journal's shadow, cell writes do not touch `dimension`; structural ops rewrite it as ADR-0018 §3.2 says; the save grows it by the changed set (§7.2 step 4). One rule, no "or recompute" | §7.2 step 4, §6.1 | the layer rewrites the `dimension` element | Yes |
| **C6** | **`rebase_after_save(output)`**: during the save's serialization record, for **every** node and text of each part Layer 2 re-rendered, the span it occupies in the output, not only for the re-rendered nodes: Layer 2 copies clean nodes and clean start/end tags from `src[span]`, so every clean node after the first change moves (a node inside a raw-copied subtree gets its old span plus that subtree's offset delta). Raw-copied parts keep their spans. Then make the output the parse source of every `XmlDocument` and the original of the `Package` (Layer 1's raw copy), and clear every dirty flag. Afterwards "dirty" means "differs from the current Base" again (review round 7, M1; review round 8, M4). Cost: linear in the nodes of the re-rendered parts (oracle 10). If J1 finds the span walk too intrusive in `ooxml-core`, the fallback, with the same oracles, is to reparse each re-rendered part from the output and rebuild that sheet's census and indexes as at open (snapshots are dropped at the save, so no node identity is needed); the choice is recorded in J1. Until C6 lands, the shadow is reopened from the output after a save (Q7 (A′)) | R2, §7.2 step 7, §10.1 | none needed: the layer opened the **new** Base lazily at every save and carried pins; in the verification (B.2) also (A′) `reopen_after_save` (`EJ_REOPEN=1`), and a session with a structural op always reopens after its save | No for the span walk, which the spike does not have. The rebase's **effect** is tested in both modes: the second-session cases of oracles 12 and 13 pass under (A) and (A′), and `mutant_no_rebase` (restores read the first Base) fails them. |
| **C7** | **canonical cell form at save**, in `ooxml-xlsx` only: for each changed cell whose node is not the Base's (a cell restored to a later epoch's snapshot included; review round 9, m3), an `s` resolving to `xf` 0 is absent if the Base node has no `s` or there is no Base node, and `s="0"` otherwise (review round 9, n1), and a changed `c` with no children is replaced by a fresh empty-element node (own-dirty, rendered `<c …/>`). Layer 2's default rendering is **not** changed, so docx and pptx output is unaffected (§7.1, review round 7, M5; review round 8, m5) | §7.1, oracle 11 | the text layer wrote every written cell in a canonical form (`xf` 0 as the Base wrote it, self-closing) | Output: yes, for the cases tested. Not provided by C1–C5. |
| **C8** | **cell state reads**: a cell's `f` attributes (`t`, `ref`, `si`, `ca`, `aca`, …) as a typed read, and its rich runs, those of a **shared** rich string (`si`) included, which §4.4's state equality and R1's P comparison need and the public API does not expose (F2) | R1, R2, §4.4 | `Sem` (value or formula text, `f` attributes, `t`, rich flag, `s`) read through the cell's raw node; the rich flag only for inline strings | Partly: no runs, and no shared rich strings (the fixture has none). A shared member's expanded text (for R3's seeds and P) comes from a reference shifter for plain A1 references (`project::translate`). |

C2 (the dirty-descendant count) and C6 (parse source, spans, the package's original) change
`ooxml-core`'s Layer 2, which docx and pptx share. Each must pass every format's ADR-0001 tests
and the python-pptx oracle, with byte-identical docx/pptx output for unchanged inputs (review
round 8, m5). C7 stays in `ooxml-xlsx`.

**F11 traces and the API that removes each** (review round 7, M5):

| Trace (Appendix B) | Removed by |
|---|---|
| `s="0"` from `set_style_index(0)` on a cell without `s` | R2 (C2) when the cell is back; C7 otherwise |
| a formula written away and back loses its cache | C2 full restore; C2 content restore when only `s` differs |
| `<c …></c>` for a node that lost its children | R2 (C2) when the cell is back; C7 otherwise |
| a strip made by a save lost by a later style-only write | C3 strips in the tree; C6 makes the stripped node the new Base's |
| a garbage session `xf` revived by dedupe | C4 (drop, renumber, rebuild the reverse lookup) |
| `fullCalcOnLoad` not monotone on the shadow | C3 (`Deferred` sets no flag at write; `finish_calc` decides once) |

With C1–C8 in core the shadow equals the output after a save, the carried state goes away, the
View has stable indices, and Commit is `finish_calc` + `compact_registries` + `dimension` +
canonical cells + `to_bytes()` + `rebase_after_save`. A cheap per-part `serialize_into` is not
needed once these edit the tree; the spike reached 1.6–1.8× without it (2.0× with its epoch
support, §7.3).

### 8. Formulas and references

#### 8.1 Formula text written in the session (decided)

- A formula op keeps its text as given, plus its birth epoch. It is rewritten in **one
  place only**: by the ADR-0018 (or ADR-0009) operation of each later structural op that
  rewrites references, on the shadow at append. The output is the shadow's text.
- Example (Test oracle 1, fixed case): epoch 0 writes `A1 = B5*2`, then
  `insert_rows(3, 1)`. Both the shadow and the output hold `B6*2`. A step-map translation on
  top would give `B7*2` (oracle 9 mutant).
- The text is **not** converted to id form: Apple's id-based references [3-16] would
  re-render every formula, and ADR-0001 requires that a formula no edit touches keeps its
  bytes.
- Base formulas, names, CF/DV, charts and every other registry place (ADR-0018 §2.2) are
  rewritten by the same operation; the Journal adds nothing there.

#### 8.2 Two kinds of structural op

| Kind | Who issues it | Runs as |
|---|---|---|
| **Excel semantics** (`insert_rows`, `delete_cols`, …) | native, Python, adapters | one ADR-0018 operation |
| **Splice** `splice(axis, p, d, values[i])` (ExcelJS `spliceRows`/`spliceColumns`, and `insertRow`, `insertRows`, `duplicateRow`, which call it) | adapters | by **Q2 (A)** (decided): `delete(p, d)` if `d > 0`, then `insert(p, i)` if `i > 0`, then the `i` rows' cell writes as keyed ops of the splice's `seq`. Its sequential reference is the same three calls |

ExcelJS 4.4.0 (`lib/doc/worksheet.js` L483-548, probe in review round 1): `spliceRows` moves
rows' values, styles and heights, does **not** rewrite cell formulas (`A1 = B5*2` stays after
`spliceRows(2, 0, …)`, also after reload; `SUM(B2:B5)` moved to `C7` unchanged), **does**
rewrite defined names (`S!$B$5` → `S!$B$6`, via `definedNames.spliceRows`), and drops a note
on a moved cell. ADR-0022's notes already record that the adapters' splice and the Rust
whole-row API "have different semantics".

#### 8.3 Formula caches

The cache rule is **Q1 (A)** (decided): ADR-0018 §3.7 + ADR-0003 §3.3. Revision 8 (Q7)
applies it once at the save over the changed set and the structural ops' recorded strips
(R3, §7.1).

### 9. Locality and atomicity

#### 9.1 Locality (ADR-0001)

- The output differs from the Base only inside the **union of the allowed-diff rows** (ADR-0014
  §2's data table, ADR-0018 oracle 1) of: each cell of the changed set (every target that
  differs, a hand-off's new master included, §4.4); each cell of R3's strip
  set, `calcPr` and `calcChain.xml` as R3 decides; the registries' appended items and counts
  (R4); each sheet's `dimension` (§7.2 step 4); the row or column of each row/col property op
  (review round 9, m2); and each structural and barrier op. This is
  ADR-0001's T2 for a Journal, and Test oracle 4 checks it. A cell R1 skipped, or R2 restored
  without a carried mark (§4.4), contributes no row; a restored cell with a carried mark is in
  the changed set and has its row.
- Parts no op reaches are raw-copied (Layer 1); nodes no op reaches, and restored nodes, keep
  their spans (Layer 2). A structural op parses every worksheet (ADR-0018 §2.1 step 1) but
  re-renders only the nodes it changes.

#### 9.2 No-ops and write-backs

R1 and R2 (§7.1) together make a read → modify → write-back of a region change only the cells
the caller changed, and make reverting a value remove its edit (ADR-0021's SheetJS rule): R1
skips the write of a value a cell already holds, and R2 restores a cell whose writes ended where
they started, its cache included, so a value changed and reverted under a dependent formula
strips nothing. Neither grows `dimension` (§7.2 step 4), except that a cell with a carried
mark from an earlier epoch stays in the changed set (§4.4). The View still echoes each op until its
echo ends or compaction (§10.1). An op on a missing cell is never a no-op (R1). Revision 7's
Commit-time no-op test is Appendix A.5.

#### 9.3 `Err` ⇒ byte-identical

| Failure | Effect |
|---|---|
| append refused (§4.5) | Journal and shadow unchanged: same ops, `seq` counter, id counter, snapshots, View reads |
| a splice or flush refused part-way (§4.5) | the whole call undone: log, key index, `seq` counter, vectors, tombstones, echo ends, snapshots, shadow (by replay) as before it; ids it took are discarded; a flush returns `JournalInternal` and breaks the Journal (§11) |
| op poisons the shadow (internal) | the op is not appended; the shadow is rebuilt by replay; `JournalInternal` |
| save fails before step 2 of §7.2 | no output; Base, log, shadow, snapshots and changed set unchanged; `JournalInternal`; a retried `save` gives the bytes the first would have given (F14, tested in the spike) |
| save fails in steps 2–7 of §7.2 (bug, injected fault, panic) | no output; Base and log unchanged; the shadow was marked stale at the start of step 2, before anything changed it, so a panic leaves the mark too (review round 7, m4); it is rebuilt by replay from the Base, which gives back the state before the save (Test oracle 12); `JournalInternal`; a retry starts from scratch |
| the replay of that rebuild (or of any rebuild, §3.2) fails | the failure is deterministic (a bug in a sequential call or a rule), so a retry would fail again: the call returns `JournalInternal` and the Journal is **broken** (`JournalBroken`, §12): only `truncate` and reload are accepted, as after a failed flush (§11) |
| poison inside a save step (ADR-0003 §3.1) | as the second row |

Atomicity is structural: the Base is not touched until the swap (MVCC [2-4], shadowing
[2-7]). This replaces ADR-0021's byte-snapshot staging and ADR-0023's per-transaction
`Workbook::fork()`.

What this mode gives up (F14): no second engine re-derives the output from the Base, so a
**silent** bug in a sequential call, or a history-dependent trace that R2 and R4 do not cover,
reaches the output. A poisoning is still caught (`JournalInternal` + replay). The guards are
Test oracle 1 against the sequential reference, 11 (history independence), 12 (replay from the
Base gives the same bytes as the live shadow) and 13 (bisimulation after a save).

### 10. Compaction, second save, truncation (revision 8)

#### 10.1 After a successful Commit

- The output bytes become the new Base. The shadow is **kept**; it is not reopened from the
  output (revision 7's §10.1 reopen is not done). After steps 2–5 of §7.2 its tree holds what
  the output holds, and after step 7 (`rebase_after_save`, C6) its parse source, spans and the
  package's original are the output's and no node is dirty. Without C6 the spans of a node
  kept from before the save would still point into the old Base, and a second session that
  writes a saved cell and back would restore the **pre-save** bytes with `Ok` (review round 7,
  M1). Test oracle 13 checks that the shadow behaves as a Journal opened from the output would:
  same refusals, same normalized reads, same next output.
- The log is emptied; the commit mark is set to the last `seq`. The snapshots, the changed
  set and its carried marks, the structural `calc` records and the `sst/@count` delta are
  cleared: the new Base is
  the reference of the next session. Strips made by the save are in the new Base (C3, C6).
- Session items are Base items now, in the shadow's numbering, which R4 made the output's.
- **Origins are not folded away.** Each live `Session` op leaves an **echo record**
  `(key → seq, api)`, so the adapter keeps echoing after save, as ExcelJS does for its
  in-memory objects [7-2]. An echo record ends as §6.1 says.
- **Ids survive compaction.** The vectors are kept (run-compressed), so ids that handles hold
  stay valid. Dead ids leave the vectors; the counter keeps them unissued.

#### 10.2 Second save

The second Commit's Base is the first Commit's output. An empty Journal saves it
byte-identically; a non-empty one is local to it. In the spike a second session of the same ops
reversed (mostly no-ops) saved the Base bytes at 1.1M cells; that result rests on the text
layer opening the new Base and carrying pins, so it is **not** evidence for C6 (Appendix B;
review round 8, m4). The verification (Appendix B.2) ran oracle 12's two second-session fixed
cases (round 7 M1, round 8 M4) and their bisimulation under both (A) and (A′): byte-equal to the
first session's output; `mutant_no_rebase` fails all three. This tests what the rebase must
achieve, not C6's span walk, which the spike does not have. A′'s cost is measured (§7.3).

#### 10.3 Truncation

- `Journal::truncate(seq)` drops every op with a larger `seq` from the log, pops the key
  index, cuts the ends and `next_seq` back to `seq + 1`, and **rebuilds the shadow before it
  returns** (by `truncate_fast` when the cut allows it, else by replay; designer decision 2,
  2026-12-02): a replay that fails is the caller's error, not a surprise at the next read, and
  leaves the Journal broken. The id counter is not rolled back. This is how ADR-0023-style transactions
  (`with wb.transaction():`) roll back, without a snapshot of the parsed parts.
- **`truncate_fast(seq)`** gives the same result without a replay when every cut op is a keyed
  op: for each cell a cut op targeted, `restore_cell` puts back its snapshot (C2; a `None`
  snapshot removes the cell), then the ops that targeted that cell **from the one that took
  its current snapshot** up to `seq` are applied again through §7.1's rules (none when that op
  is itself cut). Ops before the snapshot are already in the snapshot; re-applying them would apply birth-epoch text on top of a node a
  structural op has rewritten (review round 7, M4: `A1 = B5*2`, `insert_rows(3, 1)` kept, a
  write to `A1` cut, gives `B5*2` instead of `B6*2`). It falls back to replay when a cut op is
  structural, barrier or a row/col property op (which targets no cell, so no restore would undo
  it; review round 9, m2), when a cell has **no snapshot record** in the current epoch (a `None`
  snapshot is a record: the cell was missing), or when **any cut op or any op it would
  re-apply belongs to a call with more than one target, or targets a shared-group or array
  cell** (review round 8,
  M5: a kept write to a shared master hands off to `C2`, a cut write to `C2` hands off again;
  restoring `C2` and re-applying the kept op on a master that is already a constant leaves
  `C2` a member of a group without a master, where replay makes it the master). A
  `write_cells` of more than one cell is therefore a replay too; the fast path covers single-cell keyed ops on
  ordinary cells, the common case it was measured on.
  It must give the same reads and bytes as replay (Test oracle 14). In the spike (which
  writes snapshots back with ordinary writes, and falls back for missing, empty, rich, inline
  and shared-formula cells) it was 14–28× faster than replay (§7.3). The verification (Appendix
  B.2) ran it across epochs with re-application from the current epoch and the fallbacks above
  (replay for any cut structural op or `write_cells`, and for any cut or re-applied op on a
  group cell): 3,000 random cuts, 790 on the fast path, all equal to replay in reads and bytes;
  the round 7 M4 case passes, and `mutant_tf_from_mark` and `mutant_tf_no_restore` fail it; 43 vs
  307 ms at 10,000 rows. The round 8 M5 hand-off cut is not reached, since the spike falls back
  for every group cell, and barrier and row/col property ops are not run.
- **Call boundaries.** `truncate(seq)` and `truncate_fast(seq)` accept only a `seq` at a call
  boundary: the last op of a call (a `write_cells`, a splice, a flush) or the commit mark. A
  `seq` inside a call is refused with `TruncateInsideCall { seq, call_end }` and changes nothing:
  cutting there would leave a partial call that was never accepted, against §3.2's "re-applies
  only ops that were accepted on the same prefix", and a hand-off's choice and
  `SharedFormulaMaster` are decided per call (review round 9, m5). Adapter transactions hold
  call-boundary `seq`s, so they never meet it.
- `truncate(seq)` with `seq` below the commit mark is **refused**:
  `Err(TruncateBeforeCommit { seq, committed })`, Journal unchanged. Committed ops are in the
  Base and cannot be cut. A save inside an open transaction is refused by the binding and
  the adapters (Q5 (A)), so a transaction's rollback never meets this error.

### 11. The Wasm and binding boundary

- Nothing is serialized before Commit; an op costs its call on the shadow.
- Adapters **may buffer** appends and send them as one typed-array batch (at a getter, a
  save, or a size limit), but only ops that the JS-side classifier (ADR-0021 projection, ids
  from the View) proves acceptable. Any op that could be refused is flushed and appended
  synchronously, because the reference libraries throw at the call site.
- A flush is one call (§4.5). If op `i` is refused (a classifier bug, or a state-dependent
  refusal such as `StyleTableFull` that the classifier cannot see), the whole flush is
  undone and the Journal is **broken**: the call that caused the flush (a getter, `write`,
  `writeBuffer()`, a size limit hit by a setter) throws `JournalInternal { seq, source }`,
  where `seq` is the one op `i` would have had; every buffered call since the last flush is
  as if never made; every later call except `truncate` and reload throws
  `JournalBroken { at }` (Q6). The caller was told those calls succeeded, so continuing, or
  saving the earlier ops alone, would lose them silently.
- Very large sheets are serialized part by part with ADR-0010's serializer rules; a SAX-style
  rewrite of a part [7-5] is a later optimization, not part of this ADR.

### 12. Errors

| Error | When |
|---|---|
| (existing kinds) | append refused by the sequential API on the shadow: the same error |
| `Unsupported { op }` | a part B op whose prerequisite has not landed (§4.1) |
| `StaleHandle { id }` | an op names a dead id (§5.5) |
| `TruncateBeforeCommit { seq, committed }` | truncation below the commit mark (§10.3) |
| `TruncateInsideCall { seq, call_end }` | truncation at a `seq` inside a call of several ops (§10.3) |
| `TruncatePastEnd { seq, last }` | truncation to a `seq` beyond the last op taken (`last` is `current_seq()`; owner decision 2026-12-02); nothing changes (§10.3) |
| `JournalInternal { seq, source }` | a save, replay or shadow apply failed after acceptance (a bug), or a refused flush (§4.5, §9.3, §11) |
| `JournalBroken { at }` | any call but `truncate` or reload after a failed flush (`at` is the flush's start `seq`; §11, Q6), or after a replay that failed (`at` is the commit mark; §9.3, review round 7, m4). A broken Journal accepts `truncate(seq)` only for `seq <= at` (that is `seq == at`: it rebuilds from the Base); a larger `seq` is refused with `Broken { at }` (§10.3, designer decision 3, Q6 (A)) |

### 13. Relationship to other ADRs

#### 13.1 ADR-0001

Kept unchanged: Layers 1–3, T1/T1b/T2, `Err` ⇒ byte-identical. The Journal adds two
guarantees on top: locality is checked against the Base for the whole Journal (§9.1), and a
failed Commit cannot reach the caller as a poisoned state (§9.3).

#### 13.2 ADR-0003, ADR-0009, ADR-0014, ADR-0017, ADR-0018

Their operations run once, on the shadow at append; the output is the shadow's. Their refusals
keep their error kinds and their oracles keep applying. ADR-0003 §3.3 and ADR-0018 §3.7 run once
per save instead of once per write (R3, `CalcPolicy::Deferred`). Additions on `main`: P1 and P2
(§4.1), and C1–C8 (§7.4), all listed in Delivery.

#### 13.3 ADR-0021 and ADR-0022 (uncommitted): what is replaced

Neither ADR numbers its sections; sections are named by heading.

| ADR | Section / decision | Replaced by |
|---|---|---|
| 0021 | **"Mutation and ownership"**, ExcelJS bullet: per-setter staging from the last committed bytes, publish candidate bytes and read view | Journal append on the shadow + View (§3.2, §4, §6); Commit at `writeBuffer()` (§7) |
| 0021 | **"Mutation and ownership"**, SheetJS bullet: baseline diff of enumerable properties at `write`, disposable workbook per write | the adapter appends ops when it detects the change (or at `write`, as one batch, §11); Commit (§7). The rules "reverting a value removes that edit" and "an unchanged write returns a copy of the original bytes" are kept as §9.2 and GetPut |
| 0021 | **"Mutation and ownership"**, handle identity by load generation and coordinate | handles keyed by id (§6.2); reload starts a new Base |
| 0021 | **"Rust changes and transaction choice"**, paragraphs 2–3: byte-snapshot staging vs a Rust candidate | Commit by serializing the shadow (§7, §9.3); the comparison is closed |
| 0021 | **"Cell and range projection"**: "accept insertion only within [the original range]", "reject deletion or modification of `!ref`", "reject structural, range, removal … changes" | lifted as restrictions of the mechanism; whether each is lifted for an adapter is measured with the differential harness, not decided per item |
| 0021 | **"Acceptance criteria"** 4 (staging failure isolation) and the staging part of 5 | Test oracles 3 and 5 here |
| 0022 | **"Decision"**, paragraph 1: "Existing XLSX mutations continue through the lossless workbook and edit APIs. A future edit batch must validate before committing and preserve existing edit-refusal behavior." | §4.5 and §7: the edit batch is the Journal |
| 0022 | Implementation notes on the XLSX document adapters' **edit mechanism**: candidate documents per edit; table handles with per-handle pending edits; "byte-snapshot to Rust-held staging" measurements; "ExcelJS row splice with notes and formula ranges" (clear-and-rewrite of shared groups and arrays in two plans) | §4 ops, §5 ids, §8.2 splice, §7 Commit. The behaviours these notes pinned become differential-harness cases |
| 0022 | **Kept**: XLSB projection and generated option mappers ("Decision" paragraphs 2–4, "Spike", "Spike outcome", XLSB notes), "Streaming XLSX write/read primitives", "Node ExcelJS model container" | not affected (no Base or a different codec) |

Also kept from ADR-0021: Context, Upstream comparison, "First milestone" surfaces and option
matrix, "Distribution and naming", "Tree shaking", Wasm initialization, the projection
classification table (it becomes the echo/normalized projection of §6.1).

#### 13.4 ADR-0023 (uncommitted)

Affected:

- §6.2/§6.3 workbook-scoped batches and group-wise clears become batches of journal ops;
  `write_changed_cells` is §9.2 (R1, R2);
- §11.2 transactions become `truncate(seq)` (§10.3) instead of `Workbook::fork()`; a save
  inside a transaction is refused (Q5 (A));
- §5 `read_range` reads the View in normalized mode;
- §9 (lifting the classifier) and §10 (packaging, CI) are unaffected.

ADR-0023 is rewritten on this basis before its review round 2, now that this ADR is accepted
(owner decision Q4).

### 14. Compatibility work

No per-item SheetJS/ExcelJS fixes are resumed. After J4 (Delivery), a **differential
harness** runs the same op sequences through the reference libraries and through the
adapters and compares the results (among its cases: a Base cell outside a range-shaped stale
`dimension`, written back unchanged, which is absent from SheetJS `sheet_to_json` after
reload, §6.1); it is a follow-up with its own task, and its results
replace the per-item ledger.

## Test oracles

1. **Sequential equivalence (proptest)**: *sequential application ≡ Journal + Commit (§7)*,
   under the projection below. (Revisions 2–7 stated it as "≡ normalize, then compile";
   normalization is Appendix A.)
   - **Sequential reference**: open the fixture as a `Workbook` and call the public Rust API
     for each op immediately. Ops the API refuses are dropped (`Err` ⇒ byte-identical).
   - **Journal path**: append each op, then Commit.
   - **Assertions**: (i) a **part A** op is refused at append **iff** the sequential API
     refuses it, with the same error kind (part B ops are excluded: P2's indices are accepted by
     the sequential API, §4.1, F8); (ii) both Commit and the sequential save succeed; (iii) the
     two outputs have equal projections **P**; (iv) each output satisfies every validity
     predicate below, against its own Base.
   - **P** is a model extracted from each output; two outputs are equal iff their models are
     equal. **Modeled, compared as values**: per sheet, every cell's value (shared strings
     and rich runs resolved to text and runs), value type, and formula text and kind (shared
     members expanded to their own text; array and dynamic ranges); a formula cell's value
     and `t` are not here but in the cache exclusion below; every cell's **resolved**
     style (the `xf` with its numFmt code, font, fill, border, alignment, protection, named
     style and unknown attributes, by content, not index), where every present `c` is a cell,
     an empty one (no value, no formula) included, and a missing cell is absent from the
     model (a missing cell and an empty `c` with the same resolved style are different);
     row/col properties; **h1** (Q3:
     unknown attributes and extension children of `c`/`row`/`col`, as attribute maps and
     canonical XML); sheet views, panes and selections; every range feature and object (with
     `dxf` resolved); sheet list, order, names, states; defined names; every registry place of
     ADR-0018 §2.2; `docProps/app.xml` as canonical XML; for every
     `c` with `cm` or `vm`, the content of the metadata block each resolves to (a map
     cell → block content, not a set of blocks, so a cell pointed at another block of the
     same set differs; review round 6, m3); the part set, relationships and
     content types except `calcChain.xml` and the metadata part. **Not modeled**: every other
     part and element is compared byte-for-byte.
   - **P excludes**, each replaced by a predicate (on **both** sides unless the row says so):

     | Excluded | Why it may differ | Predicate instead |
     |---|---|---|
     | `sst` item order and unused items | R4 drops unused session items and numbers survivors canonically; the sequential registries are append-only | both: `@uniqueCount` = item count; every index in range. Journal side only: `@count` = the Base's count plus (the number of `t="s"` cells in the output minus that in the Base), counted directly over every sheet, so cells removed by structural ops count (R4; review round 7, m2); absent iff the Base's `sst` has no `@count`; a Base without an `sst` part counts as 0 (review round 8, n2). The sequential side is not held to `@count`: on `main` a number written over a shared-string cell leaves `@count` unchanged (F4, A.8) |
     | order and unused entries of `cellXfs`, fonts, fills, borders, `numFmts`, `dxfs` | R4 keeps fewer `xf`s; R1/R2 append none for no-ops and write-backs | every `s` and `dxfId` in range; equality is through resolution in P. Journal side only: no unreferenced session item (R4) |
     | shared-group hand-off shape | the sequential side writes `si` and `ref` of a split group by its own history; R2 compares `f` attributes, so a cell that was handed off is never restored on the Journal side either, and both sides split the same groups (R1 never skips a write on a group cell, review round 8, M1), but the split groups' attribute bytes are not part of P | per-cell formula text in P; the hand-off's new master is in the Journal's changed set (§4.4), so oracle 4 and the `dimension` predicate cover it |
     | metadata part: presence, its relationship and content type, order and unreferenced types and blocks | a `set_dynamic_formula` on a cell a later structural op deletes leaves it on both sides; a restore (R2) of a dynamic-array cell can leave the block its session write added unreferenced | both: every `c/@cm` and `c/@vm` resolves to a block in range; a Base metadata part is kept; a Base without the part gains one only if the side's log has a `set_dynamic_formula`. Blocks and parts no `c` references may remain on either side |
     | `dimension/@ref` (SheetJS `!ref`) | the sequential call grows it on every write, a no-op included; the Journal grows it only by the changed set (§7.2 step 4) | both: present iff the sheet's Base (or new-sheet template) has it. Sequential side: covers every surviving cell it wrote, a written cell being one the plan of any call it ran targets, barrier ops included; a cell a conditional op skips (`remove_formula` without a formula, P1 on a missing cell) is not written. Journal side: covers every surviving cell of its changed set **and**, without reference to the changed set, every surviving cell that a keyed or barrier op of the log targeted and whose value, type, resolved style, presence or formula-ness (has `f` or not) differs from the Base cell with the same id, or that has no Base cell (review round 8, M3; formula text is left out because a structural op rewrites it without a write); on a sheet with no changed cell and no structural op, the `dimension` element has the Base's bytes |
     | presence of `calcChain.xml` | the sequential path removes it on any formula-set change, even a reverted one | present only if the side's formula-cell set equals its Base's (by id: a Base formula cell whose id died is a difference) and no structural op of the side met its ADR's calcChain condition (a formula cell moved or deleted, ADR-0018 §3.7; `delete_sheet`, ADR-0009; review round 7, M3; review round 8, m1), and then byte-equal to the Base's |
     | cached values `<v>` and `fullCalcOnLoad` | R2 restores reverted caches and R3 strips only over the changed set, so the Journal side strips less (Q1) | both: a kept `<v>` (of a formula cell or of an array result cell) is byte-equal to the Base's for that cell id, **and** no cell it reads (ADR-0003 dependents, transitively) differs **in content** from the aligned Base cell: value, type, formula text with shared members expanded; a style difference counts only when the workbook is style-sensitive (both halves are required; the spike checked only the first until its verification, review round 7, B1; "differs in P", the earlier wording, fails on the **sequential** side, which strips nothing for a style-only change of an input, Appendix B.2); the Journal's strip set ⊆ the sequential strip set. **Structural direction** (review round 8, M6), checked by id against the sequential reference's own record: the harness records, at each structural op of the sequential side, the cells that op's ADR strips there (ADR-0018 §3.7 or ADR-0009 §12, white-box, by id); every such cell that is alive and holds `f` in the Journal's output has no cached value there. This covers what "no cell it reads differs" cannot: `ROW()`, `CELL`, `ADDRESS`, `OFFSET`/`INDIRECT` with text, whole-column references whose content shifts, shrunk ranges and names, and references turned `#REF!`, all stale with every read cell equal. **Probe clause**
     (review round 9, M1), independent of the sequential side's record, which lists only cells
     that held a formula when the op ran: the harness also runs a **probe**, the Base with only
     the log's structural ops applied in order (no keyed or barrier ops), recording at each the
     cells its ADR strips (ADR-0018 §3.7 or ADR-0009 §12, by id, white-box); every cell that a
     log op targeted and that holds `f` and a `<v>` in the Journal's output, and that the probe
     stripped, is a failure (such a `<v>` can only be the Base's, by the first half, and the
     probe shows a structural op of the log made it stale). A case whose probe refuses a
     structural op skips this clause, and such cases are counted. `fullCalcOnLoad` (not in manual mode), **in both directions**: on each side it is set if and only if the Base had it, a cache of a cell the side did not write was stripped, the side's cell writes changed its formula-cell set (ADR-0003 §3.3 item 2), or a structural op of the side met its ADR's `fullCalcOnLoad` condition (any formula among its dependents, cached or not; ADR-0018 §3.7; review round 10, m3); the one-directional "set if" of revision 8 caught neither a missing nor an extra flag; the stronger "or any formula written" of revision 7 does not hold on `main` (F5, A.8) |

     Why this does not hollow the equation: everything a consumer reads after load (values,
     formulas, resolved formats, structure, features, names) is in P, and `!ref` is bounded
     by its predicate. What is excluded is
     either storage layout (indices, order, unused items) or state the consumer recomputes
     (calcChain, caches), and each has a predicate that catches the one visible risk, a
     stale cache or a dangling index. The Journal side is further bounded by oracles 4, 5 and
     11. Any other difference fails.
   - **Generator**:
     - fixtures: a synthetic workbook with every guarded feature (merges, shared groups,
       arrays, CF/DV with relative formulas, a table with totals, names, a second sheet that
       refers to the first, sticky-end ranges), formula cells on the second sheet with a 3-D
       reference, a reference at the last row and column, and a reference that makes
       `delete_sheet_strict` refuse; rows with `customFormat` and `col/@style` over missing
       cells; a merge whose non-anchor cell holds a value (F13); and the
       committed POI fixtures ADR-0018 uses;
     - ops: 1–32 per case, drawn from every part A row of §4.1; structural ops (splice
       included) about 1 in 5; coordinates biased to boundaries (`p = r1`, `p = r2 + 1`, the
       last row, merge anchors, shared-group edges) and to cells earlier ops wrote;
       `set_style_index` only with Base indices or indices out of range on both sides (F8);
     - formulas in the fixtures and the values (J2): position-dependent ones (`ROW()`,
       `COLUMN()`, `CELL`, `ADDRESS`, `OFFSET` and `INDIRECT` with text), whole-column and
       whole-row references, named ranges read through `ROWS`/`SUM`, and 3-D ranges, so that the
       structural direction of the cache predicate is exercised by generated cases, not only by
       fixed ones (review round 8, M6);
     - values: constants, formulas whose references hit the edited band, reverts to the Base
       value, repeated writes to one key, **content + style on one cell, chains of style
       patches** (fill, font, border; a full patch in the middle; `set_datetime` after a fill);
     - fixed cases: B1's `A1 = B5*2` then `insert_rows(3, 1)` (output `B6*2`); formula `=1` then
       constant 5 on a formula cell; a value changed and reverted under a dependent formula;
       constant 5 on `S2!A1` holding `SUM(Sheet1:S2!A5)`, then `Sheet1` `insert_rows(0, 1)`;
       the same with `Sheet1!A1048576`, and with `Sheet1!A5*2` then
       `delete_sheet_strict("Sheet1")` (all `Ok`); `set_formula("1+1")` then `remove_formula()`
       on a Base constant (empty cell); `set_number` then `set_num_format` on a missing cell in
       a styled column (the new `xf` has no column font); on missing `B1`/`B2` under a bold
       `col/@style`, `set_datetime(d)` then `set_number(5)` (`xf` numFmt 14 with the column
       font) and `set_number(5)` then `set_datetime(d)` (numFmt 14, default font);
       `set_dynamic_formula("1+1")` at `A5` then `delete_rows(4, 1)` on a Base without a
       metadata part (both pass); on the same Base,
       `set_dynamic_formula("_xlfn.SEQUENCE(B30)")` at `A5`, `insert_rows(20, 1)`,
       `delete_rows(5, 1)` (both sides keep a part no `c` references; both pass); under a bold
       `col/@style` on column B, `set_style_index(0)` on missing `B5` (the sequential side writes
       `<c r="B5" s="0"/>`, the Journal `<c r="B5"/>` by C7; both are a present cell with `xf` 0,
       default format; R1 does not skip it); a write at `D10` then
       `delete_rows(10, 1)` under `dimension` `A1:C5` (sequential `A1:D9`, Journal `A1:C5`:
       `D10`'s id is dead, so it is not in the changed set; both pass); under `dimension`
       `A1:A2` (a range, so SheetJS reads it as `!ref`), `set_number(7)` on `C3` holding the
       constant 7 (sequential `A1:C3`; R1 skips the no-op and the Journal keeps `A1:A2`, so
       oracle 5 gives the Base bytes, oracle 4 sees no row, and oracle 1 passes by the
       `dimension` predicate); under `dimension` `A1:C5`, a hyperlink with `text` at `D10`
       (both `A1:D10`) and, under `A1:A2`, `merge_clearing("B3:C3")` with a value in `C3`
       (both `A1:C3`);
       under `xf 1` bold, `remove_formula` then `set_style_index(1)` on `C3` holding the
       constant 7 (both `s="1"`), and `set_number`, `remove_formula`, `set_fill` on a formula
       cell (the fill is kept); `remove_formula` on a Base constant `C3` outside `dimension`
       `A1` and on missing `D10` (both sides keep `A1`); the same value written to a
       non-anchor cell of a merge (refused on both sides with `MergedCell`, though it reads
       equal: F13), and `set_number(G3, 4)` on an array result cell holding 4 (refused on both
       sides with `ArrayResultCell`; F13, §4.5;
       `f13_same_value_on_merge_non_anchor_and_array_result`); a missing `B6` in a `customFormat` row, `remove_formula`,
       `set_num_format("0.00")`, `set_number(1)` (the row's fill is kept; F1). When P1 lands:
       P1 on missing `B5` under a bold `col/@style` (no `c` on either side), and
       `set_number(5)` then P1 on missing `B6` (an empty `c` without `s` on both sides).
       For J2 (review round 10, m3): on sheet `A`, `=B!A1` with no `<v>`, then
       `insert_rows(B, 0, 1)` (`fullCalcOnLoad` on both sides, though nothing is stripped).
       Added after review round 7: `C1 = A1*2` with cache 2, `set_number(A1, 5)` then
       `set_font(C1, italic)` (both sides strip `C1`'s cache; B1); a shared master given a
       constant and then its original text (a hand-off on both sides; the new master's row is in
       the Journal's allowed diff and `dimension`; M2); `set_string("abc")` over
       a rich string "abc" (applied on both sides, the runs dropped; m1). For J2: `insert_rows`
       before a row holding a formula with a calcChain (no `calcChain.xml` on either side), then
       a style patch on the moved formula cell (no cache on either side; M3); `delete_rows` over
       a `t="s"` cell written earlier as a number, and over a Base `t="s"` cell (`@count` by the
       Journal predicate; m2).
       Added after review round 8: on a shared group `C2:E3` with master `D2`, the member `E3`'s
       own text written back (`set_formula(E3, "$A3+E$1")`; R1 does not skip it, both sides split
       the group), then `write_cells([D2: 1, E3: 2])` (the same result on both sides, `Ok`; M1);
       `F = A1*2` with a cache, a constant written to `F` and then its text written back, then
       `set_number(A1, 5)` (no cache for `F` on either side: the restore put back
       `has_cache`; M2). For J2: under `dimension` `A1:C5`,
       `set_number(F20, 6)`, `insert_rows(100, 1)`, `set_number(F20, 7)`, `set_number(F20, 6)`
       (`F20` is in both sides' `dimension`; M3); `ROW()` below an `insert_rows`,
       `MATCH(x, A:A, 0)` over a shifted column, `ROWS(MyRange)` over a shrinking delete, a
       reference turned `#REF!`, each followed by a style patch on the formula cell (no cache on
       either side; M6); `move_sheet` that moves a sheet into or out of a 3-D range read by a
       formula with a cache, and `delete_sheet` with a calcChain (both sides strip and drop
       calcChain alike; m1).
       Added after review round 9: on the shared group `C2:E3` with master `D2` (member text
       `$A{r}+{c}$1`), `set_number(D2, 1)` (the group hands off to `C2`, `=$A2+C$1` with the Base
       cache) and then `set_number(A2, 99)`, and the same two ops in the reverse order: no cache
       for `C2` on either side (M2). For J2, with sheets `A` and `B`: `A!X = MATCH(7,B!A:A,0)`
       with a cache, `set_number(A!X, 9)`, `insert_rows(B, 3, 1)`, `set_formula(A!X,
       "MATCH(7,B!A:A,0)")` (no cache on either side; caught by the probe clause, not by the
       sequential record); `A!X = B!A5*2` with a cache, `set_number(A!X, 9)`,
       `insert_rows(B, 3, 1)`, `set_formula(A!X, "B!A5*2")` (same text, now the old `A4`; no
       cache on either side, and `A!X` is content-changed); the same pattern with `add_sheet` and
       `move_sheet` into a 3-D range, `rename_sheet` making a name resolve, and a formula through
       a name over `B` (the restored dependency edges are the new ones on both sides); and a cell
       on `A` set from 5 to 9, `insert_rows(B, 3, 1)`, then 10 and 9 (`A!X` keeps its carried mark
       and its row in `dimension`) (M1).
       Added by the spike verification of revision 8 (Appendix B.2), the first four each failing
       its `adr_*` mutant: on the array `G2:G3 = {A2:A3*2}`, `set_number(A2, 99)` (no cache for `G2` or
       `G3` on either side); on the shared group `C2:E3`, `set_formula(E3, "$A3+E$1")` then
       `write_cells([D2: 1, E3: 2])`, with `Sheet2!A1 = Sheet1!C2*2` (its cache kept on both
       sides; the Journal strip set ⊆ the sequential one); `A5` holding `=1+1` and listed in
       calcChain, `set_number(A5, 5)`, `delete_rows(4, 1)` (no `calcChain.xml` on either side);
       `set_font` on missing `B!A7` under `A!A1 = MATCH(7,B!A:A,0)` (the cache kept on both
       sides); a style-only change of an input (the dependent's cache kept on both sides).
       Fixtures with a `dimension` that does not cover every cell feed oracles 1, 4, 5 and 11.
   - **Shrinking**: proptest's sequence shrinking (drop ops), then a custom step that drops a
     whole epoch with its structural op, then coordinates toward the nearest boundary and
     values toward the simplest of their kind. Failing seeds are committed as
     `proptest-regressions` files.
2. **View and Reload laws.**
   - View law: for every accepted `set(k, x)`, `get(k)` in echo mode returns `x` immediately
     after, and until an echo-ending op of §6.1. An op R1 skipped echoes too.
   - Per group (F3): a style patch does not end a value echo; `set_fill` does not end a `font`
     echo; a full style ends every group's echo.
   - Replay: after a truncation, a failed Commit and a forced shadow rebuild, every key reads
     equal in normalized mode to a sequential workbook given the same accepted ops, up to the
     pending strips and restored caches of §6.1.
   - Rollback: `set(k, x)`, `set(k, y)`, `truncate(1)` echoes `x` again.
   - Reload law: after Commit, reopening the output and reading every touched key returns
     `normalize(echo(x))`; per adapter, `normalize` is its projection, checked against the
     pinned reference library in the differential harness. Normalized reads before the save
     equal those after a reload, `dimension` included (§6.1).
   - No View read exposes a session `xf` index before a save (F12).
3. **`Err` ⇒ byte-identical and "accepted ⇒ saves".**
   - Every refusal of a one-op call leaves the Journal and the shadow equal (ops, `seq` counter,
     id counter, snapshots, View reads, shadow `to_bytes`) to before the call, R1's candidate
     no-ops included (F13).
   - Fault injection (`Err` and panic, `catch_unwind`) at each step of §7.2 (`finish_calc`,
     `compact_registries`, `dimension`, canonical cells, serialize, `rebase_after_save`, swap),
     in `restore_cell`, in each structural operation's steps 3.1–3.5 of ADR-0018 §2.1 on the
     shadow, and in a shadow apply: no output, Base and log unchanged, the shadow unchanged or
     rebuilt by replay as §9.3 says (a panic in steps 2–7 leaves the stale mark), the next
     `save` of an empty Journal returns the Base bytes, and a retried Commit without the fault
     succeeds with the same output. A fault injected into the replay itself (every attempt)
     leaves the Journal `JournalBroken` until `truncate` or reload (§9.3).
   - Part-way refusals: a splice whose delete succeeds and whose insert (`ShiftOffSheet`) or
     row write refuses returns that error, and a flush whose op `i` refuses (for each `i`)
     returns `JournalInternal` with it as `source`. Both leave the internal state as before
     the call (log, key index, `seq` counter, vectors, tombstones, echo ends, snapshots,
     shadow `to_bytes`); the id counter may only have grown. After the splice, View reads are
     also compared; after the flush every call but `truncate`/reload returns `JournalBroken`.
   - **Invariant**: every Journal accepted in oracle 1's generator saves with `Ok`. Any
     `JournalInternal` fails the test.
4. **Locality against the Base**: the byte diff of the output against the Base lies in the
   union of §9.1's allowed-diff rows (ADR-0014 §2, ADR-0018 oracle 1); a cell R1 skipped, or R2
   restored without a carried mark (§4.4), contributes no row and keeps the Base's bytes
   byte-for-byte (in epoch 0 every restore is of this kind). A cell restored to a later
   epoch's snapshot keeps its carried mark and its row (review round 8, M3).
5. **GetPut and no-ops** (Journal path only): an empty Journal, and a Journal whose ops are all
   skipped or restored (write the Base value; write then revert; a string, and a style patch,
   written then reverted, so the registry parts return to their Base nodes, review round 9, m1;
   a value write under a dependent then revert; a formula written away and back, its cache
   kept), save
   byte-identically to the Base, in the first session and after a save (C6). White-box: an op R1 skips leaves the shadow's worksheet
   without a dirty node. The sequential path is not held to this; its difference is the
   excluded calc state and `dimension` of oracle 1.
6. **Maps and ids**: a marker written at an id's cell is read back from the shadow at the
   vector's index of that id, after any op sequence; `insert(p, n)` then `delete(p, n)` is the
   identity on survivors (ADR-0018 oracle 3's analogue); corner ids of §5.4 give the shadow's
   extent; no id is ever issued twice across appends, truncations, part-way refusals, replays and compactions.
7. **Compaction**: commit, then commit an empty Journal: byte-identical to the first output;
   echo records survive and end as §6.1 says; handles held across the save still resolve.
8. **Truncation**: `truncate(seq)` then Commit is byte-equal to a Journal that never had the
   later ops. The generator truncates between repeated writes to one key (`set(k,1)`,
   `set(k,2)`, `truncate(1)` reads 1), across structural ops and style chains.
   `truncate` below the commit mark returns `TruncateBeforeCommit` and changes nothing.
9. **Mutation checks** (hand-written, each must fail a test):
   - the four rules: R1 removed (oracle 5's white-box test); R1 judged before validation
     (oracle 1's merge fixed case, F13); R2 removed; R3 removed (the shadow strips at each
     write); R4 removed (every session item kept, in shadow order). Spike `ad74d32` has the
     four "removed" mutants (`mutant_no_noop`, `mutant_no_revert`, `mutant_no_defer`,
     `mutant_no_gc`); each fails (README "Commit = shadow serialization");
   - `restore_cell` that keeps the dirty flags; `dimension` grown by a restored or skipped
     cell, or by the shadow's writes (C5); treating an op on a missing cell as a no-op when its
     `xf` equals `s = 0` or the row/col default (round 5 M1); a strip made by a save dropped by a later
     style-only write;
   - review round 7: R3 subtracting the whole changed set instead of the content-changed cells
     (B1; oracle 1's fixed case, with the full cache predicate); no `rebase_after_save` (M1;
     oracles 12 and 13's second-session fixed case); snapshots for the op's own cell only, not
     every target (M2; oracle 1's hand-off fixed case through oracle 4 and `dimension`);
     structural strip records dropped, and calcChain kept after a formula moves (M3; J2 fixed
     cases); `truncate_fast` re-applying from the commit mark instead of from the snapshot (M4;
     oracle 14 across a structural op, J3); C7 off (M5; oracle 11's style round trip); the
     stale mark set after step 2 (m4; oracle 3's panic case); `sst/@count` not decremented by a
     structural delete (m2; J2);
   - review round 8: R1 skipping a write on a shared or array cell (judged by P) (M1; oracle
     1's shared-member-then-batch fixed case); `restore_cell` that does not put back the derived
     state (M2; oracle 1's `has_cache` fixed case, oracle 12's white-box census comparison,
     oracle 14's `delete_sheet_strict` case); a restore that clears the carried mark (M3;
     oracle 1's `F20` case through the `dimension` predicate, J2); C6 that moves only the
     re-rendered nodes' spans (M4; oracle 12's `A1`/`A3`/`A5` second-session case); a
     `truncate_fast` without the multi-target and group-cell fallback (M5; oracle 14's hand-off
     cut, J3); structural strip records dropped, caught by generated cases through the
     structural direction of the cache predicate, not only by a fixed case (M6; J2); sheet ops
     recording no strips, or `delete_sheet` not removing calcChain (m1; J2);
   - review round 9: a structural op that closes only its own sheet's snapshots and those of
     the formulas it rewrites (M1; the J2 fixed cases on another sheet, through the probe
     clause); R3 subtracting a hand-off's new master (M2; oracle 1's `D2`/`A2` hand-off case;
     subtracting the content-changed cells is caught only together with raw seeding, below); C4 that leaves a reverted registry part dirty (m1; oracle 5
     with a string write and revert); `truncate_fast` without the row/col property fallback (m2;
     oracle 14); C7 skipping a cell restored to a later epoch's snapshot (m3; oracle 11, J2); a
     `truncate` inside a call accepted (m5; oracle 8); R1 skipping part of a `write_cells` (m5;
     oracle 1 with a `write_cells` of a write-back and a change);
   - spike verification of revision 8 (Appendix B.2), the wordings that failed, kept as
     mutants: R3's strip test without array result cells (`adr_r3_formula_only`; the `G2:G3`
     case); R3 seeded by §4.4's raw equality (`adr_r3_seed_raw`; the round 8 M1 and round 7 M2
     cases, the group proptest); a cell created by a style patch counted as a content change
     (`adr_missing_is_content`); a dead id's formula change dropped from the calcChain test
     (`adr_dead_mark_drops_fx`); C7 keeping `s="0"` on a created cell (`mutant_c7_created_keeps_s0`).
     **Equivalent mutants**, recorded so they are not mistaken for gaps: round 7's "subtract the
     content-changed cells" (`mutant_r3_subtract_content`) is equivalent to "subtract nothing" under
     P-compared seeds (§7.1 R3), and caught only together with `adr_r3_seed_raw`; R1 (b) dropped
     (`mutant_r1_group_cells`) is unobservable in a spike whose R1 judges only plain formulas, so
     J1 must test it with C1's R1 on a group cell (it may be equivalent in J1 too, since C1's
     (c) reports census kind and group; if so J1 records it as equivalent; review round 10, n3);
   - echo ended per cell instead of per group (F3); a session `xf` index exposed or accepted
     by `set_style_index` before a save (F12);
   - `truncate_fast` that re-applies the kept ops without restoring first;
   - kept from revision 7: keeping the shadow after a part-way refusal (round 2 M4); mapping
     session formula text through step maps (B1); folding at append (B2); reusing a dead id;
     publishing output before serialization succeeds; folding origins at compaction;
     truncating below the commit mark.

   The compiled Commit's mutants are in A.7.
10. **Measurements** (published, no CI gate): the ADR-0021 scalar and sparse browser fixtures
    (ten setters then save); ADR-0018 §3.8's two benchmarks through the Journal; `k` repeated
    row inserts at row 1 on the 1M-cell sheet (append cost); save cost (§7.2 steps 2–7)
    against a sequential `to_bytes`, target 2× (ADR-0018 §3.8; spike: 1.6–1.8× with the text
    layer, 2.01× with revision 8's rules and epochs, 4.64× with a reopen (A′), §7.3), with C6's span walk over every node of the re-rendered parts (or its reparse
    fallback) and C7 included (review round 8, m3, M4); append overhead of R1/R2; a normalized read's
    `would_strip` and an alternating setter/getter load (1,500 pairs at 1.1M cells; §6.1,
    review round 7, m7); truncation (`truncate_fast` and replay) and part-way-refusal replay;
    peak memory and Wasm memory capacity, against the current paths.
11. **History independence (proptest, byte-identical).** On one Base, a log F and a log L that
    is F with **noise** inserted give **byte-identical** outputs, and also equal P, oracle 1's
    predicates and oracle 4's locality. Noise is a block of keyed ops, within one epoch, on cells
    that hold their Base content when the block starts (named by id, so the definition holds
    after a structural op) and that R2 can restore: not shared or array members or masters, and
    not cells whose `f` has attributes `set_formula` does not write (review round 7, M2). Every
    cell the block targets (C1) ends in the state it had before the block. Blocks: a change of
    value (number, strings, bool, error or formula) and a write-back; a style patch (bold,
    italic, fill, number format, border, an index) and a write-back of the Base index; a write
    of the Base value; a write of the Base index. Three variants: noise only on cells F never
    writes; noise also on cells F writes later (before F's first op there), plus a different
    value written before each of F's full content ops; and a **style round trip after F's
    content ops** (after one of F's content ops on a cell, a patch and then the index the cell
    had, including `set_style_index(0)` on a cell without `s`; review round 7, M5). Noise on
    the excluded cells is a fourth variant compared in P only. Over the `dimension`s of oracle
    1's fixtures, which include shared groups and arrays from J0 on. Barrier ops are not noise
    (they are not restored and their `dxfs` are append-only). **Across structural ops**, stated as
    the spike verified it (Appendix B.2): noise inside an epoch, on cells not touched since that
    epoch's structural op, is **byte-identical** (5,000 cases); a block that **spans** a
    structural op (a change before it, the write-back after it, at the moved position) is
    **P-equal** and meets oracle 1's predicates, and is byte-identical only when the carried mark
    leaves no trace (259 of 385 cases in the spike; the others differ by `dimension` or a strip,
    as §4.4 says). The test asserts bytes for the first kind and P for the second. This replaces
    revision 7's acceptance criterion "sequential = normalize, then apply" (Delivery).
12. **Replay equality.** The live shadow's output equals the output after the shadow is marked
    stale and rebuilt by replay from the Base; checked again after a save and a second session,
    where the live side was rebased (C6) and the replay opened the output. White-box, the two
    shadows' derived state is compared too: census entries (kind, text, range, `has_cache`,
    `results_stripped`), dependency edges, `vm` entries and row indexes, so that later refusals
    and strips agree, not only the output (review round 8, M2); the spike has no such comparison
    (its shadow never restores a node in memory, Appendix B.2), so it is first run in J1. Fixed cases: (review round 7,
    M1) session 1 sets `A1` from 5 to 6 and saves; session 2 writes 7 and then 6 to `A1` (R2
    restores it) and saves: the output keeps 6, byte-equal to session 1's output; (review round
    8, M4) session 1 writes `A1` and `A3` and saves; session 2 writes `A5` (later in the same
    part, a clean node whose span C6 moved) and back, and saves: byte-equal to session 1's
    output.
13. **Bisimulation after a save.** Run L1 and save (J1, shadow kept). Open the output as a new
    Journal (J2). Run the same L2 on both. Refusals, normalized reads over the grid (the
    fixture's used range plus one row and one column around it; review round 7, n2) before and
    after L2, and the next outputs are equal, the outputs in P and in bytes. Fixed case: oracle
    12's second-session write-back (M1).
    **Across table renames** (#670; `journal/tests/rename_bytes.rs`): a table rename re-parses
    the sheets whose formulas it rewrites, and C7 then reads the tags it took (#665, PR #668), so
    no other oracle checks those bytes (oracle 1 compares P, oracle 11 runs one library on both
    sides, oracle 12 reads the same tags on both sides). On a fixture whose formulas name the
    table and with Base cells that have `s="0"` (one out of schema order), (a) oracle 13 runs with
    `rename_table`/`rename_table_column` in both sessions, and (b) **rename order**: a session and
    the same session with its renames moved to the front (their order kept) give byte-identical
    outputs and the same refusals. (b) holds when no other op names a table or touches its range
    (cell ops outside the table and the formulas, rows inserted and deleted below the table, a
    copy of the sheet without them) and no cell, by id, is written on both sides of a rename: a
    rename closes an epoch, so a cell set back to its Base across it keeps the later epoch's form
    and strips its dependents' caches (§7.1 C7, R3); a generated case that breaks the second
    condition is skipped. (b) also checks that the copy (of a sheet with no `s` in its Base)
    writes no `s="0"` (C7, ADR-0031 §6.2); most generated cases hold a copy block (a `Sheet2`
    cell set to `xf` 0 or bold, the copy, the copy's cell set to `xf` 0). (a) bolds one cell
    before L1's renames and sets it to `xf` 0 first in L2, and L2 renames the names L1 left.
    Without #668's `rename_tags`, (b) fails; with the no-Base entries of `c7_bases` dropped
    (#664), its copy check fails; with `rename_tags` kept over a save, (a) fails (each 8 of 8
    runs at 48 cases, PR #671 round 1 m1). Because (b) excludes a cell written on both sides of
    a rename, the rule that the first rename's tag wins is not visible to it; the fixed case
    `tables::the_first_rename_keeps_the_base_tag` keeps it (PR #671 round 1 m2). 48 cases each
    in CI (`OOXML_RENAME_BYTES_CASES`); 2,000 in release before merge.
14. **`truncate_fast` = replay.** At a random cut, with and without an earlier save,
    `truncate_fast` and `truncate` (replay) give equal reads and byte-identical outputs. From J3
    the generator also cuts keyed ops after a **kept** structural op on cells written before
    it (review round 7, M4: `A1 = B5*2`, `insert_rows(3, 1)`, a cut write to `A1` gives
    `B6*2`), and, with shared groups in the fixture, keeps a write to a shared master and cuts a
    later write to the new master (review round 8, M5; both sides replay, by §10.3's
    conditions). Fixed case for the derived-state restore (review round 8, M2): a constant
    written over `S2!A1 = Sheet1!A5*2` and cut by `truncate_fast`; then
    `delete_sheet_strict("Sheet1")` is refused as after a replay (the restored census entry
    references `Sheet1` again; J3). Besides bytes and reads, the census and indexes of the two
    shadows are compared (white-box, as in oracle 12; not run by the spike, Appendix B.2).

## Delivery

Prerequisites (each its own task; the op stays `Unsupported` until it lands): **P1** before
J1 (ExcelJS clears); **P2** before J1 for session `xf` indices; **P3–P6** independently, each
joining oracle 1 with its own sequential reference when it lands. P7 and P8 are not planned
(Q1 (A), Q2 (A)). **C2** (with its derived-state restore) before J0, which builds R2 on it;
**C1, C3–C5, C7 and C8** (§7.4) before J1's Commit, except C3's structural part, before J2;
**C6** before (A) replaces (A′): J1 may ship without it, and until C6 lands the shadow is
reopened from the output after each save (Q7 (A′); review round 8, m3; review round 10, m5);
until C1 lands, R1 is off (§4.5).

0. **J0** (native only): ids, vectors, log and key index (style groups), the shadow with R2 on
   C2, the projection P, and oracle 1's harness on keyed ops **without a save**: the shadow and
   the sequential workbook are compared in P, before any save, together with refusal
   equivalence (i). The save-side predicates (`dimension`, the cache predicate, `sst/@count`,
   calcChain) need the Commit and C1's targets and C3, so they join in J1 (review round 9, m4).
   The measurement spike of oracle 10 for append cost; the save cost is measured in J1. The spike (`cb57de4`, `ad74d32`) did J0's
   keyed slice through the public API with the substitutes of §7.4; J0 redoes it on C1–C8.
   J0's fixtures include shared groups and arrays (the spike's `group_workbook` has a shared
   group, an array and a merge since its verification, Appendix B.2).
1. **J1**: View (echo per group and normalized), Commit (§7) for keyed and barrier ops with
   R1–R4, and the minimal part of §10.1 that oracles 5, 12 and 13's second session need
   (empty the log, set the commit mark, drop snapshots and marks, C6 or its reopen stand-in);
   oracles 2–5, 11 and 12, and oracle 13's fixed case; oracle 1's save-side predicates.
   **Acceptance**: oracle 1 (sequential equivalence, with the save) and oracle
   11 (history independence, byte-identical) at 20,000 cases each, and every rule's mutant
   caught. Oracle 1's cache predicate is implemented **in full**: a kept `<v>` is the Base's
   **and** no cell it reads (transitively) differs in content from the Base (the structural direction
   joins in J2). The spike implemented only the first half, which is why B1 of review round 7
   passed 20,000 cases (Appendix B).
2. **J2**: structural ops (splice under Q2 (A) included); oracles 1 and 11 with structural ops,
   the epoch rule of §4.4; oracle 6.
3. **J3**: echo records and the rest of §10.1, truncation with `truncate_fast`; oracles 7, 8,
   13 (generated) and 14.
4. **J4**: the ExcelJS and SheetJS adapters switched to the Journal (replacing §13.3's
   sections); oracle 10.
5. Follow-up (own task, owner to confirm): the differential harness (§14).

## Alternatives considered

1. **Diff states at save** (state-based lens; XML 3-way merge [6-8]): has to guess the
   correspondence after structural edits; that guess is defect (d) [4-4]. Rejected.
2. **Keep byte-snapshot staging per setter** (ADR-0021): measured reopen cost per setter
   (Context), and no provenance. Rejected.
3. **A Rust-held candidate or `fork()` per edit or transaction** (ADR-0021's comparison,
   ADR-0023 §11.2): fixes atomicity only; ADR-0021's implementation notes found no consistent
   setter-latency gain across both browsers. Rejected for the Journal, which also fixes (a),
   (b) and (d).
4. **Coordinates as keys, shifted at each structural op** (OT style [3-1]): every structural
   op rewrites the pending edits; hidden information follows positions, not identities
   [4-2]. Rejected for ids; OT and id-based CRDTs differ mainly in where the work happens
   [3-6], and ids make keyed writes free.
5. **Id-form formulas throughout** [3-16]: every formula would be re-rendered at save,
   breaking ADR-0001 for untouched formulas. Rejected.
6. **General OT/CRDT** [3-7, 3-8, 3-9]: built for concurrent writers. One linear history
   needs only the TP1 condition [3-2]. Rejected.
7. **Memoized red facades**: about 2× memory [1-7]. Not the default.
8. **Validate on the View, without a shadow** (revision 1): re-implements every guard of
   ADR-0003/0009/0014/0017/0018 over Base + Journal, a second engine that can drift from the
   sequential API; a structural op needs every earlier epoch applied to validate (review M2).
   Rejected.
9. **Commit = serialize the shadow, without rules** (revision 7's Alternative 9 as written):
   write-backs keep the sequential strips and calcChain removal, garbage registry items stay,
   and the bytes depend on the history (F11). Each rule's mutant shows the difference (oracle
   9). Rejected; the decision (§7) is this with R1–R4.
10. **An `Arc`-shared copy-on-write working copy** (revision 1): not on `main`; `Package` and
    `Workbook` own their parsed parts. It would need an `ooxml-core` change and would still
    parse every worksheet for a structural op. Rejected for now (review M4).
11. **The compiled Commit** (revisions 2–7; Appendix A): normalize a copy of the log, open a
    working copy from the Base, compile epoch by epoch, serialize, reopen. Saved in 8.1–8.6× a
    sequential `to_bytes` (6× without the reopen) against the 2× target; batching gains nothing
    on `main` (F7); its placement rule needed a correction (F1). It needs no core API beyond
    P1/P2 and the plan types (F2), and it is an independent second engine. Not chosen (Q7 (B));
    kept as an appendix, and the spike keeps it runnable (`EJ_MODE=compile`). Whether J0/J1 keep
    it as a test-only second reference for oracle 1 is Q7's side question.
12. **The compiled Commit, keeping the working copy as the next shadow** (F6, revision 7's
    §10.1 "left for measurement"): removes the reopen, but opening the Base alone costs about
    2.3× a sequential serialize, so the save stays above 2×. Not measured further. Rejected
    (Q7 (C)).

## Consequences

- Each edit costs its sequential call on the shadow plus R1's test and R2's snapshot and check
  (2–3 µs per op at 110k cells at `ad74d32`, with R1; while R1 is off until C1, 25 µs per op on
  a write-back-heavy session, §7.3); no reopen or serialize per edit.
- A save costs R3, R4, `dimension`, the canonical cell form, one serialize of the kept shadow
  and the rebase: 2.01× a sequential `to_bytes` (one run, so at the 2× target only within
  noise) in the spike's text-layer stand-in with revision 8's rules (1.6–1.8× before epoch
  support; without C6/C7 in core; remeasured in J1), 4.64× while the output is reopened
  instead of rebased (Q7 (A′)), plus about 1.7× of dependency-graph rebuild in the next
  session, against 8.1–8.6× for the
  compiled Commit. A structural op runs once.
  No Base open and no reopen at save.
- The output depends on the final state of each cell, not on how it got there (oracle 11), so
  write-backs and reverts are free, as SheetJS-style region writes need.
- Core grows eight APIs or API extensions (C1–C8): C1–C5, C7 and C8 before J1 (C2 before J0,
  C3's structural part before J2), C6 before (A) (J1 may ship under (A′) without it); C2 and C6 change `ooxml-core`'s Layer 2, shared with docx and pptx);
  without them the rules can only be emulated by a text layer that carries state across saves
  and does more than the rules say (Appendix B).
- Provenance is explicit, so echo-then-normalize behaviour is a read mode, not adapter code.
  Echoes end per style group.
- Atomicity no longer depends on each consumer: a failed Commit leaves the Base, and poison
  never escapes. A rollback, or a call refused part-way, costs a replay or a `truncate_fast`.
- No second engine re-derives the output: a silent bug or an uncovered history-dependent trace
  in the shadow reaches the output. Oracles 1, 11, 12 and 13 are the guard (§9.3).
- Session style indices are not readable before a save; adapters hold styles by content.
- Structural edits no longer move pending edits or hidden information by guesswork.
- Refusals equal the sequential API's by construction for part A, R1 included: validation runs
  first, and R1 skips only ops that change nothing a later validation reads, never a write on a
  shared or array cell (§4.5, §7.1; review round 8, M1). R1 is an optimization; the output and
  the refusals are the same with it off.
- Part B ops are refused until their prerequisites land, so some adapter behaviours wait.
- The adapters' per-item mechanisms in ADR-0021/0022 are superseded; their pinned behaviours
  must be re-established through the differential harness, and some may regress until then.

## Open questions for the project owner

**Owner decisions 2026-11-25** (Q1–Q6): every question is decided as its recommended option
(A). The options are kept below as the record of what was weighed. **Owner decision 2026-11-25**
(Q7, revision 8): (A) reached through (A′), with the side question answered yes.

- **Q1. Formula caches (`<v>`) at Commit.**
  - Options:
    - **(A)** apply ADR-0018 §3.7 for structural ops and ADR-0003 §3.3 for value writes,
      once, over the changed set (R3; revision 7: over the normal form): strip the caches of
      every formula touched, directly or transitively, and set `fullCalcOnLoad` (not in manual
      mode); untouched formulas keep their caches and bytes. A new formula has no cache
      (ADR-0003 §3.1a); a supplied result (ExcelJS `{formula, result}`) is echoed in the
      session (§6.1) but not written. `CalcPolicy::KeepStaleCaches` stays opt-in.
    - **(B)** keep every stale `<v>` and only set `fullCalcOnLoad` (make `KeepStaleCaches` the
      default).
    - **(C)** strip every formula cache in a touched sheet.
    - **(D)** (A), but a supplied result is written as `<v>` unless a later op puts the formula
      in the strip set. This changes ADR-0003 §3.1a and needs P7.
  - **Decided: (A).** It is the rule the sequential path already applies, so
    oracle 1 needs only the excluded calc-state difference; (B) shows stale values in
    LibreOffice, which ignores `fullCalcOnLoad` (ADR-0003 §3.3); (C) loses caches no edit
    affected; (D) trusts a caller-supplied value that nothing checks.
- **Q2. Bias, deleted positions, and splice.**

  Table (ADR-0018 §3.2, LibreOffice without `ExpandRefs`):

  | Reference | Insert before start | Insert at start | Insert strictly inside | Insert just after end | Delete covering it | Delete covering part |
  |---|---|---|---|---|---|---|
  | single cell (formula token) | moves | moves | – | unchanged | `#REF!` (prefixed form kept) | – |
  | range start/end (formula, `sqref`, merge, table) | moves | moves (not expanded) | expands | unchanged (not expanded) | `#REF!` / feature removed / refused per ADR-0018 §3.5–§3.6 | shrinks to the survivors |
  | whole rows/cols on the other axis | sticky | sticky | sticky | sticky | sticky | sticky |
  | range end at the sheet edge | pinned | pinned | pinned | – | deleted wins over pinning | pinned |
  | journal entry on a cell (keyed by id) | follows its id | follows its id | follows its id | follows its id | **dropped** (dead, §5.5) | – |
  | objects ADR-0018 refuses (chart series, print areas, pivot sources, …) | moves | moves | as range | unchanged | **refused** (`ReferenceDeleted`) | as ADR-0018 |

  - Options for **splice ops** (§8.2), the part that was open:
    - **(A)** a splice is `delete(p, d)` + `insert(p, i)` + writes, with the table above:
      formulas keep pointing at the same cells, references into the deleted rows become
      `#REF!`. Part A: verifiable by oracle 1 now;
    - **(B)** ExcelJS 4.4.0's behaviour (§8.2): cells move, cell formulas are not rewritten,
      defined names are, notes on moved cells are dropped. Needs P8;
    - **(C)** (B) by default with a per-call option for (A). Needs P8.
  - **Decided: (A).** Silent wrong references are the failure ADR-0018 was
    written to prevent ("places it cannot rewrite refuse instead of going stale"), and
    ooxml-rs fails closed rather than reproduce a data-losing behaviour (ExcelJS also drops
    notes). The difference from ExcelJS is recorded as an intended deviation in the
    differential harness.
- **Q3. Hidden Base information when a cell, row or column is overwritten, moved or copied.**

  Classes: **h1** unknown attributes and extension children of `c`/`row`/`col`; **h2** style
  index `s`; **h3** value-describing attributes (`t`, `cm`, `vm`, the cached value); **h4**
  row/col presentation (`ht`, `customHeight`, `hidden`, outline level); **h5** objects
  anchored to the cell (note, hyperlink, DV/CF membership); **h6** formula structure
  (shared-group membership, array range).

  Table (option (A)):

  | Operation | h1 | h2 | h3 | h4 | h5 | h6 |
  |---|---|---|---|---|---|---|
  | overwrite value in place | keep | keep | **drop** (describes the old value) | keep | keep | per ADR-0003 (hand-off) |
  | clear (P1) | keep | keep | drop | keep | keep | per ADR-0003 |
  | structural shift of surviving rows/cols | keep (follows the id) | keep | keep | keep | keep (moved by ADR-0018) | per ADR-0018 §3.3 |
  | copy sheet (P3) | keep | keep | keep | keep | per ADR-0018 §4 | keep |
  | copy cells/rows inside the session (P6) | **drop** | keep | drop for formulas, keep for constants | keep | **drop** | drop (written as own formulas) |
  | new cell (insert, splice) | – | the row/col default | – | – | – | – |

  A cell restored by R2 gets all of h1–h6 back from its snapshot.

  - Options:
    - **(A)** the table above: inherit along identity-preserving ops, drop on copies;
    - **(B)** inherit only `s` on every op (what a model-rebuilding library keeps);
    - **(C)** inherit everything, including on copies.
  - **Decided: (A).** Hidden data follows identity, the resourceful-lens rule
    [4-2]; a copy creates a new identity, and copying hidden data is the InteropGrabBag leak
    [7-8]. (B) loses data ADR-0001 promises to keep; (C) repeats the leak. Rows of (A) for
    part B ops apply when those ops land.
- **Q4. ADR-0023.** Rewrite ADR-0023 on the Edit Journal (§13.4) before its review round 2,
  or keep it as it is and adapt it after J3? **Decided: rewrite after this ADR is accepted**
  (the recommended option), so its transactions and batches are not built twice.
- **Q5. A save inside a transaction** (`with wb.transaction(): …; wb.save(); raise`).
  - Options:
    - **(A)** the binding and adapters refuse `save` while a transaction is open (an error at
      the `save` call; the Journal is unchanged);
    - **(B)** allow it; the rollback then fails with `TruncateBeforeCommit`, and the caller
      sees that the saved ops stay;
    - **(C)** allow it, and roll back by appending inverse ops after the commit mark.
  - **Decided: (A).** A rollback that cannot roll back is the silent failure M5
    found; (B) makes it loud but late; (C) needs an inverse for every op, which part B ops do
    not have. The core rule (§10.3) is the same under every option.
- **Q6. After a failed flush** (§11; a classifier bug or a state-dependent refusal).
  - Options:
    - **(A)** the flush is undone and the Journal is broken: every call but `truncate` and
      reload throws `JournalBroken` until the caller truncates (to any `seq` at or below the
      flush's start) or reloads;
    - **(B)** the flush is undone and the Journal stays usable, the caller having been told
      by one exception that the buffered calls since the last flush are gone;
    - **(C)** no buffering: every op is appended synchronously (the 1-call-per-setter cost).
  - **Decided: (A).** (B) lets a caller that catches and ignores the one
    exception save a file without edits it was told succeeded; (C) gives up §11's batching,
    which J0 measures before it is relied on.
- **Q7. How Commit produces the output** (revision 8; F6, F9).
  - Options:
    - **(A)** serialize the kept shadow under R1–R4 and the canonical cell form (§7), with no
      reopen; needs C1–C8 (§7.4), none of which exists on `main` today;
    - **(B)** the compiled Commit of revisions 2–7 (Appendix A): 8.1–8.6× with the reopen, 6×
      without; F1 and F7 open; an independent second engine; needs no core API beyond P1/P2
      and the plan types (F2);
    - **(A′)** (A), but after each save the shadow is reopened from the output (revision 7's
      §10.1) until C6 lands; then (A). It avoids the risks of C6 (review round 7, M1; review
      round 8, M4) at **4.64×** a sequential `to_bytes` per save (measured in the verification:
      155 ms save + 158 ms reopen at 10,000 rows; revision 8 estimated about 4×), **plus** the
      dependency-graph rebuild on the next write after each save (second session 81 vs 25 µs/op,
      about 1.7× a `to_bytes` at 2,000 ops), and lets J1 ship before C6. C6 then becomes a later cost optimization with oracles 12 and 13 as its
      guard;
    - **(C)** (B) with the working copy kept as the next shadow (Alternative 12): no reopen,
      still above 2× because the Base is opened at every save.
  - **Facts for the decision** (review round 7, m5):
    - The cost of (A) was measured with the spike's **text layer** standing in for the core
      APIs: 1.6–1.8× at `ad74d32`, **2.01×** with revision 8's rules and epoch support (§7.3).
      The 2× target is reached only within noise (2.01×, one run) and **only with the kept
      shadow**, so it depends on C6 (or its reparse fallback limited to the re-rendered parts)
      and J1 must show it on C2–C8; (A′) is 4.64× plus the next session's dependency-graph
      rebuild (about 1.7×). C1–C8 are not
      implemented; J1 measures (A) again on them (oracle 10), with C6's span recording and C7
      included.
    - **R1 is off until C1 lands** (§4.5): until then every write-back is applied and removed by
      R2, which costs a snapshot and a dirty part, and a write-back of a shared member's own text
      splits the group (as it does sequentially). The spike shows why it must be off (an R1
      before validation accepts writes the sequential API refuses with `MergedCell` and
      `ArrayResultCell`) and what it costs: 25 instead of 8 µs per op on a second session of
      write-backs.
    - **Spike evidence after verification** (Appendix B.2). The spike at `ad74d32` was weaker
      than revision 8 first said (B1 passed 20,000 cases under a half cache predicate; keyed ops,
      one epoch, no groups, R1 before validation). The verification then ran revision 8's rules
      with the full cache predicate on shared and array formulas, row and column structural ops
      and a second session under (A) and (A′), with a mutant per rule and per round 7–9 detail
      (20,000 cases for oracle 1 and the one-epoch oracles 11–14, 5,000 for groups and structural
      ops). It found four rule wordings that failed or were ambiguous (array result cells, raw
      seeding, the dead-id calcChain test, a cell created by a style patch) and fixed each by
      stating the rule as the sequential plan runs it; none needed new machinery. **Still
      unproven**: sheet ops and their records, splice, barrier ops, P1, the round 8 M5 hand-off
      cut, the white-box derived-state comparison of oracles 12 and 14, a real C6 span walk,
      style-sensitive workbooks, and measurements at 1.1M cells; also `set_dynamic_formula`,
      rich runs and shared rich strings, row and column property ops, call-boundary truncation,
      a registry part's return to its Base node, a second session after a structural op under
      (A), a real `Deferred` op's record, and `fullCalcOnLoad` over uncached formulas
      (Appendix B.2).
    - (A) has no second engine; oracles 1, 11, 12 and 13 are its guard (§9.3).
    - **The evidence for (B) is discounted the same way** (review round 8, m6): the spike's
      `EJ_MODE=compile` oracle 1 uses the same half cache predicate (`src/project.rs`), so its
      20,000 cases do not check stale caches on dependents either. (B) strips through the
      sequential API, so it does not have B1's error, but that is an argument, not a test
      result. (B) also ran keyed ops only and one epoch; the spike's oracle 1 now checks the full
      cache predicate in both modes, but the verification reran (B) only through its mutant list
      (each compiled-Commit mutant still fails; Appendix B.2), not as a long run.
    - **Size of C1–C8** (no line estimate is made; listed by crate and the invariant each must
      keep): C1 plan without apply (`ooxml-xlsx` edit plans; a plan has no side effect) — the
      largest refactor, since every write path must split; C2 snapshot and restore
      (`ooxml-core`: a dirty-descendant count in `XmlDocument`; `ooxml-xlsx`: census, dependency
      edges and indexes restored with the node; the census stays a function of the tree); C3
      `Deferred`, `finish_calc`, `would_strip` and the structural records (`ooxml-xlsx` edit and
      the ADR-0009/0018 operations; Q1 (A) applied once); C4 registry compaction (`ooxml-xlsx`
      styles and shared strings; Base items keep their numbers, reverse lookups stay
      consistent); C5 `dimension` (`ooxml-xlsx`, small); C6 rebase (`ooxml-core` writer and
      `Package`; every span points into the current parse source, docx/pptx output unchanged);
      C7 canonical cells (`ooxml-xlsx` only, review round 8, m5); C8 state reads (`ooxml-xlsx`,
      read-only). C2 and C6 must pass every format's ADR-0001 tests and the python-pptx oracle.
    - **Errors only (A) can have** (review round 9, n2): M1 (a snapshot restored across a
      structural op on another sheet) and M2 (R3's subtraction missing a hand-off's new master)
      were stale caches with `Ok` from rules defined on **state** (restore to a snapshot,
      subtract a set) that disagreed with the sequential **history**. (B) strips through the
      sequential API and keeps no snapshots, so it has neither kind. Both were fixed by making the
      rule more conservative (close every snapshot; subtract nothing); the recommendation is
      unchanged, but this kind of error is (A)'s standing risk, and oracles 1 and 11 are its guard.
      The verification's raw-seeding and dead-id calcChain failures are of the same kind and were
      found by oracle 1 in the spike, before any core work.
    - **R1 is optional** after review round 8 (M1): it skips only what R2 would restore and
      never a write on a group cell, so the output and the refusals do not depend on it; C1 is still
      needed for the targets it reports (a hand-off's new master, §4.4), which the changed set
      depends on, and for R1's cost saving.
  - **Side question for (A):** keep the compiled Commit as a **test-only** second reference
    for oracle 1 in J0/J1 (it exists in the spike, keyed ops and one epoch), relaxing §9.3's
    "no second engine" for tests only? Recommended: yes until J2, then drop it unless it finds
    a bug the sequential reference does not.
  - **Decided (owner, 2026-11-25): (A), reached through (A′)**; side question: yes (the compiled
    Commit stays a test-only reference until J2). Recommended was the same: **(A)**, **reached through (A′)** if C6 is not ready when J1's
    Commit is: (A′) is the same design with a reopen, so nothing is built twice. (A) is the only
    option that can meet ADR-0018 §3.8's 2× target, and each rule has an oracle and a mutant to
    catch it (the round-7 to round-9 mutants and the verification's `adr_*` mutants included,
    all run in the spike). Its cost is eight core APIs or extensions and the loss of a second engine
    (§9.3). The owner agreed on 2026-11-25 to take the fallback (shadow serialization) and
    reduce its drawbacks with remedies; this question asks the owner to confirm that direction
    as the ADR's decision with the facts above.

## Appendix A. Unimplemented alternative — the compiled Commit

Revisions 2–7 decided this Commit; revision 8 moved it here (Alternative 11, Q7 (B)). The text
is revision 7's, with section references renamed (A.1–A.6). The spike implements it as
`Mode::Compile` (commit `cb57de4`; `EJ_MODE=compile` in `ad74d32`) for keyed ops in one epoch.
A.8 lists what the spike found. In this appendix "Commit" means the compiled Commit; "§"
references point to the body, "A.n" to this appendix.

### A.1 Start state

The compiled Commit records, for each keyed op, the cell on the shadow just before the op:

```rust
struct LoggedOp { /* … as §4.2 … */ start: Option<Start> } // keyed ops only
enum Start { Formula, Missing, Other } // formula cell (incl. shared/array member), no `c`, else
```

N3 (iv) and A.4 read the key's **start state** in an epoch: the `start` of the key's first op
in that epoch.

### A.2 Normalization

`normalize(log)` produces the **normal form**: per epoch, a sequence of keyed entries and
barrier ops, using only these rules [5-1]:

| Rule | Statement |
|---|---|
| N1 | Content and row/col property keys, same epoch: an **unconditional full** op drops every earlier op on its key back to the key's latest two-half op (exclusive); a **conditional** op and a two-half op drop nothing, and a two-half op is never dropped (tables below). |
| N1s | Style keys, same epoch: patches are **composed**, not replaced (rules below). |
| N2 | Keyed entries on different keys commute. |
| N3 | A keyed entry of epoch `k` moves to epoch `k+1` across structural op `k+1` iff (i) its ids are live after op `k+1`; (ii) its payload holds no coordinate or sheet-name text, or op `k+1` rewrites no reference; (iii) it is outside the op's **guard zone**: on the edited sheet, the cells of every merge, table, array or data-table range, shared group, protected range and anchored object, and for an insert the last `n` rows or columns; (iv) its key's **start state** in epoch `k` (the `start` of the key's first op in that epoch) is not `Formula`, on **any** sheet, and is not `Missing` when its first op is a style patch. Otherwise it stays, together with every entry on its key. |
| N4 | A keyed entry on an id that op `k+1` kills is dropped (a tombstone; §5.5). |
| N5 | Structural ops never reorder among themselves. |
| N6 | An entry never moves to an epoch before its ids exist. |
| N7 | Barrier ops never move, and a keyed entry never moves past a barrier op on its sheet or of workbook scope. |

**What a structural op reads**, and which N3 condition covers it: every formula cell of every
sheet, rewritten or refused (`UnrewritableReference` for 3-D or unlexable formulas,
`ShiftOffSheet` for references pushed off the grid, `sheet_ops/grid.rs`), and counted by
`delete_sheet_strict` (`SheetInUse`): (iv); every registry place (ADR-0018 §2.2): changed only
by barrier ops, (N7); on the edited sheet, the features and the last `n` rows of ADR-0018
§2.4, §3.2, §3.3.2–§3.3.3, §3.5–§3.6: (iii); the row/col default a missing cell inherits
(`missing_cell_style`): (iv). Staying is always correct (Commit then applies the entry before
the structural op, as the sequential API did), so the rules may only lose batching, never
correctness. The normal form pushes every entry as late as N3 allows. N3 is the TP1
condition; it is tested, not argued (Test oracles 1, 9).

**Content folding (N1).**

| Kind | Ops | Reads the current content? |
|---|---|---|
| unconditional full | `set_number`, `set_string(_inline)`, `set_rich_string`, `set_rich_string_declared`, `set_bool`, `set_error`, `set_formula`, `set_dynamic_formula`, `write_cells` `Number`/`String`/`Formula` | no |
| conditional | `remove_formula`, `write_cells` `RemoveFormula` (a cell without a formula is left alone, `worksheet.rs`); P1 (a missing cell is left alone) | yes (P1: whether the cell exists) |
| two-half (not folded) | `set_datetime`, `*_with_format`: content and style request in one sequential call | its style half may (`EnsureDate`) |

**Two-half calls are not folded.** Such an op is one entry: its halves stay together, it is
never dropped by a later full content op or full patch, it drops nothing, and folding on its
key happens only between two of them. It compiles as one write in its own place in `seq`
order. Without this, a fold that replaces only its content half changes which op creates a
missing cell, and so the base its patch resolves on (review round 3, M1: `set_datetime` then
`set_number`, and the reverse, on a missing cell under a `col/@style`).

A conditional op is kept after the entries it follows and compiles in a later batch (A.4),
so it sees the same predecessor as sequentially (`set_formula` then `remove_formula` on a
Base constant leaves an empty cell, not the Base value). Composing it into one full write is
an optimization this ADR does not make.

**Style composition (N1s).** `StyleRequest` (`setters.rs`) has three kinds:

| Kind | Requests | Reads the current `xf`? |
|---|---|---|
| full | `Format` (unset groups from the default style), `Index(i)` with `i` a Base `xf`, P2's `xf` by content | no |
| partial | `NumFormatOnly`, `FontOnly`, `FillOnly`, `BorderOnly`, `Named` | yes (keeps the other groups) |
| conditional | `EnsureDate` (sets built-in 14 only if the current format is not a date) | yes |

Rule: per cell and epoch, keep the patches in `seq` order, except that a **full** patch drops
every earlier patch on that cell back to the latest two-half op (whose style half it never
drops). A partial or conditional patch drops nothing. The result
resolves to the same `xf` as the sequential chain, because a full patch ignores what was
before it and every kept patch sees the same predecessor chain. The sequential path may
append extra, unused `xf` entries; that is an excluded difference (Test oracle 1).
A content op never reads `s`; it writes `s` only by **creating** a cell, which then has no
`s` (0), while a patch on a missing cell starts from the row/col default
(`missing_cell_style`, `edit.rs`). A.4 keeps that order. Otherwise folding and composition
are independent, apart from the two-half rule above.

**Workbook-scoped side effects of content ops**, each matched to an exclusion of Test
oracle 1: string writes append `sst` items (registry exclusion); two-half calls and patches
append `xf`s and their font, fill, border and `numFmt` entries (registry exclusion);
`set_dynamic_formula` creates or extends the metadata part (metadata exclusion); formula and
value writes strip caches, set `fullCalcOnLoad` and remove `calcChain.xml` (calc-state
exclusions); writes outside `dimension` grow it (`dimension` exclusion). A dropped entry (N1, N4) can
leave such an effect on the sequential side only; no effect of the list is outside P's
exclusions or rules.

**Registry indices allocated in the session.** A payload that names a registry entry created
in this session (an `xf` from P2, a `dxf` returned by `add_differential_format`) is stored by
the entry's **content**, as the shadow holds it, not by index. Commit may allocate differently
(folding, N4, no-ops), and resolves it by reuse-or-append of identical bytes (ADR-0006 §5.8
for `dxf`; P2 for `xf`).

### A.3 Compilation

1. **Normalize** a copy of the log (A.2). The log itself is not changed.
2. **Drop the shadow**. Only the Base bytes, the log, the normal form and the vectors stay.
3. **Working copy**: `Workbook::from_bytes(Base)` (an existing call; census at open,
   ADR-0003 §1).
4. **Compile and apply, epoch by epoch**, on the working copy:
   - the keyed entries of epoch `k` → batches (A.4), each one `CellWritePlan` per sheet
     (ADR-0003 §3.1a), written at the coordinates of epoch `k` (id → index on the vector as it
     was in epoch `k`). Formula text is written **as given**, in its birth-epoch coordinates.
     A `set_dynamic_formula` entry is not batched: it also registers the metadata part
     (`apply_writes_with(plan, registry)`, `dynamic.rs`), so it compiles as its own
     sequential call, closing the batch before it (A.4);
   - each barrier op → its own sequential API call, in `seq` order relative to the batches;
   - structural op `k+1` → **exactly one** ADR-0009 or ADR-0018 operation, which rewrites every
     formula already written, as on the shadow;
   - each step's `Err` or poison stays inside the working copy;
   - `dimension/@ref` is kept by the working copy's own calls, by the sequential API's rule
     (`plan_target`, `worksheet.rs`: a written cell outside it grows it; a structural op
     rewrites it as a range, ADR-0018 §3.2). A **written cell** is one that the plan of any
     call Commit runs **targets** (passes `plan_target`): keyed entries, and barrier ops that
     write cells through the same plan (`set_hyperlink` with `text`, the hidden cells
     `merge_clearing` clears). A cell a conditional op skips (`remove_formula` on a cell
     without a formula, P1 on a missing cell) is not written. Commit does not
     copy the shadow's: an entry skipped as a no-op (A.5) or dropped (N1, N4) grows nothing,
     and on a sheet with no written cell and no structural op the `dimension` element keeps its
     Base bytes (oracles 4, 5). A sheet without `dimension` stays so.
5. **Serialize once**: Layer 1 raw-copies every part the working copy did not change; Layer 2
   re-renders only dirty nodes (ADR-0001), so each changed part is "original byte spans +
   replaced pieces", as a rope [1-8].
6. **Swap**: only when every step and the serialization succeeded is the output returned,
   the output becomes the Base, and compaction runs (§10). On any failure the working copy is
   dropped, the Base and log are unchanged, and the shadow is rebuilt by replay (§3.2).

Commit **reuses** the edit plans and their tests instead of adding a second editing engine.
What it adds is the order (epochs), the coordinate translation (ids → indices), folding,
and the one-shot serialization.

### A.4 Batches within an epoch

Entries are taken in `seq` order and placed greedily into the current batch, which is closed
when the next item cannot join it:

| Next item | Joins the current batch when |
|---|---|
| content entry for cell `c` | `c` is not yet in the batch, or `c`'s write there is `StyleOnly` with no content: they merge into one `(CellOp, Extra { style })` |
| two-half op for cell `c` | only when `c` is not yet in the batch (`Extra` holds one style request) |
| style patch for cell `c` | `c` is not yet in the batch, or `c`'s write there has content and no style request, **the key's start state is not `Missing`, and that content is not a conditional op**: they merge |
| conditional content entry (N1) | only when `c` is not yet in the batch; no later item for `c` joins it. `remove_formula` on a cell without a formula skips the whole write, a merged style request included (`edit.rs` L419-421), so a merged patch would be lost with `Ok` |
| any entry for cell `c` | otherwise never (`DuplicateCellWrite`, `edit.rs` L373-376); and never when the batch already writes another cell of `c`'s shared group (`SharedFormulaMaster`, ADR-0003 §4.2) |
| barrier op, or a `set_dynamic_formula` entry | never: the batch closes before it, and it runs alone (A.3 step 4) |

Entries of one key are placed in `seq` order; a folded full entry takes the place of the
key's **first** content op of its fold segment (A.2), so a patch made after the cell was
created stays after it. When the start state is `Missing`, the base is decided by the key's
first op in the epoch in `seq` order **before folding**, skipping conditional content ops
(on a missing cell they create nothing, as sequentially): if it is a content op that creates
the cell, that content is written alone first (no `s`, as sequentially) and every patch resolves on 0 (a merged
write would resolve on the row/col default, review round 2, M3); if it carries a style half
(a patch or a two-half op), it creates the cell with the row/col default, as sequentially.
A two-half op is never folded and no fold crosses it, so a fold can change the first op's
kind only when a full patch drops a first patch, and a full patch ignores its base: the
`xf` is the same either way, and reading before folding keeps the rule unique. A two-half
op is one write with both halves, as the sequential call is. Merging is otherwise sound because a content op never reads `s` and a style patch never reads the value. So
"write a value to an existing cell, then set a fill" is one write; "set a fill, then a font, then a
border" on one cell is three consecutive batches, each patch resolved on its predecessor, as
sequentially.

### A.5 No-op entries at Commit

At step 4, an entry is skipped as a **no-op** only when its cell **exists** (`c` is present) in
the working copy at that point and the entry changes nothing there: a content entry whose
payload **reads equal** to the cell (ADR-0023 §6.2: same value kind and value, same formula
text; a formula never reads equal to a constant), or a style batch entry whose resolved `xf`
equals the cell's `s` (0 when the attribute is absent). An entry on a **missing** cell is never
a no-op, whatever the row/col default: the sequential call creates the cell (with `s`, or
without it for a content op, A.2), and that `c` changes how the cell is formatted (review
round 5, M1: `set_style_index(0)` on a missing cell under a bold `col/@style`). A conditional
op on a missing cell is compiled as its own call, which does nothing there, as sequentially. A read → modify → write-back of a region changes only the cells the caller
changed, and reverting a value removes its edit (ADR-0021's SheetJS rule). A skipped entry
is not written, so it does not grow `dimension` either, unlike the sequential call (A.3
step 4). The View still echoes the op until compaction (revision 7's §10.1).

### A.6 Cost and memory

- At most **one parsed workbook** is alive at a time: the shadow before Commit, the working
  copy during it, the reopened output after it (revision 7's §10.1). The Base bytes and the output bytes
  are extra, as in today's open and save.
- No worksheet is cloned. ADR-0018 §2.1 rejected a staged clone (289 ms for a 200k-formula
  sheet, the tree's memory doubled); keeping the shadow alive next to the working copy would
  be that cost, which is why step 2 drops it.
- A save costs one open of the Base (census: 0.29 s for a 1M-cell sheet, ADR-0018 §3.8 citing
  ADR-0010), the compiled plans, one serialize, and one reopen of the output (revision 7's §10.1), against
  the sequential path's serialize alone. It is measured against ADR-0018 §3.8's 2× target in
  J0 (Test oracle 10). It failed: see A.8, F6.

Spike `cb57de4` measured it (same machine and workload as §7.3, one run each confirmed by two
or more within 10%):

| | 10,000 rows (110k cells) | 100,000 rows (1.1M cells) |
|---|---|---|
| Commit: open / apply / serialize | 160 / 168 / 70 ms = 419 ms | 1,765 / 1,388 / 666 ms = 3,998 ms |
| peak heap during Commit (shadow dropped) | 47.0 MiB | 446.9 MiB |
| reopen of the output (revision 7's §10.1) | 162 ms | 1,742 ms |
| sequential `to_bytes` | 69 ms | 684 ms |
| **save (Commit + reopen) / sequential `to_bytes`** | **8.4×** | **8.4×** |
| `normalize` + batches (2,001 ops → 1,992 entries, 2 batches) | 1.5–1.8 ms | 1.7 ms |

### A.7 Oracle parts of the compiled Commit

- Oracle 1 was stated as "sequential application ≡ normalize, then compile", with a second
  property `normalize(normalize(log)) = normalize(log)` (held over 1,024 cases in the spike).
  Oracle 11 replaces it as the acceptance criterion of the body.
- Mutants of this design (oracle 9 of revision 7): N3 moving an entry out of the guard zone
  rule; N3 moving an entry whose start state is a formula on another sheet (round 2 M1);
  folding a conditional content op last-wins (round 2 M2); merging content and patch on a
  cell the content creates (round 2 M3); folding the content half of a two-half op, or folding
  across it (round 3 M1); copying the shadow's `dimension` at Commit, or growing it for a
  skipped no-op (round 4 M2); treating an entry on a missing cell as a no-op (round 5 M1);
  merging a style patch into a conditional content op's write (round 4 M1); N7 moving an entry
  past a barrier; last-wins on style patches (B3); merging two style patches into one write.
  The spike's `--features` mutants for the keyed slice (`mutant_noop_missing`,
  `mutant_merge_missing`, `mutant_style_last_wins`, `mutant_cond_last_wins`,
  `mutant_keep_shadow`, `mutant_fold_at_append`, `adr_literal_placement`) each fail a test
  under `EJ_MODE=compile`.

### A.8 Issues found by the spike

Recorded as this design's issues; they are not fixed here because the design is not chosen.

- **F1. A.4's placement rule contradicts the `Missing`-start base rule.** Placement: "a folded
  full entry takes the place of the key's first content op of its fold segment"; base rule: the
  base of a missing cell is decided "skipping conditional content ops". Counterexample: `B6`
  missing in a `customFormat` row with `s=2` (a fill); `remove_formula`,
  `set_num_format("0.00")`, `set_number(1)`. Sequentially `remove_formula` does nothing, the
  patch creates the cell with the row's fill, and the number keeps it; under the literal
  placement the number takes the `remove_formula`'s slot, creates the cell with `s` = 0, and the
  fill is lost. The spike places a folded full entry at the segment's first **unconditional**
  content op (its own `seq` if there is none); 20,000 cases then pass, and the literal rule
  (`adr_literal_placement`) fails within about 1,000. The case is a fixed case of oracle 1 in
  the body.
- **F2. The compiled Commit needs crate-private plan types**, and A.5's style no-op needs a
  style API that resolves without applying. A.4's merged `(CellOp, Extra { style })` write,
  and batched booleans, errors and two-half ops, exist only through `plan_writes` /
  `CellWritePlan`; `write_cells` carries no style request. Telling "reads equal" apart for a
  shared **rich** string needs the `si` runs, which the public API does not expose. (The
  plan-without-apply part is C1 of the body.)
- **F4. Oracle 1's `sst/@count` predicate fails on `main` for the sequential side.** A number
  written over a shared-string cell leaves `count="2"` with one `t="s"` cell, because the
  string registry is not activated. The body states the predicate per side (Test oracle 1).
- **F5. Oracle 1's predicate "`fullCalcOnLoad` set if any cache was stripped or formula
  written" fails on `main`.** `set_formula` on a cell with no dependents strips the cell's own
  cache but does not set the flag (ADR-0003 §3.3 item 2 sets it only for a dependent or a
  formula-set change). The body uses ADR-0003's condition (Test oracle 1).
- **F6. Save cost 8.4× a sequential serialize** at 110k and 1.1M cells, against 2×. Opening the
  Base (≈ 2.3× a serialize) and the reopen (≈ 2.3×) dominate; without the reopen it is 6×.
  Resolved by Q7.
- **F7. Batching does not pay on `main`.** One `write_cells` of 10,000 distinct cells applies
  in 294 ms; 10,000 `set_number` calls take 180 ms (1.1M cells: 1,888 vs 1,601 ms). The gains
  come from folding and no-op skipping, not from batches; this design should not count batching
  as a cost win before `write_cells` scales.

## Appendix B. Spike evidence for §7

Evidence, not design: the spike runs §7.1's rules through `ooxml-xlsx`'s public API, so it
stands in for C1–C8 with a **text layer** (`src/shadow.rs`). B.1 is the run revision 8 was
first written on; B.2 is the later run of revision 8's own rules.

### B.1 Commit = shadow serialization (commit `ad74d32`)

Details are in the spike's README, section "Commit = shadow serialization". B.2 closes part of
"What the spike does not show" below; the list is kept as it was written.

- **Text layer.** It opens the Base lazily as a `Package` (nothing parsed), takes each part the
  shadow dirtied, rewrites it, and calls `set_part` only where the result differs from the
  Base's text; every other part is raw-copied. Restored cells are written as the Base's bytes
  for that `c` (with `s` set where only the style changed); every other written cell takes the
  shadow's bytes in a canonical form (registry indices renumbered, `xf` 0 written as the Base
  cell wrote it, a childless element self-closing); `dimension` is the Base's element grown by
  the changed cells; R3 strips `v`/`is`/`t` in text and adds `fullCalcOnLoad` to the Base's
  `calcPr` text; R4 appends surviving items after the Base's in canonical order.
- **Carried state.** Because the kept shadow is not the output, the layer carries the difference
  across saves until a later write replaces it: **pins** (cells whose output is the Base's
  bytes, with the Base cache for the View), **strips** (made by a save; a shadow that never
  dirtied the sheet still holds the stale cache) and **registry maps** (shadow index → Base
  index for saved session items; `set_style_index(i)` and the View translate). C2 and C4 make
  all three unnecessary.
- **Counterexamples found on the way** (F11; each fixed in the layer, each a reason for C2 or
  C4): `set_style_index(0)` on a cell without `s` writes `s="0"`, which a later value write
  keeps; `set_formula` drops the cache, so a formula written away and back, then restyled,
  lost its Base cache (and a later `remove_formula` diverged from a replay); a node that loses
  its children serializes as `<c …></c>`; a strip made by a save must survive a later
  style-only write; `fullCalcOnLoad` is not monotone on a `KeepStaleCaches` shadow (20,000 cases
  found histories where the deferred rule needs the flag but the shadow never set it, so the
  layer sets it on the Base's text); after a save a garbage `xf` can be revived by dedupe, so
  the shadow's numbering differs from a Journal opened from the output (F12).
- **Tests.** The whole earlier suite runs in this mode (it is the default) and under
  `EJ_MODE=compile`. `tests/shadow_mode.rs` has oracles 11–14 as proptests (512 cases per run;
  one run at `EJ_CASES=20000`: all six proptests in 119 s, and `oracle1` in this mode in 134 s,
  all pass) and one fixed case per rule. The oracle 1 cache predicate in the spike
  (`src/project.rs`) checks only "a kept `v` is the Base's", not "no cell it reads differs",
  so these passes say nothing about stale caches on dependents (below). A failed save keeps the shadow and the carried state;
  a retry gives the same bytes.
- **Mutants.** `mutant_no_noop` (R1) fails the white-box no-op test and the GetPut skip count;
  `mutant_no_revert` (R2) fails GetPut, oracle 1 (the `dimension` predicate), both history
  tests, replay, bisimulation and the registry test; `mutant_no_defer` (R3) fails GetPut, the
  revert-under-dependent case, both history tests, replay, bisimulation, `truncate_fast` and the
  registry test; `mutant_no_gc` (R4) fails GetPut, both history tests, `truncate_fast`, and the
  registry and `xf` 0 tests.
- **Save breakdown** (§7.3's runs): calc decision 2.0 / 5.5 ms; registries 2.2 / 4.6–5.1 ms;
  sheets (shadow part serialized, Base part inflated, scan, rewrite) 42–47 / 486–501 ms; zip
  (one part recompressed, the rest raw-copied) 66 / 647–680 ms, at 110k / 1.1M cells. Heap of
  2,000 appends: +2.2 MiB (snapshots) against +1.6 MiB in the compiled mode.
- **Limits.** Keyed ops only (no structural or barrier ops), one epoch; no shared formulas or
  arrays in the fixture; the no-op test runs before validation (F13); style no-ops only for
  `set_style_index`; `truncate_fast` writes snapshots back with ordinary writes and falls back
  to replay for missing, empty, rich, inline and shared-formula cells; `raw_input` is kept in
  Rust.
- **What the spike does not show** (review round 7). Revision 8 first cited the spike as
  evidence for more than it covers:
  - **B1.** The spike's R3 (`src/shadow.rs`, `calc()`) subtracts the whole changed set from the
    strip set, as revision 8's R3 did. With `C1 = A1*2` (cache 2), `set_number(A1, 5)` and
    `set_font(C1, italic)`, it writes `<f>A1*2</f><v>2</v>` with `Ok`, and its `oracle1()`
    passes the case because its cache predicate has only its first half. The 20,000 passing
    cases therefore do not cover the case; §7.1 R3 is corrected, and the spike's code is not.
  - **M1.** The text layer opened the **new** Base lazily at every save and carried pins, so it
    never restored a node whose spans pointed into an older Base. Its second-session tests pass
    for that reason, not because the shadow alone would have been right; C6 is new.
  - **M2.** No shared group or array in the fixture: hand-off targets, R1 on a shared member
    and noise on such cells are untested.
  - **M3, M4.** No structural op and one epoch: R3's structural part, calcChain after a
    formula moves and `truncate_fast` across an epoch are untested (J2, J3).
  - **M5.** The layer wrote **every** written cell in a canonical form and restored the cache of
    a cell whose content came back under a new style (`Act::BaseStyle`). Neither is in C1–C5 as
    revision 8 listed them, so "Commit is literally `to_bytes()`" and the history-independence
    result held for the layer, not for those APIs; C2's content restore and C7 are new.
  - **Review round 8.** Further paths the spike never ran: the text layer restored at save and
    never touched the shadow's census, so the derived-state restore of C2 is untested (M2); one
    epoch, so the carried mark is untested (M3); C6's span walk does not exist in the spike
    (M4); `truncate_fast` fell back for shared-formula cells, so the hand-off cut is untested
    (M5); the structural direction of the cache predicate has no implementation (M6).
  - **Review round 9.** Also never run by the spike: snapshots closed by a structural op on
    another sheet and the probe clause (no structural ops; M1); a hand-off's new master in R3's
    strip set (no shared groups; M2); the return of a registry part to its Base node (the text
    layer compared texts instead; m1); call-boundary truncation (m5).
  - The rules of §7.1 and §7.4 are stated to be correct regardless of these gaps; the fixed
    cases and mutants that check them are in Test oracles 1, 3, 9, 11–14, for J0–J3.

### B.2 Revision 8 verification (commits `5eb021d`..`6339047`)

After review rounds 7–9 the owner stopped review-only iteration and had the spike run revision
8's rules (§4.4, §4.5, §7.1 R1–R4, §7.2, §10.3, oracles 1, 4, 5, 11–14). Each rule and each
detail fixed in rounds 7–9 has a mutant (a `--features` switch, `mutants.sh`) that must fail a
test. Where a rule as written failed, the written rule stays behind an `adr_*` switch and the
spike runs the fixed rule by default. Details are in the spike's README, section "Revision 8
verification"; new tests `tests/groups.rs` (shared group, array, merge: `group_workbook`),
`tests/structural.rs` (row and column ops on two sheets: `struct_workbook`, and the oracle
workbook), `tests/sessions.rs` (second session).

- **How the spike stands in for C1–C8.**

  | API | Stand-in | Limit |
  |---|---|---|
  | C1 targets | `handoff_target`: before a content write on a shared master, the first member in (row, column) order, as `plan_handoff` picks it, is snapshotted and tracked | shared groups only; no validation before R1, so R1 is off |
  | C2 within an epoch | the text layer: a restored cell is written at save as its snapshot's bytes | the shadow's own node keeps its history (F11) until the next epoch boundary |
  | C2 at an epoch boundary | `materialize`: before a structural op the shadow is serialized, restored and content-restored cells are spliced back as their snapshots' bytes, `dimension` is set back to the epoch's, and the shadow is reopened | one serialize and two parses per structural op |
  | C3 structural record | the op runs first on a copy of the shadow under `StripDependentCaches`; the cells whose cache it removed (by new position), whether it moved or deleted a formula cell, and the `t="s"` cells it deleted are its `calc` record | only cells holding a cache are recorded, as `plan_strip` does; a real `Deferred` op's record is not compared; no `needs_full_calc`: the spike sets `fullCalcOnLoad` whenever calcChain is removed, which is not main's condition (§7.1 R3) |
  | C4, C5, C7 | the text layer at save, as in B.1, with Base-node lookups by id across epochs | — |
  | C6 | (A) kept shadow + the text layer's carried state; (A′) reopen after each save (`EJ_REOPEN=1`) | no span walk; a session with a structural op always reopens after its save |
  | C8 | `Sem` with a shared member's text expanded by a reference shifter for plain A1 references | plain references only; no rich runs |
  | ids | positions remapped through each structural op for the key index, echo records, marks, records and written cells | rows and columns; no sheet op |

  The harness's own stand-ins: P expands shared members the same way, array result cells count
  as caches, and the sequential side's and the probe's strip records are taken by diffing the
  cached cells before and after each structural op.

- **Verified** ("held": every fixed case passes, the proptests pass, and the rule's mutant fails):
  - oracle 1's **full cache predicate**, both halves, with "differs in content" (oracle 1;
    `project::stale_cache_check`; `mutant_half_cache_predicate`); read as "differs in P" it fails
    on the sequential side (`a_style_only_input_change_keeps_the_cache_on_both_sides`);
  - R3 without subtraction on round 7 B1 (`mutant_r3_subtract_changed` fails);
  - **shared and array hand-off**: hand-off targets (`m2_round7_master_constant_then_text_back`,
    `mutant_no_handoff_target`), round 9 M2 in both orders (`m2_round9_handoff_then_input_both_orders`),
    R1 narrowing and **refusal equivalence** with R1 off (`m1_round8_member_write_back_then_batch`,
    `mutant_r1_skip_group`; `f13_same_value_on_merge_non_anchor_and_array_result`, `r1_unvalidated`),
    R3 reading the restored state (`m2_round8_restored_formula_then_input`, `mutant_r2_no_derived`,
    the spike's analogue of round 8 M2);
  - **structural strip records** (`mutant_drop_records`, also through generated cases),
    **workbook-wide snapshot closing** and **carried marks** (the three round 9 M1 cases in
    `tests/structural.rs`; `mutant_close_own_sheet`, `mutant_restore_clears_mark`; the probe
    refused 0 of 2,270 cases with an accepted structural op);
  - **`dimension`** (`m3_round8_f20`, `a_write_then_its_row_deleted`), **`sst/@count` after
    deletes** (`m2_round7_sst_count_after_a_delete`, `mutant_no_sst_removed`), **calcChain on a
    moved formula** (`m3_round7_insert_before_a_formula_then_restyle_it`);
  - oracle 11 across epochs (byte-identical within an epoch, P-equal across one: 259 of 385
    spanning blocks byte-identical; `history_across_a_structural_op_is_p_equal`) and oracle 12
    across epochs;
  - **`truncate_fast` with its fallbacks** across epochs (`fast_truncate_equals_replay_across_epochs`,
    `m4_round7_fast_truncate_after_a_kept_insert`; `mutant_tf_from_mark`, `mutant_tf_no_restore`);
  - **second session** under (A) and (A′) (`tests/sessions.rs`; `mutant_no_rebase`); the whole
    earlier suite also passes with `EJ_REOPEN=1`.

  Long runs: oracle 1 and the one-epoch oracles 11–14 at 20,000 cases (also under (A′));
  groups and structural ops at 5,000 cases on each fixture.
- **Rule wordings that failed or were ambiguous**, each fixed in the body and kept as a mutant
  (oracle 9): R3's strip test missed **array result cells** (`adr_r3_formula_only`); R3 seeded by
  §4.4's **raw** equality stripped a hand-off master's dependents (`adr_r3_seed_raw`); the
  **calcChain** test lost a dead id's formula change (`adr_dead_mark_drops_fx`, found by a 5,000-case
  run); a **cell created by a style patch** read as a content change (`adr_missing_is_content`).
  C7 as written held; the spike had not followed it for a created cell (`mutant_c7_created_keeps_s0`).
  The longer runs also found three spike bugs, each now a fixed case.
- **Equivalent mutants.** `mutant_r3_subtract_content` (round 7's R3) gives the same output as
  revision 8's R3 once seeds are compared as P compares them; it fails only together with
  `adr_r3_seed_raw`. So round 7's subtraction and revision 8's "nothing subtracted" are
  equivalent after the seeding fix, and §7.1 keeps the simpler statement. `mutant_r1_group_cells`
  (R1 (b) dropped) is unobservable because the spike's R1 judges only plain formulas; J1 tests
  it with C1.
- **Measurements**: §7.3, second table.
- **Still unproven**: sheet ops (`add_sheet`, `move_sheet`, `rename_sheet`, `delete_sheet`) and
  their §12 records; splice; barrier ops; P1; the round 8 M5 hand-off cut (the spike replays for
  any group cell); the white-box census and dependency comparison of oracles 12 and 14 (the
  spike's shadow never restores a node in memory, so there is nothing to compare); a real C6
  span walk; style-sensitive workbooks; measurements at 1.1M cells with revision 8's rules;
  `set_dynamic_formula` (spill result cells, the metadata predicate, `vm` as derived state; the fixtures have no dynamic arrays); rich runs and shared rich strings (C8); the row and column property ops (§10.3); call-boundary truncation (`TruncateInsideCall`, review round 9, m5); the return of a registry part to its Base node (C4; the text layer compares texts); a second session after a session with a structural op under (A) (the spike always reopens after such a save); the white-box comparison of a real `Deferred` op's record (C3); `fullCalcOnLoad` for a structural op whose formulas hold no cache (`needs_full_calc`, R3; review round 10, m3).

## Sources

Numbers follow the bibliography compiled for this ADR (Evidence, above).

- [1-1] Crowley, C. "Data Structures for Text Sequences." University of New Mexico, 1998
  (unpublished manuscript).
- [1-3] Lyu, P. "Text Buffer Reimplementation." VS Code Blog, 2018-03-23.
- [1-6] Lippert, E. "Persistence, Facades and Roslyn's Red-Green Trees." 2012-06-08.
- [1-7] rust-analyzer / rowan, and the rust-analyzer "Syntax" design document.
- [1-8] Boehm, Atkinson, Plass. "Ropes: An Alternative to Strings." SP&E 25(12), 1995.
  DOI 10.1002/spe.4380251203.
- [2-2] Fowler, M. "CQRS." 2011.
- [2-4] PostgreSQL documentation, "Concurrency Control — Introduction (MVCC)" and "Write-Ahead
  Logging".
- [2-5] Berenson et al. "A Critique of ANSI SQL Isolation Levels." SIGMOD '95. DOI
  10.1145/223784.223785.
- [2-6] O'Neil et al. "The Log-Structured Merge-Tree (LSM-Tree)." Acta Informatica 33(4), 1996.
  DOI 10.1007/s002360050048.
- [2-7] Rodeh, O. "B-trees, Shadowing, and Clones." ACM TOS 3(4), 2008. DOI
  10.1145/1326542.1326544.
- [2-8] Linux kernel documentation, "Overlay Filesystem".
- [3-1] Ellis, Gibbs. "Concurrency Control in Groupware Systems." SIGMOD '89. DOI
  10.1145/67544.66963.
- [3-2] Nichols et al. "High-Latency, Low-Bandwidth Windowing in the Jupiter Collaboration
  System." UIST '95. DOI 10.1145/215585.215706.
- [3-3] Ressel et al. "An Integrating, Transformation-Oriented Approach to Concurrency Control
  and Undo in Group Editors." CSCW '96. DOI 10.1145/240080.240305.
- [3-5] Imine et al. "Proving Correctness of Transformation Functions in Real-Time Groupware."
  ECSCW 2003. DOI 10.1007/978-94-010-0068-0_15.
- [3-6] Sun et al. "Real Differences between OT and CRDT under a General Transformation
  Framework …" PACMHCI 4(GROUP), 2020. DOI 10.1145/3375186.
- [3-7] Shapiro et al. "Conflict-Free Replicated Data Types." SSS 2011. DOI
  10.1007/978-3-642-24550-3_29.
- [3-8] Kleppmann, Beresford. "A Conflict-Free Replicated JSON Datatype." IEEE TPDS 28(10),
  2017. DOI 10.1109/TPDS.2017.2697382.
- [3-9] Nicolaescu et al. "Near Real-Time Peer-to-Peer Shared Editing on Extensible Data
  Types." GROUP '16. DOI 10.1145/2957276.2957310 (Yjs).
- [3-12] ProseMirror Guide ("Transformations") and reference manual (`prosemirror-transform`:
  `StepMap`, `Mapping`, `MapResult`).
- [3-13] Microsoft Fluid Framework, `@fluidframework/matrix` (SharedMatrix) README.
- [3-15] Danziger et al. "Systems and Methods for Mutations and Operational Transforms in a
  Collaborative Spreadsheet Environment." US 9,720,897 B2 (Google), 2017.
- [3-16] Coblenz, Flisakowski. "Reference Representation and Transformation in Collaborative
  Documents." US 9,684,646 B2 (Apple), 2017.
- [4-1] Foster et al. "Combinators for Bi-Directional Tree Transformations." POPL 2005; TOPLAS
  29(3), 2007. DOI 10.1145/1232420.1232424.
- [4-2] Bohannon et al. "Boomerang: Resourceful Lenses for String Data." POPL 2008. DOI
  10.1145/1328438.1328487.
- [4-3] Hofmann, Pierce, Wagner. "Edit Lenses." POPL 2012. DOI 10.1145/2103656.2103715.
- [4-4] Diskin, Xiong, Czarnecki. "From State- to Delta-Based Bidirectional Model
  Transformations: The Asymmetric Case." JOT 10, 2011. DOI 10.5381/jot.2011.10.1.a6.
- [5-1] Roundy, D. "Darcs." Haskell Workshop 2005. DOI 10.1145/1088348.1088349.
- [6-2] Bendre et al. "Towards a Holistic Integration of Spreadsheets with Databases: A
  Scalable Storage Engine for Presentational Data Management." ICDE 2018. DOI
  10.1109/ICDE.2018.00020.
- [6-5] Mokhov, Mitchell, Peyton Jones. "Build Systems à la Carte." PACMPL 2(ICFP), 2018. DOI
  10.1145/3236774.
- [6-7] Hammer et al. "Adapton: Composable, Demand-Driven Incremental Computation." PLDI
  2014. DOI 10.1145/2594291.2594324.
- [6-8] Lindholm, T. "A Three-Way Merge for XML Documents." DocEng 2004. DOI
  10.1145/1030397.1030399.
- [7-2] ExcelJS 4.x README.
- [7-5] Open XML SDK: "How to: Parse and read a large spreadsheet document".
- [7-8] Vajna, M. "InteropGrabBag in LibreOffice Writer." FOSDEM 2014.
- **C6f: the rebase covers the chart-sheet bundle (2026-12-08).** (a) *Which parts.* The tally of the fallbacks of
  oracles 12 and 13 (2,000 cases of each generator, release, `PROPTEST_RNG_SEED=7`; part occurrences over saves) showed
  the chart sheet's `xl/chartsheets/sheetN.xml` in 260 / 263 / 234 / 291 fallbacks (12 / 12 structural / 13 / 13
  structural), with its rels, `xl/drawings/drawingN.xml` (+ rels) and `xl/charts/chartN.xml` in the same saves; every chart
  in the oracles is a chart sheet's. (b) *Derived state that reads them.* None. The sheet list, ids, kinds and positions
  (`SheetEntry`, `first_visible`, `Env::sheets_lc`, the names' scopes) are read from the workbook part and are rebuilt by
  every rebase (`Loaded::load`; `same_sheets` still refuses a rebase whose list differs from the session's); the census
  scans worksheets, macro and dialog sheets only (a chart sheet has no entry, and the orphan scan is skipped by a rebase,
  whose part list changes only by chart sheets and worksheets the session already tracked); the registries, the graph, the
  indexes and the contexts are per worksheet; `ObjectState` (media index, shape high-water marks) is reset, as at open; the
  deleted sheet ids are cleared (a fresh open takes them from the workbook part and the calcChain); the part-name and
  relationship-id allocators are the package's `removed_names` / `removed_rel_ids`, which the core rebase clears
  (`RemovalHistoryKept`, C6b); the drawing and chart counters are not state (`Numbered` takes the next free number
  from the package, `drawing_shape_max` reads the drawing). `Workbook::refresh_chart_caches` and the formula rewrites read
  the chart parts at the call. (c) *Rule.* `unvouched_parts` allows, besides what it did, the parts of the chart sheets'
  bundles **as the output holds them**: each chart sheet's part and rels, the drawing its `drawing` relationship names with
  its rels, and the charts that drawing's `chart` relationships name (`chartsheet_bundle`). A chart or drawing of a
  worksheet is not in a bundle and still reopens (follow-up: images). (d) *Tests* (`journal/tests/rebase.rs`).
  `chart_sheets_across_saves_are_rebased`: a chart sheet added and saved twice, a worksheet and a row insert beside it (the
  insert rewrites the chart's formulas), a session cut back to the commit mark after a save, the chart sheet removed, a new
  one added in the freed part names, a last save; on a Base with and without a chart sheet; every save is rebased, the
  outputs are `Reopen`'s, and the white-box comparison with a fresh open (no new exception, no new compared field) and
  oracle 13's `compare` pass after each save. `a_chart_sheet_save_rerenders_the_bundle_and_is_rebased` (the five parts
  are re-rendered; a chart re-rendered alone in a second session is rebased) and `a_worksheets_chart_is_not_in_the_bundle`.
  Mutants, each killed by a named test: the deleted sheet ids kept (a stale sheet-id counter;
  `mutant_rebase_keeps_the_removed_sheet_ids_is_killed`), drawings and charts vouched by name instead of by what a chart
  sheet reaches (`mutant_rebase_vouches_every_drawing_is_killed`), the bundle not vouched (`mutant_rebase_without_the_bundle_is_killed`).
  (e) *Fallbacks* (same cases and seed before and after; saves that fell back; rebased plus fell back is unchanged per
  run): oracle 12 642 -> 420; 12 structural 348 -> 104; oracle 13 557 -> 325; 13 structural 479 -> 123. Chart-sheet parts
  among the unvouched: 0 after. Every other part's count is unchanged. What remains, by part: the sheet rels (hyperlinks),
  images (their drawings and media), comments and vml, tables. (f) *Cost* (release, `measure::rebase_cost_chartsheet`,
  the §7.3 fixture, 2,000 ops plus one chart sheet, median of 3, one run per row; `OOXML_NO_CHARTSHEET_BUNDLE=1` is the
  "before"): 10,000 rows, sequential `to_bytes` 75-78 ms: save + rebase 8.28x before (it fell back; save + reopen 8.64x) ->
  **3.73x** now (save + reopen 7.64x), second session 102 -> 42 us/op, second save 2.07x -> 1.96x. 100,000 rows, 692-707 ms:
  7.76x -> 7.79x (save + reopen 7.89-8.43x): the save is dominated by something the rebase does not touch. Both
  policies pay it, and a worksheet add instead of the chart sheet gives 2.75x at 100,000 rows. `add_chart_sheet` ends in
  `Workbook::rebuild()`, which resets the registries, contexts and indexes; the save's R4 then probably activates
  them by scanning every sheet again (not profiled). That is the edit side, not the rebase (open question).
- **C6f follow-up: `add_chart_sheet` keeps the registries across its rebuild (2026-12-08).** (a) *Profile* (release,
  100,000 rows, 2,000 ops plus one chart sheet, one run; timing instrumentation in `save_inner`, not committed). Of the
  Rebase save's 2.4 s: R4 (`compact_sst` and `compact_styles_deferred`) **1.0-1.09 s** (a session that kept its registries:
  0.09 s), `refresh_styles_registry` 0.47-0.52 s (the same with and without the add), `to_bytes_rebasable` 0.67 s,
  `finish_calc` 0.07 s, the rebase 0.08 s. Sequentially (`measure::chart_sheet_phases`): `add_chart_sheet` 510 ms,
  of which `Workbook::rebuild` alone 439 ms, `to_bytes` after it 654 ms (the same for a worksheet add). So the
  suspected cause was half right: `rebuild()` itself is a one-time 0.44 s of the add (0.7x a `to_bytes`) and not what the
  save pays; what the save pays is that `rebuild()` also resets `registries`, so R4 activated the string and the style
  registry by scanning every worksheet. (b) *Update.* A chart sheet adds no worksheet, string or style, and the
  registries are not position-keyed (the string registry: the part, the item lookup, `t="s"` counts; the style
  registry: the tables and the largest references), so `add_chart_sheet` keeps them across `rebuild()`, **provided the add stripped no `t="s"` cell** (review round 1, M1: under the default policy the add strips the cached values of 3D-reference formulas, and the string registry's `refs` counts those cells; then the string registry is dropped and the next write scans, as before; the strip clears `t` and `<v>`, never `s`, so the style registry is always kept; the file's `sst/@count` is not lowered at the add, as for a worksheet add on main, a follow-up); everything else
  `rebuild()` refreshes is read from the workbook part or keyed by sheet position and is rebuilt as before. When kept, the string
  lookup equals a fresh activation (checked directly); the style registry's `max_ref` memo (a guard against references
  that dangle in the original, which writes do not raise) is lower than a scan's after a style write and is not
  compared: writes after the adds give the bytes of a workbook that rescanned. A refused add changes nothing
  (`a_refused_chart_sheet_leaves_the_bytes_unchanged`). (c) *Tests* (`journal/tests/rebase.rs`):
  `chart_sheets_keep_the_registries_across_saves` (Journal saves under Rebase and Reopen, equal bytes, white-box
  comparison and `compare` after every save; a Base with tables, an image and names with a `localSheetId`),
  `add_chart_sheet_keeps_the_registries_equal_to_a_scan`; mutant `mutant_add_chart_sheet_drops_the_registries_is_killed`
  (the restore removed by hand also fails the test above); `a_chart_sheet_that_strips_string_caches_leaves_the_counts_of_a_fresh_open` (M1, default policy, `t="s"` caches of 3D formulas, positions 0-3, next write equals a reopen's) and `mutant_chart_sheet_restores_a_stale_string_registry_is_killed`. Oracles 12 and 13 (both families, and the chart-sheet
  generators), 2,000 cases, `PROPTEST_RNG_SEED=7`, Rebase: pass. (d) *Cost* (`measure::rebase_cost_chartsheet`, median of
  3; before = `OOXML_CS_DROP_REGISTRIES=1`): 10,000 rows save + rebase 3.87x -> **2.39x**, save + reopen 7.76x -> 6.23x;
  100,000 rows 3.56x -> **2.14x** and 7.80x -> 6.41x (a save without the add: about 2.0x and 6.1x). What remains is
  the reopen's own cost and R4/`refresh_styles_registry`. Not done: a worksheet add (`finish`) and the other structural
  ops also drop the registries through `rebuild()`; narrowing them needs the same argument per op (a deleted sheet
  changes the `t="s"` counts).
- **C6f follow-up 2: the other structural ops keep the registries across their rebuild (2026-12-08).** (a) *Which ops.*
  Every public op that ends in `Workbook::rebuild()` reset `registries`, so the next string or style write (and the
  next save's R4) scanned every worksheet to activate them again: 1.03-1.32 s (1.6-2.0x a `to_bytes`; 105-127 ms at 10,000 rows) at 100,000 rows for each op in the table below
  (`measure::structural_ops_cost`, release, median of 3; the chart-sheet add had been fixed already). (b) *What a registry
  depends on.* The string registry: the part, the item lookup (`si` bytes), `entries`, and `refs` = the `t="s"` cells over
  the census sheets. The style registry: the styles part's tables and `max_ref`: the largest `s`/`style` over the census
  sheets, and the largest number found after `numFmtId`, `dxfId`, `DxfId` in the **text of every XML part**
  (`scan_ids`). `rebuild()` now goes through `rebuild_keeping(allow_empty, Keep)`, which puts back what an op names; the
  default (`Keep::NONE`) is the old behaviour. `Change::keep_effective` takes the string registry back when the op's
  `invalidate` stripped `t="s"` cells (`removed_shared_refs != 0`; round 2 M1 of #551), and
  `Keep::unless_style_scan_text` takes the style registry back when a text the op adds or removes has one of the three
  scan names (a sheet, name or table name `a dxfId='9' b`; a pathological name, but the scan reads text). (c) *Ops and
  conditions.* **Kept** (strings unless a strip of `t="s"`; styles unless a scan name): `add_sheet`, `add_sheet_with_id`
  (the new sheet has no cell; the name is checked), `add_chart_sheet` (the name and the chart's `Debug` text),
  `move_sheet` (a reorder; no text added), `rename_sheet` (formula text, names and targets are rewritten, no cell; the old and
  new name and every rewritten text are checked for scan names; PR #554 round 1 m1), `rename_table` and `rename_table_column` when the header cell is not rewritten (names checked).
  Kept without the strip condition (the op has no `invalidate`, no cell): `set_sheet_state` (strings; styles unless the
  workbook part has a scan name), `set_tab_color(_attributes)` (strings; styles unless an old or new attribute value
  has one), `set_defined_name(s)`, `set_global_defined_name(s)`, `Worksheet::set_print_references` (strings; styles
  unless the workbook part or an argument has one). `Worksheet::insert_rows` and `insert_cols`: styles unless the insert deletes a `<col>` (formatting shifted
  entirely past XFD leaves with its `style`; PR #554 round 1 m2), because an insert adds no cell and renumbers and no
  other `s`, `style`, `dxfId` is added or removed, strings iff `delta == 0`, i.e. no `t="s"`
  cache was stripped (when it was, `SharedStrings::apply` has adjusted `refs` by the strip's count already, but the
  count is not argued here, so the registry is dropped). **Not changed** (equality not shown): `delete_sheet`,
  `delete_sheet_strict`, `delete_sheet_allow_empty` (the sheet's `t="s"` cells, its largest `s` and the text of its
  parts leave both registries), `Worksheet::delete_rows` and `delete_cols` (the same for the deleted cells; the grid
  plan's `deleted_strings` reads `t` with `attr`, a scan reads it normalised, and adjusting `refs` by it would need that
  agreement shown), and every op that ends in a shifted write (`rename_table_column` with a header cell,
  `insert_table_rows`, `append_table_rows`, the table-column inserts: `apply_steps` with `shifted_sheet` rebuilds after
  the write; the registries there are written by the write and were not argued against a shift). (d) *Tests*
  (`journal/tests/keep.rs`; `rebase.rs::structural_ops_keep_the_registries_across_saves`): per op and per calc policy
  (default, `KeepStaleCaches`, `Deferred`), on a base with 3D references, `CELL` and dependent caches stored as `t="s"`,
  a table, and a sheet whose strings and style nobody else uses, with the registries activated bare and by writes:
  what is kept equals a fresh activation (string lookup and `refs`; the whole style state, `max_ref` included, for the
  bare activation), the next writes' bytes equal a reopen's, and the expectation of which registry survives is
  asserted; scan-name text; refused calls (`Err` => byte-identical); Journal sessions under `Rebase` and `Reopen` write
  equal bytes with `check_shadow` and `compare` after each save. Mutants: `DELETING_OPS_KEEP` (a deleting op restores
  both registries; killed by `mutant_deleting_ops_keep_the_registries_is_killed`), `STRUCTURAL_KEEPS_STRIPPED_STRINGS`
  (restore after a strip; `mutant_restoring_after_a_strip_is_killed`), `STRUCTURAL_DROPS_REGISTRIES` (the old
  behaviour; `mutant_dropping_everything_is_killed`), `STYLE_SCAN_TEXT_IGNORED`
  (`mutant_ignoring_the_style_scan_text_is_killed`). Five `journal/tests/fast.rs` tests used an insert as the way to a cold
  style registry; `insert_first_row` now drops the registries itself. Oracles 12 and 13 (both families), 2,000 cases,
  `PROPTEST_RNG_SEED=7`, Rebase, `--all-features`: pass. (e) *Cost*: `measure::structural_ops_cost` (release, `--all-features`, 2,000 session writes first, median of 3; before = the same tree with `OOXML_KR_DROP=1`'s behaviour, run from main). The next string write plus the next style write, 100,000 rows: `add_sheet` 1,110 -> **71 ms**, `move_sheet` 1,320 -> 267 ms (71 ms of it the registries, the rest the first write loading the moved sheet's index), `rename_sheet` 1,114 -> 72, `set_sheet_state` 1,113 -> 71, `set_tab_color` 1,113 -> 72, `set_defined_name` 1,119 -> 71, `set_print_references` 1,108 -> 72, `insert_rows` 1,767 -> 75, `insert_cols` 1,130 -> 73, `rename_table` 1,119 -> 82; `delete_sheet`, `delete_rows`, `delete_cols` and `rename_table_column` (header cell) unchanged (1,110 / 1,748 / 1,278 / 1,034 ms before, 1,117 / 1,707 / 1,215 / 1,108 after). A Journal save under Rebase after one logged op, against a sequential `to_bytes`, 100,000 rows: `add_sheet` 3.73x -> **2.25x**, `move_sheet` 4.03x -> 2.50x, `rename_sheet` 3.74x -> 2.23x, `insert_rows` 4.45x -> 2.62x, `delete_sheet` 4.69x -> 4.61x and `delete_rows` 4.43x -> 4.43x (unchanged); 10,000 rows: 3.81x -> 2.39x, 4.21x -> 2.74x, 3.94x -> 2.43x, 4.73x -> 2.79x, delete_sheet 4.62x -> 4.76x, delete_rows 4.66x -> 4.61x. What remains of a kept save is the Rebase's own cost, `refresh_styles_registry` and, for a structural op, `rebuild()` itself (0.44 s at 100,000 rows in the op, not in the save). The deleting ops stay at the scan; the same argument per op (the exact `refs` and `max_ref` after the deleted cells) would remove it.
- **C6f follow-up 3: deletes keep the string registry, with its `t="s"` count lowered (2026-12-09).**
  (a) *What changes.* `delete_sheet` (and `_strict`, `_allow_empty`), `Worksheet::delete_rows` and `delete_cols`
  no longer drop the string registry (PR #554 round 1's recommendation). The registry's only state a delete moves
  is `refs`, the number of `t="s"` cells over the census sheets (the part, the item lookup and `entries` are those of
  the untouched `sst`), so keeping it is exact when `refs` is lowered by every `t="s"` cell that leaves the scan:
  the deleted cells and the cells `invalidate` strips (under `StripDependentCaches` only; the other two policies
  plan the strip and apply nothing). *The style registry is still dropped* (the deleted cells' `s`, a deleted sheet's
  `<col style>` and the `numFmtId`/`dxfId` text of its parts leave the scan, as in PR #554 m2). (b) *The count.*
  `delete_sheet`: the scan of the deleted worksheet's part (what the sequential op already uses for `sst/@count`)
  plus `strip_cells`' count for the other sheets, taken off in `finish` after the rebuild (`Change::exact_refs`,
  `lower_kept_refs`); a chart sheet has no cell, only the strips count. The sheet's part is the first member of
  `closed_set`, and another census sheet's part is never in it (its workbook relationship is a use from outside the
  set, so the fixpoint keeps it), so no other sheet loses cells. `delete_rows`/`delete_cols`: `SharedStrings::apply`
  already adds `delta = -(deleted t="s" cells + strip.shared_refs)` to `refs` when the registry is active (the call
  activates it first), so the grid path only stops dropping it. *Spelling*: the grid plan reads `t` through
  `attr().trim() == "s"`, `scan_sheet` through the normalised value; the test table pins that `t=" s "`,
  `t="&#115;"` and `t="s&#10;"` agree. *Overlap guard*: a cell both deleted and stripped would be subtracted twice;
  the grid records the deleted `t="s"` cells' positions and drops the registry when a strip position equals one.
  It is reachable (PR #555 round 1, M1): an array formula whose anchor lies outside its own `ref` (`A5` with
  `ref="A1:A3"`, or `E1` with `ref="A1:C1"`) reads the deleted band; the anchor survives as a dependent and the
  strip clears the `t="s"` caches of the whole `ref` rectangle, which the delete removes (the `ArrayFormulaSplit`
  refusal only covers a `ref` cut partly). Without the guard `refs` goes below zero. Tested by
  `a_cell_both_deleted_and_stripped_is_not_counted_twice` and `the_overlap_guard_fires_under_the_default_policy_only`
  (rows and columns, three policies, scan equality and bytes = reopen), killed-mutant `DELETE_IGNORES_OVERLAP`
  (which no earlier test killed). Other shapes probed: a deleted shared-formula master whose child is stripped (the
  deleted master is not a dependent: no overlap); `delete_sheet` excludes the deleted part from its strip
  (`gone_part`): no overlap. (c) *Paths that still drop*: the style registry on
  every delete; both registries on `rename_table_column` with a header write and the table-row ops (unchanged,
  they end in a shifted write); the string registry of a grid delete with the overlap above. No path of the three
  ops drops the string registry otherwise. Not touched: an insert that strips still drops it (`delta != 0`;
  PR #554 round 1 shows `apply`'s `refs` equals a scan there, a follow-up). (d) *Tests*
  (`journal/tests/keep.rs`): the 18-op table (per op, per calc policy, bare activation and activation by writes)
  now expects the string registry kept after a delete and the style registry dropped, with six more delete cases
  (a sheet in the 3D range, with the table, with the formulas; rows under a dependent; rows of cached formulas; a
  precedent column); `deletes_lower_the_kept_string_count_exactly` (a hand-made sheet with three spellings of
  `t="s"`, a `t="str"` cell, a shared formula whose master is deleted, merged cells, caches of a precedent; each
  op in all three policies, by bare activation and by writes: `refs` equals the cells left, the registry equals a
  scan, the writes after equal a reopen's, and the table of cells each op takes is pinned, so the strips are
  counted: 8/3/3 for the first row delete, 11/9/9 for `delete_sheet(Sheet1)`, ...);
  `an_item_whose_last_use_is_deleted_is_reused_and_saved_as_after_a_reopen` (the last use of an item, a sheet holding
  the only uses of three items, a column holding the only uses of two: then a reuse of an item nothing uses, a new
  item, an orphan written then overwritten, saved bytes equal to a reopen's); `the_caches_a_delete_strips_are_counted`
  (3D strips, dependents and a precedent column under the default policy);
  `journal/tests/rebase.rs::deletes_keep_the_string_registry_across_saves` (four Journal saves per base, row and
  column and sheet deletes between writes, Reopen = Rebase bytes, white-box `check_shadow` and `compare` after each
  save). *Mutants*: `DELETE_FORGETS_STRIPPED_USES` (lowers by the deleted cells only; killed by
  `mutant_forgetting_the_stripped_uses_is_killed`, i.e. `the_caches_a_delete_strips_are_counted` and the pinned
  table; the Journal's shadow strips nothing, so the Journal sessions cannot see it), `DELETE_SUBTRACTS_TWICE` (killed
  by `mutant_subtracting_twice_is_killed` and by `mutant_subtracting_twice_is_killed_by_the_journal_sessions`: R4
  asserts its count equals the registry's running `refs`), and the existing `DELETING_OPS_KEEP` (restores both
  registries unrefreshed; killed by the style expectation and the scan equality). Oracles 12 and 13 (both
  families), 2,000 cases, `PROPTEST_RNG_SEED=7`, Rebase, `--all-features`, release: pass. (e) *Cost*
  (`measure::structural_ops_cost`, release, `--all-features`, 2,000 session writes first, median of 3; before =
  `OOXML_KR_DROP=1`, which gives the old behaviour of the three ops). 100,000 rows: the next string write after
  `delete_sheet` 547 -> **61 ms**, `delete_rows` 741 -> 63, `delete_cols` 567 -> 61; the next string plus style
  write 1,114 -> 630, 1,698 -> 1,025, 1,210 -> 697 (the style write still scans every sheet). A Journal save under
  Rebase after one logged op against a sequential `to_bytes`: `delete_sheet` 4.66x -> **3.96x**, `delete_rows`
  4.44x -> **3.69x**; 10,000 rows 4.64x -> 3.93x and 4.70x -> 3.99x (next string write 57 -> 6 ms, 73 -> 6). What
  remains is the style registry (`refresh_styles_registry` and the style write's scan: dropping it needs the
  deleted `s` and `style` maxima argued, the same as PR #554 m2) and the op itself.
- **C6f follow-up 4: deletes keep the style registry; stripping ops keep the string registry (2026-12-10).**
  (a) *Strips (string registry).* A strip clears `t` and `<v>` of cells that stay, so the registry's `refs` goes down
  by exactly the `t="s"` cells it cleared (`strip_cells` counts them with the same trim as `scan_sheet`). Every
  op whose `invalidate` stripped (`add_sheet`, `add_chart_sheet`, `move_sheet`, `rename_sheet`, `rename_table`,
  `rename_table_column` without a header write, `insert_rows`, `insert_cols`) now keeps the string registry
  and takes `removed_shared_refs` off it after the rebuild (`lower_kept_refs`, in `finish`, the chart-sheet add and
  `commit_table_rename`); `Change::exact_refs` is gone: the count is exact for every op that has one, because none of
  them deletes a cell (the delete's overlap guard is unchanged). PR #554 round 1's hand mutant (`strings: true` on an
  insert) gave the same `refs` as a scan; the new test pins it for four spellings of `t="s"` in all three policies.
  (b) *Deletes (style registry).* What the registry holds that a delete can change: `max_ref[cellXfs]` (the largest
  `s` of a cell or row, `style` of a column, over the census sheets), `max_ref[dxfs]` (the largest `dxfId`/`DxfId`
  value in any XML part) and `next_numfmt` (one past the largest `numFmtId`, at least 164). A maximum survives the
  removal of values **strictly below it**: the element that holds it is still there. So a delete collects what it
  removes (`StyleUses`: the largest `s`, `dxfId`, `numFmtId`, and an `opaque` flag) and
  `Styles::survives_removal` keeps the registry iff each is below the registry's own maximum (`numFmtId` <= 163 also
  passes). Equality with the maximum is not provable (another element may hold it; the registry keeps no count): dropped.
  Sources: the deleted cells and rows of a grid delete (`s`, and the text of their source span, so a cell that
  carries `numFmtId='900'!A1` in its formula is read; an edited cell is walked); the removed nodes of the features
  scan (a `<col>` with its `style`, a rule with its `dxfId`, anything with a scan name); every rewritten text's old
  value (`report.rewritten`, which includes relationship targets and defined names); the cached values a strip
  clears (a `<v>` that says `numFmtId='900'` is text a scan reads: this also fixes the insert, which kept the
  registry); for `delete_sheet`, the deleted worksheet's own `scan_sheet` maximum, the text of every part in
  `closed_set` and of their relationships parts, of the workbook relationships and of every part the op stages (its old text; when
  its largest `numFmtId` and `dxfId` do not change, as when only a tab selection or a formula changed, it counts
  for nothing). "Every part the op stages" includes the calcChain a grid delete or `delete_sheet` removes (not
  under `Deferred`): its old text is read as a removed part (PR #574 round 1, m1). An unedited row or cell read
  from its span is walked like an edited one when the span holds a `c`/`row`/`col` start tag below its own cells
  (an `extLst`), since a scan counts `s` at any depth (m2). (c) *What still drops* (exactness not shown): a removed value equal to or above a maximum (the
  session's own styled cells have `s` above the memo `max_ref` that writes do not raise, so deleting cells a
  session styled drops it; a CF rule or a number format holding the largest id); a grid delete that stages a part
  other than the workbook (comments of a deleted cell, a chart, a drawing, a table); a `<col>` deleted past XFD by an
  insert (follow-up 2, unchanged); a delete from `sheetData`, a row or a features container that has a
  non-whitespace text child (the gap may join two texts into `numFmtId='9000'`; m3); `rename_table_column` with a header write and the table-row ops (unchanged); a
  part that cannot be decoded. (d) *Tests* (`journal/tests/keep.rs`): the delete cases of the table now say which
  drop the style registry (`drops_styles`); `a_delete_keeps_the_style_registry_when_nothing_removed_reaches_a_maximum`
  (18 hand-made deletes: cells, rows, `<row s>`, `<col style>`, rules, formula text, rewritten formula text, sheet
  deletes, a sheet named `a numFmtId='900' b`; each in three policies: scan equality, expected kept/dropped, and
  style (reuse, new, orphan, number format) and string writes equal to a reopen's);
  `a_strip_that_clears_scan_text_drops_the_style_registry`; `strips_lower_the_kept_string_count_exactly`;
  `rebase.rs::style_registry_across_deletes_and_inserts_in_journal_sessions` (white-box `check_shadow` and
  `compare`, Reopen = Rebase). *Mutants*: `DELETING_OPS_KEEP` (styles kept without looking; killed by
  `mutant_keeping_styles_after_a_delete_without_subtracting_is_killed` and, in the Journal,
  `mutant_deleting_ops_keep_styles_is_killed_by_the_journal_sessions`), `StyleUsesIgnoreRowCol`
  (`<row s>`/`<col style>` forgotten; `mutant_forgetting_a_removed_row_or_col_style_is_killed`),
  `StyleUsesIgnoreText` (`mutant_forgetting_removed_scan_text_is_killed` and
  `mutant_forgetting_the_stripped_values_is_killed`), `STRUCTURAL_KEEPS_STRIPPED_STRINGS` now keeps the strings after
  a strip without subtracting (`mutant_keeping_strings_after_a_strip_without_subtracting_is_killed`,
  `mutant_keeping_strings_after_a_strip_is_killed_by_the_spellings`, the chart-sheet mutant of `rebase.rs`).
  Oracles 12 and 13 (both families), 2,000 cases, `PROPTEST_RNG_SEED=7`, Rebase, `--all-features`, release: pass.
  (e) *Cost* (`measure::structural_ops_cost` and `strip_insert_cost`, release, `--all-features`, 2,000 session
  writes first, median of 3, 100,000 rows; before = main). The next string plus style write: `delete_sheet`
  631 -> **97 ms**, `delete_rows` 1,069 -> **89**, `delete_cols` of a styled column 713 -> 727 (dropped: the session's
  styled cells), `delete_cols` of an unstyled column 534 -> **0.2**; an insert that strips `t="s"`: `insert_rows` 790 ->
  **77**, `insert_cols` 561 -> **74** (the next string write 776 -> 64 and 548 -> 62). A Journal save under Rebase after
  the logged op against a sequential `to_bytes`: `delete_sheet` 3.94x -> 3.0-3.8x, `delete_rows` 3.64x -> 2.6x (the machine
  was loaded; two runs); an insert 2,455 -> 2,484 ms (unchanged: the shadow strips nothing under `Deferred`).
- **C6f follow-up 5: the sheet-list ops update the derived state in place instead of `Workbook::rebuild` (2026-12-10).**
  (a) *Profile* (release, `measure::chart_sheet_phases`, the §7.3 fixture, 2,000 session ops, then `rebuild()` alone).
  100,000 rows: 434-452 ms = `formula_census` 218-238 ms (a scan of the big sheet) + `load_context(first_visible)`
  203-219 ms (the context is cleared, so the sheet is parsed and `SheetIndex::build` runs again) + `read_workbook`
  0.01 ms + `load_shared_strings` 0.08 ms. 10,000 rows: 43 ms = 22 + 20. (b) *What replaces it.* `add_sheet`,
  `add_sheet_with_id`, `add_chart_sheet`, `move_sheet` and `rename_sheet` pass `rebuild_narrow` the map "new sheet
  index -> old index" (`Change::narrow`; a sheet the op adds has none) and the parts they staged (`Change::touched`).
  The sheet list, names, `calcPr` and `calcChain` are read as before (they are the parts the op changed, and cheap).
  The census slices of the sheets the op left alone are copied under their new index (`CensusReuse::old_of`, the
  rebase's copy), a staged sheet and a sheet with removed or added entries (`Census::disturbed`: ids not in
  document order) are scanned as at open, and the `sst` cache is kept when its part was not staged. The contexts and
  row indexes of the sheets the op left alone are moved to their new keys (a staged sheet's are dropped; so are all
  contexts when a relationships or table part was staged, none of these ops does); the first visible sheet's context
  is loaded as at open; the graph, registries and `style_sensitive` are reset as before. (c) *Why equal to a fresh
  open.* The census, context and index of a sheet are functions of that sheet's tree (and, for the census, of the
  `cm` blocks of the metadata part; for a context, of its relationships and table parts), so a sheet whose tree the
  op did not stage has the state a scan of it gives, provided the session kept the old state in step: the census by
  `push`/`remove` (both mark the sheet disturbed), the index by the edits that move rows and cells. The one field
  that a strip leaves stale is read from the cached value: a strip lowers `has_cache` and a scan then reads
  `spill_error` false, so the copied slice applies `spill_error &= has_cache` (PR #575 round 1, M1; every other
  field comes from `f`, `cm` or the cell's position, which a strip does not touch, and `results_stripped` is
  already cleared in the copy). The rebase after a save re-reads a re-rendered part, so it never met this. "The session kept `has_cache` in step" includes a strip by position: a formula cell inside
  another anchor's result rect (an overlap Excel does not write) is cleared without being a dependent, so every strip
  lowers `has_cache` of the census entry at each position it cleared, not only of the dependents (PR #575 round 2, m1;
  `a_formula_stripped_by_position_loses_its_cache_in_the_census`). Declined, with the whole rebuild: an edit block or a `bx`
  formula in the old census (the rebase declines the same), an empty workbook, a new sheet list that is not the old
  one under the map (same part and kind for every old sheet), and an old census read against a `cm` block that the
  metadata part no longer has (`Narrow` fell back, counted). `move_sheet` is a permutation of the keys, so the moved
  sheet's index is kept, not rebuilt (the "next write after a move" cost of #554). (d) *Cost* (release,
  `measure::structural_ops_cost`, median of 3; `OOXML_NARROW_OFF=1` is the "before"). Op time, 10,000 rows /
  100,000 rows: `add_sheet` 43 -> 2.6 ms / 433 -> 27 ms; `add_chart_sheet` 44 -> 2.9 ms / 443 -> 30 ms (with 2,000
  session ops, `chart_sheet_phases`: 49 -> 8.7 ms / 499 -> 83 ms); `move_sheet` 25 -> 4.1 ms / 254 -> 41 ms, and the
  next string write after it 26.5 -> 5.7 ms / 258 -> 60 ms; `rename_sheet` 182 -> 146 ms / 1,893 -> 1,483 ms (the
  rename's own closed-world scan and rewrite remain). A Journal save after one logged op is unchanged (2.2-2.7x of a
  sequential `to_bytes`): the op runs on the shadow at `append`, not in the save. (e) *Checks.* Every narrowed
  rebuild compares itself with a whole one in tests (`Workbook::verify_narrow`: sheet list, names, `calcPr`, calcChain,
  the shared-string cache (only when `kept_sst`), census cells and index, kept contexts and indexes), which the existing structural tests, oracles 1, 12 and 13 and the
  chart-sheet generators run through; `journal/tests/narrow.rs` holds the fixed cases against a fresh open of the
  output (`fresh_diff`, and the strict `check_shadow` + `compare` under `Reopen` and `Rebase`), the refusals
  (`Err` => byte-identical, derived state untouched), the declined cases and five mutants: the census copied under its
  old index, stale index and context keys after a move, the census of a staged sheet copied, the first visible
  sheet's context not loaded, and a copied slice that keeps `spill_error` after a strip (M1; the probe is
  `a_stripped_spill_cache_does_not_survive_a_narrowed_rebuild`). The wasm guard (`wasm_guard.rs`) scans every
  non-test file of the crate for `Instant::now` and `SystemTime::now`, as a call or as a path (m1); two older
  constructors that read the clock are listed in it. No `ooxml-core` change. Not done: `rename_sheet`'s own scan, `delete_sheet`,
  `insert_*`/`delete_*` (their rebuild is a shift of rows, not a map of sheets) and the other ops that end in
  `rebuild_keeping`.
- **C6f follow-up 6: `delete_sheet` takes the narrowed rebuild too (2026-12-15).** (a) *Map.* The delete passes
  `Change::narrow` = the old positions without the deleted one (`d`), so the sheets after it move down one; the deleted
  sheet's census slice, context and index are not carried. `CensusReuse::maps_sheets` accepts an old sheet the map
  does not name only when its part is in no entry of the new list (the part left with the sheet); a map that drops a
  sheet whose part is still listed is not vouched for and the census is scanned (`a_map_that_drops_a_listed_sheet_is_not_vouched_for`).
  Every other rule of follow-up 5 holds as written: a staged sheet (rewritten formulas, stripped caches) is scanned
  and its context and index are read again, an edit block, a `bx` formula or a stale `cm` block do the whole rebuild,
  and `verify_narrow` compares each narrowed rebuild with a whole one in tests. The orphan scan stays skipped: the
  old census had no block, and the delete removes the sheet's part with it. (b) *`select_tab`'s staging is not a
  touch.* A worksheet that `select_tab` alone staged (to set or remove `sheetView/@tabSelected`, the active sheet's
  mark, ADR-0009 m11) is left out of `touched`: `select_tab` returns them and runs last, right before `commit_with_views`, so nothing
  restages them in between (PR #603 round 1 m1, n1):
  no census entry, row index or context reads that attribute. Without this the big active sheet was scanned and
  indexed again after every delete that moved the active tab. Mutant: `VIEWS_ONLY_OFF` ->
  `mutant_tab_staging_counts_as_touched_is_killed`. (c) *No `select_tab` prefilter.* A raw-byte test (no `tabSelected`, no hazard) could skip the parse of a sheet
  that is not to be selected, but it turned `set_sheet_state` refusals into `Ok` (a duplicated attribute, an unbound
  prefix, nesting past `max_depth` in a sheet nothing else parses; PR #603 round 1 M1), and a delete parses every
  worksheet in its rewrite pass anyway. `select_tab` parses every worksheet it may change;
  `sheet_ops/select_tab_tests.rs` keeps those three refusals (`Err` => byte-identical). (d) *Save.* The `Rebase` save after a delete does not fall back to the reopen
  (test-only tally at 100,000 rows with 2,000 session ops: rebased 1, fell back 0). It costs more than after an
  add (about 2,300-2,600 ms against 1,600-2,200 ms in the same probe) because the rebase scans the census of the
  active sheet again (`formula_census` 740-850 ms against 12-18 ms): `select_tab` staged that sheet through the
  registry plan, which leaves the part detached, and the rebase counts a detached part as replaced
  (`to_bytes_rebasable_against`). Vouching for such a part is a change to the rebase's rule, not made here. (e) *Cost* (release, `measure::structural_ops_cost`, 100,000 rows,
  median of 3; "before" = `OOXML_NARROW_OFF=1`, main's path): `delete_sheet` op 1,005 -> 640-680 ms
  (`formula_census` 197-200 -> 11-22 ms, `load_context(first_visible)` 156-160 -> 0 ms; `select_tab` 118-380 ms
  both, the clone); the Journal save after it 2,194 -> 2,181-2,193 ms (unchanged). (f) *Checks.*
  `journal/tests/narrow.rs`: deletes in front, of a chart sheet, inside a 3D range, of a 3D endpoint, of a sheet with
  a local name, under `Deferred`, after session edits, down to zero sheets, each against a fresh open (`fresh_diff`);
  Journal sessions with deletes under `Reopen` and `Rebase` (the strict `check_shadow` + `compare`, every save rebased,
  same bytes); refused deletes change neither bytes nor state; the stale-key mutant after a delete.
  `sheet_ops/select_tab_tests.rs`: the three refusals of (c).
- **C6g: the rebase covers a worksheet's relationships part that only gained hyperlink relationships (2026-12-08).**
  (a) *Which saves.* The tally of C6f's fallbacks (same cases and seed) had `xl/worksheets/_rels/sheet1.xml.rels`
  in every fallback of oracle 12 (420) and 12 structural (104), and in 297 of oracle 13's 325 and 117 of 13
  structural's 123 (the rest do not re-render it). `set_hyperlink` with an external target adds a
  relationship (a new relationships part when the sheet has none); `remove_hyperlink` keeps the relationship
  (several links may share an Id), so a removal re-renders no rels. (b) *Derived state that reads a sheet's rels.*
  One thing is cached: `SheetContext` (`load_context`) reads the table, pivot-table and query-table
  relationships, and a hyperlink op does not touch them; the context is kept, as for any sheet the session edits.
  Everything else reads the rels at the call: the hyperlink reads (`Workbook::hyperlinks`), the comment, image and
  table writers, `sheet_ops`' scans. The Id allocators are the package's: a new `Id` is the next free one in the
  rels as they are plus `removed_rel_ids`, which the core rebase clears (`RemovalHistoryKept`, C6b), and a rebased
  package's rels part is the output's bytes, so the Id after a rebase is a reopen's (a hyperlink, then an image, a
  note or another link on the same sheet; checked against `Reopen`'s output). The comment, table and object
  bookkeeping is reset by every rebase already. **No state is added**; the rule is what the rebase vouches for.
  (c) *Rule.* `unvouched_parts` allows a worksheet's relationships part that the save re-renders when the
  relationships of the part differ from the Base's only among those of type `hyperlink`: every other
  relationship (Id, type, target, mode) is in both and equal, none gained, lost or changed. The Base is the
  Journal's (`to_bytes_rebasable_against(Some(&base))`, opened as a package only when such a part is re-rendered; a
  worksheet with no rels part in the Base has the empty set). A hyperlink relationship may be gained freely
  (none is read). Without the Base, or when either side's rels cannot be read, nothing is vouched. A save that
  also gains a table, a note or an image relationship keeps falling back (and, since each adds a part that is not
  vouched, would anyway); an image added to a drawing the Base already has changes no sheet relationship, so
  only the drawing keeps that save from the rebase. (d) *Tests* (`journal/tests/rebase.rs`).
  `hyperlink_sheet_rels_across_saves_are_rebased`: a link added and saved twice, a second link and a row insert, a
  session cut back to the commit mark after a save, a link replaced (removed, the same cell linked elsewhere), a
  last link, then an image and a note on the sheet, a link after them, another image and a link; on a Base with
  no rels part and on a Base whose sheet has a note, an image and a link already. The outputs are `Reopen`'s byte
  for byte (so the Ids are), the six saves with only links are rebased and the two with an image or a note
  reopen, the white-box comparison with a fresh open (no new exception, no new compared field) and oracle 13's
  `compare` pass after each save. `a_link_on_a_sheet_with_a_table_is_rebased` (the context's tables are kept and
  equal a fresh open's), `the_rebase_vouches_a_sheet_rels_part_only_for_hyperlink_relationships` (another
  relationship gained or lost declines; a second hyperlink relationship does not; no Base, no vouching).
  `a_part_outside_the_whitelist_falls_back_to_the_reopen` now uses an image: its hyperlink is rebased.
  Mutants, each killed by a named test: any sheet rels change vouched
  (`mutant_rebase_vouches_any_sheet_rels_is_killed`; this one pins the policy, as no derived state reads a
  non-hyperlink relationship that an op could add without another unvouched part), the Base's rels read as empty
  (`mutant_rebase_reads_the_base_rels_as_empty_is_killed`), the old package kept
  (`mutant_rebase_keeps_the_old_package_is_killed_by_a_hyperlink_save`: the rels stay a dirty tree and the Id history
  is the session's). A stale Id counter cannot be injected here (the allocator is the core's, whose mutant
  `RemovalHistoryKept` is killed by `numbering_after_a_rebase_is_a_reopens`). (e) *Fallbacks* (same cases and
  seed, release; saves that fell back; saves a worksheet's rels part alone kept from the rebase, counted by the
  test-only tally, are 0 after in all four): oracle 12 420 -> 249; 12 structural 104 -> 50; oracle 13 325 -> 229;
  13 structural 123 -> 78. The part counts of comments, vml, drawings, media and tables are unchanged; the
  remaining `sheetN.xml.rels` occurrences (249 / 50 / 201 / 72) are saves that also re-render one of those. What
  remains, by part: images, comments and vml, tables. (f) *Cost* (release, `measure::rebase_cost_hyperlinks`, the §7.3
  fixture, 2,000 ops plus 20 external links, median of 3; `OOXML_NO_HYPERLINK_RELS=1` is the "before"). 10,000
  rows, sequential `to_bytes` 67 ms: save + rebase 6.20x before (it fell back; save + reopen 6.05x) -> **2.36x**,
  second session 86 -> 33 us/op, second save 2.09x -> 2.04x. 100,000 rows, 679-684 ms: 6.11x -> **2.11x**
  (save + reopen 6.19x / 6.16x), second session 452 -> 171 us/op, second save 1.92x -> 1.94x.
- **C6h: the rebase covers the comment parts (2026-12-08).** (a) *Tally* (oracles 12 / 12 structural / 13 / 13
  structural, 2,000 cases, release, `PROPTEST_RNG_SEED=7`; each fallback once, under the set of families of the parts
  it left unvouched; the test-only `REBASE_SETS` line). Before C6h, 249 / 50 / 229 / 78: comments/VML 99 / 20 / 117 / 38
  (alone or with the sheet rels: 89 + 0 / 20 / 112 / 38; the rest with tables or images), tables 91 / 15 / 61 / 17,
  images and drawings 71 / 15 / 56 / 23; worksheet charts and other parts 0. The comments family is the largest in all
  four and needs no `ooxml-core` change and no decision beyond C6g's rule. (b) *Derived state that reads the parts.*
  None is cached from them. The comment bookkeeping (`comment_guids` and its scanned flag, `vml_block_high`) and
  `ObjectState` (`known_shapes`, `scanned_note_shapes`, `shape_high_water`, the media index) are reset by every
  rebase, as at open, and read the trees on the first use; the part-name allocators (`xl/comments{}.xml`,
  `xl/drawings/vmlDrawing{}.vml`, the threaded-comment and person parts) and the relationship-id allocator are the
  package's `removed_names` / `removed_rel_ids`, cleared by the core rebase; the census, registries, graph, indexes and
  contexts read neither the comment parts nor `legacyDrawing`; `SheetContext` reads only table, pivot and query-table
  relationships. **No state is added.** (c) *Rule.* `unvouched_parts` allows, besides what it did, the parts that the
  output's worksheets name by a `comments`, `vmlDrawing` or `threadedComment` relationship, and the workbook's
  `person` part (`comment_parts`); and a worksheet's relationships part now also when only relationships of those
  three types (besides `hyperlink`) were gained, lost or changed, every other relationship being the Base's
  (`is_family_rel`). A drawing or a table is not vouched (an edit of one re-renders its part alone, and falls back);
  neither are the relationships of a VML drawing (a header or footer image adds a media part and keeps reopening).
  (d) *Tests* (`journal/tests/rebase.rs`). `note_parts_across_saves_are_rebased`: a note added and saved twice; a
  second note with rows inserted above (the anchors move); a session cut back to the commit mark after a save; a note's
  text replaced; a note removed; a note added after the removal (the part names and relationship Ids are the freed
  ones); a note and a link in one save; every note removed; on a Base without notes, one with two notes and one with a
  threaded comment. The outputs are `Reopen`'s byte for byte, all eight saves with a log are rebased, and the white-box
  comparison with a fresh open (no new exception, no new compared field) and oracle 13's `compare` pass after each
  save. `comment_parts_are_vouched_and_other_object_parts_are_not` (a note edit re-renders the comments part alone and is
  rebased; a table edit is not). Mutants, each killed by a named test: the comment GUIDs, VML block high-water and
  object shape ids kept (`mutant_rebase_keeps_the_comment_state_is_killed`), every `xl/drawings/` and `xl/tables/`
  part vouched by name (`mutant_rebase_vouches_every_object_part_is_killed`), the comment parts not vouched
  (`mutant_rebase_without_the_comment_parts_is_killed`); C6g's `mutant_rebase_vouches_any_sheet_rels_is_killed` still
  pins "any relationship change vouched". (e) *Fallbacks* (same cases and seed; saves that fell back; rebased plus
  fell back is unchanged per run): oracle 12 249 -> 160; 12 structural 50 -> 30; oracle 13 229 -> 117; 13 structural
  78 -> 40. The comments family's share is 0 where it stood alone or with the sheet rels (89 / 20 / 112 / 38 saves);
  a save that also adds a table or an image still falls back for that part (6 + 2 + 2 / 0 / 5 / 0 saves, now counted
  under tables or images). What remains: tables with their sheet rels 89 / 15 / 61 / 17, images and drawings with
  their sheet rels 71 / 15 / 56 / 23. (f) *Cost* (release, `measure::rebase_cost_notes`, the §7.3 fixture, 2,000
  ops plus 20 notes, median of 3; `OOXML_NO_COMMENT_PARTS=1` is the "before"). 10,000 rows, sequential `to_bytes`
  67 ms: save + rebase 6.29x before (it fell back; save + reopen 6.14-6.33x) -> **2.29x**, second session 86 -> 33
  us/op, second save 2.06x -> 2.01x. 100,000 rows, 655-659 ms: 6.16x -> **2.04x** (save + reopen 6.13-6.15x), second
  session 445 -> 160 us/op, second save 2.01x -> 2.00x.
- **C6i: the rebase covers the table parts (2026-12-08).** (a) *Tally* (oracles 12 / 12 structural / 13 / 13
  structural, 2,000 cases, release, `PROPTEST_RNG_SEED=7`). Before C6i, 160 / 30 / 117 / 40: tables with their sheet
  rels 89 / 15 / 61 / 17 (plus 6 / 0 / 5 / 0 that also add an image, counted under both), images and drawings with
  their sheet rels 71 / 15 / 56 / 23. (b) *Derived state that reads the table parts*, every reader: the `SheetContext`
  (`load_context`: `tables`, a `TableHeader` per `tablePart`, read from the sheet's `table` relationships and the table
  parts; kept by the table edits, which push or remove the header in the same apply step, and cleared with the
  `indexes` by every structural op's `rebuild`); the workbook-wide id and display-name registry (`table_high_water`,
  `table_names`, filled by `load_table_names` from every table part and slicer cache; reset by every rebase, as at
  open, and read again on the first use, so a removed table's id is a fresh open's and not the session's); the
  part-name allocator for `xl/tables/tableN.xml` and the relationship-id allocator (the package's `removed_names` /
  `removed_rel_ids`, cleared by the core rebase); structured references in formulas (formula text in the sheets,
  defined names and other table parts; the census reads none of it, and a rename re-renders those parts, which are
  vouched or fall back); autofilter (`table/autoFilter` lives in the table part; `sheet/autoFilter` is the sheet's).
  **No state is added and none is rebuilt beyond C6a-C6h**: the white-box comparison with a fresh open (contexts
  included, no new exception) passes after every save below. A reload of the touched sheets' contexts was written as
  an option and found unnecessary (the edits keep them equal to a fresh load), so it is not done. (c) *Rule.* The
  `table` relationship joins the sheet-rels family (`is_family_rel`); `unvouched_parts` allows the parts the output's
  worksheets name by a `table` relationship (`table_parts`). A table part with no `table` relationship naming it, and
  a `table` relationship that names another kind of part, are not vouched. (d) *PR #546 review m1, n1.* Every named
  comment or table part is vouched only when its content type is the one its relationship promises
  (`named_parts`: `comments`, `vmlDrawing`, `threaded comments`, `person`, `table`); a `comments` relationship that
  names a drawing, or a `threadedComment` one, no longer vouches it. The mutant switch `VOUCH_EVERY_VML_DRAWING` is
  `VOUCH_EVERY_OBJECT_PART` (it vouches the drawings), and the rule test asserts an image save, which is declined.
  (e) *Tests* (`journal/tests/rebase.rs`). `table_ops_across_saves_are_rebased`: a table added and saved twice; its
  style and a filter button; rows inserted below the sheet's table and image (at or above a table is refused by
  design, `StructureBlocked`, so a table is never resized by a structural op); a second table on another sheet
  after the rebase (its id and name are a reopen's); a session cut back to the commit mark after a save; a table
  removed; a table added after the removal (the freed id, name and part name); a table with a totals row (a
  structured reference); two tables removed. On a Base without tables and one whose sheet has a table, a note and an
  image. Outputs are `Reopen`'s byte for byte, all saves rebased, the white box and oracle 13's `compare` pass after
  each. `a_table_rename_is_rebased`: `rename_table` (applied to the shadow, it is not a Journal op) with structured
  references on both sheets. `table_parts_are_vouched_by_relationship_and_content_type`,
  `a_comment_relationship_vouches_only_a_part_of_the_comment_content_type` (the m1 cases). Mutants, each killed by a
  named test: the table id high-water mark and name registry kept
  (`mutant_rebase_keeps_the_table_registry_is_killed`, white box after a removal of the highest id); every
  `xl/tables/` part vouched by name (`mutant_rebase_vouches_every_table_part_is_killed`); the table parts not vouched
  (`mutant_rebase_without_the_table_parts_is_killed_by_the_fixed_cases`); a relationship vouching whatever the content
  type (`mutant_rebase_ignores_content_types_is_killed`, both rule tests). (f) *Fallbacks* (same cases and seed):
  oracle 12 160 -> 71; 12 structural 30 -> 15; oracle 13 117 -> 56; 13 structural 40 -> 23. Every remaining one is
  images and drawings with their sheet rels, unchanged (71 / 15 / 56 / 23); the tables' share is 0, nothing else
  changed. (g) *Cost* (release, `measure::rebase_cost_tables`, the §7.3 fixture, 2,000 ops plus 20 tables, median of
  3; `OOXML_NO_TABLE_PARTS=1` is the "before"). 10,000 rows, sequential `to_bytes` 67-68 ms: save + rebase 6.06x
  before (it fell back; save + reopen 6.01-6.46x) -> **2.36x**, second session 84 -> 33 us/op, second save 1.99x ->
  2.02x. 100,000 rows, 673-677 ms: 6.03x -> **2.10x** (save + reopen 6.06x / 6.10x), second session 457 -> 172
  us/op, second save 1.94x -> 1.93x.
- **C6j: the rebase covers the worksheets' drawings, their relationships and media (2026-12-08).** (a) *Tally*
  (oracles 12 / 12 structural / 13 / 13 structural, 2,000 cases, release, `PROPTEST_RNG_SEED=7`). Before C6j, with
  the C6i generators: 71 / 15 / 56 / 23, every one "images/drawings + sheet rels" (the sheet's `drawing`
  relationship, the drawing, its rels and `xl/media/*`); worksheet charts (`xl/charts/*` reached from a worksheet
  drawing) 0, as in C6h. They are therefore not covered: a worksheet's chart part that a save re-renders (a sheet
  rename or a structural op rewrites its formulas) still reopens (`a_worksheets_chart_is_not_in_the_bundle`, and the
  fallback test now uses it). (b) *Derived state that reads these parts*, every reader: `ObjectState`
  (`images/mod.rs`): the media (dedupe) index, built by `media_index` from every drawing of every worksheet and keyed
  by the SHA-256 of the bytes (`insert_image`, `set_background_image` read it; `replace_image_part` clears it); the
  shape-id marks (`shape_high_water`, `known_shapes`, `scanned_shapes`, `scanned_note_shapes`: the next `cNvPr/@id` of a
  drawing is the high-water mark plus one, so the id of a removed picture is not reused within a session but is after
  a reopen); the part-name allocators for `xl/drawings/drawing{}.xml` and `xl/media/image{}.<ext>` and the
  relationship-id allocators of the sheet's and the drawing's rels (the package's `removed_names` / `removed_rel_ids`,
  cleared by the core rebase); anchors (a structural op rewrites a drawing's `from`/`to` markers, `drawing_anchors`,
  and blocks the ones it cannot move; nothing caches an anchor); `Worksheet::images` and `charts` read the trees at
  the call; the census, registries, graph, indexes and `SheetContext` read none of it (the context reads table, pivot
  and query-table relationships only). **No state is added and none newly rebuilt**: `ObjectState` is reset by every
  rebase (since C6c) and filled from the output on first use, which is what a fresh open does, so the allocators and
  the dedupe table after a rebase are a reopen's; this is checked, not assumed (c). (c) *White box.* `workbook_diff`
  already compared `objects` (the bookkeeping struct, empty on both sides after a save); it now also reads, from each
  side's package, what the next image writer would decide (`images::allocator_probe`): the media index built from the
  drawings (sorted; a stale dedupe table in `ObjectState` is caught by the `objects` comparison, not by this), each worksheet's drawing and its next shape id, the next numbered part names for drawings,
  media (`png`, `jpeg`) and charts, and the next relationship id of each drawing's rels; they must be equal. (d) *Rule.*
  `unvouched_parts` allows, besides what it did, the parts that the output's worksheets name: the drawing a
  worksheet's `drawing` relationship names when it has the drawing content type, that drawing's relationships part,
  and the media its `image` relationships name when they have an `image/*` content type (`drawing_parts`); and a
  worksheet's relationships part also when only `drawing` relationships (besides the earlier family) were gained,
  lost or changed (`is_family_rel`). Not vouched: a drawing or a media part no such relationship names, a `drawing`
  relationship naming another kind of part, a media part only a VML drawing (a header or footer picture) or the sheet's
  background `image` relationship names, a chart. (e) *Tests* (`journal/tests/rebase.rs`). `image_ops_across_saves_are_rebased`:
  an image added and saved twice; the same bytes on the second sheet after the save (dedupe: the media part is shared);
  different bytes on the first sheet; rows inserted above two-cell anchors (the drawing's `row` markers move; checked);
  a session cut back to the commit mark after a save; a picture removed; a picture added after the removal (the freed
  shape id); every picture removed (the media and the rels go); on a plain Base with one-cell anchors, with two-cell
  anchors, and on `table_base` (a picture, a table and a note already). `an_image_beside_a_chart_is_rebased` (an
  image on a sheet whose drawing holds a chart: the drawing and its rels are re-rendered, the chart part is not),
  `the_object_state_after_a_rebase_is_a_reopens` (the shape id of a picture removed in an earlier save is reused, as a
  reopen does), `drawing_parts_are_vouched_by_relationship_and_content_type`. Outputs are `Reopen`'s byte for byte,
  every save with a log is rebased, the white box and oracle 13's `compare` pass after each. Rule tests that used
  an image as the not-vouched example now use a worksheet's chart. Mutants, each killed by a named test: the media
  index and shape marks kept (`mutant_rebase_keeps_the_object_state_is_killed`: the white box, and the third
  picture's id in the output), every `xl/drawings/` part vouched by name (`mutant_rebase_vouches_every_object_part_is_killed`,
  an unnamed drawing), every `xl/media/` part vouched by name (`mutant_rebase_vouches_every_media_part_is_killed`),
  the drawing parts not vouched (`mutant_rebase_without_the_drawing_parts_is_killed_by_the_fixed_cases`),
  and C6i's content-type mutant (`mutant_rebase_ignores_content_types_is_killed`) still sees the `drawing` relationship
  that names a chart. (f) *Fallbacks* (2,000 cases, release, seed 7, the generators of this PR: the display-name arm
  of PR #548 m1 changed the case streams; with `OOXML_NO_DRAWING_PARTS=1`, the drawing parts unvouched, the same
  cases fall back 63 / 16 / 71 / 17): oracle 12 **0**, 12 structural **0**, oracle 13 **0**, 13 structural **0**
  (rebased 4,170 / 4,058 / 5,933 / 5,980). With the C6i generators it was 71 / 15 / 56 / 23. No residue: every
  save of these generators is rebased. What still reopens: a worksheet chart a save re-renders, header or footer
  pictures (the VML drawing's relationships and its media), a background picture's media, and the census cases
  (`block`, `bx`). (g) *PR #548 round 2.* m1: the display-name table arm drew a table in 9 of 256 cases and the
  M1 mutant survived the default counts; a new `DispTable` generator arm (add with a display name that differs
  from the name, style or remove by the display name; weight 5 of 137 in `keyed_op_s`) puts one in 40 of 256 cases
  and `table_display_name_mutant_is_killed_by_generated_cases` kills `CACHE_TABLE_NAME_NOT_DISPLAY_NAME` in 20 of
  them (asserts at least 25 drawn and 10 killed). n1: the header-rename test's doc no longer says that structured
  references follow the rename. (h) *Cost* (release, `measure::rebase_cost_images`, the §7.3 fixture, 2,000 ops plus 20
  images (10 of each of two byte strings), median of 3; `OOXML_NO_DRAWING_PARTS=1` is the "before"). 10,000 rows,
  sequential `to_bytes` 68 ms: save + rebase 5.97x before (it fell back; save + reopen 5.95-6.33x) -> **2.35x**, second
  session 83 -> 35 us/op, second save 1.99x -> 2.04x. 100,000 rows, 655-661 ms: 6.12x -> **2.04x** (save + reopen
  6.08-6.15x), second session 460 -> 176 us/op, second save 2.02x -> 1.99x.
- **The save's style refresh reads only the parts the session re-renders (2026-12-16).** (a) *Cost.* Every Journal
  save ended in `refresh_styles_registry`, a whole activation of the style registry: every XML part read for the
  largest `numFmtId`/`dxfId`/`DxfId` (`scan_ids`) and every census sheet read **again** for its largest `s`/`style`
  (`scan_sheet`), whether or not the session touched it. Phase timers (test-only `prof`, release, 100,000 rows, main):
  the census pass was most of it (a clean sheet is inflated and walked by the namespace reader: 0.55-1.05 s under
  load), `scan_ids` 0.06-0.36 s. (b) *Change.* The Journal keeps what the last save's refresh read of each part
  (`Journal::style_scan`, a `ScanMemo`: per part name, the two id maxima and, for a census sheet, the largest `s`).
  That is the text of the output, which is the new Base: the shadow after the save (rebased or reopened) reads
  through to it. The next save passes the memo to R4's activation (`compact_styles_deferred`, when no registry is
  active) and to the refresh (`Styles::activate_with`). A part takes its memo entry only when its current text is
  its original bytes: state `Raw` or an unedited tree, and not detached — exactly the parts `Package::write_to`
  raw-copies, so the entry describes the bytes that part has in both the Base and the output. Every other part
  (an edited tree, replaced or detached content, a part the memo does not name, an entry that lacks the census
  maximum) is read, once for both scans (the error order of the two passes is kept: id errors in part order first,
  then census errors in sheet order). The styles part is always read. The memo is taken at the start of `save` and
  put back only at the swap (§10.1), so a failed save leaves none and the next save reads every part; a save with
  no active registry, or the `NoReopen` test mutant (the shadow keeps reading the old Base), stores none. Nothing
  else is skipped: compaction, C7 and the refresh run as before, and the registry is still a whole activation of the
  output, built from per-part maxima that are each either read now or read from the same bytes at the last save.
  `scan_sheet` also compares names without allocating. (c) *Checks.* In tests every activation that used the memo
  is compared with an activation that reads every part (`VERIFY_SCAN_MEMO`, on by default; the registry dump and
  the per-part scans), so every Journal save of the suite and the oracles runs through it.
  `journal/tests/style_scan.rs`: outputs with and without the memo equal under both policies (a style write, number
  and scan-text writes on the other sheet; the memo was taken), a failed save leaves no memo (`Err` => byte-identical
  Base). Hand mutants, each killed with the verification off by a white-box comparison of the kept registry with a
  whole scan: the memo taken for an edited part (`StyleScanReusesEdited`,
  `mutant_scan_memo_for_an_edited_part_is_killed`), a failed save leaving the memo of the output it did not publish
  (`KeepScanMemoOnError`, a truncate back to the Base and a write on the other sheet:
  `mutant_scan_memo_kept_after_a_failed_save_is_killed`). (d) *Cost* (`measure::save_fixed_cost`, release,
  `--all-features`, the §7.3 fixture without session ops, a first save, then one op and the timed save; median of 3,
  two runs each; load average 5-13 before and after each run). `Rebase`: a write of the value the cell has 736 / 727 -> **150 / 146** ms (refresh
  0.15 ms), one number write 1,435 / 1,391 -> 1,400 / 1,330 ms (unchanged: the written sheet is the big one and is read
  again, 0.50 s), `insert_rows(5, 1)` 2,410 / 2,397 -> 2,138 / 2,126 ms (refresh 0.68 s). `Reopen`: 4,060 / 3,926 -> 3,409 / 3,145,
  4,733 / 4,410 -> 4,360 / 4,208, 5,729 / 5,652 -> 5,129 / 5,343 ms (R4 there includes the string registry's
  activation, which reads every sheet and is not touched here). Not done: a save that edits the big sheet still reads all of
  it; skipping that needs the maxima of what the edit removed and added (the delete argument of C6f follow-up 4
  for every write), an open question of the PR.
- **The style refresh of an edited sheet: `s` from the memo and the edits (2026-12-16).** Follow-up of the note
  above (PR #605's open question, its review's proposal). (a) *Change.* For an edited census sheet (an edited,
  not detached tree, whose memo entry has the census maximum `m`), `scan_parts` no longer runs `scan_sheet` over
  the serialized text. `edited_max_s` follows the serializer (`ooxml_core` `write_node`) over the dirty part of
  the tree: every node it re-renders (own-dirty, created, or self-closing with children) gives its `s`/`style`
  (`added`; SML `c`/`row`/`col`, read from the tree as `scan_sheet` reads the text), and everything of the source it
  no longer writes gives `removed`: the source tag of a re-rendered node, and the gaps of a dirty node's content
  between the spans its children keep (deleted or replaced children, old text). `removed` is read lexically
  (`c`/`row`/`col` at any prefix: an over-count only falls back). The tree's source is the part's original bytes
  (a non-detached tree: a staged dirty tree is detached, `package/add.rs`), which the memo describes. The result is
  `max(m, added)` when every removed value is **strictly below** `m` (the element that holds `m` is still written,
  verbatim: the C6f follow-up 4 argument), and the whole sheet is read otherwise: a removed value at or above `m`,
  a namespace declaration on a re-rendered tag (old or new: it could re-bind verbatim descendants), a child out of
  source order or outside its parent's content (a move), source text the lexical reader cannot read. `numFmtId`
  and `dxfId` are still read from the whole serialized text (`part_ids`: a gap could join two texts). (b) *m1 of
  PR #605.* The detached check of `reads_original` is now pinned
  (`the_scan_memo_is_not_taken_for_a_detached_part`: a part staged clean by a registry plan, detached, whose memo
  entry holds a larger `s` and `numFmtId`). (c) *Checks.* `VERIFY_SCAN_MEMO` compares every activation that used
  the memo, the delta included, with a whole scan (dump and per-part scans) in the whole suite and the oracles.
  `journal/tests/style_scan.rs`: a session of writes, a session `xf`, scan text, `insert_rows`, `StyleIndex`
  writes and `delete_rows` on the memo's sheet, outputs equal to a session without the memo in both policies, the
  delta taken; `the_style_delta_falls_back_when_the_maximum_is_removed`. Hand mutants, each killed with the
  verification off by comparing the kept registry with a whole scan: `StyleDeltaRemovedAtMax` (a removed value
  equal to `m` passes), `StyleDeltaIgnoresGaps` (deleted rows not read), `StyleDeltaIgnoresOldTag` (the restyled
  cell's old `s` not read), `ScanMemoIgnoresDetached` (m1); `may_name_style` always false (by hand) is killed too.
  (d) *Cost* (`measure::save_fixed_cost`, release, `--all-features`, median of 3, 100,000 rows; before = main
  9c18081b in its own target dir, load average 9.3 -> 5.2; after, 7.6 -> 5.6). `Rebase`: no-op write 151 -> 138 ms,
  one number write **1,320 -> 908 ms** (refresh 0.46 s -> 48-56 ms: the serialized text for `part_ids` 23 ms,
  `part_ids` 20-26 ms, the delta 1.3 ms), `insert_rows(5, 1)` **2,117 -> 1,847 ms** (refresh 0.67 -> 0.42-0.43 s:
  the serialized text 222-228 ms, `part_ids` 42-47 ms, the delta walk over the 1.1 M re-rendered rows and cells
  150-155 ms). `Reopen`: 3,143 -> 3,207, 4,175 -> 3,822, 5,116 -> 5,038 ms. (e) *Not done.* The refresh still
  serializes an edited sheet for the `numFmtId`/`dxfId` text and the save serializes it again; sharing that text is
  a follow-up. A sheet whose largest `s` is on the cells an edit re-renders (a write to a cell with that style, an
  insert above such cells) still reads the whole sheet: a removed value equal to `m` is no proof under the rule
  above, although `added >= m` would make `max(m, added)` exact too (an open question of the PR).
- **The style delta also holds when `added` reaches the source's maximum (2026-12-16).** PR #609's open question 1
  (its review's proposal). (a) *Change.* `edited_max_s` returns `max(m, added)` when nothing is opaque and either
  every removed value is strictly below `m` (as before) or `added >= m`; with `m` `None` (a source without SML
  `s`) the second always holds. *Why it is exact.* The output is the source's verbatim spans and the re-rendered
  nodes. Every SML `s`/`style` of a verbatim span is at most `m` (`m` is the census scan of those same bytes, and
  no re-rendered tag declares a namespace, old or new, so their bindings are the source's: the opaque rule, which
  is unchanged). Every re-rendered node is written and its value is counted in `added` (a node the walk counts
  that the serializer writes verbatim carries its source value, which is in the output too). So the output's
  maximum is at most `max(m, added)` and at least `added`; when `added >= m` both are `added`, whatever was
  removed (a removed value at or above `m`, or a lexically counted foreign `c`, included). This covers an insert
  above cells with the largest `s` and a write that re-renders such a cell's tag. A removal at the maximum with
  `added < m` (a restyle of the only such cell to a smaller `s`, its row deleted) still reads the whole sheet.
  (b) *Checks.* `VERIFY_SCAN_MEMO` covers it as before; `journal/tests/style_scan.rs`
  `the_style_delta_is_taken_when_added_reaches_the_maximum` (an insert above `B1`, the largest `s`, and a string
  write to `B1` take the delta and equal a whole scan; a restyle of `B1` to `s="2"` falls back),
  `the_style_delta_without_a_source_maximum_is_added` (a deleted row with a foreign `x:c s="9"`, `m` `None`), and
  an insert of row 1 added to the Journal session (verification on, both policies). Hand mutants:
  `StyleDeltaAddedBelowMax` (`added >= m - 1` passes: the restyle to `s="2"` keeps 3, killed) and
  `StyleDeltaAddedAboveMax` (`added > m`: correct but the insert reads the whole sheet, killed by the delta count).
  (c) *Cost* (`measure::save_fixed_cost` with `OOXML_STYLED=1`: column `B` has `s = r % 4`, so the largest `s`
  is on every fourth row; release, `--all-features`, 100,000 rows, median of 3; before = this branch with main's
  `styles.rs`, load average 9.2 -> 5.3; after, 7.0 -> 5.9). `Rebase`: `insert_rows(5, 1)` **2,315 -> 1,873 ms**,
  a string write to `B3` (`s="3"`) **1,301 -> 894 ms**; a number write to `B3` (only its `v` is re-rendered) 889 ->
  894 ms and to `A8` 890 -> 914 ms (both already took the delta); no-op write 167 -> 161 ms. `Reopen`: 5,281 ->
  4,889, 3,865 -> 3,397, 3,923 -> 3,815, 3,815 -> 3,810, 3,287 -> 3,183 ms.
- **The save serializes an edited sheet once (2026-12-16).** Follow-up of the two notes above (their "not done":
  the refresh serialized an edited sheet for its `numFmtId`/`dxfId` text, and the save serialized it again).
  (a) *Change.* Under `Rebase` the style refresh moves after the rebase (`DeferredRefresh`, `journal/commit.rs`).
  Before the serialization, where the refresh ran, the save takes `output_memo` (`registry/styles.rs`): the Base
  memo's entry of every part the save raw-copies (`reads_original`), and for an edited census sheet whose source
  the memo describes its largest `s` from the edits (`edited_max_s`, unchanged) with no ids. After
  `rebase_after_save`, before `base_style_counts` reads the registry, `refresh_styles_registry` runs on the
  rebased shadow with that memo. Its original is the output, and every re-rendered tree's source is the text the
  serializer wrote, so the refresh reads the ids of the re-rendered parts from `XmlDocument::source` (no second
  serialization, no inflate). `scan_parts` now reads any clean, non-detached tree from its source (the text
  `read_part` would inflate; `decode_xml_text` borrows UTF-8 text), and takes the largest `s` of an entry without
  ids. No `ooxml-core` API changed. *Why the output and the registry are main's.* The refresh changes only
  `registries.styles` (it parses no part that is not already parsed but the styles part, which is clean), so the
  output, serialized from the same trees, is byte-identical. Between `output_memo` and the serialization nothing
  runs but test fault points (`to_bytes_rebasable_against` is `&self`), so the trees the delta read are the trees
  the output was written from; the refresh then reads the output's own text for every re-rendered part and the
  Base's (= the output's raw-copied) bytes' scan for the rest, which is what the refresh before the serialization
  read. *Paths that keep the old order.* `Reopen` (its registry is dropped by the reopen; it still serializes
  twice), a registry that is not active, the `NoReopen` mutant, and a `Rebase` save that will not rebase (no plan:
  the core declined or the workbook layer cannot vouch, or no `sst` counts): then the old shadow, unchanged since the
  serialization, is refreshed right after it with the Base memo, as before. A rebase that fails after it changed
  the shadow, or a refresh error after the rebase, falls back to the reopen, whose `base_style_counts` activates the
  registry over the same text (so a refresh error is still the save's error) and no memo is kept (the next save
  reads every part). A failed save keeps no memo, as before. (b) *Checks.* `VERIFY_SERIALIZE_ONCE` (tests, on by
  default) serializes every re-rendered tree when `output_memo` is taken and asserts that the rebased source the
  refresh reads equals it; `VERIFY_SCAN_MEMO` compares the refresh with a whole scan of the rebased shadow (the
  output), so every Journal save of the suite and the oracles runs through both. `journal/tests/style_scan.rs`
  `the_deferred_refresh_equals_the_refresh_before_the_serialization` (a session of writes, a session `xf`, scan
  text, inserts and deletes, with and without the memo: outputs, kept registries and memos equal the old order,
  `SERIALIZE_ONCE` off; every save deferred). Hand mutants: `RefreshTakesBaseMemo` (the rebased shadow's refresh
  takes the Base memo, reusing the scans of parts whose text changed: killed, verification off, by the white-box
  whole-scan comparison), `OutputMemoBeforeC7` (the memo and texts taken before C5/C7 change the trees: caught by
  `VERIFY_SERIALIZE_ONCE`, `mutant_output_memo_before_c7_is_caught_by_the_verification`); the verification
  removed by hand makes that test fail. `KeepScanMemoOnError` now leaks the output's memo taken before the
  serialization and is still killed. (c) *Cost* (`measure::save_fixed_cost`, release, `--all-features`, 100,000 rows,
  median of 3; before = main 8c4d8e9e in its own worktree and target dir; load average 4.7-16 over the runs).
  `Rebase` `insert_rows(5, 1)` **1,881 -> 1,615 ms** (styled: 1,897 -> 1,650 ms); the refresh 0.42 s -> 145 ms
  before the serialization (the delta walk) + 18 ms after the rebase (`part_ids` over the rebased source). One
  number write 964 -> 897 ms, no-op write 148 -> 155 ms, styled `B3` writes 904 / 898 -> 899 / 901 ms (only a
  small part of the sheet is re-rendered, so its serialization was ~23 ms). `Reopen` unchanged (3,147 -> 3,062,
  3,784 -> 3,765, 4,831 -> 4,836 ms). Peak heap above the live heap of a timed `Journal::to_bytes` (a scratch
  probe with `ooxml_bench::PeakAlloc`, a 100,000 x 11 numbers sheet, median of 3): 9.6 / 71.3 / 154.4 MiB for
  no-op / one write / `insert_rows` before and after (the peak is in the serialization and the rebase, not the
  refresh); time 134 / 924 / 1,569 -> 137 / 895 / 1,300 ms. *Not done*: `Reopen` still serializes an edited
  sheet twice (its reopened shadow activates the registry again in `base_style_counts`; using that activation for
  the memo is a separate change).
  (d) *Review round 1* (`docs/reviews/pr611-round1.md`). M1: `the_deferred_refresh_reads_an_edited_sheets_ids_from_the_output`
  (two `dxf`s and a conditional format with `dxfId="1"` on `Sheet1`, `Rebase`) guards that the deferred refresh reads an
  edited sheet's `numFmtId`/`dxfId` from the output's text; hook `OutputMemoKeepsIds` (the Base memo's ids kept) is
  killed. m1: `scan_parts` reading a clean tree's source checks the source's length against
  `ParseOptions::max_part_bytes` and returns the `PartTooLarge` that `read_part` gave (a rebased tree's source is the
  output's text, which nothing else checks): `the_scan_of_a_rebased_tree_keeps_the_part_size_limit` (limit 4,096, a
  sheet grown past it, rebased: the next activation's `Err` is main's); hook `ScanSourceIgnoresLimit` makes it `Ok`
  and is killed. *New refusal* (review round 2 m1): the save itself changed. A `Rebase` save whose output sheet
  exceeds `max_part_bytes` is now `Err(JournalInternal { Core(PartTooLarge { part, limit }) })` where main gave `Ok`:
  the deferred refresh reads the rebased clean tree's source within the limit and fails, and the fallback reopen
  refuses the same part. This is main's `Reopen` result, and main's `Ok` wrote a file that could not be opened again
  under the same limit. `a_save_that_grows_a_sheet_past_the_part_size_limit_is_refused_and_changes_nothing` (shadow
  limit 4,096 through the test-only `SHADOW_MAX_PART_BYTES` in `open_shadow`; both policies: the `Err`, the Base
  byte-identical, after cutting the edit the save is the Base and the session goes on); with no limit the same
  `Rebase` save is `Ok`, and `open_shadow` ignoring the hook fails the test.
  Under `VERIFY_SCAN_MEMO` a clean tree's source is also asserted equal to `read_part`'s bytes. m2:
  `the_output_memo_takes_no_style_delta_for_a_detached_sheet` (direct); hook `OutputMemoIgnoresDetached` is killed.
- **A row or column op adds its seed formulas by mark, not by search (2026-12-16).** (a) *Where the op's time
  went.* Phase timers along `edit_grid` (test-only `prof`, `measure::structural_ops_cost` with `OOXML_PHASES=1`,
  release, 100,000 rows, 2,000 session writes): `insert_rows(5, 1)` 2,447-2,471 ms, of which
  `dependents_of_seeds` 920-960 ms, the rebuild 440, the apply 440, `plan_formulas` 180-200, `validate` and the
  indexes 185-190, `features` 150; `delete_rows(5, 1)` the same. Inside `dependents_of_seeds` the graph walk took
  13 ms. The rest was the loop that adds the seed formulas the walk did not find: a row op seeds every formula it
  rewrites (`plan_formulas`, about 100,000 here), and each was added after `d.formulas.contains(&fid)`, a linear
  search of a list that also grows to 100,000. (b) *Change.* A `Vec<bool>` over the census ids, set for the walk's
  formulas and then per seed as it is added (`mem::replace`), takes the place of the search. The list is the same,
  element for element and in order: a seed is pushed exactly when it is alive and neither found by the walk nor
  pushed before, which is what the search tested. Everything downstream (`results`, `cells`, the strip plan, the
  record, `fullCalcOnLoad`) is read from that list, so the output and every refusal are unchanged. No public API
  and no `ooxml-core` change. (c) *Checks.* `VERIFY_SEED_DEDUP` (tests, on by default; `measuring()` turns it off)
  repeats the old search on every call and asserts the same list, so every structural test and oracle runs
  through it. `journal/tests/seed_dedup.rs`: a repeated seed, a seed the walk found, seed order. Hand mutants:
  the walk's formulas not marked first (a seed the walk found is added twice) and a seed not marked when added (a
  repeated seed is added twice); each fails `seed_dedup` with the verification off, and 12 or more lib tests
  with it on. (d) *Cost* (release, `--all-features`, `structural_ops_cost`, `OOXML_KR_ONLY=insert_rows,delete_rows`,
  median of 3; before = main 3ccb6ebd in its own worktree and target dir; load average 9.3 -> 5.4 before, 7.7 ->
  5.2 after). Op: `insert_rows` 2,446 -> **1,572 ms**, `delete_rows` 2,511 -> **1,532 ms**; with `OOXML_STYLED=1`
  2,493 -> 1,567 and 2,464 -> 1,531 ms (`dependents_of_seeds` 920-1,010 -> 22 ms). The sequential `to_bytes`
  after the op (926 / 925 -> 950 / 939 ms; styled 904 / 896 -> 912 / 920) and the Journal's `Rebase` save after one
  logged op (1,868 / 1,863 -> 1,899 / 1,881 ms; styled 1,876 / 1,911 -> 1,877 / 1,881) are unchanged within noise:
  the Journal runs the op at `append`, not in the save. What remains of the op is the rebuild and the apply (about
  0.44 s each), `plan_formulas`, `validate` and `features`.
- **The open reads each census sheet once for both registries (2026-12-16).** (a) *Profile* (release,
  `--all-features`, `measure::open_cost`, the §7.3 fixture, 100,000 rows, main ecca3bb9, median of 3). `Journal::open`
  2,424 ms: `Workbook::from_bytes` (the census: inflate and scan of the big sheet, 647 ms; the first visible
  sheet's context: inflate, parse and `SheetIndex`, 902 ms), then `base_style_counts` (the style activation: the
  ids over every XML part, 17 ms, and `registry::scan_sheet` over each census sheet for its largest `s`, 404 ms)
  and `base_sst_counts` (each census sheet inflated again, about 50 ms, and the same `registry::scan_sheet` over the
  same text for its `t="s"` count, about 400 ms; the pass 461 ms). The big sheet was read by four passes; the last one repeated the third.
  (b) *Change.* `Workbook::base_counts` replaces the two calls in `Journal::open` and in the save's reopen
  (`journal/commit.rs`). When it activates the style registry (none active: always at open and on a reopened
  shadow), the activation returns the `t="s"` count its `scan_sheet` read of each census sheet
  (`Styles::activate_counting`, `SharedCounts`), and `base_sst_counts`' loop takes that count instead of reading
  and scanning the sheet again. A sheet without a count (none at open; a registry already active, a memo or delta
  entry) is read as before. No public API and no `ooxml-core` change. *Why equal.* The count is the same function
  (`registry::scan_sheet`) over the same bytes: the activation read every census sheet with no memo, from
  `read_part` or from a clean tree's source (asserted equal to `read_part` under `VERIFY_SCAN_MEMO`, and checked
  against `max_part_bytes`), and nothing runs between the two calls. *Errors.* `base_counts` first does what
  `styles()` did (`check_poisoned`, the activation), then `base_style_counts`, then the sst counts, so the first
  error is the old first error: a census sheet the scan refuses fails the activation, before the sst pass, as
  before; when the activation succeeded every census sheet was read and scanned without error, so the skipped
  second pass could not have failed. The part size limit and the DTD/entity refusals are in the reads, which run
  as before. (c) *Checks.* `VERIFY_OPEN_COUNTS` (tests, on by default; `measuring()` turns it off) compares every
  count taken this way with `base_sst_counts` (a scan of every sheet), so every Journal open and reopen of the
  suite and the oracles runs through it. `journal/tests/open_counts.rs`: counts and the style registry equal the
  two old calls (three workbooks: several sheets with `t="s"`, `t=" s "`, a foreign `y:c t="s"`, a row style, an
  empty sheet, the styled fixture; every census sheet took its count), an active registry scans as before, the
  errors of a refused sheet (one and two), a missing styles part and a poisoned workbook equal the old calls' and
  `Journal::open`'s, Journal sessions in both policies. Hand mutants, each killed by `base_counts_equal_the_two_scans` with the verification off (and by 9 or more
  lib tests with it on): the activation records the largest `s` for the count (the wrong field of `SheetScan`),
  and every census sheet takes one sheet's count (`m.values().min()` for `m.get(&p)`). (d) *Cost* (`measure::open_cost`, release, `--all-features`, 100,000 rows, median of 3; before = main ecca3bb9 in
  its own worktree and target dir; load average 8.5 -> 7.6 before, 7.6 -> 9.4 after). `Journal::open` **2,424 ->
  1,966 ms** (`base_style_counts` + `base_sst_counts` 421 + 461 -> `base_counts` 421 ms); with `OOXML_STYLED=1`
  **2,507 -> 2,006 ms**. The first write after the open (54 -> 57 ms; styled 55 -> 57) and the `Rebase` save after it
  (1,748 -> 1,766 ms; styled 1,749 -> 1,759) are unchanged within noise. A `Reopen` save calls `base_counts` on the
  reopened shadow and skips the same pass (not timed here). *Not done:* the census (`formula_census`, 647 ms) and
  the style activation (`scan_sheet`, 404 ms) still read the big sheet apart, and the first visible sheet is
  inflated by the census and again by its context; folding the census scan into the registry scan would need the
  two readers (`census::scan_sheet` and `registry::scan_sheet`) shown equal on every input, including the
  refusals, so it is left.
- **The save after a delete takes the tab-only sheet as edited, and the first save has the open's memo
  (2026-12-16).** Follow-up of C6f follow-up 6 (d) ("vouching for such a part is a change to the rebase's rule,
  not made here"). (a) *Profile* (release, `--all-features`, `measure::structural_ops_cost` with
  `OOXML_KR_ONLY=delete_sheet OOXML_PHASES=1`, 100,000 rows, 2,000 session writes, then `delete_sheet("Extra")`
  and the timed `Rebase` save; main a67faf7b). The save took 2,016-2,126 ms: serialization 733-755 ms, then
  `rebase_after_save` 699-750 ms, of which `formula_census` 649-702 ms (the big `Sheet1` scanned again), and the
  deferred style refresh 477-527 ms, of which `scan_sheet` of the same sheet 458-507 ms. The delete moved the
  active tab to `Sheet1`; `select_tab` staged it through the registry plan for `tabSelected` alone, so the part is
  detached, and the rebase and the style scan treat a detached part as replaced. (b) *Change 1: the tab-only
  sheet.* `commit_with_views` records in `Workbook::views_only` each worksheet `select_tab` alone staged whose
  part was **not detached** before the op; every rebuild (`rebuild_narrow`, so every structural op), every
  `apply_registry_edit` and the rebase clear the set. `Workbook::views_only_original(p)` (in the set, state
  `Parsed`) then makes the rebase leave `p` out of `replaced` (it stays re-rendered) and makes `original_lost` false
  for the style scan. *Why it is exact.* A non-detached `Parsed` tree is the parse of its original entry
  (`ensure_parsed` parses only `Raw` bytes; the core rebase makes the output the original); `select_tab` clones it
  (the clone shares that source) and changes only `sheetView/@tabSelected`; no registry plan was applied since
  (each clears the set), so the tree is that clone plus lens edits, which the census tracks (`disturbed`) and the
  style delta reads like any other edit. Hence (i) the census slice the narrowed rebuild copied for the sheet
  (follow-up 6 (b): no census entry reads the attribute), plus the tracked edits, is what a scan of the output
  reads, so the rebase copies it unless `disturbed`, as for an edited sheet, and the graph's ids stay; (ii) the
  tree's source is the bytes the Base's memo describes, which is all `edited_max_s` needs. Under `Reopen` the
  refresh before the serialization takes the delta too. A sheet already detached before the op, one restaged
  later, or any rebuild in between falls back to the old rule. No output and no derived state changes (the package
  is untouched: the part is still detached and written as before); no refusal, error or public API changes.
  (c) *Change 2: the open's memo.* `Journal::open` activates the style registry with no memo and read every part
  (`base_counts`); that activation's `ScanMemo` describes the Base exactly as a save's refresh would, and was
  dropped. `Workbook::base_counts_and_memo` returns it and the Journal keeps it as `style_scan`, so the first save
  reads only the parts the session re-renders (before, it read every census sheet, the big one included, whatever
  the session did). The same rules as for a save's memo apply (taken at the start of `save`, none after a failed
  save). (d) *Checks.* `VERIFY_VIEWS_ONLY` (tests, on by default; `measuring()` turns it off): every rebase that
  took a views-only sheet as edited loads the census again with that sheet in `replaced` and asserts the census
  cells and index equal; `VERIFY_SCAN_MEMO` compares every activation that used a memo (the open's, the delta
  of the tab-only sheet) with a whole scan, so every Journal save of the suite and the oracles runs through both.
  `journal/tests/views_only.rs`: a session around a delete under both policies (every save rebased, the strict
  white box against a fresh open, the views-only sheet taken once, same bytes under `Reopen` and `Rebase`); a
  formula written after the delete; the style delta taken for the tab-only sheet and not after a registry edit
  that restages it from new text or for a sheet detached before the delete (white box: the activation with the
  memo against a whole scan). Hand mutants: `ViewsOnlyKeptOnRegistryEdit` (the restaged sheet keeps the Base's
  maximum `s`, killed), `ViewsOnlyTakesDetached` (a sheet detached before is recorded, killed), and by hand
  `views_only_original` always false (the old rule: the session test's count and the delta test fail).
  `style_scan::saves_with_the_scan_memo_equal_saves_without_it` now also drops the open's memo in its run without
  a memo.
  (e) *Cost* (release, `--all-features`, 100,000 rows, median of 3, two runs each; before = main a67faf7b in its
  own worktree and target dir, run right after; load average 10.4 -> 5.5 over the four runs). `structural_ops_cost`
  (`OOXML_KR_ONLY=delete_sheet`), the `Rebase` save after the delete: **2,016 / 2,073 -> 971 / 982 ms** (1.40x
  of a sequential `to_bytes`, was 2.9x); change 1 alone (no open memo) 1,370 / 1,369 ms. In the save:
  `formula_census` 649-702 -> 11-16 ms, `rebase_after_save` 699-750 -> 54-62 ms, the deferred refresh 477-527 ->
  18-21 ms (+ 2-3 ms before the serialization); the serialization (720-750 ms) is unchanged: it is the output.
  The op (`delete_sheet` 685 / 674 -> 678 / 716 ms) is unchanged. `measure::open_cost` (one write after the open,
  then the save; load average 12.5-17): `Journal::open` 2,077 -> 2,019 ms (unchanged, the memo is kept, not
  computed), the save **1,839 -> 1,401 ms**. *Not done:* `select_tab` still clones the big sheet in the op
  (120-395 ms) and the op's style removal serializes the staged clone; staging the attribute in place would make
  the part non-detached, which changes the zip entry's options under `to_bytes_with_compression` (a detached part
  is written with default options), so it is left.
- **C6f follow-up 7: `set_sheet_state` takes the narrowed rebuild (2026-12-17).** (a) *Why this op.* Of the calls
  the Journal takes, `set_sheet_state` is the only workbook-level one that ends in a structural rebuild
  (`protect_workbook`, `unprotect_workbook` and `add_differential_format` edit a tree in place); its `append` at
  100,000 rows cost about 600 ms, of which the census scan and `load_context(first_visible)` were each about 200 ms.
  (b) *Map and touched parts.* The op passes the identity map (`Change::narrow`, no sheet moves) and stages
  `workbook.xml` (the `state` attribute and `workbookView/@activeTab`), `docProps/app.xml` when its shape is
  recognized, and, on a hide, the worksheets `select_tab` alone stages for `sheetView/@tabSelected`. Those go to
  `commit_with_views` as before: they are not `touched` (follow-up 6 (b)) and, when not detached before the op, are
  recorded in `views_only` for the save (PR #614's rule, unchanged). Everything else of follow-up 5 holds: the sheet
  list (with each sheet's `visible`), the names, `calcPr` and `calcChain` are read again; no census entry, row
  index or context reads the sheet's state (`SheetEntry::visible` is the only field that does, and it is read
  from the new list). (c) *First visible sheet.* Hiding or showing a sheet can move the first visible sheet. The
  narrowed rebuild sets `first_visible` from the new list and loads that sheet's context and index as at open (or
  keeps the ones the session loaded); the old first visible sheet's context stays, as any context the session
  loaded does. `verify_narrow` compares `first_visible` and every kept context and index with a whole rebuild's.
  (d) *Checks.* `journal/tests/narrow.rs`: ten state changes in a row (hide after the first visible sheet, very
  hide, a chart sheet, show a very hidden and a hidden sheet, hide and very hide the first visible, active sheet,
  a repeated state, show it again) on the narrow base, after session edits and under `Deferred`, with every context
  loaded and with only the session's, each taken narrowed once and compared with a fresh open (`fresh_diff`);
  Journal sessions of `SetSheetState` between writes under `Reopen` and `Rebase` (the strict `check_shadow` +
  `compare`, same bytes); the refusals (`LastVisibleSheet` hidden or very hidden, a missing sheet) change neither
  bytes nor state and run no rebuild. Mutants: `NoFirstVisibleLoad` after a hide of the first visible sheet
  (`mutant_not_loading_the_new_first_visible_sheet_is_killed`), `VIEWS_ONLY_OFF` after a hide that selects the big
  sheet (`mutant_tab_staging_counts_as_touched_after_a_hide_is_killed`), and by hand: the op without `narrow`, a
  rotated map (declined by `maps_sheets`, the "taken once" checks fail) and `first_visible` kept from before the op
  (`verify_narrow` and `fresh_diff` fail). No error, refusal, public API or `ooxml-core` change. (e) *Cost*
  (release, `--all-features`, `measure::sheet_state_cost`: `large_workbook` 100,000 rows with `Extra` at 1, 2,000
  session writes, then the logged op and the `Rebase` save; median of 3, two runs each, main 03fa709f in its own
  worktree and target dir; load average 11.6 before, 7.3 after). `append` main -> this: hide `Extra` 626 / 623 ->
  275 / 266 ms, very hide 638 / 610 -> 258 / 241 ms, show `Extra` 424 / 430 -> 15 / 12 ms, hide `Sheet1` (the first
  visible sheet moves to `Extra`) 217 / 220 -> 13 / 13 ms, show `Sheet1` (it moves back) 424 / 429 -> 13 / 14 ms.
  The save after it is unchanged (940-1,030 ms) except after the hide of `Sheet1`, 1,148 / 1,146 -> 957 / 948 ms.
  The saved bytes are main's in every case (hash of the output). What remains in a hide of `Extra` is
  `select_tab`'s clone of the big active sheet to give it `tabSelected` (the "not done" of PR #614).
  *Not done.* The ops the Journal does not take: `set_tab_color` stages the sheet it colors (that sheet is scanned
  either way) and would take the identity map unchanged; `set_defined_name(s)` and `set_print_references` change
  the defined names, for which no argument is made here, and `rename_table` stages table parts and rewrites
  formulas (every context is dropped then); none is changed here.
- **The save's `sst` activation takes the open's per-sheet counts (2026-12-17).** (a) *Cost.* R4 activates an
  inactive string registry (`compact_sst`: no string write since the open or the last reopen, or a structural op
  dropped it). That activation read every census sheet only for its `t="s"` count (`refs`): an edited sheet
  was serialized from its tree and scanned again (`registry::scan_sheet`), right before `compact_sst_inner`
  walks the same trees and counts again for the output (F2). Profile (main 03fa709f, 100,000 rows): the first
  save's R4 514-546 ms, a later `Rebase` save's (the registry kept) 90 ms. (b) *Change.* The open's style
  activation already read each census sheet's count (`SharedCounts`, "the open reads each census sheet once");
  `Workbook::base_counts_and_memo` returns it and the Journal keeps it as `sst_scan` (also after a reopen,
  whose `base_counts` reads every sheet of the output; a `Rebase` save keeps none: its registry stays
  active, and a failed save keeps none). R4's activation (`SharedStrings::activate_with`, through
  `compact_sst_with`) takes, per census sheet named there: the count itself when the part's text is still the
  original (raw or a clean tree, not detached unless `views_only_original`); for an edited tree whose source is
  the original, the count from the edits (`edited_shared`); otherwise it reads the part as before. Nothing else
  changes: `refs` is still `scan_sheet`'s count of the current text, so the kept registry, the next Base's
  counts (`sst_counts_after_compaction`) and the output are main's; F2 (the output's `@count` from the
  recount) is unchanged, and so is the debug cross-check of the recount against `refs`. *The count from the
  edits.* It follows the serializer as the style delta does (`edited_max_s`): the output is the source's
  verbatim spans and the re-rendered nodes, so its count is the source's count, minus the `t="s"` SML `c` in
  what the serializer no longer writes of the source (the old tag of a re-rendered node, the gaps of a dirty
  node's content), plus the re-rendered SML `c` nodes whose unprefixed `t` trims to `s`. A count needs every
  removed and added `c` exactly (the style delta only needs a maximum), so the two counting rules are not
  mixed: the tree's `sheetData/row/c` recount is never used for `refs`, and every removed tag is read as
  `scan_sheet` reads it (namespace-resolved SML `c`, unprefixed `t`, normalized and trimmed). A removed old tag
  is the node's own element (its qualified name must equal the node's, whose binding is unchanged); in a gap
  an unprefixed `c` is SML iff the default namespace in scope there (the node's own declaration or its
  ancestors', from the tree) is. The sheet is read instead when the walk cannot vouch: a namespace
  declaration on a re-rendered tag, in an old tag or in removed text; a prefixed `c` in removed text; a child
  out of source order or outside its parent's content (the style delta's rule); a spanned child under a
  created parent (a copy or a move, which the maximum tolerates and a count does not); removed text the
  lexical reader cannot read. *Errors.* An activation error is swallowed by `compact_sst` (nothing compacts),
  so only the `Ok`/`Err` outcome must match: a sheet taken from `sst_scan` has the bytes the open scanned
  without error, and an edited tree's serialization is the core writer's well-formed output around verbatim
  spans that scanned without error; `VERIFY_SST_SCAN` compares the outcome as well. No public API, no
  `ooxml-core` change, no new refusal. (c) *Checks.* `VERIFY_SST_SCAN` (tests, on by default): every
  activation that took counts is compared with one that reads every sheet (the registry dump with `refs`, or
  the error), so every Journal save of the suite and the oracles runs through it. `journal/tests/sst_scan.rs`:
  after each op of a session (an insert that re-renders every row, `t="s"` cells made numbers or booleans,
  `t=" s "` and `t="&#115;"` spellings, a string write, a row delete, the delete of a row holding an SML `c`
  under its own prefix declaration, which falls back) the activation with the open's counts equals a whole
  scan and took the expected sheets; sessions in both policies equal sessions without the counts (bytes, and
  under `Rebase` the kept registry against a fresh activation); a failed save keeps none (`Err` =>
  byte-identical). Mutants, each killed with the verification off by the direct comparison: hooks
  `SstScanReusesEdited` (the open's count for an edited sheet) and `SstDeltaIgnoresRemoved`; by hand, the added
  side without the trim (`t == "s"`) and the gap's default namespace not taken from the node (`inner = outer`).
  (d) *Cost* (release, `--all-features`, 100,000 rows, median of 3; before = main 03fa709f in its own worktree
  and target dir with the same `measure.rs` reporting; one `tools/heavy.sh` run, main then this branch, load
  average 7.8 -> 6.0 for main, 8.8 -> 4.9 for this branch). `measure::open_cost` (one write after the open,
  then the first save, `Rebase`; it now also prints the save's phases): the first save **1,384 -> 947 ms**, its
  R4 526 -> 93 ms; with `OOXML_STYLED=1` **1,357 -> 922 ms**, R4 547 -> 111 ms. `measure::save_fixed_cost`
  (a later save): `Rebase` unchanged (no-op 156 -> 156, one write 919 -> 897, `insert_rows` 1,617 -> 1,646 ms;
  styled 163 / 877 / 1,624 / 875 / 871 -> 162 / 882 / 1,636 / 872 / 871 ms: its registry is kept, nothing is
  activated); `Reopen` (every save activates, with the reopen's counts) no-op 2,630 -> **2,117**, one write
  3,601 -> **2,833**, `insert_rows` 4,408 -> **3,940** ms; styled 2,628 / 3,224 / 4,304 / 3,200 / 2,806 ->
  2,203 / 2,877 / 4,058 / 2,884 / 2,859 ms. *Not done:* a string write activates the registry at the write
  (`edit.rs`), which still reads every sheet: the counts live on the Journal, not the shadow; and
  `compact_sst_inner`'s recount (about 90 ms here) stays, since it is what ships (F2).
- **A string write's `sst` activation takes the open's per-sheet counts too (2026-12-17).** Follow-up to the
  note above (its *Not done*). (a) *Cost.* A string write activates an inactive string registry at the write
  (`Workbook::shared_strings_active`), which read and scanned every census sheet: about 530 ms for the first
  string write after the open of a 100,000-row sheet, as much as R4's activation was. (b) *Change.* The counts
  move from the Journal to its shadow (`Workbook::sst_scan`, `None` on every sequential `Workbook`), and the
  write's activation takes them through the same `SharedStrings::activate_with` as R4 (so `VERIFY_SST_SCAN`
  checks it too; `SharedStrings::activate` is now tests only). Their lifetime keeps the note above's rules:
  set by the open and by a reopen's swap, taken by every save (a rebased or failed one leaves none), kept by a
  replay (the fresh shadow's original archive is the Base the counts describe; a recovered failed save has
  none to keep) and by a `Workbook` clone (same original archive); a structural op or a truncate keeps them,
  since `shared_now` decides per sheet from the part's state whether the count still holds. No public API, no
  `ooxml-core` change, no new refusal or error; the registry is the same (`refs` included), so the output is
  `main`'s. (c) *Checks.* `journal/tests/sst_scan.rs::a_string_write_takes_the_open_counts`: in both policies,
  for a new string and one the cell already holds, a session of string writes, an insert, a rebuild, a
  delete and a truncate, twice with a save after each round, with the verification on: the bytes equal a
  session whose shadow never held counts, and the sheets that took their count are pinned per step (none after
  a `Rebase` save). Hand mutants: the write's activation without the counts (killed by that test), the save
  cloning the counts instead of taking them (killed by it and by
  `saves_with_the_open_counts_equal_saves_without_them`), the replay dropping them (killed by the first).
- **A row or column op walks the edited sheet once for its plan and renumbers by path (2026-12-17).** Follow-up of
  "a row or column op adds its seed formulas by mark" (its "what remains"). (a) *Profile* (release, `--all-features`,
  `measure::structural_ops_cost` with `OOXML_KR_ONLY=insert_rows,delete_rows OOXML_PHASES=1`, 100,000 rows, 2,000
  session writes, main 469794ad, test-only timers inside the phases). A Journal `append` of `insert_rows(5, 1)` took
  1,400-1,540 ms: `validate` 176-196 ms, `plan_formulas` 178-206, the features 143-158 (of which `formula_paths` of
  the big sheet 75-91 and `completeness` 65-68), the retain, check and strip plan 74-91, the apply 353-419 (of which
  `renumber` 289-340), the rebuild 422-432 (`formula_census` 208-219, `load_context(first_visible)` 205-209);
  `delete_rows` the same. Two of these repeat work on the edited sheet's tree. `validate` walks every row and cell
  and parses each `r`; `formula_paths` walked the same tree again for the cells with an `f` child and parsed their
  `r` again. `renumber` took every row and cell lens by finding `sheetData` under the root again (a lens from the
  root, a search of its children, then the row and the cell), about 1.2 million times here, and `validate` had
  formatted each moved cell's new `r` into its own `String` beforehand. (b) *Change.* `GridPlan::validate`
  records the child index of the `sheetData` it walks (the root's first, as before) and, in the same walk, every
  cell with an `f` child (row and cell child index, parsed `r`), in document order; the edited sheet's
  `formula_paths` takes its edits from that list (other sheets still walk theirs). `renumber` finds `sheetData`
  once and takes each row and cell lens by its path under it (`lens_mut_at`); a moved cell's new `r` is kept as a
  `CellIndex` and formatted into one reused buffer at the write. *Why equal.* The walks are the same iteration
  (the root's first `sheetData`, its `row` children, their `c` children, by child index), `formula_paths`' test
  was "has an `f` child and `CellIndex::parse(r)` succeeds", and `validate` has already parsed every such `r` with
  `CellIndex::parse` (it refuses the op otherwise); nothing changes the tree between the two (the names part, the
  plan and the features read only). The renumbering makes the same `set_attr` / `remove_attr` calls, with the same
  values (the `Display` of the same `CellIndex`), on the same nodes and in the same order; only the way to the node
  changed. `sheet_data` still runs once before any write, so a missing `sheetData` or a root that is not a
  worksheet fails as before, and an op that renumbers nothing does not call it, as before. No public API, no
  `ooxml-core` change, no new refusal, error or error order. (c) *Checks.* `VERIFY_RENUMBER` (tests, on by default;
  `measuring()` turns it off) runs the old search on a copy of the tree and asserts the same tree, its dirty
  flags and counts included (`Debug` of the root); `VERIFY_FORMULA_PATHS` runs the second walk on a copy of the
  edits and asserts the same paths and the same edits left. Every structural test and oracle runs through both.
  `journal/tests/grid_walk.rs`: a row insert above a shared group with a formula that does not move but is
  rewritten and a formula on another sheet, a row delete, a column insert and delete (spans), each with the
  verification on and off and the same output. Hand mutants: a moved cell not renumbered (`self.cells` from the
  second) fails the three `grid_walk` tests and 17 or more `journal::tests::structural` tests; formula cells listed only
  when they move fails `row_inserts_rewrite_moved_and_unmoved_formulas` (the unmoved `H1` keeps an edit:
  "structural formula has no editable cell") and 7 `journal::tests::structural` tests.
  (d) *Cost* (release, `--all-features`, `structural_ops_cost`, `OOXML_KR_ONLY=insert_rows,delete_rows`, 100,000
  rows, median of 3; before = main 469794ad in its own worktree and target dir, run right after this branch,
  both with the same `measure.rs` reporting; load average 7.9 -> 9.7 for this branch, 9.7 -> 6.6 for main).
  Journal `append`: `insert_rows` 1,408 -> **1,213 ms**, `delete_rows` 1,424 -> **1,221 ms**; the sequential op
  1,552 -> 1,317 and 1,519 -> 1,345 ms. By phase: `validate` 171-190 -> 78-101 ms (the `String` per moved cell),
  the features 139-155 -> 80-89 (`formula_paths` of the big sheet), the apply 363-453 -> 265-363 (`renumber`). The
  `Rebase` save after the op is unchanged (1,628 / 1,620 -> 1,645 / 1,683 ms, within the machine's noise; the save
  runs no grid op). *Output.* The Journal's `Rebase` save and the sequential `to_bytes` after `insert_rows`,
  `delete_rows`, `insert_cols` and `delete_cols`, at 10,000 and 100,000 rows, plain and with `OOXML_STYLED=1`, hash
  the same on main and on this branch (16 pairs). *Not done:* the rebuild (`formula_census` and the context of the
  first visible sheet, about 0.43 s) and `plan_formulas` (about 0.19 s) are left: making them cheaper means moving
  the edited sheet's census and row index by the op, which this note does not argue for.
- **The reads of fixed sequences are pinned by count (2026-12-17).** The speed-ups of PRs #605, #609-#611 and
  #613-#617 change no output, so no output test sees one undone; a count of what was read does. Not covered:
  #612, a CPU-only change (seed dedup by mark instead of a linear search) that reads nothing less; its
  correctness is `VERIFY_SEED_DEDUP`'s and its speed only the measurements see. #611 (serialize once) is
  covered only through `output_memo`'s `style_part`/`sheet_scan` counts; the number of serializations is not
  counted. `crate::read_counts` (tests only; every call site is
  `#[cfg(test)]`, the non-test build is unchanged) counts per thread: whole index loads (`Loaded::load` without
  reuse), census sheet scans, sheet contexts, row indexes, parts the style activation scanned for ids,
  `registry::scan_sheet` passes, census sheets the `sst` count read again, and parts a sheet op's closed-world
  formula scan read. `journal/tests/read_counts.rs` runs, under `Rebase` with the verifications off
  (`measure::measuring`), on a three-sheet fixture (300, 60 and 10 rows): open; a number write and its save,
  a second write and save, a save with nothing; a no-op save; the first string write; `delete_sheet`,
  `set_sheet_state` hide and show, `rename_sheet`, `insert_rows`, each with its save. Every phase's counts must
  equal main 469794ad's (`PINNED`): a higher count fails as a speed-up undone, a lower one fails with a request
  to lower `PINNED` (so a later regression cannot hide under a stale bound); each failure names the phase, the
  counter and its pinned and new values. The switches `NARROW_OFF` and `VIEWS_ONLY_OFF` are set off in the test,
  not read from `OOXML_NARROW_OFF`. The test also
  asserts that a save took the views-only sheet (the fixture covers PR #614). Mutants, each failing the test:
  `NARROW_OFF` and `VIEWS_ONLY_OFF` (kept as `undoing_a_speed_up_exceeds_the_pinned_counts`), and by hand: the scan
  memo never taken (#605), `output_memo` without the style delta (#609/#611), the open's counts not shared
  (#613), `views_only_original` always false and the open's memo dropped (#614), `sst_scan` never taken
  (#616/#617). Not counted: `ooxml-core`'s own reads (`Package::read_part` has no test hook in this crate).
- **ADR-0029 R1: an unvouched save takes the full rebuild, not the reopen (2026-12-17).** A save the
  rebase cannot vouch for (a re-rendered part outside `unvouched_parts`' allowed set, a census
  `block`, a `bx` formula), or whose new `sst` counts R4 cannot give, still runs the core rebase;
  the rebased package then goes through `Workbook::from_package` and the Base counts and memo are
  read as `Journal::open` reads them (ADR-0029 §1, outcome 2). Output bytes are unchanged; such a
  save costs about 4× a sequential `to_bytes` instead of about 6× (ADR-0029 S3). The save still
  reopens on a core decline, a failed `rebase_after_save` or style read, and under `Reopen`; ADR-0029
  R2 turns those into `Err` and removes the policy. Test counter `full_outcomes()`; switch
  `FORCE_FULL` with four forced-full oracles; mutant `FullAsVouched`. Details in ADR-0029's note.
- **ADR-0029 R2: no save reopens its output; `SavePolicy` is gone (2026-12-18).** Step 7 of §7.2 now has
  three outcomes: the vouched rebase, the full rebuild (R1), or `Err`. A save the core declines, or whose
  `rebase_after_save`, count read (`base_counts_and_memo` on the full path) or deferred style refresh /
  `base_style_counts` fails, returns `Error::JournalInternal`; `save` then calls `recover`, which replays the
  log onto a shadow opened from the **old** Base, so the Base, the log and the commit mark are unchanged
  (`Err` ⇒ byte-identical, ADR-0029 §1 and §3). The `source` of a declined save is the error a reopen of the
  output reports first: the save opens the declined output's package metadata
  (`Package::from_bytes_with` with the shadow's `ParseOptions`) and reports its error; when that passes,
  `PartTooLarge`/`SpanLimit` report `PartTooLarge { part, limit }` and anything else `Malformed` (ADR-0029
  §4). **Historical from here:** §7.2 step 7's reopen, §7.4 C6's "Until C6 lands, the shadow is reopened
  from the output after a save (Q7 (A′))", and Q7 (A′) itself; the J1a reopen and the C6d–C6j "falls back
  to the reopen" wording describe the save before ADR-0029. **New `Err` cases** (ADR-0029 §2): a core
  decline of any reason, including the new `RebaseDeclineReason::PartTooLarge` (the core declines a part the
  save **wrote**, a re-rendered tree or replaced bytes, above `max_part_bytes`, after the metadata checks; a
  part copied unchanged from the Base is not checked), and a failed rebuild after the core rebase. **§4.5
  exception (ADR-0029 round 3 m1):** "an accepted Journal always saves" does not cover the size limits of
  the output the session itself grows, `PackageTooLarge` and `PartTooLarge` on a written part: the save
  fails, and a shorter log (`truncate`) saves. A part only copied from the Base is never refused, so a
  Journal `open` accepted still saves when its ops grow no part past the limit. **Removed:** `SavePolicy`,
  `OOXML_SAVE_POLICY`, `DEFAULT_POLICY`, `set_save_policy`, `PolicyGuard`, the `NoReopen` mutant, the
  Reopen-only proptests and fixed cases, `outcomes().1`. **CI time:** CI times, from the "test, clippy, codegen --check" job's log (wall clock in a parallel run,
  start taken as the "running for over 60 seconds" line minus 60 s): the deleted reopen tests, last
  run on main `c9c9434e`'s CI (they cannot run in this PR's), took about 182 s
  (`oracle12_under_reopen`), 132 s (its structural twin), 115 s and 88 s
  (`bisimulation_after_a_reopened_save` and its structural twin), about 517 s in all; the
  forced-full runs in PR #629's CI (head `b2aa4eca`) took about 137 s and 110 s (oracle 12 and
  12s) and 88 s and 64 s (oracle 13 and 13s), about 399 s. The `ooxml-xlsx` lib suite took
  2,193 s on main `c9c9434e` and 1,544 s on PR #629; the job took 54 min and 40 min (the
  runners differ, so the difference is not all R2's). Details in ADR-0029's note R2.

PR #779 (ADR-0039 G-W5, declared-only fonts): normalized reads of an `xf` that `Format` cannot express compare by its
resolved content, never by index. A session index is renumbered by a save, and reopening the output turns the entry into a
Base one, so neither kind of index is stable. The key is the `xf`, its number format code, font, fill and border rendered
from their elements (`Workbook::xf_resolved`), plus the `reasons`; expressible formats are unchanged.

- **A range read that holds no formula cache rebuilds no calc inputs (#745, 2026-12-28).** `Journal::read_range` used to
  call `refresh_inputs` first, and every write bumps `generation`, so each read after a write rebuilt `calc_inputs`
  (one snapshot and state read per tracked cell, plus a walk of the log for the structural records): O(session-written
  cells) per read, quadratic for an alternating write/read loop. Only a formula cell that holds a cache asks the
  strip mask (`read_range_with_cache_mask` calls it per deferred candidate), so the read now runs a first pass whose
  mask stops at the first ask; if it never asks, that pass is the result (no cell can be stripped), and otherwise the
  inputs are built and the read runs as before. No semantics change: a range with a formula cache in it is read as
  it was (and still costs one rebuild per generation; making that incremental needs per-key invalidation hooks on every
  shadow mutator and is left open in #745). Test `a_read_after_a_write_rebuilds_no_calc_inputs_unless_a_cache_is_in_range`
  counts rebuilds; mutant `NormMutant::ReadAlwaysInputs` is killed by it.

**Post-acceptance note (ADR-0040 PR B, 2026-12-30): the Journal oracle tests moved.** `crates/ooxml-xlsx/src/journal/tests/`
and the inline test modules of `journal/{replay,project,read_range,public,state,extent}.rs` that used its fixtures now live in
the test-only crate `crates/ooxml-xlsx-oracles` (`src/journal/…`, `proptest-regressions/journal/…`). Every test path in this
ADR that reads `journal/tests/X.rs` is now `crates/ooxml-xlsx-oracles/src/journal/X.rs`, and a test name
`journal::tests::X::t` is now `journal::X::t` (run with `cargo test -p ooxml-xlsx-oracles journal::X::`). The mutant enums
the library reads (`BarrierMutant`, `SpliceMutant`, `StructuralMutant`) stay in the library behind `test-support`.
See [ADR-0040](0040-xlsx-oracle-tests-crate.md).
