# ADR-0033 — xlsx row ops: move the derived state instead of rebuilding it

- Status: **Accepted** (revision 6, 2026-12-19); R1 implemented (post-acceptance note, 2026-12-20)
- Review: [round 1](0033-opus-review-round1.md) (converged: no; Blocker 2, Major 4, Minor 7, nit 3;
  reflected in revision 2), [round 2](0033-opus-review-round2.md) (converged: no; Blocker 1,
  Major 3, Minor 5, nit 1; reflected in revision 3), [round 3](0033-opus-review-round3.md)
  (converged: no; Major 2, Minor 4, nit 2; reflected in revision 4, see the table "Round 3 findings
  and revision 4"), [round 4](0033-opus-review-round4.md) (converged: no; Major 2, Minor 3, nit 1;
  reflected in revision 5, see the table "Round 4 findings and revision 5"),
  [round 5](0033-opus-review-round5.md) (converged: yes; Minor 3, nit 1; reflected in revision 6,
  see the table "Round 5 findings and revision 6").
- Date: 2026-12-19
- Repository baseline: `6c35b6ae` (main after PRs #634 and #635; ADR-0032 G1 is on `main`); the
  round 1 and round 2 reviews read `99a6b626`, which changes nothing this ADR relies on. Open ADR
  PRs: #196 (ADR-0025); ADR-0026 to ADR-0032 are on `main`, so this ADR takes 0033.
- Owner decisions this ADR starts from: 2026-12-17 **A3** (record a row or column shift instead of
  rewriting every row and rebuilding the derived state); 2026-12-19, ADR-0032 Q5 (written after
  ADR-0032 G1); **2026-12-19, the scope of this ADR (§0)**.
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (Layer 2 spans, `Err` ⇒
  byte-identical, T1/T1b/T2), [ADR-0018](0018-xlsx-phase7-structural-edits.md) (the row and column
  operations), [ADR-0024](0024-xlsx-edit-journal.md) (§3.2 shadow and replay, §4.2 `StructuralCalc`,
  §4.4 epochs, and the post-acceptance notes C6f follow-ups 1–7, "a row or column op walks the
  edited sheet once for its plan and renumbers by path", "the reads of fixed sequences are pinned by
  count") and [ADR-0032](0032-xlsx-memos-by-source-and-revision.md) (G3, the narrowed rebuild's
  `touched` check).
- Spike: `spikes/xlsx-deferred-row-moves/` (public API only, its own workspace) and the existing
  `journal::tests::measure::structural_ops_cost` with `OOXML_PHASES=1`. Figures in "Spike results".

## Revision 6

Round 5 converged (Blocker 0, Major 0). Revision 6 takes its Minor findings and nit:

- corrects the reason `ambiguous_group` is kept: an ambiguous group anywhere in the workbook makes
  every row op `Err(UnrewritableReference)` (`grid.rs:859`), so on an `Ok` op the value is always
  `false`; the §7 test now expects the `Err` with byte-identical output, and the mutant
  `AmbiguityLost` (equivalent) is dropped (round 5 m1);
- says that the positions of the plan's edits are kept before `patches` is consumed, since
  `formula_paths` re-keys the edits by tree path (§3, round 5 m2);
- adds a sheet with a formula cell holding two `f` elements to R1's fallbacks, with a test (round 5
  m3);
- says that the strip skips positions in the deleted rows (round 5 n1).

## Revision 5

Round 4 found that revision 4's means of R1, "read every cell the apply wrote again with the scan's
per-cell reader", loses the sheet-wide `ambiguous_group` (M1) and, on a sheet whose formulas read
their own row (`K{r} = A{r}*2`, the measured fixture), re-reads almost every formula after the band
at every op, so the gain claimed for later ops was not there (M2). Revision 5:

- **updates the edited sheet's entries from the plan**, not from the tree (§3, round 4 M2 (a)): the
  text, `ref`, the shared detach and the data-table inputs come from the plan's `FormulaEdit`s; a
  strip position takes `has_cache: false` as a cell write does (`lower_stripped_caches`). No tree is
  read for the census; the cost is in the number of cells the op wrote (§8, spike S7);
- keeps `ambiguous_group` from the old entry, with the reason an `Ok` op cannot change the master
  count (§3, round 4 M1), and adds the test and the mutant `AmbiguityLost` (§7);
- adds the acceptance that the first and the second op on the `K{r} = A{r}*2` fixture are not
  slower than on main, with a guard (§9);
- falls back when the old index holds a wrapped grid (round 4 m1); names the updated set by position
  (the strip of result ranges included), drops the deleted rows' `vm_cells`, and counts every
  `FormulaEdit` field (round 4 m2); names fixtures on which `ShiftSkipsOne` and `StrippedFlagKept`
  take the move path (round 4 m3); drops the `load_context` variant (round 4 n1).

## Revision 4

Round 3 found that the rule of revision 3's unit M1 ("move these entries, read those again") was
narrower than what a row op's apply actually changes (M1), and that spike S6 measured neither E1 as
specified nor today's `GridPlan`, so E1's real gain is expected near zero (M2). Revision 4:

- **drops E1** (the eager renumber as one walk) to "Alternatives considered", with the reason and the
  condition to reconsider it (§0, round 3 M2); its Minors (m1's refusal fixture, m2's
  `VERIFY_RENUMBER`) go with it;
- renames the remaining unit **M1 → R1** (round 3 n1: "M1" collided with the review finding IDs and
  with ADR-0032's memo table, next to which §10 puts it);
- widens R1's rule to everything the apply changes (§3, round 3 M1): every cell the apply wrote is
  read again, every sheet the apply wrote is in `touched` and scanned again, the other entries take
  the values a scan gives (`results_stripped`, `spill_error`), the fids are packed as a whole load
  packs them, and a `disturbed` sheet is put back in document order or falls back;
- corrects the fallback list (`validate` does not check row order; the existing `census.block` /
  `bx_any` filter), the description of the context and `load_context`, and the lowering of the index
  items on a delete (round 3 m1, m3, m4);
- puts the order of the unit in §10: after ADR-0032 G3 and after PR #639;
- corrects step 8 of "What a row op does today" (round 3 n2).

## Context

### What a row op does today

`Worksheet::insert_rows` and `delete_rows` both run `Workbook::edit_grid`
(`sheet_ops/grid.rs`); the Journal's `accept_structural` (`journal/structural.rs`) runs the same
call on its shadow (`op::apply_seq`) and then moves its id vectors. The steps, with what each one
reads. "Whole" means work in the size of the sheet or of the workbook's formulas, whatever the
band is.

| # | Step (code) | Reads / writes | Whole? |
|---|---|---|---|
| 1 | `GridPlan::validate` | walks every `row` and `c` of the edited sheet, parses every `r`, collects the moved rows and cells (with their new numbers), the deleted ones, the formula cells, the deleted `t="s"` cells and style uses | yes: every cell |
| 2 | `ensure_index` of every worksheet; `load_context(sheet)` | the row index of each sheet (built once, kept) | once per sheet |
| 3 | defined names | every name's text through `FormulaContext::rewrite` | names only |
| 4 | `plan_formulas` | every live census formula of the workbook: its new position, its precedents, a rewrite of its text when it reads at or after the band; each shared group re-translated | yes: every formula |
| 5 | per worksheet: `formula_paths`, `features::plan` | merges, conditional formats, validations, hyperlinks, `dimension`, `cols`, selections, tables, drawings, … | features of every sheet |
| 6 | `dependents_of_seeds`, retain, `check_write_dependents`, `plan_strip` | the seeds are every rewritten or moved position-dependent formula; a row op seeds the whole edited sheet (`Band::seed_all`) | yes: every formula (since #612 by mark) |
| 7 | apply (`apply_registry_edit`): strip, `apply_formulas`, `renumber`, `remove`, `features.finish`, `SharedStrings::apply` | the strip removes `<v>`/`t` of every formula that reads the edited sheet, on any sheet (default policy `StripDependentCaches`); `renumber` sets `r` on every moved `row` and `c` (dirty) | yes: every moved cell |
| 8 | `rebuild_keeping` | `Loaded::load`: `formula_census` of every census sheet (a clean sheet from its text, a dirty one, such as the edited sheet, from its tree through `scan_parsed_sheet`), then `load_context(first_visible)` (context and `SheetIndex` built again from the tree) | yes: every sheet, the first visible sheet's tree |
| 9 | Journal: `dying_formula_changed`, `formula_echo_texts`, `id_calc`, `insert_run`/`delete_run`, `close_epoch` | the id vectors are run lists (`AxisVec`), so moving them is O(runs) | no (session-sized) |
| 10 | Save | the edited sheet has every moved row and cell dirty: it is re-rendered, rebased (C6b) and deflated; ADR-0030 reuses no chunk after the band | yes: the moved rows |

Step 8 is *positional bookkeeping*: it re-reads what the op itself just wrote. Steps 3–6 decide
*what the file says* (a formula `K10 = A10*2` becomes `K11 = A11*2` after `insert_rows(5, 1)`) and
carry the op's refusals; they are not touched here.

### Where the time goes

See "Spike results" S1: at 100,000 rows the op is about 1.33 s, of which the rebuild (step 8) is
0.46–0.47 s, the apply (step 7, mostly `renumber`) 0.34–0.38 s and `validate` 0.09–0.10 s;
`plan_formulas` (0.19–0.22 s), the features (0.08–0.11 s) and the strip plan (0.08–0.10 s) are the
rest. A session that makes `k` row ops pays all of it `k` times. The save after the op serializes
the moved rows (step 10), 0.43–0.46 s of the Journal's 1.11 s save.

## Spike results

The spike (`spikes/xlsx-deferred-row-moves/`, public API only) and the existing measurement
`structural_ops_cost`, release, the shared 32-thread host, each figure the median of 3 within one
process, each run inside one `tools/heavy.sh` call with `uptime` before and after. S2, S5 and S6
were taken for alternatives not taken (the deferral, E1) and are kept because they bound them.

**S1. Where the op's time goes** (`structural_ops_cost`, `OOXML_KR_ONLY=insert_rows,delete_rows
OOXML_PHASES=1 OOXML_J1G_ROWS=100000`, §7.3 fixture plus 2,000 session writes; main `6c35b6ae`;
load average 12.4 before, 11.0 after). The rebuild's `formula_census` reads the edited, dirty sheet
from its tree (`scan_parsed_sheet`), the others from their text:

| Phase (ms) | `Workbook` `insert_rows(5, 1)` | `delete_rows(5, 1)` | Journal `append` insert | Journal `append` delete |
|---|---|---|---|---|
| whole op | **1,332.7** | **1,376.4** | **1,203.5** | **1,269.4** |
| `validate` + indexes (step 1–2) | 92–103 | 86–99 | 77–115 | 93–104 |
| `plan_formulas` (4) | 187–198 | 193–217 | 194–231 | 191–216 |
| features (5) | 82–87 | 84–107 | 81–92 | 88–91 |
| `dependents_of_seeds` (6) | 22–27 | 23–32 | 21–24 | 22–23 |
| retain, check, `plan_strip` (6) | 80–90 | 79–99 | 77–110 | 76–84 |
| apply (7; `renumber` is most of it) | 338–355 | 339–379 | 296–304 | 299–315 |
| rebuild (8) | 457–472 | 466–474 | 434–444 | 437–473 |
| of which `formula_census` | 239–252 | 236–247 | 217–231 | 227–246 |
| of which `load_context(first_visible)` | 213–222 | 219–225 | 208–211 | 205–223 |

After the op, the sequential `to_bytes` is 398 ms (143 ms before the op: the moved rows are
re-rendered). The Journal's `Rebase` save after one logged op is 1,114.9 ms (insert) and
1,112.3 ms (delete), of which `serialize` 433–459 ms and `rebase_after_save` 92–102 ms.

**S2. Renumbering in the tree against a pass over the text** (section B; the edited sheet alone,
100,000 rows, 11 cells each, `K{r} = A{r}*2`, 37.0 MiB of XML; load average 11.7 before, 13.8
after):

| Path | First step | Second step | Sum |
|---|---|---|---|
| B1 eager (today) | renumber: `set_attr` on every moved `row` and `c` through `lens_mut_at` with preserved spelling, 304.1 ms | `serialize` of the dirty tree (every moved start tag through `render_preserved_tag`), 243.5 ms | **547.6 ms** |
| B2 a text pass | `serialize` of the clean tree (verbatim), 23.6 ms | one pass over the text that rewrites the moved ` r="…"` values, 108.2 ms | **131.9 ms** |

**S3. Moving the derived state in place** (section C): 1,100,000 cell positions and 100,000 row
entries, each `+1` at or after the band, **0.5 ms** (against the rebuild's 0.44–0.47 s in S1). It
moves integers only; the census entries the apply wrote (rewritten or stripped formulas) are
updated from the plan, measured in S7.

**S4. Ops in a row** (section A; the plain fixture, no session writes): one `insert_rows(5, 1)`
1,395.4 ms, one `delete_rows(5, 1)` 1,372.1 ms (`to_bytes` after: 377.5 and 375.9 ms); **ten
`insert_rows(5, 1)` in a row 15,133 ms**, ten times one op.

**S5. The writer's own cost and the attribute spelling** (section D; the S2 sheet, and the same
sheet with every fourth row and its cells spelled `r='…'` and every fourth `r = "…"`; load average
14.5 when the run took the lock, 10.6 after):

| Fixture | Eager renumber | `serialize`, moved tags through `render_preserved_tag` | Splice of the value into every moved tag (pass) | Splice, fallback where the spelling is not ` r="…"` (pass) |
|---|---|---|---|---|
| canonical (` r="…"` only) | 247.9 ms | **215.8 ms** | 172.1 ms; bytes equal to eager | 169.6 ms; 0 tags fall back; bytes equal |
| spelled (half the rows `r='…'` or `r = "…"`) | 251.2 ms | **207.2 ms** | 174.9 ms; **599,964 tags differ** from eager | 192.2 ms; 599,964 tags fall back; **bytes equal** |

A writer that renumbered while serializing would still render every moved start tag (0.21–0.22 s);
a splice of the value breaks the bytes of `r='…'` and `r = "…"`.

**S6. An eager plan and apply against one direct walk** (section E, added for round 2 M3; the two
fixtures of S5; 100,000 rows; median of 3 in one process, one `tools/heavy.sh` call; load average
7.84 before, 7.85 after). Kept as the record behind the E1 alternative; **round 3 M2 found that it
does not measure today's `GridPlan`**: the spike's plan pushes a `String` per cell (`GridPlan`
pushes a `Copy` `CellIndex` and writes through one reused buffer), and its walk copies the column
letters verbatim and visits every child of a row (E1 would parse each `r` again with
`CellIndex::parse` and write through `Display`, which allocates per cell).

| Fixture | Spike's eager plan | Eager apply | Eager plan + apply | Spike's direct walk | Bytes after `serialize` |
|---|---|---|---|---|---|
| canonical (` r="…"` only) | 111.1 ms | 145.2 ms | **256.3 ms** | **225.1 ms** | equal to eager |
| spelled (half the rows `r='…'` or `r = "…"`) | 100.5 ms | 152.0 ms | **249.5 ms** | **199.9 ms** | equal to eager |

The per-node `lens_mut_at` + `preserve_attribute_spelling` + `set_attr` calls, 200–225 ms, are the
same in both paths: with `ooxml-core` unchanged, that is the floor of an eager renumber.

**S7. The census update from the plan** (section F, added for round 4 M2; 100,000 rows, median of 3 in one process, two runs each inside one `tools/heavy.sh` call; load average 17.4 and 16.1 before, the same after (the 1-minute figure; the host had been at 42)). The
edited sheet's slice in `FCell`'s shape (100,000 entries, one per row, `K{r} = A{r}*2`); the plan's
edits of `insert_rows(5, 1)` (99,996 new texts keyed by old position, built before the clock, as the
op's plan holds them); timed: each entry looks up its edit and takes the text, is moved by the band
and takes `results_stripped: false`, `by_pos` is built again, and (first op) each of the 100,000
strip positions lowers `has_cache` and `spill_error` through `by_pos`:

| Op | Run 1 | Run 2 |
|---|---|---|
| first op (every position stripped) | 19.7 ms | 25.9 ms |
| second op (nothing stripped) | 14.0 ms | 23.6 ms |

Both are under a tenth of the 0.22–0.25 s census scan of S1, taken at a lower load.

**What the spike does not show.** R1's narrowed rebuild is not built (S3 moves integers, S7 updates a
census-shaped vector with std types; S1 gives the rebuild it replaces); the real `Census` (its
`fids` packing over all sheets) and the context read are not measured, which is why §9 compares the
whole op with main. Columns are not measured.

## Decision

### 0. Owner decision (2026-12-19) and what revision 4 changed within it

**Owner, 2026-12-19:** the scope is M1 (now **R1**: the census, row index and context are moved,
not built again) and today's eager renumber rewritten in a faster form (E1). `ooxml-core` does not
change. Revision 2's M2 (the core rule) and M3 (the deferral in the Journal) are not done; whether
to take them up again is decided after the units are in and measured. The implementer is a Claude
(Opus) subagent per unit, as for ADR-0029 to ADR-0032.

**Claude, 2026-12-19 (revision 4), within that decision:** round 3 M2 showed that the faster
renumber's gain is not there to take: spike S6 measured neither today's `GridPlan` nor E1 as
specified, and in production E1 would remove only the 1.1 M-entry `cells` vector while adding a
second `CellIndex::parse` and a per-cell `String` from `Display`; the expected gain is around zero,
possibly negative. **E1 is therefore dropped** (recorded under "Alternatives considered" with the
condition to reconsider it). The scope is R1 alone; nothing outside the owner's decision is added.
No question is left open.

### 1. What changes, and what does not

- **The tree is renumbered at the op, as today**, for the public `Workbook` and the Journal's shadow
  alike. Every reader of a worksheet tree sees current numbers at every moment; nothing about the
  accessors, `PartRev`, the writers, the rebase or `Worksheet`'s readers changes.
- **R1**: after a row op, the rebuild moves the edited sheet's census slice and row index by the
  band, updates the entries the apply wrote from the op's plan, reads the context again, and scans
  again every other sheet the apply wrote, instead of scanning the edited sheet and building its
  index again from the tree.
- **Unchanged**: `validate`, `renumber` and every refusal; `plan_formulas`, the names, the features,
  the dependents, the strip plan, `StructuralCalc`; the removal of deleted rows; the Journal's model
  (epochs, ids, replay, `truncate`, save, rebase); column ops (`insert_cols`, `delete_cols`) take
  today's whole rebuild (their cell moves are within rows; a later note).

### 2. The unit

| Unit | What changes | Expected gain at 100,000 rows |
|---|---|---|
| **R1** positions moved, not re-read (`ooxml-xlsx`) | the rebuild after a row op keeps the edited sheet's census slice and row index **moved** by the band and updates the written entries from the plan (a mode `Narrow::Rows` of the narrowed rebuild, ADR-0024 C6f follow-up 5) | the rebuild's census scan and index build of the edited sheet, about 0.44 s of the 1.20–1.38 s op (S1), less the update from the plan, in the number of cells the op wrote (S3, S7, §8) |

### 3. R1: the narrowed rebuild moves the edited sheet

A row op today does a whole rebuild (`rebuild_keeping` without a narrowing). R1 adds a mode
`Narrow::Rows { sheet, band }`. The rule: **on the edited sheet, every entry is moved and every
entry the apply wrote takes what the plan wrote, without reading the tree; every other sheet the
apply wrote is scanned again; and the result equals a whole load field for field, fids included.**

- **What "written" means.** A part is written by the op when the apply closure
  (`apply_registry_edit`) took it with `xml_part_mut`, or the registry staged it. That includes a
  sheet the op only stripped: with the default policy `StripDependentCaches`, a row op's dependents
  are seeded with the whole edited sheet (`Band::seed_all`, `grid.rs:1160`, `189-196`), so the strip
  (`strip_cells`, `grid.rs:1275-1277`) removes `<v>`/`t` of every formula that reads the edited
  sheet, on any sheet, through `xml_part_mut` (`grid.rs:1276`), without a patch or a registry stage.
  **Every written part is in `touched`.**
- **Other sheets.** A sheet the op did not write is carried as in C6f follow-up 5
  (`carry_sheet_state`). A written sheet (formulas or features rewritten, or only stripped) is
  scanned again as today. ADR-0032 G3's check (a sheet whose `PartRev` changed is in `touched`)
  catches a written sheet missing from `touched`; that is one reason R1 comes after G3 (§10).
- **The census slice of the edited sheet** is updated from values the op already holds; no tree is
  read (round 4 M2 (a)).
  - **Deleted.** Entries of deleted cells are dropped, and so are the `vm_cells` of the deleted rows,
    formula cells or not (`Census::vm_cells` holds every `vm` cell, round 4 m2 (ii)).
  - **Moved.** Every other entry is moved by the band: `at`, its `by_pos` key, and the `vm_cells` at
    or after the band. `range` is not moved by R1: when a `ref` changes, the plan holds the new one
    (below), and a `ref` the plan did not edit did not change in the file.
  - **The plan's edits.** For each `FormulaEdit` the apply wrote on the edited sheet (keyed by the old
    position, so looked up before the move), **every field** is applied to the entry, as
    `apply_formulas` (`grid.rs:971-999`) applied it to the `f` element (round 4 m2 (iii)). The
    position is not in `patches`: `GridPlan::formula_paths` and `formula_paths` (`grid.rs:599-610`,
    `999`) re-key each edit by its tree path (`[di, ri, ci]`), and the apply closure consumes
    `patches` before `rebuild_keeping` runs (`grid.rs:1289-1301`). So the pairs `formula_paths`
    returns also carry `at`, and the edited sheet's `(at, FormulaEdit)` pairs are handed to
    `Narrow::Rows` before `patches` is consumed (round 5 m2):
    - `text` replaces `text`;
    - `reference` replaces `range` (`Some(None)` clears it);
    - `detach_shared` removes `t` and `si`: the kind becomes `Normal`;
    - `inputs` (`r1`/`r2` of a data table) have no field in `FCell`; the entry is unchanged by them,
      which `VERIFY_ROW_SHIFT` confirms.
    - The kind of a shared cell is then derived by the scan's rule from the updated fields
      (`master = range.is_some() && !text.is_empty()`, `census.rs` `finish_cell`), so a member the
      plan promotes to master (the anchor deleted) reads `master: true`. A member whose anchor text
      or `ref` changed, but which has no edit of its own, is unchanged in the file (a member's text is
      empty) and in the census; R1 does not touch it (this replaces revision 4's "all members read
      again").
  - **The strip.** Every position the strip cleared on the edited sheet takes `has_cache: false` and
    `spill_error: false` (the `<v>` and `t` are gone, so a scan finds neither), as the cell-write path
    lowers the census without a tree (`lower_stripped_caches`, `edit.rs:223`). The set is **by
    position** (`planned.cells`, i.e. `(sheet, at)`, after the move), not `planned.fids`: `plan_strip`
    also clears every cell inside an array or dynamic-array result range (`deps.results`,
    `edit.rs:1859-1863`, `2097-2121`), and a formula cell there (a broken `ref`, `Ok` today) loses its
    cache without being in `fids` (round 4 m2 (i)). A position in the deleted rows is skipped
    (`band.cell(at)` is `None`): `deps.results` is narrowed only by whether the anchor survives
    (`grid.rs:1164-1165`), so a surviving array whose result range crosses the deleted rows puts
    deleted positions in `planned.cells` (round 5 n1).
  - **Scan-only fields.** Every entry of the slice takes `results_stripped = false` (a scan never sets
    it; a session write may have, `edit.rs:1736,1983`). `volatile` (`ca`) and `dynamic` (`cm`) are
    attributes no `FormulaEdit` writes; they stay. `has_cache` and `spill_error` of an entry not
    stripped stay: the apply writes no cache.
  - **`ambiguous_group` is kept from the old entry** (round 4 M1). It is a sheet-wide value (a scan
    counts the masters per `si` over the slice, `census.rs:606-618`), so no per-cell rule can give it.
    Keeping it is exact because on an `Ok` op it is always `false` (round 5 m1): an ambiguous entry
    reads `Prec::Everything` (`graph.rs:166`), which `plan_formulas` takes as reading the band on any
    sheet (`grid.rs:762-771`), so its group enters the group pass and every row op is refused with
    `Err(UnrewritableReference)` (`grid.rs:859`), whether the group is on the edited sheet or
    another. The census an `Ok` op hands to R1 holds no ambiguous entry, and an edited group ends
    with one master (the surviving master, or the candidate promoted in its place).
- **Fids and `disturbed`.** A whole load numbers the census in sheet order and document order, packed.
  R1 removes nothing with `Census::remove` (which leaves a hole and marks the sheet `disturbed`,
  `census.rs:169-171`); it builds the result census in that packed order over all sheets (carried,
  rescanned and moved slices), as a whole load does today, and leaves `disturbed` empty.
- **A `disturbed` edited sheet** (the session wrote or cleared formulas in it: `edit.rs:2038`,
  `snapshot.rs:300`) has a slice that is not in document order. R1 sorts it by position (row, then
  column) before packing. That equals document order only when the rows are ascending and the cells
  of each row are ascending; when not, R1 falls back (below). Carried sheets that are `disturbed` are
  already scanned again, not carried (`rebase.rs:138`).
- **The `SheetIndex` of the edited sheet** is moved: each `RowEntry::row` at or after the band by the
  shift. For a delete, the removed rows' entries are dropped and the `item` of each later entry is
  lowered by **the item range `grid.remove` actually removed** before it, and `sd_len` with it:
  `remove` removes rows with `remove_indices(…, true)` (`grid.rs:642-665`), which also removes the
  whitespace text between consecutive removed rows, so the count is the removed items, not the
  removed rows. Each row's `cells` (column and item index inside the row) do not change: a row op
  moves whole rows. **A delete drops `columns`** (the lazily held column span; the removed rows may
  have held its lowest or highest column), as `SheetIndex`'s own removals do; an insert keeps it
  (inserted rows are empty) (round 2 m3).
- **The context** of the edited sheet (`SheetContext`: merges, tables, pivots, `query_table`;
  `workbook.rs:69`) is read again from the tree, by today's `load_context` (`workbook.rs:665-692`):
  R1 inserts the moved index into `indexes` first, and `ensure_index` does nothing when an index is
  there (`workbook.rs:697`, round 4 n1). As today, only `first_visible`'s context is read eagerly;
  others are read at their next access. When the op wrote a table part or
  a `.rels`, `carry_sheet_state` drops every sheet's context (`side_touched`, `workbook.rs:606`), as
  today; R1 keeps that.
- **Where it can't move**, R1 falls back to today's whole rebuild of that sheet's state:
  - the narrowing filter of `rebuild_narrow` (`census.block` set, or `census.bx_any`;
    `workbook.rs:521`): `Narrow::Rows` sits under that filter like every narrowing;
  - a sheet whose census marks implicit references (`Census::implicit_references`);
  - a sheet whose index is `Err(_)` (for example `RowsOutOfOrder`, `index.rs:200`), or any of whose
    rows holds `RowErr::CellsOutOfOrder`. **`validate` does not refuse these** (round 3 m1): it
    refuses a missing or bad `r`, a cell disagreeing with its row, alternate content and a band
    out of range (`grid.rs:416-519`); duplicate or descending rows pass with `Ok` today, the index
    kept as `Err` and skipped (`grid.rs:957`). The fallback keeps R1 total in that case;
  - an old index whose `wrapped_grid` is true (round 4 m1): `contains_wrapped_grid` searches the
    whole tree (`index.rs:129-140`), so a row such as `<row r="7"><x:wrap><c r="A7"/></x:wrap></row>`
    sets it, while `validate` looks only at direct `c` children (`grid.rs:482`) and lets a delete of
    that row pass with `Ok` when no strip runs. A moved index would keep `true` where a fresh build
    gives `false` (the later cell writes refused with `UnresolvedSibling`); recomputing it needs a
    walk of the whole tree, so R1 falls back;
  - a sheet holding a formula cell with two or more `f` elements (a schema violation `validate`
    passes, `grid.rs:484-485`; counted in `validate`'s walk) (round 5 m3): the scan keeps the
    **last** `f` (`census.rs:514-519`) while `apply_formulas` rewrites the **first**
    (`grid.rs:973-976`), so the plan's text is not what a whole load reads;
  - a column op.

**The verification (round 2 m4).** `VERIFY_ROW_SHIFT` (test builds, on by default; `measuring()`
turns it off, as `VERIFY_NARROW`) runs after each `Narrow::Rows` rebuild, inside `verify_narrow`:
a whole `Loaded::load` of the live package into a separate value, and for the edited sheet a
fresh `SheetIndex::build` and `load_context` into separate values; the moved census (by fid, as
`verify_narrow` compares `census.cells`, and `census_dump` with `by_pos` and `disturbed`,
`workbook.rs:1177-1188`), index and context are compared with them field by field and **kept**, as
`verify_narrow` keeps the carried state today. The tree is current (it was renumbered at the op), so
the comparison needs no fork and changes nothing live. The index comparison includes `columns`:
`SheetIndex::dump()` leaves it out, so the check compares `stored_columns` of the moved index (when
it holds one) with the fresh index's full pass.

### 4. (Removed in revision 4: E1, see "Alternatives considered")

### 5. The Journal

Nothing in ADR-0024's model of a structural op changes; only its cost does. The shadow runs the same
`edit_grid` and gains R1. Replay, `recover` and `truncate`'s replay path re-run the logged ops and
gain the same. The save, the rebase, ADR-0030's chunk reuse and ADR-0032's `PartRev` and memos see
the same tree and bytes as today.

### 6. Correctness

The output must be the bytes the eager path writes today: the same op on the same workbook, saved,
gives the same file (oracles 12 and 13, the sequential comparison and the 16 output pairs of the
2026-12-17 note unchanged).

- **R1** writes no tree; its derived state is checked against a whole rebuild after every row op of
  the suite (`VERIFY_ROW_SHIFT`, §3).
- **`Err` ⇒ byte-identical.** No new refusal. Every refusal stays in `validate` and the planning
  steps, before `apply_registry_edit`, as today; the existing "refusal ⇒ unchanged bytes" tests of
  the row ops run unchanged.
- **Locality (T1, T1b, T2).** Unchanged: R1 changes no write.

### 7. Tests and hand mutants

Tests (R1):

- `VERIFY_ROW_SHIFT` on in the whole suite (§3); the structural oracles (12s, 13s) at 2,000 cases in
  release.
- `journal/tests/read_counts.rs` gains a row-op phase whose census scans and row-index builds of the
  edited sheet drop to 0 (pinned lower).
- Shared groups whose anchor moves across the band, and whose anchor text changes.
- A delete that removes the rows holding the lowest and the highest column, then a read of the used
  range.
- **Strip (round 3 M1):** with the default policy, a row op on Sheet1 (band at row 10) where Sheet1
  holds `B2 = A1*2` with a cached value (before the band, text and position unchanged) and Sheet2
  holds `=Sheet1!A1` with a cached value; after the op both entries have `has_cache: false`, Sheet2
  is in `touched`, and a following cell write's `plan_strip` sees the same as after a whole rebuild.
- **`results_stripped`:** a cell write that sets `results_stripped` on an entry of the edited sheet,
  then a row op; the entry reads `false`, as a scan gives. The anchor is one the op does not strip
  (`{=Sheet2!A1:A2}`, or the op under `KeepStaleCaches`), so the entry takes only the move.
- **Session formulas (`disturbed`):** formulas written and cleared on the edited sheet in the session
  (inside, before and after the band), then a row op; the fids and `by_pos` equal a whole load's and
  `disturbed` is empty. The same with the session writes on another sheet.
- **Out of order (round 3 m1):** duplicate rows (`<row r="5"/><row r="5"/>`) and descending rows: the
  op returns `Ok` as on main, the saved bytes equal main's, R1 falls back. A row whose cells are out of
  order: R1 falls back (does not sort).
- **Indented delete (round 3 m3):** an indented sheet (whitespace text between rows), deleting two
  and three consecutive rows, then a cell read and write after the band through the moved index.
- A sheet with implicit references (falls back); a workbook with `census.block` set (falls back).
- **Ambiguous group (round 4 M1, round 5 m1):** the fixture of `p1_two_masters_with_one_si`
  (`tests/phase1_review_r3.rs`; A1:A2 and A5:A6 each hold a master of `si` 0, with caches), then
  `insert_rows(10, 1)` with the default policy: `Err(UnrewritableReference)` and the saved bytes
  equal the input's; the same with the fixture on Sheet2 and the op on Sheet1. R1 is not reached.
- **Two `f` in one cell (round 5 m3):** `<c r="B10"><f>A10*2</f><f>A10*3</f></c>`, then
  `insert_rows(5, 1)`: R1 falls back, the result equals main's (bytes and census), and
  `VERIFY_ROW_SHIFT` does not run on that sheet.
- **Wrapped grid (round 4 m1):** a sheet with `<row r="7"><x:wrap><c r="A7"/></x:wrap></row>` and no
  formulas, `delete_rows(7, 1)`: `Ok`, R1 falls back, the index equals a fresh build
  (`wrapped_grid: false`), and a following cell write succeeds as on main.
- **Plan edits (round 4 m2):** a shared group whose anchor is deleted (the promoted member reads
  `master: true`), a group detached by the op (`Normal`), a data table whose `r1` moves, and a
  broken-`ref` formula cell inside an array's result range that the strip clears (`has_cache:
  false` though not in `fids`); a delete over rows holding `vm` cells, with and without `f`.

Hand mutants, each a switch with the named killing test:

| Mutant | What it does | Killed by |
|---|---|---|
| `ShiftSkipsOne` | the moved census keeps one entry's old `at` | `VERIFY_ROW_SHIFT` on a row op with a formula after the band whose text does not change (`=$A$1`, `=1+1`), so it takes only the move (round 4 m3) |
| `IndexItemsKept` | a deleted row's later item positions are not lowered | the delete test after the band; `VERIFY_ROW_SHIFT` |
| `WhitespaceNotCounted` | items are lowered by the removed rows, not the removed item range | the indented delete test |
| `CensusTextKept` | a rewritten formula's entry keeps its old text | `VERIFY_ROW_SHIFT` on `K10 = A10*2` after `insert_rows(5, 1)` |
| `KindNotDerived` | the kind is not derived again after the edits (a promoted member keeps `master: false`, a detached cell stays `Shared`) | the plan-edits test |
| `StripByFid` | the strip lowers `has_cache` by `planned.fids`, not by position | the plan-edits test (the formula cell in a result range) |
| `VmCellsKept` | a deleted row's `vm_cells` stay | the plan-edits test (`vm` cells); `VERIFY_ROW_SHIFT` |
| `WrappedGridMoved` | R1 moves an index whose `wrapped_grid` is true | the wrapped-grid test |
| `DoubleFMoved` | R1 moves a sheet holding a cell with two `f` | the two-`f` test (`VERIFY_ROW_SHIFT` panics on the moved census) |
| `ColumnsKept` | a delete keeps `columns` | the column-span test; `VERIFY_ROW_SHIFT`'s `stored_columns` comparison |
| `StripCacheKept` | a stripped entry of the edited sheet keeps `has_cache: true` | the strip test (Sheet1 `B2`) |
| `StripOnlySheetCarried` | a sheet the op only stripped is carried, not scanned again | the strip test (Sheet2); G3's `touched` check |
| `StrippedFlagKept` | a moved entry keeps `results_stripped: true` | the `results_stripped` test, with an anchor whose entry is not stripped by the op: it reads another sheet (`{=Sheet2!A1:A2}`), or the op runs under `KeepStaleCaches` (round 4 m3) |
| `DisturbedOrderKept` | a `disturbed` slice keeps its session order, fids not packed | the session-formulas test |

### 8. Cost

From S1 and S3 (100,000 rows):

- **R1** removes the rebuild's census scan of the edited sheet and its index build, about 0.44 s
  (S1: `formula_census` 0.22–0.25 s, of which the edited sheet is most at this size; `load_context`
  0.21–0.22 s; the context read stays), replaced by the moves (S3: 0.5 ms for 1.1 M positions) and
  the update of the census from the plan.
- **The update is in the number of cells the op wrote, whatever the policy** (round 4 M2). Revision
  4 read every written cell again from the tree; on the measured fixture every formula after the
  band reads its own row (`K{r} = A{r}*2`), so its text changes at **every** op, and that re-read
  would have been nearly a census scan at every op, not only at the first. Revision 5 reads no tree:
  it moves each planned text into its entry (the plan built the `String` already), lowers the strip
  positions through `by_pos`, and builds `by_pos` again. S7 measures this on the fixture's shape
  (100,000 entries, 99,996 text edits): 14–26 ms, with the strip or without (S7, at load average 16–17), against the 0.22–0.25 s census scan it
  replaces. The first op (default policy, every cache stripped) and later ops (nothing left to strip;
  the Journal's shadow, `Deferred`, never strips) therefore gain about the same.
- **Other written sheets are scanned again, as today**, so they cost what they cost on main; updating
  them from the plan too is left for after the measurement.
- **Where R1 gains nothing more than today:** an op that writes a table part or a `.rels` drops every
  sheet's context (`side_touched`); an op under the narrowing filter (`census.block`, `bx_any`), on a
  sheet with implicit references or out-of-order rows or cells, falls back to the whole rebuild.
- **The op** would go from about 1.20–1.38 s to about 0.80–1.00 s, the first op and later ones alike; the rest
  is `validate`'s walk, the renumber, `plan_formulas`, the features, the dependents and the strip
  plan, which carry the op's decisions.
- **The save** is unchanged: the moved rows are dirty and rendered through `render_preserved_tag`
  (S5: 0.21–0.22 s for this sheet).

### 9. Unit and acceptance

| Unit | Scope | Acceptance |
|---|---|---|
| **R1** | `ooxml-xlsx`: `Narrow::Rows`; every written part in `touched`; the census update from the plan (edits, strip positions, deleted `vm_cells`, `ambiguous_group` kept); the census and index moves (items lowered by the removed range, `columns` dropped on delete); fids packed, `disturbed` empty; the fallbacks (wrapped grid and two-`f` cells included); `VERIFY_ROW_SHIFT`; no public API change | §7's tests and mutants; `structural_ops_cost` (`insert_rows`, `delete_rows`, 100,000 rows, the §7.3 fixture with `K{r} = A{r}*2`, `OOXML_PHASES=1`, median of 3, `tools/heavy.sh`, `uptime` before and after) on main and on R1, for **the first op and a second op** on the same sheet, both with the default policy and in the Journal: **neither op is slower than on main** (whole op), and the rebuild phase of each is expected to drop from 0.43–0.47 s to under 0.05 s plus the context read; output hashes of the 16 pairs equal main's. **Guard:** if either op is slower than on main, R1 is not merged as is: the update is narrowed (for example, over a threshold of written cells the edited sheet takes `scan_parsed_sheet` while the index is still moved) or the op takes the whole rebuild, and the measurement is repeated |

R1 records in ADR-0024's notes what it changed, with the measurements. After R1 is in, the
measurements decide whether the deferral or a core primitive (below) is taken up, in a new revision
or ADR.

### 10. Order

R1 starts from `main` **after ADR-0032 G3 is merged** (both change the narrowed rebuild and its
`touched` check, and G3's check catches a written sheet missing from `touched`, §3) **and after
PR #639 (ADR-0031 C1) is merged** (it touches `workbook.rs` and `sheet_ops/mod.rs`, which R1 also
changes).

### Post-acceptance note (2026-12-20, R1)

R1 is implemented in `ooxml-xlsx` as §3 says. No public API change, no `ooxml-core` change, no
output-byte change, no new refusal.

- **Where.** `sheet_ops/grid/row_move.rs` (`RowMove`: the band, the edited sheet's
  `(at, FormulaEdit)` pairs by old position, the strip positions, the removed item ranges);
  `Narrow::rows` (`Narrow::Rows` of §3) and `CensusReuse::moved`; `SheetIndex::rows_moved`,
  `rows_readable`, `wrapped_grid`. `formula_census` pushes the moved slice at the edited sheet's
  turn (packed, document order, `disturbed` empty); `rebuild_narrow` moves the old index and inserts
  it after `carry_sheet_state`; the edited sheet is in `touched`, so its context is read again
  (eagerly when it is `first_visible`). `GridPlan::formula_paths` also returns `at` (m2 of round 5),
  `GridPlan::remove` returns the item ranges `remove_indices` removed (whitespace included), and
  `validate` notes a cell with two `f`.
- **`touched`** (every part the apply writes): the edited part; every sheet with formula or feature
  patches; every sheet the strip clears; every part staged in `change` (the workbook, drawings,
  comments, charts); the relationships part of every source whose `#` target
  `features::relationships` retargets; the calculation chain and the workbook's relationships part
  when the chain is removed; the `sst` part when its count changes. A `.rels` in `touched` drops
  every sheet's context (`side_touched`), as the whole rebuild did. M6's check (ADR-0032 G3) runs on
  this path with the revisions taken just before `apply_registry_edit`.
  The `sst` part and the retargeted `.rels` are in `touched` defensively: no derived state reads
  them today (the shared-string cache does not hold the count, and a hyperlink retarget does not
  change `SheetContext`), so leaving them out is not observable (PR #648 round 1 m1, mutants MB, MD).
- **What the implementation decided that the text left open.**
  - *Fallback* is today's whole rebuild (no narrowing at all), not a narrowed rebuild with the
    edited sheet scanned: the other sheets of a row op keep today's path when R1 does not apply.
  - The strip set is kept by **old** position: the band is injective, so it is the same set as §3's
    "after the move" with the deleted positions (n1) dropped by construction.
  - The moved slice is always sorted by position (a no-op for a slice that is not `disturbed`).
  - The edits are held in a `Cell` and taken by the census move, so the planned texts are moved,
    not cloned. A planned `ref` that does not parse (not produced by the plan) makes the sheet take
    the scan instead.
  - *Implicit references on the edited sheet are unreachable*: `validate` refuses a row or cell
    without `r` (`MissingReference`) before R1. The fallback is kept; the test pins the refusal with
    byte-identical output. A `bx` formula (the narrowing filter) takes the whole rebuild.
- **`VERIFY_ROW_SHIFT`** (`workbook.rs`, on in tests, off in `measuring()`): with `VERIFY_NARROW`,
  `verify_narrow` runs after every R1 rebuild (census by fid, `census_dump`, contexts, indexes) and,
  for the moved index, compares its kept column span with a full pass of a fresh build.
- **Tests** (`journal/tests/row_move.rs`; each fixture also asserts R1 taken or not by the test
  counter `ROW_MOVED` and that the output equals the whole rebuild's under `NARROW_OFF`): the
  `K{r} = A{r}*2` / `=$A$1` sequence (insert, insert, delete, write, delete, then a read and a write
  through the moved index); the column span after deleting the rows holding the lowest and the
  highest column; the strip (Sheet1 `B2`, Sheet2 `=Sheet1!A1`); `results_stripped` with
  `{=Sheet2!A1:A2}`; session formulas written and cleared on the edited sheet and another;
  duplicate and descending rows and out-of-order cells (fall back, `Ok`); the indented delete of two
  and three rows; implicit references and `bx`; the ambiguous group on the edited sheet and on
  another (`Err(UnrewritableReference)`, byte-identical); two `f` (falls back; the census keeps the
  last `f`); the wrapped grid (falls back, `wrapped_grid: false`, a later write succeeds); the plan
  edits (anchor deleted → promoted master, a detached group, a data table whose `r1` and `ref`
  move, a formula cell in an array's result range stripped by position, deleted `vm` cells with and
  without `f`); the `Deferred` policy (the Journal's shadow) takes R1.
- **Mutants**: all 14 of §7 are switches in `mutant_hooks.rs` (`Row*`), each killed by its named
  test (the verification, or G3's `touched` check for `StripOnlySheetCarried`, panics).
- **Read counts**: `insert: insert_rows` and `full: string` go from `[1, 3, 1, 3, …]` to
  `[0, 1, 1, 2, …]` (no whole load; `Sheet1` neither scanned nor indexed again; `Sheet2`, rewritten,
  is scanned; the two indexes are the op's own `ensure_index` of the other sheets). `NARROW_OFF`
  still exceeds the pinned counts.
- **Suite and oracles**: `cargo test -p ooxml-xlsx --all-features` (debug, every verification on)
  passes. Oracles 1 (`oracle1_with_structural_ops`), 12, 12s, 12 and 12s with the full rebuild
  forced, the four bisimulations (13, 13s, forced) and `sequential_equals_shadow*`: release,
  `--all-features`, `PROPTEST_RNG_SEED=7`, 2,000 cases each (`OOXML_J0_CASES`, `OOXML_J2B_CASES`,
  `OOXML_J3C_CASES`), one `tools/heavy.sh` call: 13 passed (load average 21.2 before, 13.2 after).
- **Performance** (§9): `structural_ops_cost`, release, `--all-features`, 100,000 rows, the §7.3
  fixture with 2,000 session writes, `OOXML_KR_ONLY=insert_rows,delete_rows,insert_rows_2nd,delete_rows_2nd`
  (`_2nd`: a second op on the same sheet after an untimed first, added to the measurement for §9),
  `OOXML_PHASES=1 OOXML_HASH=1`. Each value is a median of 3 within one process; six invocations,
  each its own `tools/heavy.sh` call, alternating `main` 533c6a7f and R1 on separate targets
  (1-minute load average before → after: main 8.0 → 5.0, 6.0 → 5.5, 8.9 → 9.6; R1 6.8 → 6.2,
  7.9 → 5.1, 9.6 → 5.8). Default policy throughout.

  | Measurement (ms) | `main` (run 1 / 2 / 3) | R1 (run 1 / 2 / 3) |
  |---|---|---|
  | `Workbook` `insert_rows(5, 1)` | 1,287.6 / 1,274.8 / 1,347.6 | **908.4 / 917.7 / 937.8** |
  | `Workbook` `delete_rows(5, 1)` | 1,284.4 / 1,269.7 / 1,320.5 | **918.5 / 920.8 / 943.2** |
  | second `insert_rows(5, 1)` | 1,387.2 / 1,415.5 / 1,430.3 | **994.7 / 995.4 / 1,048.6** |
  | second `delete_rows(5, 1)` | 1,425.6 / 1,432.5 / 1,417.8 | **1,003.0 / 1,014.5 / 1,037.4** |
  | Journal `append` insert | 1,185.4 / 1,192.2 / 1,236.3 | **788.0 / 802.8 / 849.1** |
  | Journal `append` delete | 1,160.3 / 1,192.9 / 1,313.5 | **783.3 / 799.1 / 818.7** |
  | Journal second `append` insert | 1,487.8 / 1,449.7 / 1,576.5 | **1,033.7 / 1,029.2 / 1,060.4** |
  | Journal second `append` delete | 1,477.5 / 1,459.9 / 1,582.7 | **1,039.7 / 1,061.4 / 1,071.1** |
  | Journal save+rebase after insert / delete | 1,080.5, 1,094.0 / 1,098.2, 1,093.0 / 1,117.9, 1,121.5 | 1,074.6, 1,068.2 / 1,080.4, 1,062.7 / 1,122.1, 1,106.7 |
  | the op's `grid: rebuild` phase (9 values per op) | 440–474 | 26–47 |

  Neither op is slower than on `main`, first or second, sequential or in the Journal (§9's guard
  not triggered): the op drops by 0.37–0.43 s, as §8 expected (0.80–1.00 s). The rebuild phase is
  now the moved slice, the other sheets' scans (`Sheet2`-like sheets the op rewrote) and the
  context read. The save is unchanged, as §8 says. The output hashes the measurement prints (4
  Journal ops × the Journal's save and the sequential `to_bytes`, 8 hashes) are equal in all six
  invocations. The 16 output pairs of the 2026-12-17 note (`insert_rows`, `delete_rows`,
  `insert_cols`, `delete_cols` at 10,000 and 100,000 rows, plain and `OOXML_STYLED=1`, `OOXML_HASH=1`,
  `OOXML_C6_RUNS=1`) hash the same on `main` and on R1.

## Alternatives considered

- **Keep the eager path as it is** (status quo). What is left after the 2026-12-16 and 2026-12-17
  notes is proportional to the sheet by construction; R1 removes the part that only re-reads what
  the op wrote.
- **E1: the eager renumber as one walk (revision 3; dropped in revision 4, round 3 M2).** On the row
  axis `validate` would stop collecting `cells` (every cell of a moved row moves with it), and
  `renumber` would walk `rows`, setting each row's `r` and then each `c` child's `r` (parsed again
  with `CellIndex::parse`, written through `Display`) with preserved spelling. The tree and the
  bytes would be today's. Dropped because the measurement behind it does not apply: spike S6's
  "eager plan" pushes a `String` per cell while `GridPlan` pushes a `Copy` `CellIndex` and writes
  through one reused buffer, and S6's walk copies the column letters verbatim (the mutant
  `LettersVerbatim`) and visits every child; in production E1 removes only the 1.1 M-entry `cells`
  vector and adds a second parse per cell and a per-cell `String` from `Display`, so the expected
  gain is around zero, possibly negative, against 11 byte fixtures, 4 mutants and a rebuilt
  `VERIFY_RENUMBER` comparison (whose plan would have to be built independently of the walk, from
  `validate`'s per-cell `band.cell(from)`, round 3 m2). **Reconsider** if section E is rewritten
  in `GridPlan`'s form (the plan pushes `CellIndex`, the apply writes through a reused buffer, the
  walk parses each `r` again and keeps only `c` children) and shows `validate` plus apply in
  `structural_ops_cost` dropping by 20 ms or more.
- **Defer the row numbers (revision 1 and 2's M2 and M3; not taken, owner 2026-12-19).** A row op
  records a shift (a pending attribute rule on the part, kept by `ooxml-core`'s `Package`) instead
  of renumbering the tree, and the rule is applied ("settled") at the next access of the sheet's tree
  or at the save. Revision 2's form: the rule lives on the package entry; every `&mut` tree accessor
  (`xml_part`, `xml_part_with`, `xml_part_mut`) settles first, the `&self` ones (`parsed_part`,
  `PartView::parsed`) return `None`, and two hidden accessors give the base tree to a closed list of
  "door" sites; invariant R′ (every `r` under the scope in the coordinates of the rule's base, none
  written while it is pending); deferral in the Journal's shadow only; the save settles and then runs
  today's writer. Expected gain: today's renumber (about 0.30 s) per row op not followed by another
  access of that sheet's tree. What stands against it, for a later decision:
  - **round 1 B1/B2**: with a rule on the tree, readers of `r` outside the planned list read stale
    numbers and corrupt other cells with `Ok` (`formula_paths` on another sheet; C7 copying `r`
    through `attrs()`). Revision 2 closed them by making the package the barrier: the reads of `r`
    cannot be listed, the ways to a tree can.
  - **round 2 B1**: the shadow reaches the tree through `Worksheet`'s `&self` readers
    (`formula_text_of` → `Worksheet::cell` → `parsed_part(..).expect(..)`) inside every structural
    op (`formula_echo_texts`, `end_rewritten_echoes`), and in the Journal's reads; with a rule pending
    they panic. Settling in `Workbook::worksheet_at` closes it but settles at every op on a sheet with
    a formula echo unless those reads move to the census.
  - **round 2 M1**: `edit_grid` itself reaches the edited and the other sheets through settling
    accessors (its entry, the parse loop, `formula_paths`, `features::plan`, `add_stripped`, the data
    table reads); a settle between `validate`'s mapping and the new rule would apply the old rule
    twice (`Ok`, corrupt). It needs every path of `edit_grid` classified and a `defer_renumber` that
    checks the rule it composes on.
  - **round 2 M2**: a settling read moves `PartRev`, against ADR-0032 §2 ("a read never changes it")
    and G3's check; either the settle does not draw a revision or ADR-0032 is amended.
  - **round 2 M3**: the gain survives only for row ops on one sheet with no session write or read of
    that sheet between them (writing into an inserted row settles).
  - Revision 2's other parts (one rule per part, composition by breakpoints with deleted base rows,
    `fork` keeping the rule, no raw copy of a pending part, the M2 core oracle, the gate tests by
    accessor and by count) are in that revision's text (`383acdec`) and its reviews.
- **Revision 1's rule on `XmlDocument`, kept by a list of the readers of `r`.** Round 1 showed the
  list cannot be closed. Superseded by revision 2's barrier, itself not taken.
- **Renumber while serializing** (revision 1's choice). The writer would still render every moved
  start tag (S5: 0.21–0.22 s, against 0.25 s for the eager renumber), and a splice of the value
  breaks the bytes of `r='…'` unless it falls back to `render_preserved_tag`. Not taken.
- **A core primitive for the renumber** (a mutable child iterator or a batch `set_attr` on
  `RawNode`, skipping `lens_mut_at`'s per-node path and checks). The per-node calls (S6: 200–225 ms)
  are the floor of any eager renumber without it; it changes `ooxml-core`, which §0 excludes. Left
  for the measurement after R1.
- **Virtual `r`: the read API applies a rule** (`RawNode::attr` returns the current value). A
  `RawNode` does not know its depth or document; threading them through every lens read costs every
  read of every format. Rejected.
- **Defer the formula texts too** (store them relative, R1C1-like). The text is what the file says
  and what the refusals and the dependents are computed from. Rejected.
- **Columns in the same unit.** R1's index move extends to columns (a column op moves cells inside
  each row, and `cols` is a feature), but the index's per-row cell lists move too. Kept apart.

## Consequences

- A row op no longer rebuilds the edited sheet's census, row index and context (R1); it updates
  the entries its apply wrote from its own plan, and its cost is then in `validate`'s walk, the renumber, and the
  formulas and features it rewrites.
- Output bytes, the public API, `ooxml-core`, the Journal's model and the save do not change.
- The deferral, E1 and a core primitive stay recorded here with what stands against them; the
  measurements after R1 decide whether to revisit them.

## Open questions for the owner

None. Revision 2's five questions were decided on 2026-12-19 by the scope of §0 (Q1: M1 and E1
only, E1 since dropped by revision 4 within that decision; Q2 and Q3: moot without a deferral; Q4:
R1 after G3; Q5: a Claude (Opus) subagent, no core change).

## Round 5 findings and revision 6

| ID | Finding | Revision 6 |
|---|---|---|
| m1 | an ambiguous group anywhere makes every row op `Err` (`grid.rs:859`); §3's reason and §7's `Ok` test disagree with main; `AmbiguityLost` is equivalent | Taken: §3's reason rewritten (always `false` on an `Ok` op); §7's test expects `Err(UnrewritableReference)` with byte-identical output, on the edited sheet and on another; `AmbiguityLost` dropped |
| m2 | `formula_paths` re-keys the edits by tree path and the closure consumes `patches`; the position is lost before R1 | Taken: §3 keeps `at` in the pairs `formula_paths` returns and hands the edited sheet's `(at, FormulaEdit)` to `Narrow::Rows` before `patches` is consumed |
| m3 | a cell with two `f`: the scan keeps the last, `apply_formulas` rewrites the first | Taken: R1 falls back on such a sheet (§3); §7 test; mutant `DoubleFMoved` |
| n1 | the strip may name positions in the deleted rows | Taken: §3 says a position with `band.cell(at) == None` is skipped |

## Round 4 findings and revision 5

| ID | Finding | Revision 5 |
|---|---|---|
| M1 | the per-cell re-read sets `ambiguous_group` false; `Ok` ops then disagree with a whole rebuild | Taken: the re-read is gone (M2); `ambiguous_group` is kept from the old entry, with the reason an `Ok` op does not change the master count (§3, `grid.rs:849-866`); §7 test on `p1_two_masters_with_one_si` + `insert_rows(10, 1)`; mutant `AmbiguityLost` |
| M2 | a formula that reads its own row is rewritten at every op, so the re-read is nearly a census scan at every op; §8 and §9 do not hold on the ADR's fixture | Taken, option (a): the edited sheet's entries are updated from the plan (`FormulaEdit`; the strip by `lower_stripped_caches`'s rule); §8 rewritten (cost in the cells written, spike S7); §9 requires the first and the second op on the `K{r} = A{r}*2` fixture to be no slower than main, with a guard |
| m1 | a moved index keeps `wrapped_grid` | Taken: R1 falls back when the old index has `wrapped_grid` (§3); §7 test; mutant `WrappedGridMoved` |
| m2 | the updated set is by position (result ranges), deleted rows' `vm_cells`, every `FormulaEdit` field | Taken: §3 (strip by `planned.cells`; `vm_cells` dropped; `text`, `reference`, `detach_shared`, `inputs`, kind derived again); §7 plan-edits test; mutants `StripByFid`, `VmCellsKept`, `KindNotDerived` (replacing `SharedMembersKept`, which revision 5's rule makes moot) |
| m3 | `ShiftSkipsOne` and `StrippedFlagKept` can survive on the named fixtures | Taken: §7 names fixtures that take the move path (`=$A$1`; an anchor reading `Sheet2`, or `KeepStaleCaches`) |
| n1 | no `load_context` variant is needed | Taken: §3 uses today's `load_context` after inserting the moved index |

## Round 3 findings and revision 4

| ID | Finding | Revision 4 |
|---|---|---|
| M1 | R1's (then M1's) rule is narrower than the apply: the strip changes `has_cache` of entries whose text and position stay; a strip-only sheet is not staged; `results_stripped` survives a move; `disturbed` sheets and fid order are not handled | Taken: §3 rewritten (every written cell read again; every written part in `touched`, strip-only sheets included; moved entries take the scan's values; fids packed as a whole load, `disturbed` empty; a `disturbed` sheet sorted by position or falling back); §7 tests (strip on the edited and another sheet, `results_stripped`, session formulas) and mutants `StripCacheKept`, `StripOnlySheetCarried`, `StrippedFlagKept`, `DisturbedOrderKept`; G3's check as a reason for the order (§10) |
| M2 | S6 measured neither E1 nor `GridPlan`; E1's gain is near zero | Taken: E1 dropped to "Alternatives considered" with the reason and the condition to reconsider; recorded in §0 as Claude's change within the owner's decision |
| m1 | `validate` does not check row order; E1's refusal fixture is wrong | E1's fixture dropped with E1. The fact bears on R1: §3's fallback no longer says `validate` refused; out-of-order rows and cells fall back; §7 tests duplicate/descending rows (`Ok`, bytes equal main's) and out-of-order cells |
| m2 | `VERIFY_RENUMBER`'s comparison would be circular; `WalkSkipsLast` has no named test | Dropped with E1 (the independent-plan requirement is kept in the E1 alternative) |
| m3 | a delete also removes the whitespace between consecutive removed rows | Taken: §3 lowers the items by the range `remove` removed; §7 indented delete test; mutant `WhitespaceNotCounted` |
| m4 | the context's contents, `load_context`'s `ensure_index`, `side_touched`, the `block`/`bx_any` filter | Taken: §3 (context fields; a `load_context` variant without `ensure_index`; `side_touched` kept; `Narrow::Rows` under the filter), §8 (where R1 gains nothing) |
| n1 | "M1" collides with finding IDs and ADR-0032's memo table | Taken: the unit is R1 |
| n2 | step 8 and S1 say the census is read from text | Taken: the edited, dirty sheet is read from its tree (`scan_parsed_sheet`) |

## Round 2 findings and revision 3

| ID | Finding | Revision 3 |
|---|---|---|
| B1 | `Worksheet`'s `&self` readers reach the shadow's tree inside every structural op and panic with a rule pending | Not applicable: the deferral is not taken (§0); the tree is current at every moment. Recorded under "Alternatives considered" |
| M1 | `edit_grid` settles mid-op; the old rule can apply twice | Not applicable (no rule). Recorded under "Alternatives considered" |
| M2 | a settling read moves `PartRev` against ADR-0032 §2 and G3 | Not applicable (no settle; `ooxml-core` and `PartRev` unchanged). Recorded under "Alternatives considered" |
| M3 | the gain is narrower than §8 claimed; the direct walk is available without deferral | Taken in revision 3 as E1; dropped in revision 4 (round 3 M2) |
| m1 | `parse_part`/`read_current` and `name_edit.rs` bypass the barrier | Not applicable (no barrier) |
| m2 | the 33 `parsed_part` sites are miscounted (42, 7 test-only) | Not applicable: no site is classified or gated without a deferral |
| m3 | R1 (then M1) must drop `SheetIndex::columns` on a delete; `dump()` does not show it | Taken: §3 (a delete drops `columns`), `VERIFY_ROW_SHIFT` compares `stored_columns`, mutant `ColumnsKept` (§7) |
| m4 | where the verification's comparison copy lives | Taken for R1's `VERIFY_ROW_SHIFT`: separate values built by a whole load of the live package, compared and dropped, the moved state kept, off under `measuring()` (§3). `VERIFY_DEFERRED_ROWS` is gone with M3 |
| m5 | Q5: Opus, and core units were Claude's too | Taken: a Claude (Opus) subagent per unit (§0); no unit touches core |
| n1 | `settle` collides with `Journal::settle()` | Not applicable: the ADR no longer defines a settle |

## Round 1 findings

Revision 2 answered them for the deferral (its table is in `383acdec`). In revisions 3 and 4:

| ID | Revision 3 and 4 |
|---|---|
| B1, B2, M1 (validate from the index), M2, M3, M4 | Not applicable: they concern the pending rule, which is not taken; summarized under "Alternatives considered" |
| m1, m2, m3, m4, m7, n2, n3 | Not applicable (the rule, its composition, the settle) |
| m5 (shared members after an anchor change) | Kept in R1 through revision 4 (mutant `SharedMembersKept`); from revision 5 a member without its own edit is unchanged in the file and in the census, and a promoted member is covered by `KindNotDerived` (§3, §7) |
| m6 (implementer) | Superseded by round 2 m5 and §0 |
| n1 (S2's columns) | S2's table in run order |

## Appendix A. Running the spike

```sh
cd spikes/xlsx-deferred-row-moves
../../tools/heavy.sh cargo run --release -- 100000 3        # all sections: rows, runs
../../tools/heavy.sh cargo run --release -- 100000 3 E      # only section E (S6, the E1 record)
../../tools/heavy.sh cargo run --release -- 100000 3 F      # only section F (S7, R1's census update)
```

Section A uses `Workbook::from_bytes`, `Worksheet::insert_rows` / `delete_rows` and `to_bytes`;
sections B, D and E parse the sheet with `XmlDocument::parse` and renumber with
`lens_mut_at::<sml::Row>` / `<sml::Cell>`, `preserve_attribute_spelling` and `set_attr`, as
`GridPlan::renumber` does; section D's passes go over the clean `serialize`; section C is plain
vectors, and section F std vectors and maps in the census's shape. S1 is `cargo test -p ooxml-xlsx --release --all-features --lib
journal::tests::measure::structural_ops_cost -- --ignored --nocapture` with the variables named
there.
