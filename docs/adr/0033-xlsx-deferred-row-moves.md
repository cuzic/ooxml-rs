# ADR-0033 — xlsx row ops: move the derived state, renumber the tree in one walk

- Status: **Proposed** (revision 3, 2026-12-19)
- Review: [round 1](0033-opus-review-round1.md) (converged: no; Blocker 2, Major 4, Minor 7, nit 3;
  reflected in revision 2), [round 2](0033-opus-review-round2.md) (converged: no; Blocker 1,
  Major 3, Minor 5, nit 1; reflected in revision 3, see the table "Round 2 findings and revision 3").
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

## Revision 3

Revision 2 deferred the row numbers of the Journal's shadow behind a pending rule on the `Package`
(M2 in `ooxml-core`, M3 in `ooxml-xlsx`). Round 2 found that the shadow reaches the tree through
`Worksheet`'s `&self` readers inside every structural op (B1), that `edit_grid` itself settles the
rule mid-op (M1), that a settling read moves `PartRev` against ADR-0032 (M2), and that the gain
survives only for row ops with no session write or read in between, while the direct walk the
settle was to use could make today's eager renumber faster without any deferral (M3).

The owner decided the scope on 2026-12-19 (§0): **M1, and today's eager renumber made faster; no
core change; no M2 or M3.** Revision 3:

- keeps M1 as it was (round 1 and round 2 found it sound on its own) and adds round 2's Minors for it
  (m3: a delete drops `SheetIndex::columns`; m4: where `VERIFY_ROW_SHIFT` keeps its comparison);
- adds unit **E1**, the eager renumber as one walk over the moved rows (round 2 M3's proposal), with
  its cost measured by the spike's new section E (S6);
- moves the whole deferral design (rule, invariant R′, barrier, door list, settle, `PartRev`) to
  "Alternatives considered", with the findings that stand against it, as a record for a later
  decision;
- drops the open questions (decided).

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
| 6 | `dependents_of_seeds`, retain, `check_write_dependents`, `plan_strip` | the seeds are every rewritten or moved position-dependent formula | yes: every formula (since #612 by mark) |
| 7 | apply (`apply_registry_edit`): strip, `apply_formulas`, `renumber`, `remove`, `features.finish`, `SharedStrings::apply` | `renumber` sets `r` on every moved `row` and `c` (dirty) | yes: every moved cell |
| 8 | `rebuild_keeping` | `Loaded::load`: `formula_census` of every census sheet from its text, then `load_context(first_visible)` (context and `SheetIndex` built again from the tree) | yes: every sheet's text, the first visible sheet's tree |
| 9 | Journal: `dying_formula_changed`, `formula_echo_texts`, `id_calc`, `insert_run`/`delete_run`, `close_epoch` | the id vectors are run lists (`AxisVec`), so moving them is O(runs) | no (session-sized) |
| 10 | Save | the edited sheet has every moved row and cell dirty: it is re-rendered, rebased (C6b) and deflated; ADR-0030 reuses no chunk after the band | yes: the moved rows |

Steps 7 and 8 are *positional bookkeeping*: step 8 re-reads what the op itself just wrote, and
step 7 writes each moved number through a lens taken by path. Steps 3–6 decide *what the file
says* (a formula `K10 = A10*2` becomes `K11 = A11*2` after `insert_rows(5, 1)`) and carry the op's
refusals; they are not touched here.

### Where the time goes

See "Spike results" S1: at 100,000 rows the op is about 1.33 s, of which the rebuild (step 8) is
0.46–0.47 s, the apply (step 7, mostly `renumber`) 0.34–0.38 s and `validate` 0.09–0.10 s;
`plan_formulas` (0.19–0.22 s), the features (0.08–0.11 s) and the strip plan (0.08–0.10 s) are the
rest. A session that makes `k` row ops pays all of it `k` times. The save after the op serializes
the moved rows (step 10), 0.43–0.46 s of the Journal's 1.11 s save.

## Spike results

The spike (`spikes/xlsx-deferred-row-moves/`, public API only) and the existing measurement
`structural_ops_cost`, release, the shared 32-thread host, each figure the median of 3 within one
process, each run inside one `tools/heavy.sh` call with `uptime` before and after. S2 and S5 were
taken for revision 1 and 2's deferral and are kept because they bound the alternatives.

**S1. Where the op's time goes** (`structural_ops_cost`, `OOXML_KR_ONLY=insert_rows,delete_rows
OOXML_PHASES=1 OOXML_J1G_ROWS=100000`, §7.3 fixture plus 2,000 session writes; main `6c35b6ae`;
load average 12.4 before, 11.0 after):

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
moves integers only; the census entries of rewritten formulas are re-derived from their text, whose
cost is in `plan_formulas`' order.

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

**S6. Today's eager renumber against one direct walk** (section E, added for round 2 M3; the two
fixtures of S5; 100,000 rows; median of 3 in one process, one `tools/heavy.sh` call; load average
7.84 before, 7.85 after). The eager path is split into its plan (the read walk that collects every moved row and
cell with its new value as a `String`, as `GridPlan::validate` collects `rows` and `cells`) and
its apply (`lens_mut_at` + `preserve_attribute_spelling` + `set_attr` per planned node, as
`GridPlan::renumber`). The direct walk reads each moved row's `r`, writes the new value, then
reads and writes each of its cells, in document order, with `lens_mut_at` by path, `format_into`
and one reused buffer: no plan vectors, no per-cell `String`. Public `ooxml-core` API only.

| Fixture | Eager plan | Eager apply | Eager plan + apply | **Direct walk** | Bytes after `serialize` |
|---|---|---|---|---|---|
| canonical (` r="…"` only) | 111.1 ms | 145.2 ms | **256.3 ms** | **225.1 ms** | equal to eager |
| spelled (half the rows `r='…'` or `r = "…"`) | 100.5 ms | 152.0 ms | **249.5 ms** | **199.9 ms** | equal to eager |

The eager figures match S5's 248–251 ms. The direct walk saves **31–50 ms (12–20 %)**: the plan
vectors and the per-cell `String`s. What is left, 200–225 ms, is in the per-node `lens_mut_at` +
`preserve_attribute_spelling` + `set_attr` calls, the same in both paths: with `ooxml-core`
unchanged, that is the floor of an eager renumber. In `GridPlan` the read half of the plan
(parsing every `r`) stays in `validate` for its checks, so E1's gain in the op is at most these
31–50 ms, about 3 % of the 1.20–1.38 s op.

**What the spike does not show.** M1's narrowed rebuild is not built (S3 moves integers; S1 gives
the rebuild it replaces). E1 is measured outside `GridPlan` (S6): the production plan also parses
every `r` with `CellIndex::parse` and checks it, which stays in `validate`. Columns are not measured.

## Decision

### 0. Owner decision (2026-12-19)

**The scope is M1 (the census, row index and context are moved, not built again) and today's eager
renumber rewritten in a faster form (E1). `ooxml-core` does not change. M2 (the core rule) and M3
(the deferral in the Journal) are not done; whether to take them up again is decided after M1 and E1
are in and measured.** The implementer is a Claude (Opus) subagent per unit, as for ADR-0029 to
ADR-0032; neither unit touches `ooxml-core`. No question is left open.

### 1. What changes, and what does not

- **The tree is renumbered at the op, as today**, for the public `Workbook` and the Journal's shadow
  alike. Every reader of a worksheet tree sees current numbers at every moment; nothing about the
  accessors, `PartRev`, the writers, the rebase or `Worksheet`'s readers changes.
- **M1**: after a row op, the rebuild moves the edited sheet's census slice, row index and context by
  the band instead of scanning the sheet's text and building them again from the tree.
- **E1**: the eager renumber of a row op writes the moved `r` values in one walk over the moved rows
  (each row, then its cells), instead of collecting every moved cell in `validate` and setting it
  in a second loop. Same `set_attr` with preserved spelling on the same nodes: same tree, same bytes.
- **Unchanged**: `validate`'s walk and every refusal; `plan_formulas`, the names, the features, the
  dependents, the strip plan, `StructuralCalc`; the removal of deleted rows; the Journal's model
  (epochs, ids, replay, `truncate`, save, rebase); column ops (`insert_cols`, `delete_cols`) take
  today's paths in both units (their cell moves are within rows; a later note).

### 2. Two units

| Unit | What changes | Expected gain at 100,000 rows |
|---|---|---|
| **M1** positions moved, not re-read (`ooxml-xlsx`) | the rebuild after a row op keeps the edited sheet's census slice, row index and context **moved** by the band (a mode `Narrow::Rows` of the narrowed rebuild, ADR-0024 C6f follow-up 5) | the rebuild's census scan and context load of the edited sheet, about 0.44 s of the 1.20–1.38 s op (S1, S3) |
| **E1** the renumber as one walk (`ooxml-xlsx`, `sheet_ops/grid.rs`) | on the row axis `validate` stops collecting `cells`; `renumber` walks `rows` and sets each row's and its cells' `r` in place | about 0.03–0.05 s (S6: 250–256 ms → 200–225 ms for the renumber), at most; the per-node `set_attr` calls stay |

They are independent: M1 changes the rebuild (step 8), E1 the plan and apply (steps 1 and 7).

### 3. M1: the narrowed rebuild moves the edited sheet

A row op today does a whole rebuild (`rebuild_keeping` without a narrowing). M1 adds a mode
`Narrow::Rows { sheet, band }`:

- **Other sheets.** The census slices of the sheets the op did not stage are carried as in C6f
  follow-up 5 (`carry_sheet_state`). Another sheet the op staged (its formulas or features
  rewritten) is scanned again as today.
- **The census slice of the edited sheet** is moved by the band: each entry's `at` and `range`, and
  its `by_pos` and `vm_cells` keys. Entries whose text the op rewrote are re-derived from the new
  text by the scan's own per-formula reader; entries of deleted cells are removed. A shared formula
  group whose anchor text or `ref` changed has **all** its members re-derived, not only the anchor
  (round 1 m5).
- **The `SheetIndex` of the edited sheet** is moved: each `RowEntry::row` at or after the band by the
  shift; for a delete, the removed rows' entries are dropped and the `item` of each later entry is
  lowered by the number of removed items before it, and `sd_len` with it. Each row's `cells` (column
  and item index inside the row) do not change: a row op moves whole rows. **A delete drops
  `columns`** (the lazily held column span; the removed rows may have held its lowest or highest
  column), as `SheetIndex`'s own removals do; an insert keeps it (inserted rows are empty) (round 2
  m3).
- **The context** of the edited sheet (merges, table headers, `cols`, panes) is read again from the
  tree, without its index; that is small (S1's `load_context` is the index build).
- **ADR-0032 G3's `touched` check** holds: the edited sheet is staged; M1 separates "staged" from
  "read again" for that one sheet.
- **Where it can't move**, M1 falls back to today's whole rebuild of that sheet's state: a sheet
  whose census marks implicit references (`Census::implicit_references`), a sheet whose index is
  `Err(_)` (the op's `validate` refused before reaching here in that case, but the fallback keeps
  M1 total), and a column op.

**The verification (round 2 m4).** `VERIFY_ROW_SHIFT` (test builds, on by default; `measuring()`
turns it off, as `VERIFY_NARROW`) runs after each `Narrow::Rows` rebuild, inside `verify_narrow`:
a whole `Loaded::load` of the live package into a separate value, and for the edited sheet a
fresh `SheetIndex::build` and `load_context` into separate values; the moved census, index and
context are compared with them field by field and **kept**, as `verify_narrow` keeps the carried
state today. The tree is current (it was renumbered at the op), so the comparison needs no fork and
changes nothing live. The index comparison includes `columns`: `SheetIndex::dump()` leaves it out,
so the check compares `stored_columns` of the moved index (when it holds one) with the fresh
index's full pass.

### 4. E1: the eager renumber as one walk

Today (`grid.rs`, `GridPlan::validate` and `renumber`): on the row axis `validate` pushes
`(ri, new)` for each moved row and `(ri, ci, to)` for each moved cell (1.1 M entries at 100,000
rows); `renumber` then takes a lens by path for each entry and sets `r` (rows first, then cells).

E1, **on the row axis only**:

- `validate` keeps its walk, its checks and its refusals unchanged, and keeps `rows` (one entry per
  moved row). It no longer pushes `cells`: on the row axis every cell of a moved row moves with it
  (`validate` refuses a cell whose row disagrees with its row's), and no cell of an unmoved row
  moves, so `cells` is exactly "every `c` of every row in `rows`".
- `renumber` walks `rows` in order. For each `(ri, new)`: one lens on the row by path, `set_attr`
  of `r` with preserved spelling as today; then each `c` child of that row in order: read its `r`,
  parse it with `CellIndex::parse` (what `validate` parsed it with), and set
  `CellIndex { row: new - 1, col }` through the same `Display` today's loop writes, into one reused
  buffer, with preserved spelling. Rows' `spans` (column axis only) are untouched.
- A parse failure in the walk is unreachable (`validate` parsed the same text in the same op, and
  nothing writes `r` between); it returns `Err` inside the apply closure, which poisons the workbook,
  as a failing `set_attr` does today.
- The column axis keeps `cells` and today's loops.
- `VERIFY_RENUMBER` (test builds) keeps comparing the result with `renumber_by_search` fed with
  today's full plan (rebuilt for the comparison from the same walk), so the walk is checked against
  the old path on every row op of the suite.

The tree after E1 equals the tree after today's renumber node for node (same nodes, same `set_attr`
values, same spelling flags; only the order of the calls differs, which the tree does not record),
so the serialized bytes are today's.

### 5. The Journal

Nothing in ADR-0024's model of a structural op changes; only its cost does. The shadow runs the same
`edit_grid` and gains M1 and E1. Replay, `recover` and `truncate`'s replay path re-run the logged
ops and gain the same. The save, the rebase, ADR-0030's chunk reuse and ADR-0032's `PartRev` and
memos see the same tree and bytes as today.

### 6. Correctness

The output must be the bytes the eager path writes today: the same op on the same workbook, saved,
gives the same file (oracles 12 and 13, the sequential comparison and the 16 output pairs of the
2026-12-17 note unchanged).

- **M1** writes no tree; its derived state is checked against a whole rebuild after every row op of
  the suite (`VERIFY_ROW_SHIFT`, §3).
- **E1** writes the same values with the same calls (§4); `VERIFY_RENUMBER` compares the tree with
  the old path on every row op; the byte fixtures of §7 compare the saved bytes with main's.
- **`Err` ⇒ byte-identical.** No new refusal. Every refusal stays in `validate` and the planning
  steps, before `apply_registry_edit`, as today; the existing "refusal ⇒ unchanged bytes" tests of
  the row ops run unchanged, and E1 adds the refusal fixtures below with the bytes compared.
- **Locality (T1, T1b, T2).** The diff of a save after a row op is what today's path changes: the
  moved rows' and cells' `r`, the rewritten formula texts and features, `dimension`. E1 adds a T2
  case: after `insert_rows(5, 1)` on a sheet with a feature-free tail, the output differs from the
  input only inside the moved `row` and `c` start tags and the parts the op rewrites today.

### 7. Tests and hand mutants

| Unit | Tests | Hand mutants (each a switch with a named killing test) |
|---|---|---|
| M1 | `VERIFY_ROW_SHIFT` on in the whole suite (§3); `journal/tests/read_counts.rs` gains a row-op phase whose census scans and row-index builds of the edited sheet drop to 0 (pinned lower); shared groups whose anchor moves across the band, and whose anchor text changes; a delete that removes the rows holding the lowest and the highest column, then a read of the used range; a sheet with implicit references (falls back); the structural oracles (12s, 13s) at 2,000 cases in release | the moved census keeps one entry's old `at` (`ShiftSkipsOne`); a deleted row's item positions not lowered (`IndexItemsKept`); a rewritten formula's entry not re-derived (`CensusTextKept`); a shared group's members not re-derived when only its anchor changed (`SharedMembersKept`); a delete keeps `columns` (`ColumnsKept`, killed by the column-span case and by `VERIFY_ROW_SHIFT`'s `stored_columns` comparison) |
| E1 | `VERIFY_RENUMBER` on in the whole suite; **byte fixtures** saved through `Workbook` and through the Journal and compared with main's output by hash: the canonical sheet, a sheet with rows and cells spelled `r='…'`, `r = "…"`, an entity in `r` (`r="A&#49;0"`), lowercase letters and `$` signs as `CellIndex::parse` accepts them (`r="a10"`, `r="$A$10"`; rewritten as today, `A11`), an indented sheet (whitespace text between cells), rows with `spans` and an `extLst` child, empty rows, and `insert_rows`/`delete_rows` at the first row, inside, and after the last; the refusal fixtures (`r=" 7"`, rows out of order, `r="1048577"`, a cell disagreeing with its row, alternate content) with `Err` equal to main's and the bytes after the refusal equal to the input; the T2 case of §6 | the walk skips the last cell of each row (`WalkSkipsLast`); the walk writes the column letters verbatim instead of through `CellIndex` (`LettersVerbatim`, killed by the lowercase fixture); the walk drops `preserve_attribute_spelling` (`SpellingLost`, killed by the `r='…'` fixture); the cell loop stops at the row's first non-element child (`StopsAtText`, killed by the indented fixture) |

### 8. Cost

From S1, S3 and S6 (100,000 rows):

- **M1** removes the rebuild's census scan of the edited sheet and its index build, about 0.44 s
  (S1: `formula_census` 0.22–0.25 s, of which the edited sheet is most at this size; `load_context`
  0.21–0.22 s), replaced by moves in the order of S3's 0.5 ms plus the re-derivation of the
  rewritten formulas.
- **E1**: the renumber goes from 250–256 ms to 200–225 ms (S6), a gain of at most 0.03–0.05 s per row
  op, since `validate`'s parse of every `r` stays. Small; its value is that it costs no core change
  and removes 1.1 M plan entries per 100,000-row op. A cheaper renumber needs a core primitive
  (see "Alternatives considered"), which §0 leaves to the measurement after M1 and E1.
- **Together** the op would go from about 1.20–1.38 s to about 0.7–0.9 s; the rest is `validate`'s walk,
  `plan_formulas`, the features, the dependents and the strip plan, which carry the op's decisions.
- **The save** is unchanged: the moved rows are dirty and rendered through `render_preserved_tag`
  (S5: 0.21–0.22 s for this sheet).

### 9. Units, order and acceptance

| Unit | Scope | Acceptance |
|---|---|---|
| **M1** | `ooxml-xlsx`: `Narrow::Rows`, the census and index moves (`columns` dropped on delete), shared groups re-derived, `VERIFY_ROW_SHIFT`; no public API change | §7's M1 row; `structural_ops_cost` (`insert_rows`, `delete_rows`, 100,000 rows, `OOXML_PHASES=1`, median of 3, `tools/heavy.sh`, `uptime` before and after) before and after, the rebuild phase expected to drop from 0.43–0.47 s to under 0.05 s plus the re-derivation; output hashes of the 16 pairs equal main's |
| **E1** | `ooxml-xlsx`, `sheet_ops/grid.rs`: `validate` on the row axis stops collecting `cells`; `renumber` walks `rows`; `VERIFY_RENUMBER` fed the full plan; no public API change | §7's E1 row; the same `structural_ops_cost` before and after, the apply phase expected to drop by 20 ms or more for `validate` and apply together, not up (S6: 31–50 ms); spike section E re-run on the branch; output hashes of the 16 pairs equal main's |

Order: E1 first (it touches only `grid.rs`'s plan and apply, no conflict with ADR-0032 G2/G3); M1
after ADR-0032 G3 (both change the narrowed rebuild and its `touched` check). Each unit records in
ADR-0024's notes what it changed, with the measurements. After both are in, the measurements decide
whether the deferral (below) is taken up again, in a new revision or ADR.

## Alternatives considered

- **Keep the eager path as it is** (status quo). What is left after the 2026-12-16 and 2026-12-17
  notes is proportional to the sheet by construction; M1 and E1 remove the parts that only move
  numbers or re-read what the op wrote.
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
    that sheet between them (writing into an inserted row settles), and part of it, the direct walk,
    is available without deferral (E1).
  - Revision 2's other parts (one rule per part, composition by breakpoints with deleted base rows,
    `fork` keeping the rule, no raw copy of a pending part, the M2 core oracle, the gate tests by
    accessor and by count) are in that revision's text (`383acdec`) and its reviews.
- **Revision 1's rule on `XmlDocument`, kept by a list of the readers of `r`.** Round 1 showed the
  list cannot be closed. Superseded by revision 2's barrier, itself not taken.
- **Renumber while serializing** (revision 1's choice). The writer would still render every moved
  start tag (S5: 0.21–0.22 s, against 0.25 s for the eager renumber), and a splice of the value
  breaks the bytes of `r='…'` unless it falls back to `render_preserved_tag`. Not taken.
- **A core primitive for the walk** (a mutable child iterator or a batch `set_attr` on `RawNode`,
  skipping `lens_mut_at`'s per-node path and checks). It could make E1 cheaper than S6 shows, but it
  changes `ooxml-core`, which §0 excludes. Left for the post-M1/E1 measurement.
- **Virtual `r`: the read API applies a rule** (`RawNode::attr` returns the current value). A
  `RawNode` does not know its depth or document; threading them through every lens read costs every
  read of every format. Rejected.
- **Defer the formula texts too** (store them relative, R1C1-like). The text is what the file says
  and what the refusals and the dependents are computed from. Rejected.
- **Columns in the same units.** M1's index move and E1's walk extend to columns (a column op moves
  cells inside each row, and `cols` is a feature), but the index's per-row cell lists move too. Kept
  apart.

## Consequences

- A row op no longer rebuilds the edited sheet's census, row index and context (M1), and renumbers
  its tree in one walk without a per-cell plan (E1); its cost is then in `validate`'s walk, the
  formulas and features it rewrites, and the walk's `set_attr` calls.
- Output bytes, the public API, `ooxml-core`, the Journal's model and the save do not change.
- The deferral stays recorded here with what stands against it; the measurements after M1 and E1
  decide whether to revisit it.

## Open questions for the owner

None. Revision 2's five questions were decided on 2026-12-19 by the scope of §0 (Q1: M1 and E1
only; Q2 and Q3: moot without a deferral; Q4: E1 first, M1 after G3; Q5: a Claude (Opus) subagent,
no core change).

## Round 2 findings and revision 3

| ID | Finding | Revision 3 |
|---|---|---|
| B1 | `Worksheet`'s `&self` readers reach the shadow's tree inside every structural op and panic with a rule pending | Not applicable: the deferral is not taken (§0); the tree is current at every moment. Recorded under "Alternatives considered" |
| M1 | `edit_grid` settles mid-op; the old rule can apply twice | Not applicable (no rule). Recorded under "Alternatives considered" |
| M2 | a settling read moves `PartRev` against ADR-0032 §2 and G3 | Not applicable (no settle; `ooxml-core` and `PartRev` unchanged). Recorded under "Alternatives considered" |
| M3 | the gain is narrower than §8 claimed; the direct walk is available without deferral | Taken: the owner chose M1 plus the faster eager renumber (§0); E1 is that unit (§4), measured by the spike's section E (S6) |
| m1 | `parse_part`/`read_current` and `name_edit.rs` bypass the barrier | Not applicable (no barrier) |
| m2 | the 33 `parsed_part` sites are miscounted (42, 7 test-only) | Not applicable: no site is classified or gated without a deferral |
| m3 | M1's delete must drop `SheetIndex::columns`; `dump()` does not show it | Taken: §3 (a delete drops `columns`), `VERIFY_ROW_SHIFT` compares `stored_columns`, mutant `ColumnsKept` (§7) |
| m4 | where the verification's comparison copy lives | Taken for M1's `VERIFY_ROW_SHIFT`: separate values built by a whole load of the live package, compared and dropped, the moved state kept, off under `measuring()` (§3). `VERIFY_DEFERRED_ROWS` is gone with M3 |
| m5 | Q5: Opus, and core units were Claude's too | Taken: a Claude (Opus) subagent per unit (§0); no unit touches core |
| n1 | `settle` collides with `Journal::settle()` | Not applicable: the ADR no longer defines a settle |

## Round 1 findings

Revision 2 answered them for the deferral (its table is in `383acdec`). In revision 3:

| ID | Revision 3 |
|---|---|
| B1, B2, M1 (validate from the index), M2, M3, M4 | Not applicable: they concern the pending rule, which is not taken; summarized under "Alternatives considered" |
| m1, m2, m3, m4, m7, n2, n3 | Not applicable (the rule, its composition, the settle) |
| m5 (shared members after an anchor change) | Kept in M1 (§3), mutant `SharedMembersKept` |
| m6 (implementer) | Superseded by round 2 m5 and §0 |
| n1 (S2's columns) | S2's table in run order |

## Appendix A. Running the spike

```sh
cd spikes/xlsx-deferred-row-moves
../../tools/heavy.sh cargo run --release -- 100000 3        # all sections: rows, runs
../../tools/heavy.sh cargo run --release -- 100000 3 E      # only section E (S6)
```

Section A uses `Workbook::from_bytes`, `Worksheet::insert_rows` / `delete_rows` and `to_bytes`;
sections B, D and E parse the sheet with `XmlDocument::parse` and renumber with
`lens_mut_at::<sml::Row>` / `<sml::Cell>`, `preserve_attribute_spelling` and `set_attr`, as
`GridPlan::renumber` does; section D's passes go over the clean `serialize`; section C is plain
vectors. S1 is `cargo test -p ooxml-xlsx --release --all-features --lib
journal::tests::measure::structural_ops_cost -- --ignored --nocapture` with the variables named
there.
