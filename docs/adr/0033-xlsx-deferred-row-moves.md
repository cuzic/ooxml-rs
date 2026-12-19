# ADR-0033 — xlsx row moves recorded as a shift and renumbered at the save

- Status: **Proposed** (revision 2, 2026-12-19)
- Review: [round 1](0033-opus-review-round1.md) (converged: no; Blocker 2, Major 4, Minor 7, nit 3;
  reflected in revision 2, see "Revision 2" below).
- Date: 2026-12-19
- Repository baseline: `6c35b6ae` (main after PRs #634 and #635; ADR-0032 G1 is on `main`); the
  round 1 review read `99a6b626`, which changes nothing this ADR relies on. Open ADR PRs: #196
  (ADR-0025); ADR-0026 to ADR-0032 are on `main`, so this ADR takes 0033.
- Owner decision this ADR starts from (2026-12-17, **A3**): a row or column insert or delete is
  recorded as a shift and the rows are renumbered while serializing, instead of rewriting every row
  of the tree and rebuilding the derived state. Owner decision 2026-12-19 (ADR-0032 Q5): this ADR is
  written after ADR-0032 G1 merged, so that it can name the `ooxml-core` method that records a shift.
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (Layer 2 spans, `Err` ⇒
  byte-identical, T1/T1b/T2), [ADR-0018](0018-xlsx-phase7-structural-edits.md) (the row and column
  operations), [ADR-0024](0024-xlsx-edit-journal.md) (§3.2 shadow and replay, §4.2 `StructuralCalc`,
  §4.4 epochs, §5.1–§5.3 ids and step maps, §10.3 truncation, and the post-acceptance notes J2a,
  C6b, C6f follow-ups 1–7, "a row or column op adds its seed formulas by mark", "a row or column op
  walks the edited sheet once for its plan and renumbers by path", "the reads of fixed sequences are
  pinned by count", ADR-0029 R1 and R2), [ADR-0030](0030-deterministic-chunked-deflate.md) (§4, the
  reuse table) and [ADR-0032](0032-xlsx-memos-by-source-and-revision.md) (§1–§3 `SourceId`,
  `PartRev`, `PartMemo`; §9, what A3 needs from A1; the G1 note).
- Spike: `spikes/xlsx-deferred-row-moves/` (public API only, its own workspace) and the existing
  `journal::tests::measure::structural_ops_cost` with `OOXML_PHASES=1`. Figures in "Spike results".

## Revision 2

Round 1 found that M1 (moving the derived state) stands on its own, and that every Blocker and
Major sat on one weakness of revision 1's M3: invariant R ("a parsed node's `r` is in source
coordinates, a created node's is current") was to be kept by a list of the code that reads `r`, and
that list could not be closed. `formula_paths` read a stale `r` (B1), C7 copied it through `attrs()`
(B2), the census re-scan read it (M2), and `Package::parsed_part` handed it out (M3). Revision 2
keeps M1 and changes how M2 and M3 keep the invariant:

- **The rule is held by the `Package`, not by the tree, and the package is the barrier** (§3.1).
  Every `&mut` accessor of a part's tree (`xml_part`, `xml_part_with`, `xml_part_mut`) settles a
  pending rule before it returns, and every `&self` accessor (`parsed_part`, `PartView::parsed`)
  returns `None` while one is pending. The only way to a tree with a pending rule is two hidden
  accessors whose call sites are a closed list pinned by a gate test. The set of accessors that
  give out a tree is small and enumerable (a core test lists them, as G1's walk test lists the
  `&mut self` methods); the set of reads of `r` is not. B2's C7, B1's column op, the whole rebuild,
  the table checks and every write reach the tree through a settling accessor.
- **One coordinate system under the rule** (§3.2): while a rule is pending, every `r` under its
  scope, of parsed and created nodes alike, is in the coordinates the tree had when the rule was
  installed (the *base*), and nothing writes an `r` there. Revision 1's eager renumber of created
  nodes at each op is gone (m1).
- **The deferral is the Journal's shadow only** (§1, owner Q2): the public `Workbook` keeps
  renumbering the tree at the op and gains M1. `Workbook::package()` never shows a pending rule (M3).
- **`validate` keeps its walk** (M1): it reads each `r` with today's checks and maps it through the
  rule; the refusals are today's by construction. Revision 1's "the band read from the index" is
  dropped, and with it 0.08 s of the expected gain.
- **The verification forks** (M2): `VERIFY_ROW_SHIFT` and `VERIFY_DEFERRED_ROWS` compare against a
  settled `Package::fork`, never settling the live tree.
- **The save settles first** (M4, Q3): the spike's new section D measured the writer through
  `render_preserved_tag` and the attribute spellings; renumbering inside the writer saves too little
  to carry a writer branch and a rebase branch in the core now (S5).

The table "Round 1 findings and revision 2" at the end maps each finding to the section that answers
it.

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
| 11 | `truncate` across a structural op, `recover` | structural ops are not eligible for the fast path (`truncate.rs` `is_id_op`); the log is replayed from the commit mark, every structural op again | per logged structural op |

Steps 1, 7 and 8 are *positional bookkeeping*: they move numbers (`row/@r`, `c/@r`, census `at`,
index rows) by the same shift, and re-read what the op itself just wrote. Steps 3–6 decide *what
the file says*: a formula `K10 = A10*2` becomes `K11 = A11*2` after `insert_rows(5, 1)`; that text
is in the file and has to change, and its refusals (`ShiftOffSheet`, `UnrewritableReference`,
`ArrayFormulaSplit`, `StructureBlocked`, …) are the op's. They stay eager (§1).

### Where the time goes

See "Spike results" S1: at 100,000 rows the op is about 1.33 s, of which the rebuild (step 8) is
0.46–0.47 s, the apply (step 7, mostly `renumber`) 0.34–0.38 s and `validate` 0.09–0.10 s, so
**about two thirds of the op is positional bookkeeping**; `plan_formulas` (0.19–0.22 s), the
features (0.08–0.11 s) and the strip plan (0.08–0.10 s) are the rest. A session that makes `k` row
ops pays all of it `k` times, and a truncate or recover across them pays it again per op.


The same rows are also renumbered and re-read by the save (step 10): the Journal's save after one
logged row op takes about 1.11 s, of which `serialize` is 0.43–0.46 s (the moved rows are dirty).

### What already is a shift

The Journal's id vectors (`AxisVec`, `journal/ids.rs`) hold row and column ids as runs, and a
structural op moves them with `insert_run`/`delete_run` in the number of runs, not of rows (§5.1,
J2a). The Journal therefore already records a row op as a step map; it is the shadow `Workbook`
that applies it to every row. A3 is about the shadow.

## Spike results

The spike (`spikes/xlsx-deferred-row-moves/`, public API only) and the existing measurement
`structural_ops_cost`, release, the shared 32-thread host, each figure the median of 3 within one
process, each run inside one `tools/heavy.sh` call with `uptime` before and after.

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

So steps 1, 7 and 8 together are **0.85–0.95 s of the 1.20–1.38 s op**; `plan_formulas`, the
features, the dependents and the strip plan, which this ADR keeps eager, are 0.37–0.45 s.

**S2. Renumbering in the tree against a pass over the text** (the spike, section B; the edited sheet
alone, 100,000 rows, 11 cells each, `K{r} = A{r}*2`, 37.0 MiB of XML; load average 11.7 before,
13.8 after). Each path runs in the order of its columns (round 1 n1):

| Path | First step | Second step | Sum |
|---|---|---|---|
| B1 eager (today) | renumber: `set_attr` on every moved `row` and `c` through `lens_mut_at` with preserved spelling, 304.1 ms | `serialize` of the dirty tree (every moved start tag through `render_preserved_tag`), 243.5 ms | **547.6 ms** |
| B2 a text pass | `serialize` of the clean tree (verbatim), 23.6 ms | one pass over the text that rewrites the moved ` r="…"` values, 108.2 ms | **131.9 ms** |

The two texts are byte-equal **on this fixture**, whose every `r` is spelled ` r="…"`. B2 is not
what a writer branch would cost: a writer that renumbers renders each moved start tag, and
`render_preserved_tag` is B1's second column (round 1 M4). S5 measures both.

**S3. Moving the derived state in place** (the spike, section C): 1,100,000 cell positions and
100,000 row entries, each `+1` at or after the band, **0.5 ms** (against the rebuild's 0.44–0.47 s
in S1). It moves integers only; see below.

**S4. Ops in a row** (the spike, section A; the plain fixture, no session writes): one
`insert_rows(5, 1)` 1,395.4 ms, one `delete_rows(5, 1)` 1,372.1 ms (`to_bytes` after: 377.5 and
375.9 ms); **ten `insert_rows(5, 1)` in a row 15,133 ms**, ten times one op: nothing is shared
between consecutive ops today.

**S5. The writer's own cost and the attribute spelling** (the spike, section D, added for round 1
M4; the S2 sheet, and the same sheet with every fourth row and its cells spelled `r='…'` and every
fourth `r = "…"`; 100,000 rows, median of 3 in one process, one `tools/heavy.sh` call; load average
44.9 while queued, 14.5 when the run took the lock, 10.6 after). B re-run in the same call: B1
235.1 + 210.9 = 446.0 ms, B2 21.7 + 92.1 = 113.7 ms.

| Fixture | Eager renumber | `serialize`, moved tags through `render_preserved_tag` | Splice of the value into every moved tag (pass) | Splice, fallback where the spelling is not ` r="…"` (pass) |
|---|---|---|---|---|
| canonical (` r="…"` only) | 247.9 ms | **215.8 ms** | 172.1 ms; bytes equal to eager | 169.6 ms; 0 tags fall back; bytes equal |
| spelled (half the rows `r='…'` or `r = "…"`) | 251.2 ms | **207.2 ms** | 174.9 ms; **599,964 tags differ** from eager | 192.2 ms; 599,964 tags fall back; **bytes equal** |

Read with S2:

- A writer that renumbers while serializing renders every moved start tag; through
  `render_preserved_tag`, which is what keeps today's bytes, that is the dirty `serialize`,
  **0.21–0.22 s**, not B2's 0.13 s. The save after a settle is the same `serialize` plus the settle,
  whose upper bound is the eager renumber (0.24–0.25 s here; the settle writes without a lens path
  search). So renumbering inside the writer would save **at most about 0.25 s per sheet with a
  pending rule per save**, the settle.
- A splice of the new value keeps the source spelling, which `render_preserved_tag` does not: on
  the spelled sheet 599,964 tags differ. Splicing only where the spelling is ` r="…"` (one space,
  double quotes, no entity) and rendering the rest as `render_preserved_tag` does keeps the bytes
  equal on both fixtures. As a text pass it is no faster than the render (170–190 ms against
  210–215 ms); inside the writer it would skip the per-tag attribute parse, which this spike does not
  measure.

**What the spike does not show.** It has no deferred serializer and no `Package` barrier: S2 and S5's
passes run over the serialized text, not inside the core writer, and the settle is bounded by the
eager renumber, not measured. It does not move a census slice (S3 moves integers only); the census
entries of rewritten formulas are re-derived from their text, whose cost is in `plan_formulas`'
order. It does not measure how often a Journal session accesses a sheet's tree between row ops,
which decides how long a rule stays pending (§8). Columns are not measured.

## Decision

### 1. What is deferred, where, and what is not

Deferred, **in the Journal's shadow only**: the **row numbers** of the edited sheet's `sheetData`,
that is `row/@r` and the row part of `c/@r`. The shadow is a private `Workbook` (no public method
hands out it or its `Package`); the Journal sets a field `defer_rows` on it, and `edit_grid` defers
only when that field is set. The public `Workbook::insert_rows`/`delete_rows` keep renumbering the
tree at the op, so `Workbook::package()` never shows a pending rule (round 1 M3; owner Q2).

Moved instead of re-read, **in both** (M1): the positional derived state of the edited sheet
(census positions, the row index, the sheet context).

Eager, as today (the op decides and applies it at `append`):

- the formula texts and `f/@ref` of every sheet, the defined names, the features (merges,
  conditional formats, validations, hyperlinks, `dimension`, `cols`, selections, panes, tables,
  drawings, comments, charts, pivots, `calcChain`), the strip plan and its record
  (`StructuralCalc`), the shared-string count delta, the registries' `Keep`;
- the removal of the deleted rows and cells (a deleted node leaves the tree at the op);
- `GridPlan::validate`'s walk and every refusal. Under a pending rule the walk reads each `r` with
  today's parser and checks, maps it through the rule, and applies the bound and the row/cell
  agreement check to the mapped value (§3.3). The refusals are today's: the same text goes through
  the same checks, and the rule is monotone and keeps a cell's row equal to its row's (round 1 M1).

These are what the file says, and the refusals depend on them. Deferring them would mean deferring
the decision whether the op is allowed, which ADR-0024 §4.5 (validate, then apply) excludes.

Settled first: **any other access to the sheet's tree.** Every `&mut` accessor of the part settles
a pending rule before it returns (§3.1), so a cell write, a column op (`insert_cols`/`delete_cols`
on a sheet whose rows are pending, round 1 B1), C7's `canonicalize_cells` (B2), a table rename, a
read through `xml_part` and a whole rebuild all see current numbers. The deferral therefore lasts
from a row op to the next access of that sheet's tree other than another row op, or to the save
(§8 lists what settles).

Columns (`insert_cols`, `delete_cols`) are not deferred (a later note): they shift the column part of
`c/@r`, `row/@spans` and `cols`, and a column shift changes cell positions inside a row (the index's
per-row cell lists), which the row case does not.

### 2. Three units

| Unit | What changes | Gain at 100,000 rows (S1–S5) |
|---|---|---|
| **M1** positions moved, not re-read (`ooxml-xlsx`) | the rebuild after a row op keeps the edited sheet's census slice, row index and context **moved** by the band instead of scanned and built again (a new mode of the narrowed rebuild, ADR-0024 C6f follow-up 5); the tree is still renumbered at the op. For `Workbook` and the shadow alike | the rebuild's scan and build, about 0.44 s of the op |
| **M2** a pending attribute rule held by the `Package` (`ooxml-core`) | `Package` can hold one pending attribute rule per part; the tree accessors are the barrier (§3.1); `settle_renumber` writes it; `fork` keeps it; the writers never raw-copy such a part. No `XmlDocument`, writer or rebase change | none by itself (no caller) |
| **M3** the shadow's row ops record the rule (`ooxml-xlsx`) | with `defer_rows`, `edit_grid` composes a `RowShift` instead of calling `GridPlan::renumber`; the doors of §3.3; the Journal's save settles; the gate tests | `renumber`, about 0.30 s, per row op not followed by another access to that sheet's tree before the next row op or the save |

M1 is needed by M3 (a rebuild that scans the sheet would read the base numbers) and stands on its
own. M2 has no caller until M3.

### 3. The representation

#### 3.1 The rule in `ooxml-core` (M2): the package is the barrier

`ooxml-core` knows nothing of rows. M2 gives `Package` one generic thing; `XmlDocument` does not
change:

```rust
/// A pending rewrite of one attribute of the elements under one element (ADR-0033 §3.1).
pub trait AttrRenumber: Send + Sync + std::fmt::Debug {
    /// Which attribute of an element at `depth` below the scope (1 = child) is rewritten.
    fn applies(&self, depth: usize, element: &XName) -> Option<QName>;
    /// The new value, or `false` to keep `value`.
    fn rewrite(&self, depth: usize, element: &XName, value: &str, out: &mut String) -> bool;
}

/// A part's tree with its pending rule: the only way to a tree whose rule is pending.
pub struct PendingPart<'a> { pub doc: &'a XmlDocument, pub scope: &'a [usize], pub rule: &'a Arc<dyn AttrRenumber> }
pub struct PendingPartMut<'a> { pub doc: &'a mut XmlDocument, pub scope: &'a [usize], pub rule: &'a Arc<dyn AttrRenumber> }

impl Package {
    #[doc(hidden)] pub fn defer_renumber(&mut self, part: &str, scope: &[usize], rule: Arc<dyn AttrRenumber>) -> Result<()>;
    #[doc(hidden)] pub fn settle_renumber(&mut self, part: &str);
    #[doc(hidden)] pub fn has_pending_renumber(&self, part: &str) -> bool;
    #[doc(hidden)] pub fn pending_part(&self, part: &str) -> Option<PendingPart<'_>>;
    #[doc(hidden)] pub fn pending_part_mut(&mut self, part: &str) -> Option<PendingPartMut<'_>>;
}
```

- **Where it lives.** The rule is a field of the package's entry for the part, next to its
  `PartState::Parsed(XmlDocument)`; `PartState` (public) does not change. `defer_renumber` on a
  part that is not parsed, or with a different scope than a rule already pending, is refused
  (`Err`, before anything changes); with the same scope it replaces the rule (the caller composes,
  §3.2).
- **The barrier.** These are all the ways `Package` gives out a part's tree, and each one is
  decided:

  | Accessor | With a rule pending |
  |---|---|
  | `xml_part`, `xml_part_with`, `xml_part_mut` (`&mut self`) | `settle_renumber` first, then as today: the tree is current |
  | `parsed_part` (`&self`), `PartView::parsed` (ADR-0032 `PartMemo`) | `None` (they cannot settle); documented on both |
  | `pending_part`, `pending_part_mut` (hidden) | the base tree, its scope and its rule |
  | `read_part` (`&self`), and `PartView::read` through it | the bytes of a settled clone (as the writers below) |
  | `parse_part`, `parse_part_with` (`&self`) | unchanged: they parse the part's stored bytes, never the tree |

  A core test lists `Package`'s public methods that return `&XmlDocument`, `&mut XmlDocument`, a
  `PartView` or a `PendingPart*` (by the same source walk as G1's test of the `&mut self` methods)
  and requires each to be in this table, so a new accessor fails the test until it takes the
  barrier. This is what makes the invariant of §3.2 checkable: the reads of `r` cannot be listed
  (round 1 B2 copied it through `attrs()`), the ways to a tree can.
- **Dirty and raw copy.** While a rule is pending, `state(part)` is `Parsed { dirty: true }` and
  `write_to` never raw-copies the part, whatever `XmlDocument::is_dirty()` says (round 1 m7: the
  tree's flags are not touched, so `clean_up` and `replace_element_at` cannot hide the rule).
- **The writers.** `write_to`, `to_bytes` and `read_part` (`&self`) write a part with a pending rule by serializing
  a settled clone of its tree: right by construction, at the cost of a clone. `to_bytes_rebasable`
  declines the rebase of such a part (ADR-0029 R2's decline, which replays from the old Base). The
  Journal's save settles in place before it serializes (§4), so neither branch is on its path; a
  test counter pins both at 0 over the Journal's suite. No writer branch and no rebase branch
  renumber while serializing (owner Q3, S5).
- **`settle_renumber`** walks the scope's elements at the depths the rule names directly (no lens
  path search), writes each rewritten value as `set_attr` after `preserve_attribute_spelling` would
  (the nodes become dirty, the start tags are rendered by `render_preserved_tag` at the save, as
  today), and drops the rule. It cannot fail; with no rule it does nothing.
- **`fork`** (and `Clone`) keep the rule (an `Arc`). Moves, detaches and same-part copies
  (`move_in`, `move_in_by`, `detach`) need a `&mut XmlDocument`, which only a settling accessor or
  `pending_part_mut` gives (round 1 m3); no door site of §3.3 moves or copies a node.
- **`has_deferred`** (lazily expanded children): settling expands what it walks (the rows of
  `sheetData` are not deferred today; this is a guard).

#### 3.2 The row shift (M3), and invariant R′

**Invariant R′.** While a rule is pending on a part, every `r` under its scope is in the
coordinates the tree had when the rule was installed (the **base**), whether its node was parsed
or created, and the rule takes base coordinates to current ones. Nothing writes an `r` under the
scope while the rule is pending.

It holds because the only writers of `r` under `sheetData` (cell and row creation, the eager
renumber, C7, `layout.rs`, the column ops) reach the tree through a settling accessor, and the door
sites of §3.3 do not write `r`. A settle writes current numbers into every node and drops the rule,
so the next rule's base is the settled tree. Revision 1 had two coordinate systems (parsed: source,
created: current) and an eager renumber of created nodes at each op; with R′ the nodes written
before the rule are base like the others, and a settle cannot make the next rule shift a node twice
(round 1 m1).

`ooxml-xlsx` implements `AttrRenumber` as `RowShift`: depth 1 `row` → `r`, depth 2 `c` → `r` (the
column letters kept), a sorted list of breakpoints `(base_row, delta)` meaning "a base row at or
after `base_row` moves by `delta`, up to the next breakpoint", and the deleted base rows. A lookup
is a binary search, O(log k) for `k` row ops on that sheet since the rule was installed.

**Composition.** A new op's band is in current coordinates. The op maps its first row back through
the inverse of the current `RowShift` (monotone on the surviving base rows, so the inverse of a
current row is the first surviving base row whose current row is at or after it) and adds **one**
breakpoint: an insert of `n` at current row `at` shifts the base rows from that row by `+n`; a
delete of `n` records the band's base rows as deleted and shifts the base rows after it by `−n`
(round 1 n3).

**Deleted rows.** A deleted row's nodes leave the tree in the same apply closure that composes the
rule, and nothing creates a node under the scope while the rule is pending, so neither the writer
nor `settle_renumber` can meet a deleted base row. A lookup of one is unreachable by construction
(round 1 m2): it panics in debug builds and under `VERIFY_DEFERRED_ROWS` (on in the whole suite);
release keeps the value, and the M3 proptest (§7) includes a delete followed by every access that
could reach it.

A sheet whose census marks it with implicit references (`Census::implicit_references`: a `row` or
`c` without `r`) takes the eager path, as does any sheet the rule cannot cover (a scope other than
the first `sheetData`).

#### 3.3 What the readers see

The derived state is current (M1): the census holds current positions, the row index current row
numbers (with the item positions of the tree), and the contexts are moved. Every read that locates
a cell through the index (`worksheet::locate`) sees the current row. What reads the tree is
classified by the accessor it uses (§3.1), not by the attribute it reads.

**Through `xml_part`, `xml_part_with`, `xml_part_mut`: current, by the barrier.** This is almost
every reader and writer of a worksheet tree, including the ones round 1 found outside revision 1's
table: C7's `canonicalize_cells` (`canonical.rs`, B2), the column ops' `validate`, `xml_row`,
`xml_cell` and `formula_paths` on their own sheet (B1), `table_rename.rs`'s implicit-reference test
(B1), the report location in `sheet_ops/mod.rs` (B1), `check_table_footprint` (m4),
`SheetIndex::build`, `load_context` and the whole rebuild (M2).

**Through `parsed_part` / `PartView::parsed`: `None`.** These sites are 33 in `src/` outside the
tests at the baseline. Each is classified in the M3 gate test (by file and count) as one of:

| Class | Meaning | Sites at the baseline (first pass; the gate fixes the list) |
|---|---|---|
| **W** never a worksheet with a rule | the part is the workbook part, styles, strings or a table part, which never carries a rule | `sheet_ops/mod.rs` (3), `sheet_ops/name_edit.rs`, `sheet_ops/table_rename.rs:62` (table part) |
| **C** content only, moved to `pending_part` | reads counts or values, never `r` or a position derived from it; a `None` here would fall back to the part's stored bytes and count stale content, so these must not keep `parsed_part` | `registry/styles.rs` (3), `registry/strings.rs`, `dynamic.rs`, `edit.rs` (2), `tables.rs:2213`, `journal/commit.rs:387` |
| **S** positional, settles in its `&mut` caller | reads `r` or a position; its caller has `&mut Workbook` and calls `settle_rows(sheet)` first, so the site itself still sees a parsed tree | `workbook.rs:1406` (census rescan: `None` would scan the source text), `workbook/state_diff.rs`, `sheet_ops/grid.rs:824`, `tables/references.rs`, `read_range.rs:588`, `workbook.rs:953,966`, `journal/state.rs`, `journal/commit.rs:138` |
| **P** public `&self` readers of `Worksheet` | `worksheet.rs:713`, `layout.rs` (13), `validation.rs` (3), `range.rs` (2): `expect("worksheet is parsed")` | not reached on the shadow while a rule is pending (the Journal reads through its own `&mut` paths, which settle or use the index); an unclassified reach panics in tests, never reads a stale tree |

`formula_census` and `SheetIndex::build` also `debug_assert!(!pkg.has_pending_renumber(part))`.

**Through `pending_part` / `pending_part_mut`: the base tree and the rule.** The closed list (the
gate test pins it by file and count):

| Door site | Reads / writes | Why it is right |
|---|---|---|
| `GridPlan::validate` on the edited sheet | every `row`/`c` `r`, parsed and checked as today, then mapped | the refusals are today's (§1); the moved rows, formula cells and deleted cells it collects are in current coordinates |
| `formula_paths` on another sheet with a pending rule (B1) | each formula cell's `r`, mapped through that sheet's rule before `edits.remove(&(sheet, at))` | the keys are census positions, current (M1) |
| the apply on the edited sheet: removal of the deleted rows, `apply_formulas`, the strip, `features.finish` | by path; formula text and `v` children of cells, elements outside `sheetData` | none writes an `r` under the scope; the paths come from the validate walk of the same op |
| `edit_grid` recording the shift | `defer_renumber` with the composed `RowShift` | after the last refusal, inside the apply closure (§6) |
| M1's context load without the index | elements outside `sheetData` (merges, tables, `cols`, panes) | not under the scope |

A door site that reads a position under the scope reads `RowShift::current(base)` through the
rule it was handed; a hand mutant per door site (§7) drops the mapping.

**Gate tests.** (1) The core accessor test of §3.1. (2) In `ooxml-xlsx`, a source walk counts the
call sites of `parsed_part`, `PartView::parsed`, `pending_part`, `pending_part_mut` per file in
`src/` outside tests and compares them with the classification above; a new site fails until it is
classified. (3) The debug check round 1 asked for: under `VERIFY_DEFERRED_ROWS`, every `serialize`
of a worksheet checks that a span-less `c`'s row number equals its parent `row`'s output number.

`Workbook::settle_rows(sheet)` is `pkg.settle_renumber(part)`; the derived state stays right (it
was current already). `Workbook::settle_all_rows()` settles every worksheet with a rule.

### 4. The Journal

Nothing in ADR-0024's model of a structural op changes; only its cost does.

- **Epoch.** Every structural op still closes every open snapshot (§4.4). A snapshot is therefore
  never restored across a shift. A restore writes the tree through `xml_part_mut`, which settles,
  so a restored node is current.
- **Ids and step maps.** Unchanged: the id vectors already are runs (§ Context).
- **Replay and `recover`.** They open a shadow from the Base and apply the log again; each row op
  records its shift again. The replayed shadow's output is the same bytes (§6), so oracles 12 and 13
  hold unchanged. A replay is cheaper by M1, and by M3 for row ops with no access of their sheet in
  between.
- **`truncate`.** Its replay path is a replay. Its fast path does not take structural ops
  (`is_id_op`), and this ADR does not change that.
- **Save.** The Journal's save calls `shadow.settle_all_rows()` and then today's
  `to_bytes_rebasable` and rebase (owner Q3 (A)): no rule reaches the writer or the rebase, so
  ADR-0030's chunk reuse, ADR-0032's `PartRev` and the census reuse of `rebase_after_save` see what
  they see today (round 1 n2: the rebase has nothing to drop). A save that the rebase declines or a
  failed save returns `Err` and replays from the old Base (ADR-0029 R2), which drops the shadow and
  its rules.
- **Reads** (`echo`, `read_normalized`, `read_range`, `dimension`, `style_index`): through the
  shadow's index and census (current), and through `xml_part` or class S/C sites of §3.3 for the
  tree.

**The narrowed rebuild (M1).** A row op today does a whole rebuild. M1 adds a mode `Narrow::Rows
{ sheet, band }`: the census slices of the sheets the op did not stage are moved as in C6f follow-up
5; the edited sheet's slice is **moved by the band** (each entry's `at`, `range`, its `by_pos` and
`vm_cells` keys), its entries whose text the op rewrote are re-derived from the new text by the
scan's own per-formula reader, and the deleted entries are removed. A shared formula group whose
anchor text or `ref` changed has **all** its members re-derived, not only the anchor (round 1 m5).
Another sheet the op staged (its formulas or features rewritten) is scanned again as today; it has
no pending rule, because the op reached its tree through `xml_part_mut` (a door site reads it only
in `formula_paths`, which does not stage it differently). The edited sheet's `SheetIndex` is moved
(row numbers by the band; for a delete, the item positions after each removed row lowered by the
rows removed before them); its context is read again without its index (a door site under M3).
The ADR-0032 G3 check of `touched` holds: the edited sheet is staged; M1 separates "staged" from
"read again" for that one sheet.

**The verification (round 1 M2).** `VERIFY_ROW_SHIFT` (tests, on by default; `measuring()` turns it
off) compares the moved state with a whole rebuild of a **`Package::fork`** of the live package,
settled with `settle_all_rows` on the fork; the live tree and its rules are not touched.
`verify_narrow` does the same when a rule is pending. The whole rebuild proper (not narrowed) calls
`settle_all_rows()` at its entry; §8 lists the ops that take it.

### 5. ADR-0032's keys

- **`PartRev`.** Recording a shift is a change of the part: `Package::defer_renumber` is a
  `&mut self` method that draws `Edited(next)` through G1's `Package::changed`. It is the core method
  ADR-0032 §9 item 1 asked this ADR to name; G1's walk test, which enumerates `Package`'s
  `&mut self` methods, must list it, `settle_renumber` and `pending_part_mut`. A part with a pending
  rule is never raw-copied, so ADR-0032's definition (`Original` ⇔ `write_to` raw-copies) gives
  `Edited` while the rule is pending, also for a sheet whose tree has no other edit. A settle draws
  another number (the bytes do not change; a spurious bump, ADR-0032 §2). After the save the part is
  `Original` under the new `ArchiveId`, as for any re-rendered tree.
- **`SourceId`** and the text memo (G2). The memo's values (the largest `s`, `numFmtId` and
  `dxfId`, the `t="s"` count) do not depend on `r` (ADR-0032 §9 item 2). Its delta walk over the
  edited tree reaches the tree through `pending_part` (class C of §3.3) or after a settle; either way
  it reads no `r`. A memo that depends on positions must key on `PartRev`; none exists today.
- **`PartMemo`.** `PartView::parsed` is `None` while a rule is pending and `PartView::read` gives
  the settled bytes (§3.1), so a memo closure never sees a base tree. No `ooxml-xlsx` closure calls
  `parsed()` at the baseline; the gate test of §3.3 counts it with the other accessors.

### 6. Correctness

The output must be the bytes the eager path writes today: the same op on the same workbook, saved,
gives the same file. This is what keeps oracles 12 and 13, the sequential comparison and the 16
output pairs of the 2026-12-17 note unchanged. It holds when:

1. **Same values.** For every `row` and `c` under the first `sheetData`, the rule takes its base
   number to the number the eager `renumber` would have set after the same ops (invariant R′).
   Checked by `VERIFY_DEFERRED_ROWS` (tests, on by default): after every op, a `fork` is settled and
   serialized, and compared with the eager path's serialization of a clone that ran the same ops
   eagerly (`defer_rows` off); the live package is not touched.
2. **Same rendering.** The save settles and then runs today's writer: a settled start tag is
   `set_attr` with preserved spelling, which is what the eager path does. Nothing new renders a
   start tag, so the attribute spelling question of round 1 M4 does not arise (S5 shows what it
   would take).
3. **Order.** The rule is strictly increasing on the surviving base rows, so `sheetData` stays in
   ascending row order, which the index and Excel require. Checked by the proptest of §7.
4. **No stale reader.** By the barrier (§3.1) and the closed door list (§3.3), with their gate
   tests.
5. **One rule per save.** The save settles every rule; a second save after a rebase writes the same
   bytes (mutant `RuleKeptAfterSave`).

**Errors and locality (ADR-0001).**

- **`Err` ⇒ byte-identical.** All of the op's refusals stay before `apply_registry_edit`, as today.
  The rule is recorded inside the apply closure, after the last refusal; a fault there poisons the
  workbook and the Journal recovers by replay (ADR-0024 §4.5, unchanged). `defer_renumber`'s own
  refusal (not parsed, or another scope) is a programming error the closure never reaches (one
  scope per sheet, a sheet is parsed at open). `settle_renumber` cannot fail. No new refusal; the
  existing "refusal ⇒ unchanged bytes" tests of the row ops (and the Journal's `Op` refusal tests)
  run with `defer_rows` on, and M3 adds the main-against-M3 comparison of the `Error` value for the
  refusal fixtures plus `r=" 7"`, rows out of order and `r="1048577"` (round 1 M1).
- **A refusal after a settle (round 1 m4).** An op that reaches the tree through `xml_part_mut` and
  then refuses has settled the rule. The bytes do not change (a settle is output-neutral), `state`
  stays `Parsed { dirty: true }` (a pending part already reports dirty), and only `PartRev` moves.
  The Journal's fast path compares `state` and the dirty flags of the snapshot's nodes; the settle
  writes `r` of rows, which the snapshot does not hold (structural ops close every snapshot, and a
  snapshot of a cell write is taken after the settle that write caused). So the comparison is not
  affected; M3 adds a test "row op, refused cell write, truncate" through the fast path.
- **T1.** A part with no rule is written as today. M2 adds a T1 case: a rule that rewrites nothing,
  installed and saved, writes the input bytes.
- **T1b.** The re-parse of a saved output equals the settled tree (M2's oracle: random trees with
  random rules; `settle_renumber` then `serialize` against the settled clone `write_to` makes;
  byte-equal).
- **T2.** The diff of a save after a row op is what the eager path changes: the moved rows' and
  cells' `r` values, the rewritten formula texts and features, `dimension`. Since the bytes are equal
  (1–2), T2 holds as it does today.

### 7. Tests and hand mutants

| Unit | Tests | Hand mutants (each a switch with a named killing test) |
|---|---|---|
| M1 | `VERIFY_ROW_SHIFT` on in the whole suite; `journal/tests/read_counts.rs` gains a row-op phase whose census scans and row-index builds of the edited sheet drop to 0 (pinned lower); the structural oracles (12s, 13s) at 2,000 cases in release; shared groups whose anchor moves across the band | the moved census keeps one entry's old `at` (`ShiftSkipsOne`); a deleted row's item positions not lowered (`IndexItemsKept`); a rewritten formula's entry not re-derived (`CensusTextKept`); a shared group's members not re-derived when only its anchor changed (`SharedMembersKept`) |
| M2 | the accessor test of §3.1; the random-tree oracle of §6; T1 and T1b cases; G1's walk test lists the new `&mut self` methods; a part with a pending rule is `Edited` and never raw-copied; `fork` keeps the rule; `write_to` with a rule writes the settled bytes; `to_bytes_rebasable` declines such a part | `xml_part_mut` does not settle (`BarrierOpen`); `parsed_part` returns the base tree (`ParsedLeaks`); the raw copy ignores the rule (`RawCopyPending`); `fork` drops the rule; `settle_renumber` keeps the rule (`RuleKeptAfterSettle`: a second settle shifts again) |
| M3 | `VERIFY_DEFERRED_ROWS` on in the whole suite; a proptest of Journal sequences (row inserts and deletes at random places on two sheets; between them cell writes, content clears, column ops, table renames, reads, saves; sheets with formulas reading each other, merges, a table) against the same sequence with `defer_rows` off, byte-equal after each save; round 1's B1 sequence as a named test (three formulas on A, `A.insert_rows(1, 1)`, `Sheet2.insert_rows(1, 1)`, save); round 1's B2 sequence (row op, clear a moved cell, save); the gate tests of §3.3; the refusal comparison of §6; `read_counts` unchanged or lower; oracles 12, 12s, 13, 13s at 2,000 cases in release | `formula_paths` reads the base `r` of another sheet (`PathsReadBase`, killed by the B1 test); `validate` does not map (`ValidateReadsBase`); the composition takes the band in base coordinates (`BandNotMapped`: two inserts at different places); a class S site skips its settle (`CensusScansBase`: the census rescan of a pending sheet); the save does not settle (`SaveUnsettled`: killed by the `write_to` counter and the bytes); the verification settles the live tree (`VerifySettlesLive`: a counter of live settles in a "row op, row op, save" test stays at 1, the save's); a sheet with implicit references taking the deferred path |

### 8. Cost

From S1–S5 (100,000 rows):

- **The op.** M1 removes the rebuild's census scan and context load of the edited sheet, about
  0.44 s. M3 removes `renumber`, about 0.30 s. `validate`'s walk (0.08–0.10 s) stays. The op would
  go from about 1.2–1.35 s to about 0.5–0.6 s, the part left being the walk, `plan_formulas`, the
  features, the dependents and the strip plan.
- **The settle.** Each pending period ends with one settle of the sheet: at the save, or at the
  first access of the sheet's tree through a settling accessor. A settle writes the moved values
  directly (no lens path search); its cost is at most today's `renumber` (0.30 s), and the save that
  follows serializes the dirty rows as today (S5: 0.24 s through `render_preserved_tag`).
- **What settles** (the deferral ends): a cell write, clear or style change on that sheet; C7 and the
  other commit canonicalizations of that sheet; a column op on it; a table rename or any op whose
  validation reads that sheet's tree; a `read_range` or echo that reads the tree through
  `xml_part`; a whole rebuild (`Workbook::rebuild`, the sheet add, delete, rename, move and copy ops
  through `rebuild_keeping` without a narrowing, `edit.rs`'s registry edits without a `Narrow`,
  `journal/commit.rs`'s rebuild, `truncate`'s replay path); the save.
- **So**, `k` row ops on a sheet in a row followed by the save pay one renumber instead of `k`;
  "row op, write to that sheet, row op, write" pays one renumber per op as today and keeps M1's
  gain. A replay or `recover` likewise per stretch of the log.

### 9. Units, order and acceptance

| Unit | Scope | Acceptance |
|---|---|---|
| **M1** | `ooxml-xlsx`: `Narrow::Rows`, the census and index moves, shared groups re-derived, `VERIFY_ROW_SHIFT` (against a fork once M3 lands); the tree still renumbered at the op | §7's M1 row; `measure::structural_ops_cost` (`insert_rows`, `delete_rows`, 100,000 rows, `OOXML_PHASES=1`, median of 3, `uptime` before and after) before and after; output hashes of the 16 pairs equal main's; no public API change |
| **M2** | `ooxml-core`: `AttrRenumber`, the `Package` rule, `defer_renumber`, `settle_renumber`, `has_pending_renumber`, `pending_part`, `pending_part_mut` (all `#[doc(hidden)]`), the barrier on the accessors, the writers' settled-clone branch and the rebase decline, `fork` | §7's M2 row; docx and pptx output unchanged (the python-pptx oracle job, since core is touched); a `wasm32-unknown-unknown` build; core `serialize`, `to_bytes` and `save_fixed_cost` with no rule within noise; the doc change of `parsed_part` and `PartView::parsed` recorded in this ADR's notes |
| **M3** | `ooxml-xlsx`: `RowShift`, `defer_rows` on the Journal's shadow, `edit_grid` records the rule, the door sites, the class C and S changes, `settle_rows`, `settle_all_rows`, the Journal's save settles, the gate tests | §7's M3 row; the same measurements as M1 plus the Journal's append of ten row ops in a row, and the save after one and after ten; output hashes equal main's |

Order: M1 after ADR-0032 G3 (both change the narrowed rebuild and its `touched` check); M2 after
M1 has landed and been measured (owner Q1); M3 after M1, M2 and G2 (G2 changes the save's memo walk,
whose class of §3.3 M3 fixes). Each unit records in ADR-0024's notes (M1, M3) or this ADR's notes
(M2) what it changed, with the measurements.

## Alternatives considered

- **Keep the eager path and tune it further** (status quo). The 2026-12-16 and 2026-12-17 notes
  already removed the linear searches; what is left is proportional to the sheet by construction.
- **M1 only.** Moves the derived state and keeps the tree renumbered at the op: about a third of the
  op, no core change, the save unchanged. It is the first unit either way (owner Q1).
- **Revision 1's rule on `XmlDocument`, kept by a list of the readers of `r`.** Round 1 showed the
  list cannot be closed (`attrs()` copies, `formula_paths` on another sheet, the census rescan,
  `parsed_part`). Replaced by the barrier on the accessors, whose list can be closed.
- **Virtual `r`: the read API applies the rule** (`RawNode::attr` returns the current value). It
  would hide the base values from every reader, but a `RawNode` does not know its depth or its
  document, and threading them through every lens read costs every read of every format. Rejected.
- **A per-node "renumbered" flag.** It would let a created node be written before or after a shift
  without a settle, but adds a bit to every `RawNode` (72 bytes today, asserted) for the session's
  few written rows. Rejected; R′ needs no flag.
- **Defer in the public `Workbook` too** (owner Q2 (B)). `Workbook::package().parsed_part()` would
  return `None` for a sheet with a pending rule, a visible change of a public API, and the public
  `Worksheet` readers (class P, 20 sites with `expect`) would have to settle (`&self`: they cannot)
  or move to the doors. Kept for a later note if the public `Workbook` needs it.
- **Renumber while serializing** (owner Q3 (B), revision 1's choice). The writer and the rebase would
  apply the rule; S5 measures what it saves (below) and what it costs in byte compatibility (a
  splice of the value is not what `render_preserved_tag` writes for `r='…'` or `r = "…"`).
- **Defer the formula texts too** (store them relative, R1C1-like, and render at the save). It would
  remove `plan_formulas`, but the text is what the file says and what the refusals and the dependents
  are computed from. Rejected.
- **Let writes to existing cells pass the barrier** (a door for a cell write that changes no `r`).
  It would keep the deferral across "row op, write, row op", but a write that creates a cell or row
  in an inserted band has no base coordinate. Left for a later note, after M3's measurements.
- **Columns in the same units.** Possible with the same rule (depth 2 `c/@r`'s column part, depth 1
  `row/@spans`), but the index's per-row cell lists move too and `cols` is a feature. Kept apart.

## Consequences

- A row op's cost on the Journal's shadow is in the formulas and features it rewrites and one walk
  of the sheet, not in the rows it moves; a stretch of `k` row ops, and its replay, pays one renumber.
- The public `Workbook`'s row op gains M1 (the rebuild) only.
- `ooxml-core` gains a hidden, format-agnostic attribute rule on `Package`, and its tree accessors
  become a barrier: `parsed_part` and `PartView::parsed` return `None` for a part with a pending rule
  (only the Journal's shadow ever has one). docx and pptx do not use it and their output does not
  change. No writer or rebase branch.
- The ways to a worksheet tree in `ooxml-xlsx` are classified and pinned by count.
- Output bytes do not change.
- `truncate` across a row op still replays (cheaper per op); a fast path for it is not part of this
  ADR.

## Open questions for the owner

Revision 2 replaces revision 1's five questions. ★ = recommended.

1. **Scope and order of the units.**
   (A) ★ **M1 first, alone.** Accept the design now; implement M1 (no core change, about 0.44 s of a
   1.2–1.35 s row op, for the public `Workbook` and the Journal alike) and measure it; start M2 and
   M3 only after M1 has merged, with its numbers in ADR-0024's notes.
   (B) M1, M2 and M3 in sequence, without waiting for M1's numbers.
   (C) M1 only; drop M2 and M3 (no core change at all; the tree is still renumbered at every op).
   Recommended: (A). M1 is the part round 1 found sound and independent; M3's gain (about 0.30 s
   per row op) depends on how long a rule stays pending in real sessions (§8), which M1's
   measurements of the Journal can show first.
2. **Where a pending shift may exist.**
   (A) ★ **The Journal's shadow only.** The public `Workbook` keeps renumbering the tree at the op
   (it gains M1); `Workbook::package()` never shows a pending rule, and no public API changes
   behaviour.
   (B) The public `Workbook` too. `Workbook::package().parsed_part()` returns `None` for a sheet
   with a pending rule (a visible behaviour change), and the 20 public `Worksheet` readers that
   `expect` a parsed tree must move to the doors or settle.
   Recommended: (A).
3. **The save of a sheet with a pending shift** (from S5).
   (A) ★ **Settle, then today's writer and rebase.** No writer or rebase branch in `ooxml-core`;
   the bytes are today's by construction; the save pays the settle, at most about 0.25 s per
   100,000-row sheet with a pending rule.
   (B) Renumber while serializing. The writer and the rebase apply the rule, splicing the value
   where the spelling is ` r="…"` and rendering through `render_preserved_tag` otherwise (S5: bytes
   equal on both fixtures). Saves at most the settle per pending sheet per save, and adds a writer
   branch, a rebase record kind and a spelling oracle to the core.
   Recommended: (A); (B) as a later note if the save after row ops is measured to matter.
4. **Order with ADR-0032 G2 and G3.**
   (A) ★ M1 after G3 (both change the narrowed rebuild and its `touched` check); M2 after M1 is
   measured; M3 after M1, M2 and G2 (§9).
   (B) M1 now, in parallel with G2 and G3; the second to land merges the first.
   Recommended: (A).
5. **Implementer.** CLAUDE.md's exception (ADR-0024's implementation by a Claude Sonnet subagent)
   covers the Journal's code in `ooxml-xlsx`; it does not reach `ooxml-core`, which M2 changes.
   (A) ★ M1 and M3 by a Claude Sonnet subagent under the ADR-0024 exception (they change the
   Journal's shadow and the narrowed rebuild); **M2 by Codex**, as CLAUDE.md's default for code
   outside the exception.
   (B) All three by Codex.
   (C) All three by a Claude subagent: the owner extends the ADR-0024 exception to M2 explicitly.
   Recommended: (A).

## Round 1 findings and revision 2

| ID | Finding | Revision 2 |
|---|---|---|
| B1 | `formula_paths` on another sheet reads the base `r`; column ops, `table_rename.rs`, the report location read it too | `formula_paths` on a sheet with a pending rule is a door site that maps each `r` (§3.3); the column ops, the table rename and the report reach the tree through a settling accessor (§1, §3.3); the round 1 sequence is a named test, mutant `PathsReadBase` (§7) |
| B2 | C7's `canonicalize_cells` copies the base `r` through `attrs()` into a created node | C7 reaches the tree through `xml_part_mut`, which settles (§3.1); the class of readers is decided by accessor, not by grep of `attr("r")`; the debug check of span-less `c` against its `row` and the "row op, clear, save" test (§3.3, §7) |
| M1 | `validate` from the index does not refuse what the walk refuses | `validate` keeps its walk, maps after today's checks (§1, §3.3); the `Error` comparison with main for the refusal fixtures plus `r=" 7"`, rows out of order, `r="1048577"` (§6); the gain is lowered by 0.08 s (§8) |
| M2 | the census rescan reads the tree; the verification would settle the live tree | the census rescan is class S (settles in its caller) and asserts no rule; the whole rebuild settles at entry, listed in §8; `VERIFY_ROW_SHIFT` and `VERIFY_DEFERRED_ROWS` settle a `fork` (§4, §6); mutant `VerifySettlesLive` (§7) |
| M3 | `Workbook::package().parsed_part()` hands out base `r` | the deferral is the Journal's shadow only, so the public package never has a rule (§1, owner Q2); and `parsed_part` returns `None` for a part with a pending rule (§3.1) |
| M4 | the writer's cost is B1's `serialize`, not B2; a splice breaks the bytes of `r='…'` | spike section D (S5): the cost through `render_preserved_tag`, the splice's byte mismatch on `r='…'`/` r = "…"` and the fallback that keeps the bytes; the save settles first (owner Q3), no writer or rebase branch (§3.1, §4, §8) |
| m1 | created nodes before the first rule | invariant R′: base coordinates for every node under the scope (§3.2) |
| m2 | a deleted row's lookup returns the value in release | unreachable by construction (same closure, nothing created while pending); panics under debug and `VERIFY_DEFERRED_ROWS` (§3.2) |
| m3 | `move_in`/`move_in_by` keep spans | a move needs `&mut XmlDocument`, which only a settling accessor or a door gives; no door site moves (§3.1) |
| m4 | a settle on a refusing path moves `PartRev` and the dirty flags | §6 "a refusal after a settle", and a test through `truncate`'s fast path |
| m5 | shared formula members after an anchor change | all members of a group whose anchor text or `ref` changed are re-derived; mutant `SharedMembersKept` (§4, §7) |
| m6 | Q5 and the ADR-0024 exception | Q5 now splits M2 (core) from M1 and M3 |
| m7 | `is_dirty()` can lose the rule; `subtree_dirty()` callers | the rule is on `Package`, which reports `dirty: true` and never raw-copies; `XmlDocument` flags are not involved; `state_diff.rs`'s `subtree_dirty()` is a class S site (§3.1, §3.3) |
| n1 | S2's columns | S2's table rewritten in run order |
| n2 | the rebase's settle order | the save settles before the writer; the rebase has nothing to drop (§4) |
| n3 | "at most two breakpoints" | one breakpoint per op, plus the deleted rows for a delete (§3.2) |

## Appendix A. Running the spike

```sh
cd spikes/xlsx-deferred-row-moves
../../tools/heavy.sh cargo run --release -- 100000 3        # all sections: rows, runs
../../tools/heavy.sh cargo run --release -- 100000 3 BD     # only sections B and D
```

Section A uses `Workbook::from_bytes`, `Worksheet::insert_rows` / `delete_rows` and `to_bytes`;
sections B and D parse the sheet with `XmlDocument::parse` and renumber with
`lens_mut_at::<sml::Row>` / `<sml::Cell>`, `preserve_attribute_spelling` and `set_attr`, as
`GridPlan::renumber` does; section D's passes go over the clean `serialize`; section C is plain
vectors. S1 is `cargo test -p ooxml-xlsx --release --all-features --lib
journal::tests::measure::structural_ops_cost -- --ignored --nocapture` with the variables named
there.
