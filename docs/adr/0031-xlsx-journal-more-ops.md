# ADR-0031 — xlsx Journal: defined names, print references, tab colour, table renames and `copy_sheet` as Journal ops

- Status: **Accepted** (revision 3, 2026-12-18)
- Review: [round 1](0031-opus-review-round1.md) found two Blockers and one Major, fixed in
  revision 2; [round 2](0031-opus-review-round2.md) found one Major, fixed in revision 3;
  [round 3](0031-opus-review-round3.md) converged. Its Minor m1 is taken up in §6.2 step 1
  (read the entries with `structural_inputs(…, Some(seq))`, which cannot fail).
- Date: 2026-12-17
- Repository baseline: `8f159641` (main after PR #620). Open ADR PRs: #196 (ADR-0025), #621
  (ADR-0030); this ADR takes the next free number.
- Owner decision this ADR starts from (2026-12-17, **D1**): the Journal takes more operations.
  The candidates named were the defined-name setters (`set_defined_name` and its family), the
  table renames (`rename_table`, `rename_table_column`), `set_tab_color`,
  `set_print_references` and `copy_sheet` (not a Journal op today; 7.7 s on a `Workbook` at
  100,000 rows).
- Depends on [ADR-0024](0024-xlsx-edit-journal.md): §3.2 (shadow, replay), §4.1 (part A, part B
  P3/P4/P5), §4.2 (`StructuralCalc`), §4.4 (snapshots, epochs, the changed set, carried marks),
  §4.5 (validation, atomicity), §5.1 (ids), §6.1 (echo), §7.1 (R1–R4), §7.2 (C5, C7), §9.3,
  §10.3, and the post-acceptance notes C3c, J2a, J2b, J2c, J2d, J3a, J3d, C6f follow-ups 5–7,
  C6i, C6j and "the save after a delete takes the tab-only sheet as edited".
  [ADR-0009](0009-xlsx-phase3-sheet-operations.md) §9 and its notes #597, #602 and #397 (names,
  print references). [ADR-0018](0018-xlsx-phase7-structural-edits.md) §4–§6 and the P7c and P7d
  notes (table renames, `copy_sheet`). [ADR-0029](0029-xlsx-journal-drop-reopen.md) (Accepted):
  a save the rebase cannot vouch for takes the full rebuild (its outcome 2). ADR-0030 (PR #621,
  Accepted on its branch) changes the cost of deflating a re-rendered sheet, which matters for
  the save after a `copy_sheet` (§8).
  [ADR-0001](0001-lossless-round-trip-architecture.md): `Err` ⇒ byte-identical, locality.
- Spike: an uncommitted patch on the baseline (phase timers and two test functions; Appendix A).
  The figures are in "Spike results".

## Context

### Two surfaces

"The Journal takes an op" means two things in the code, and this ADR touches both:

1. **The op set** (`journal/op.rs`, `OpKind`): what `Journal::append` validates on the shadow,
   logs, replays, truncates and commits. Oracles 1, 3, 7, 11–14 generate from it. It holds
   ADR-0024 §4.1 part A: the cell content and style calls (`CellCall`), `write_cells`, row and
   column properties, the barrier calls (`BarrierCall`), the four row and column ops, the
   splice and the sheet ops (`SheetCall`: add, add chart sheet, delete in three modes, rename,
   move).
2. **The public `Journal`** (`journal/public.rs`, ADR-0023 U8a), which the Python binding
   wraps. It exposes reads, `write_cells`, `write_changed_cells`, `clear_range`, the four sheet
   ops and the four row and column ops. Every other op of the set is crate-private (the oracles
   and future adapters use it).

### The `Workbook` edit APIs the Journal does not take

From the code at the baseline (`pub fn …(&mut self…)` of `Workbook`, `Worksheet` and `CellMut`
outside tests, against `OpKind`). "Refused" means `append` returns `JournalUnsupported` with the
reason in `op::UNSUPPORTED`; "no op" means `OpKind` cannot express the call, so no caller can
reach it through the Journal at all.

| Group | APIs | Today | Reason (source) |
|---|---|---|---|
| **Candidates of D1** | `set_defined_name`, `set_defined_names`, `set_global_defined_name`, `set_global_defined_names` | no op | §4.1 part B **P5** ("add, change or remove a defined name: a new ADR"). The setters and their structural record (ADR-0009 notes #597, #602) landed since |
| | `Worksheet::set_print_references` | no op | a sheet-local `_xlnm.Print_Area`/`_xlnm.Print_Titles` name, so P5 too; not named in ADR-0024 |
| | `set_tab_color`, `set_tab_color_attributes` | no op | not in §4.1; no note decides it. C6f follow-up 7 (*Not done*): "would take the identity map unchanged" |
| | `rename_table`, `rename_table_column` | no op | §4.1 part B **P4** ("ADR-0018 §5–§6"; P7c has landed). Code: they call `invalidate` but record no `StructuralCalc` (C3c (a): "Table renames call the same `invalidate` and record nothing") |
| | `copy_sheet` | no op | §4.1 part B **P3** ("ADR-0018 §4 (P7d)"; P7d has landed, #275/#276). Code: it draws random GUIDs (`threads::guid`) and drops the copy's own strips from its record (S2) |
| Refused, with a reason | `set_calc_policy` | refused | the shadow's policy is the Journal's (R3) |
| | `add_comment`, `reply` | refused | a random comment id and a clock timestamp: a replay would not rebuild the same bytes |
| | `protect_sheet`/`protect_workbook` with a SHA-512 password and no salt | refused | an OS salt: a replay would differ |
| | `set_table_column_total` | refused | its targets need the table's range (not in J1c2) |
| | `append_table_rows`, `insert_table_rows`, `remove_table_rows`, `append_table_column`, `insert_table_column`, `remove_table_columns`, `replace_table_columns` | refused | they move cells below or right of the table (owner decision, J2) |
| | `set_formula_with_result`, `set_array_formula_with_result`, `CellWrite::FormulaWithResult` | refused | they supply a cache (J1 owner decision 1; §4.1 P7, not planned) |
| Part B, no API | move or copy cells, cut and paste | — | §4.1 **P6**: a new ADR (the reference semantics of a move) |
| Refused by the sequential API | `add_worksheet`, `add_worksheet_with_name` | refused on every opened file | ADR-0001 R2-B1; `SheetCall::AddWorksheet` exists only so the refusal is the sequential one |
| No op, no decision recorded | `CellMut::set_alignment`, `set_protection`, `set_rich_text`, `set_array_formula`; `Worksheet::set_shared_formula`, `set_shared_formula_master`, `set_shared_formula_member`, `clear_shared_formula_row`, `clear_static_array_row`, `prune_empty_cells`, `write_number`, `write_string`, `write_string_inline`, `write_formula` | no op | not in §4.1 part A; no note |
| | row and column styles and clears: `set_row_style_index`, `set_column_style_index`, `clear_row_style_index`, `clear_row_height`, `clear_column_width`, `set_outline_level`, `set_default_dimension`, `set_default_row_descent` | no op | not in §4.1 (the row/column property class has height, hidden, outline only) |
| | page and view: `set_header_footer`, `update_header_footer`, `set_margins`, `set_page_setup`, `set_printer_settings`, `set_print_options`, `set_outline_summary`, `set_ignore_numbers_stored_as_text`, `set_workbook_views`, `reset_sheet_views`, `set_view_cells`, `split_panes_at`, `set_theme_xml`, `reset_theme` | no op | not in §4.1 (the barrier class names panes, view selection, zoom, display, gridlines, right-to-left only) |
| | ranges: `merge_preserving_covered_values`, `unmerge_intersecting`, `reset_merge_follower_styles`, `replace_sheet_protection`, `set_hyperlink_tooltip`, `remove_cell_hyperlinks`, `remove_cell_hyperlinks_at`, `remove_validation_at` | no op | not in §4.1 |
| | conditional formats: `add_extended_icon_rule`, `attach_extended_data_bar`, `remove_conditional_format`, `remove_conditional_format_blocks`, `remove_selected_conditional_formats`, `remove_standalone_conditional_formats` | no op | not in §4.1 (the barrier class has the three `add_*` modes only) |
| | notes: `add_legacy_notes`, `replace_legacy_notes`, `set_note_model`, `set_note_runs` | no op | not in §4.1 |
| | objects: `insert_chart`, `refresh_chart_caches`, `set_background_image`, `remove_background_image`, `replace_image_part` | no op | not in §4.1 |
| | tables: `patch_table_column_style`, `patch_table_column_styles`, `remove_table_tail_columns`, `remove_table_tail_rows`, `set_table_filter_buttons` | no op | not in §4.1 |
| | package: `remove_vba_project`, `add_custom_properties`, `set_app_text_property`, `set_core_text_property`, `set_full_calc_on_load`, `set_template_workbook_type`, `prune_empty_template_shared_strings` | no op | not in §4.1 |
| | style registration without a cell: `register_font_style`, `register_fill_style`, `register_border_style`, `register_alignment_style`, `register_protection_style`, `register_number_format_style`, `register_streaming_style` | no op | not in §4.1; an `xf` no cell references is a session item R4 drops, and its index is a session index (F12) |

Most of the "no op" rows are APIs the Wasm compatibility layers (ADR-0021/0022) use on a plain
`Workbook`. This ADR decides the five rows of D1 and leaves every other row as it is (§1).

### What is special about the five

Each candidate is one sequential call that already validates, applies and (except the table
renames) records its strips under `CalcPolicy::Deferred`. What keeps each out of the Journal is
not the call but how it meets the Journal's rules:

- **Names and print references** change what a formula means without changing its text. That is
  the property that made every sheet op close every open snapshot (ADR-0024 §4.4, review round
  9 M1). A sheet-local name is scoped by `localSheetId`, a sheet **position**, which a later
  `move_sheet` changes.
- **Tab colour** stages one worksheet part and changes nothing a formula, cell or derived index
  reads. It is the easy case.
- **Table renames** rewrite formula text across the workbook, like `rename_sheet`, and record no
  `StructuralCalc`, so under `Deferred` the strips the sequential call makes (`Everything`
  formulas, and for a column rename with a header write the header's dependents, P7c) are lost.
  `rename_table_column` also writes a cell (the header).
- **`copy_sheet`** creates a sheet whose content is the source's **current** state (P7d), draws
  random GUIDs, drops the copy's own strips from its record, and costs 7–9 s at 100,000 rows.

## Spike results

All runs: release, `--all-features`, through `tools/heavy.sh`, on the shared 32-thread host; load
averages are given with each run. Fixture: `fixtures::large_workbook(100_000)` (one sheet of
100,000 rows × 10 numbers plus `K = A*2` with cached values, 37 MiB of sheet XML), the §7.3
fixture of ADR-0024. "Session" means 2,000 sequential writes first (`measure::ops`), as in
`measure::structural_ops_cost`. Times are medians of 3 unless stated.

### S1. `copy_sheet` at 100,000 rows, by phase

Two runs (`spike_copy_sheet_cost`), each three copies of `Sheet1` to position 1 on a fresh
`Workbook` per copy; load average 9.3 → 7.0 over the first run and 6.8 → 6.1 over the second
(which also ran S2 and S3).

| | no session | after the session |
|---|---|---|
| `copy_sheet`, run 1 (ms, three copies) | 9,017 / 7,501 / 7,398 | 6,855 / 6,920 / 6,868 |
| `copy_sheet`, run 2 | 9,220 / 7,612 / 7,581 | 6,966 / 7,013 / 6,970 |
| `to_bytes` right after the copy | 716 / 719 | 1,377 / 1,390 |
| `to_bytes` of the same workbook without the copy | 0.6 (nothing edited) | 663 / 675 |

The owner's 7.7 s is reproduced (the first copy of each run pays a cold cache). The phases
(run 2, the two warm copies of each column; ms):

| Phase | no session | after the session |
|---|---|---|
| `fork` (clone of the package and the derived state) | 126–131 | 127–130 |
| the part loop, worksheet: inflate (`read_part`) | 50–55 | 6 (the parsed tree's source) |
| — parse the source sheet (37 MiB) | 611 | 593–605 |
| — `guards::markup`, relationship ids | 56–57 | 55–63 |
| — `Identities::apply` (`xr:uid`, `codeName`, `tabSelected`) | 44–46 | 47–55 |
| — **`References::apply`** (formula retargeting walk) | **1,694–1,697** | **1,688–1,789** |
| — `Patches::apply` | 3 | 3 |
| — **parse the patched copy again** | 605–634 | 599–624 |
| — `registry::scan_sheet` of the copy (`t="s"` count) | 404–414 | 416–430 |
| stage the preview plan and the local names | 122–131 | 115–116 |
| `formerly_everything` | 55–58 | 0 |
| the preview apply (`shadow.pkg.apply(preview)`) | ≈ 300–400 | ≈ 300–400 |
| **the fork's whole `rebuild`** (census of both 100k sheets, first visible context) | 1,376–1,381 | 935–944 |
| seeds | 49–54 | 50–53 |
| `invalidate` (the copy's whole rectangle as a seed) | 550–555 | 530–551 |
| `stage_shared_string_count` (scans every census sheet when `sst/@count` moves) | 0 | 423–425 |
| stage the live plan | 237–289 | 217–221 |
| **`finish`'s whole rebuild** of the live workbook | 1,122–1,124 | 672–687 |
| total | ≈ 7,300 | ≈ 6,900 |

Revision 1 timed the preview apply (Appendix A) but left its row out; the other rows sum to
about 7.17 s and 6.59 s, and the preview apply is the ≈ 0.3–0.4 s between that sum and the
total (round 1 m1; not re-measured).

Five items are three quarters of the time: the retargeting walk (1.7 s), two parses of the
sheet (1.2 s), two whole rebuilds (1.6–2.5 s), the `t="s"` counts (0.4–0.8 s) and `invalidate`
(0.55 s). The walk visits every node of the 1.1 M-cell sheet with an owned `(String, String)`
path entry per node and a `locations::find` per node, although a cell formula is rewritten only
when it names a copied table (ADR-0018 §4.4: the sheet-prefix rewrite is for rows 21, 46 and 47,
sparklines, charts and text links); here no table is copied, so it rewrites nothing.

### S2. `copy_sheet` under `Deferred` drops the copy's own strips

`spike_copy_sheet_strips_by_policy`: `Sheet1` = `A1` 1, `B1 = A1*2` (cache 2),
`C1 = Sheet2!A1+1` (cache 6), `D1 = SHEET()` (cache 1); `Sheet2!A1` = 5. A session writes
`Sheet2!A1` = 9, then `copy_sheet(Sheet1, "Copy", 1)`, then `to_bytes`.

| | `StripDependentCaches` | `Deferred` (the shadow) |
|---|---|---|
| record (`take_structural_calc`) | `strips: []`, calcChain removed, full calc | `strips: [(0, D1)]`, calcChain removed, full calc |
| source `Sheet1` | `B1` keeps 2; `C1`, `D1` stripped | every cache kept (R3 strips at the save) |
| the copy | `B1`, `C1`, `D1` stripped | **every cache kept** |

Under `Deferred` the copy's `B1` (it touches the copy) and `D1` (position-dependent) are
stripped by ADR-0018 §4.5 on the sequential side, but they are neither applied nor in the
record: `copy_sheet.rs` keeps only the strips off the new sheet ("new-sheet caches are handled
by the copy plan itself", and the plan applies them only under `StripDependentCaches`). R3 at
the save would strip the copy's `C1` (a dependent of the written `Sheet2!A1` in the final
graph), but nothing would strip `B1` or `D1`. As a Journal op, `copy_sheet` today would save
stale caches.

### S3. What the other candidates cost on a `Workbook` today

`measure::structural_ops_cost` as it is on the baseline, with
`OOXML_J1G_ROWS=100000 OOXML_PHASES=1` and the five ops plus `add_sheet` for comparison: the
§7.3 fixture with two more sheets (`Other`, holding the table `Sales` with headers `h1`, `h2`,
and `Extra`) and the 2,000-write session, then the op on a sequential `Workbook` (median of 3;
load average 6.8 at the start of the run, 6.1 at its end). The rebuild column is the `finish` rebuild's
timers (the census scan and the first visible sheet's context: the big sheet each time).

| Op | op (ms) | of which the whole rebuild | next string + style write | `to_bytes` after |
|---|---|---|---|---|
| `add_sheet` (narrowed since C6f follow-up 5) | 27 | 13–17 | 68 | 699 |
| `set_tab_color("Sheet1", …)` | 656 | 362–391 (+ 103–121 applying the plan of the staged 37 MiB sheet) | 71 | 701 |
| `set_defined_name("Kept", …)` | 566 | 427–432 | 69 | 691 |
| `set_print_references(Sheet1, …)` | 448 | 438–449 | 69 | 700 |
| `rename_table("Sales", "Sales2")` | 2,268 | about 430 (census 212–218, context 206–217) | 68 | 697 |
| `rename_table_column("Sales", "h1", "h3")` | 2,165 | about 420 | **978** (the registries are dropped: C6f follow-up 2) | 688 |

For the three small ops the whole rebuild is 65–100% of the op: a narrowed rebuild with the
identity map (C6f follow-ups 5–7) leaves about 0.1–0.2 s (the name edit's scan of every XML
part for uses, ADR-0009 #597, and for the tab colour the staged clone of the sheet). The two
table renames spend about 1.8 s outside the rebuild, in their closed-world scan and rewrite
(not profiled here; `rename_sheet` spent 1.5 s the same way in C6f follow-up 5 (d), before
ADR-0009's note "the rename scan reads only what can name the sheet").

## Decision

### 0. Owner decisions (2026-12-17)

Answers to the open questions of revision 1 (the section "Open questions for the owner" keeps
the options for the record):

- **Q1 (order)**: (A) N and T, then R, then C1; C2 at any time.
- **Q2 (public methods)**: (B) one unit P after C1.
- **Q3 (copy of a source the session changed)**: (A) the copy inherits the source's changes
  (§6.2), including the source's recorded pending strips (B1).
- **Q4 (GUIDs)**: (A) logged and taken back at replay (§6.3). The reason is that a GUID stays
  unique across files; deterministic GUIDs would repeat in another file (M1).
- **Q5–Q8**: left to Claude, who takes the recommended answer of each: Q5 (A) (with m7's
  addition: a failing `_FilterDatabase` case is a main bug and gets its own Issue at once);
  Q6: the implementer is a **Claude (Opus) subagent**, within CLAUDE.md's ADR-0024 exception
  (these units extend ADR-0024's op set; task specs, review and merge as for every PR); Q7 (A)
  with the target corrected by m1 (§9, C2); Q8 (A).

### 1. Scope

In scope: the five candidates of D1 as ops of the Journal's op set, with their replay,
truncation, recovery, save, reads and oracles; the product changes in `sheet_ops` that the
Journal needs from them (§3–§6: a record, a GUID source, the copy's strips); the speed-ups of
`copy_sheet` and of the other four's rebuild that make the ops usable at 100,000 rows (§8); and
the public `Journal` methods for them, in one unit P after C1 (Q2 (B)).

Out of scope: every other row of the table in Context (they stay "no op" or refused); the table
row and column ops (owner decision J2 stands); `add_comment` and `reply` (§6.3's GUID log would
serve them too, but their clock timestamp needs its own rule); P6.

### 2. Rules common to the five

1. **One sequential call, on the shadow.** Each op is validated and applied by its own
   `Workbook` call on the shadow, as every part A op is (ADR-0024 §3.2, §4.5). A refusal is that
   call's error, and the Journal and the shadow are unchanged (`Err` ⇒ byte-identical, oracle 3).
   No new refusal is introduced.
2. **Class.** Names, print references, the table renames and `copy_sheet` are
   **epoch-closing** ops: like a sheet op (J2c), each closes every open snapshot of the workbook,
   bumps the epoch and logs one `seq` under `Key::Barrier(seq)`. Tab colour is a **barrier** op
   (§4.1 of ADR-0024): ordered, no epoch, no snapshot. The test for the choice is round 9 M1's:
   an op that can change the value of a formula whose text it does not rewrite, or that rewrites
   formula text, must close the epoch, or R2 can restore a cell to a snapshot whose cache and
   derived state the op made stale.
3. **Sheets by id.** Every sheet a payload names is logged by `SheetId`, not by position or
   name, and turned back into today's index or name at replay (J2c's `SheetLogged`). This covers
   a name's `localSheetId`, the sheet of a print reference and of a tab colour, and the source of
   a copy.
4. **The record.** Each op whose sequential call computes strips records them as a
   `StructuralCalc`, taken with `take_structural_calc` and stored by id in `Journal.calcs`
   (J2c (e); the `set_autofilter` barrier does the same since #602). R3, the normalized reads
   and `read_range`'s pending-cache mask read it as they read a sheet op's.
5. **No-op calls leave no trace** (§9.2, J2c (c)): a call that the sequential API takes as a
   byte-for-byte no-op (an identical name edit, the same print-reference list, a rename to the
   same name) runs its validation and is not logged. The tab colour call has no such branch;
   the op compares the attributes itself (§4).
6. **Never fast.** None of the five is eligible for `truncate_fast` (J3d (a)); a cut that
   contains one replays.
7. **Replay is exact.** A replay re-runs the op on the same prefix and must make the same
   decisions and the same bytes (oracle 12). Whatever the call draws at random or from a
   counter is logged and fed back (§6.3).
8. **Echoes.** An op that rewrites formula text calls `end_rewritten_echoes` (J2d (c)), as the
   sheet ops do. No new key kind: none of the five has an echo of its own (an adapter that
   wants to echo a name reads `defined_names()`, which is normalized). An op that writes a cell
   (the header of `rename_table_column`) also ends that cell's `Content` echo when the cell's
   state changed, as `accept_barrier` does for its targets (§5).

### 3. Defined names and print references (unit N)

**Op.** `OpKind::Names(NameCall)`, logged as `Op::Names(NameLogged)`:

- `NameCall::Set { edits: Vec<NameEdit> }` covers `set_defined_name(s)` and
  `set_global_defined_name(s)`: one call of the batch setter is one op (the setter is atomic,
  ADR-0009 #374 note). `NameEdit { name, formula, scope: Option<usize>, comment }`; logged with
  `scope: Option<SheetId>`.
- `NameCall::PrintRefs { titles: bool, formulas: Vec<String> }` for
  `Worksheet::set_print_references` on `OpInput::sheet`; logged with the sheet's `SheetId`.

**Replay.** The scope id is resolved to today's index; an id that is dead (its sheet was deleted
after the op) cannot occur, because ops replay in order. Formula text is kept as given and is
in the coordinates of its `born` epoch, as every formula text of the log (§8.1): a later
structural op rewrites the shadow's names itself (ADR-0018), never a step map.

**Class and epoch.** Epoch-closing (§2.2). The case that decides it: `A!X = SUM(N)` with a
cache; `X` written to 9; `N` redefined; `X` written back to `SUM(N)`. If the name op left the
snapshot of `X` open, R2 would restore `X`'s Base node with the cache computed from the old `N`,
and the op's record does not name `X` (it held a constant when the op ran). Closing the epoch
gives `X` a carried mark instead; the write-back then takes a new snapshot (the constant) and
stays a formula written without a cache, which is what the sequential side holds.

**Record.** `commit_name_edit` already records `StructuralCalc` (no calcChain removal, no
deleted cells; #602). The Journal keeps it by id (§2.4).

**No-op.** The setter's own skip (no staged document) is the test; the call is then not logged.

**Rebuild.** Today the setters end in `commit` → `finish` → `rebuild_keeping` with no map, a
whole rebuild of every census slice, context and index (S3). The unit passes the identity map
(`Change::narrow`, as `set_sheet_state` does since #615). The argument it must make in the PR:
the census entries, contexts and row indexes are functions of each sheet's tree (C6f follow-up
5 (c)); a name edit stages the workbook part (and, for `set_autofilter`'s path, a sheet) and no
census sheet; the names, `Env` and the graph are read again by the narrowed rebuild as by the
whole one. `verify_narrow` checks it in every test.

**Save.** The op re-renders `xl/workbook.xml`, which is in the rebase's allowed set: outcome 1
of ADR-0029. The unit asserts the outcome with the test counters for every fixed case.

**Reads.** `defined_names()` and `resolve_defined_name()` read the shadow, so they show the
edit at once. `read_range` and the normalized reads show no value change; the caches the op
will strip are masked through the record (§2.4).

**Interactions.** A later `rename_sheet`, `delete_sheet`, row or column op rewrites or refuses
on the shadow's names as on any `Workbook`. A name created by the session can make a formula
resolve that was an `Everything` formula; the setter's `invalidate` seeds it, and the record
carries it. `set_autofilter` (a barrier today) also edits a name (`_FilterDatabase`) and records
its strips, but does not close the epoch. The unit adds a fixed case for the round 9 M1 shape
with `_FilterDatabase` and either shows it unreachable (no formula can name it) or moves
`set_autofilter` to the epoch-closing class; it does not decide this by argument alone.
`set_autofilter` is already a barrier op of the Journal on main, so a failing case is a bug of
main today: whoever finds it opens an Issue at once, without waiting for N (round 1 m7), and
N's move of the class then closes that Issue.

### 4. Tab colour (unit T)

**Op.** `BarrierCall::SetTabColor(attributes)` on `OpInput::sheet`, the `(key, value)` pairs
`set_tab_color_attributes` takes (`set_tab_color(sheet, rgb)` is its one-attribute form). Logged as a barrier with the sheet by
id. The sequential call takes the sheet by name; the op resolves the name from the id at
replay.

**Class.** Barrier, no epoch: `sheetPr/tabColor` is read by no formula, census entry, context
or index. One registry reads the call's values: `set_tab_color_attributes` drops the style
registry when an old or new attribute value contains a style scan name
(`Keep::ALL.unless_style_scan_text(…)`).

**No-op.** `set_tab_color_attributes` has no "same value" branch: it always stages the sheet
and commits. So the op decides it itself: before the call it reads the sheet's current
`sheetPr/tabColor` attributes on the shadow and, if the call would set exactly those (same
keys, same values; for the empty list, no `tabColor` at all), it validates the call's
arguments, runs no call and logs nothing (§2.5). Any other call is logged, also one that
brings the colour back to the Base's (round 1 m3).

**Rebuild.** Today the call stages the sheet and ends in a whole rebuild, which also scans the
staged sheet (S3). The unit passes the identity map and treats a sheet whose only staged change
is `sheetPr/tabColor` like a sheet `select_tab` alone staged (#603, #614: not `touched`, and
recorded in `views_only` when not detached before the op), so its census, context and index are
kept and the save takes the tab-only sheet as edited. The argument is the one #603 made for
`tabSelected`: no census entry, row index or context reads `sheetPr`. If the PR finds a reader,
the sheet stays `touched` and only the identity map is passed. Either way the call's `Keep` is
passed on unchanged, so a value that names a style scan name still drops the style registry
(round 1 m4).

**Save.** The sheet part is re-rendered (allowed: a worksheet): outcome 1.

**Reads.** None of the Journal's reads shows a tab colour; no change.

### 5. Table renames (unit R)

**Op.** `OpKind::Table(TableCall)`: `Rename { old, new }` and
`RenameColumn { table, old, new }`. Tables are named by name: the Journal has no table id, and
a replay runs the ops in order, so a name is meaningful at its place in the log.

**Product change: the record.** `commit_table_rename` gains `record_structural` with the
`Invalidated` its `invalidate` returned, no calcChain removal and no deleted cells, as
`commit_name_edit` does. Both renames also set `structural_calc` to `None` on entry, as
`copy_sheet` and `commit_name_edit` do, so a refused call leaves no record (C3c (a); round 1
n1). Under `StripDependentCaches` and `KeepStaleCaches` the output is
unchanged (the record is not read there); under `Deferred` the op now keeps the strips that it
drops today. A fixed case shows the loss first: `=ROWS(INDIRECT("Sales[h1]"))` with a cache, a
session write anywhere, `rename_table("Sales", "Sales2")`, save: the sequential side strips the
cache, the Journal side must too.

**Class.** Epoch-closing: the op rewrites formula text on every sheet (as `rename_sheet` does),
so the J2d hook `end_rewritten_echoes` runs and every open snapshot is closed.

**The header cell.** `rename_table_column` on a table with a header row writes the header cell
through the composed `CellWritePlan` (ADR-0018 §6). That cell is a **target** of the op.

- *Finding it before the call* (round 1 m5). `barrier_targets` has no table range. The op asks
  the shadow through a crate-private lookup that shares `table_for_rename`'s code (the table by
  folded name or alias, its sheet and `TableHeader`): if the table has a header row and a
  column whose name matches `old` as the call matches it, the target is that column's header
  cell (sheet, the header row, the column); otherwise (no such table or column, no header row)
  the op has no target and the call's own validation decides. The lookup loads the table names
  and the sheet's context, as the call itself does next, so it reads nothing extra.
- *Snapshot and mark.* Before the call the Journal takes the target's snapshot if none is open
  (C2), and after the call the epoch closes it, so a header whose content changed gets a
  carried content mark. It is then in the changed set (C5 `dimension`, C7 canonical order) and
  an R3 content seed, which is P7c's owner-clarified rule (the header cell seeds invalidation).
- *Echo* (round 1 B2). `end_rewritten_echoes` ends only keys whose formula text changed, and
  the header holds a string. So the op treats the target as `accept_barrier` treats its targets:
  if the target's `Content` key has a live echo, it reads the target's state before the call
  and again after it, and if the state changed (or could not be read) it ends that echo at the
  op's seq. A header-sync write of the same cell earlier in the session (`set_string` on a
  header, `Staged::Headers`) is an ordinary content op whose echo is live until then; after
  `set_string("h9")` and `rename_table_column("Sales", "h9", "h10")` the echo has ended, and P,
  the normalized read and `read_range` give `h10`. A header the call leaves as it was (a rename
  that only changes case where the cell already matches, if the call allows it) keeps its echo.

**Rebuild.** Today `commit_table_rename` stages the table part and every part whose formulas it
rewrites and ends in a whole rebuild; C6f follow-up 5 drops every context when a table part is
staged. The unit passes the identity map. A sheet whose formulas were rewritten is `touched` and
scanned (as for `rename_sheet`). For the contexts, the unit either reloads the contexts of the
sheets whose table parts it staged (the cheap, safe default) or patches the renamed
`TableHeader` in place with an argument and `verify_narrow`; the PR measures both and keeps the
first unless the second saves at least 100 ms at 100,000 rows.

**Save.** The table parts are vouched (C6i), the sheets and the workbook part are allowed. A
rename that rewrites a pivot cache's `worksheetSource/@name` or a worksheet chart's `c:f`
re-renders a part outside the allowed set: outcome 2 of ADR-0029 (full rebuild), correct and
slower. The unit reports how often its generator reaches it.

**Reads.** `read_range` shows the header's new text after a column rename; `FormulaRead` shows
the rewritten formula text (normalized; the echo of a session formula the op rewrote has ended).
Pending strips are masked through the record.

### 6. `copy_sheet` (unit C)

#### 6.1 Op and ids

`SheetCall::Copy { source: usize, new_name, position }`, logged as
`SheetLogged::Copy { source: SheetId, id: SheetId, new_name, position, guids: Vec<String> }`.
Like an add (J2c (b)), the copy draws one `New` sheet id and one `New` run per axis
(`fresh = [sheet, rows, columns]`), reused by replay. The copy's row and column ids are fresh
runs: ids are scoped by sheet (§5.1), and the copy's cells are new cells.

#### 6.2 The copy reads the source's session state

The copy's cells are the source's shadow cells as they are when the op runs. Under the Journal's
rules the shadow is not yet what the save will write: R3 has not stripped, C5 has not grown
`dimension`, C7 has not canonicalized the changed cells. The sequential side's source has all of
that already (it runs `StripDependentCaches` and grows `dimension` at each write). So the copy
must take the source's pending Commit work with it:

- **The copy inherits the source's changed set by position.** For every source cell in the
  changed set (a current difference or a carried mark) that exists on the copy, the copy's cell
  at the same position gets a carried mark (`Carry`, J2a) whose fields are (round 1 m6):
  - `content_seq` = the copy op's seq if the source cell has a content mark (carried
    `content_seq`) or a current content difference from its snapshot as P compares it; else
    `None`. A source cell changed only in style gives no content mark, so R3 does not seed its
    dependents as content (the sequential side does not strip them either).
  - `style_seq` = the copy op's seq if the source cell has a live style mark (a carried
    `style_seq`, or a sensitive-at-append style write while its style differs, the net rule of
    J1g); else `None`.
  - `base_formula = false` and `base_s = None` ("missing in the Base"), since the copy has no
    Base. (Post-acceptance, #778: `base_formula` is the source cell's base formula-ness: its carried
    mark's `base_formula`, else its tracked `base_p`.)

  (A source cell the session removed has no copy cell, and a missing cell on a sheet without a
  Base is no difference.) Then C5 grows the copy's `dimension` and C7 canonicalizes those cells at the
  save as it does on the source. R3 seeds them. Their dependents are on the copy, where ADR-0018
  §4.5's copy rule strips them anyway, or are references that the new name makes resolve, which
  the copy seeds anyway; `Everything` formulas are seeds of every copy. So no strip is added that
  the sequential side does not make (oracle 1's "Journal strips ⊆ sequential strips"). The
  `dimension` is held to oracle 1's existing predicate (it may differ from the sequential side's
  where a write was reverted, as on any sheet). The cost is the size of the changed set, not of
  the sheet.
- **Caches pending on the source** (a source formula whose input the session changed, kept by
  `Deferred` until the save) are copied with their cache. A copied formula with an unprefixed
  reference is stripped by the copy rule (it touches the copy). One with only prefixed
  references depends, in the final graph, on the same changed cells as its source and is
  stripped by R3 at the save. `read_range` on the copy masks both through the record and R3's
  inputs.
- **The source's recorded strips are copied to the copy** (round 1 B1). Besides R3's inputs,
  the shadow holds a second kind of pending strip: the cells that earlier ops' records name by
  id (`Journal.calcs`, read as `calc_inputs().structural`). A name redefinition (N), a table
  rename (R), `move_sheet`'s 3-D membership change, a name that `rename_sheet` newly resolves,
  `delete_sheet`'s dependents, a row or column op's §3.7 strips, `set_autofilter` (#602) and an
  earlier copy (this section) all leave the cache in place under `Deferred` and name only the
  **source's** ids. The copy duplicates those caches, and the copy's own `invalidate` (its
  whole rectangle as the written range) does not reach a copied formula that reads only other
  sheets (`SUM(MyRange)` with `MyRange` on another sheet, `SUM(Sheet2:Sheet4!A1)`, a `#REF!`
  left by a delete). The sequential side has no such cache to copy: it stripped the source when
  the earlier op ran. So the op does this after the call, while it still knows the source:
  1. *Which entries.* Every entry of `calc_inputs_before(Some(seq))` `.structural`, with `seq`
     the copy op's (the live cells of every record logged before the copy, in today's
     coordinates; dead ids drop out as they do for R3) whose sheet is the source. It is
     `calc_inputs_before`, not `calc_inputs()`, because a replay keeps the whole log's records
     while it rebuilds `calcs` op by op, and `calc_inputs()` would also map the records of
     **later** row and column ops; `add_chart_sheet` avoids the same trap the same way
     (`journal/sheets.rs`, mutant `ChartReadsFutureStrips`) (round 2 m1). The op reads only the
     `.structural` entries, through `structural_inputs(…, Some(seq))`: unlike
     `calc_inputs_before`, it reads no cell state, so it adds no error path after the shadow has
     changed (round 3 m1). Entries come from any op with a record: sheet ops, row and
     column ops, the barrier ops that record (`set_autofilter`), and the N, R and C ops of this
     ADR. R3's content and style seeds are not entries here: they are handled by the inherited
     changed set above.
  2. *The mapping.* Source `(sheet, CellIndex { row, col })` → copy `(copy sheet, the same
     CellIndex)`, then to a `CellKey` through the copy's fresh row and column runs (§6.1). Every
     entry is mapped, whatever the copy holds at the position: a record names the **result
     cells** of a dependent array or spill (`plan_strip` puts the result range in `cells`, and R3
     strips such a position through `structural_deps` as the anchor's result range), and a
     result cell has no formula of its own but holds a cached value. A position with neither a
     formula nor a covering anchor is a no-op for R3, so nothing needs skipping (round 2 M1).
  3. *Where it goes.* The mapped keys are appended to the copy op's own `LoggedCalc.strips`
     (with the copy's own strips, next item), so they carry the copy op's seq, die with the
     copy's ids, and leave with the copy on `truncate`. R3, the normalized reads and
     `read_range`'s pending-cache mask then see them like any record.

  Oracle 1's "Journal strips ⊆ sequential strips" holds: each mapped cell is a cell whose
  source the sequential side had already stripped before the copy, so the sequential copy holds
  no cache there either.
- **The copy's own strips are recorded.** `copy_sheet.rs` keeps out of `StructuralCalc` the
  strips on the new sheet ("New-sheet caches are handled by the copy plan itself") and applies
  them only under `StripDependentCaches` (S2). Product change: the record carries them as a
  second list in the new sheet's coordinates, and the Journal names them by the copy's fresh
  ids. Under the two other policies the output is unchanged.

The alternative of serializing the source as the save would (projecting R3, C5, C7 at the op)
and copying that text is rejected: it runs most of a save inside an append, and a second copy
of the same rules is what ADR-0024 §3.2 forbids.

#### 6.3 GUIDs

The call regenerates every `xr:uid` of the copied parts and the threaded comments' ids with
`threads::guid` (random). A replay would draw others, so the replayed shadow and the live one
would differ (oracle 12). The op logs the GUIDs it used, in order, and the shadow takes them
back at replay (Q4 (A)). The reason to log rather than derive them is uniqueness: a GUID drawn
from the OS is unique across files, a GUID derived from `seq` and a counter would repeat in
every other file the Journal writes (round 1 M1). The design (round 1 M1 (1)–(4)):

1. **The source and the fork.** `Workbook` gets a crate-private field
   `guid_source: GuidSource` with `Draw` (the default: draw from the OS, today's behaviour),
   `Record(Vec<String>)` (draw, and push every GUID `guid()` returns) and
   `Replay(VecDeque<String>)` (take). The `comment_random` test hook stays a `#[cfg(test)]`
   override of the OS draw inside `Draw`/`Record`. The GUIDs are drawn on the **fork**
   (`copy_sheet.rs` → `self.fork()` → `Identities::prepare`), and `fork()` copies fields by
   value, so the source must not be copied: `copy_sheet` moves the live source into the fork
   (`mem::take`, leaving `Draw`) right after `fork()`, and moves the fork's source back into the
   live `Workbook` on every path out of the call (`Ok`, and every `Err` after the fork), next to
   today's write-back of `comment_guids`. `fork()` itself copies `Draw`, never a queue, so no
   other fork can consume or duplicate it. The Journal sets the shadow's source per op: before
   the copy op's call `Record(vec![])` (live append) or `Replay(the op's logged GUIDs)`
   (replay), and after the call it takes the source back to `Draw`.
2. **The layer.** The log holds what `threads::guid` **returns**, not the raw 16-byte draws. In
   `Replay`, `guid()` still runs its first-call scan of `known_ids` (setting
   `comment_guids_scanned`) and its callers still insert the GUID into `comment_guids`; only
   the draw-and-retry loop is replaced by taking the next GUID from the queue. A taken GUID
   that is already in `comment_guids` is `JournalInternal` (it cannot happen on the same
   prefix; no redraw). So the replayed shadow's `comment_guids` and `comment_guids_scanned`
   equal the live ones (state_diff compares them), and a live redraw after a collision leaves
   no trace in the log.
3. **Shortage and leftover.** A replay that asks for more GUIDs than the op logged, or that
   leaves some unused when the call returns, is `JournalInternal`.
4. **Oracle 1.** The sequential reference draws its own GUIDs, so with (A) as with (B) its
   `xr:uid`s would differ from the Journal's. The oracle's sequential side therefore runs each
   `copy_sheet` with its `Workbook` in `Replay(the GUIDs the Journal logged for that op)`
   (crate-private, test code), and P then compares `xr:uid` and thread ids exactly; no
   allowance is added. Order: for each copy op the oracle appends to the Journal side first and
   then runs the sequential `copy_sheet` with that op's `SheetLogged::Copy.guids`. The counts
   match although the sequential side runs `StripDependentCaches`: the GUIDs drawn are one per
   `xr:uid` and thread of the copied parts, which no strip adds or removes (round 2 m2).

The live call of a plain `Workbook` stays `Draw`; nothing changes for it.

#### 6.4 Class, record, atomicity

Epoch-closing, like `add_sheet`. The record is the call's `StructuralCalc` (3-D spans,
`SHEET()`/`SHEETS()`, every `Everything` formula, newly resolving names; calcChain removal when
the copy holds a formula), plus the copy's own strips and the source's recorded strips mapped
to the copy (§6.2). The call runs on a fork and
stages one registry plan, so a refusal before `finish` leaves the shadow untouched; a failure
inside `finish` poisons it and the Journal returns `JournalInternal` and recovers by replay
(§4.5 of ADR-0024).

#### 6.5 No new refusal, one new limit

No new refusal: every refusal is the sequential call's (ADR-0018 §4.1: pivot tables, OLE, …).
One limit is stated, not added: the copy's GUID log grows with the number of `xr:uid`s and
threads in the copied parts (the corpus holds 64 `xr:uid` attributes in sheets and 40 in tables
altogether, ADR-0018 §4.2).

#### 6.6 Reads

`sheet_names()` lists the copy at once. `read_range`, `used_range` and `first_free_row` on the
copy read the shadow; with the inherited changed set (§6.2) the copy's extent and its masked
caches are those the save will write. No echo exists on the copy (its keys are new); reads there
are normalized.

#### 6.7 Interactions with references

The copy rewrites formula text only inside the copied parts (structured references to the
source's tables, local names, chart and sparkline references; ADR-0018 §4.4 and P7d), so no
echo elsewhere ends. A copied local name gets `localSheetId` = the copy's position; later sheet
ops renumber it on the shadow. A later `rename_table` of a copied table (`Sales2`) is an
ordinary rename. A later `delete_sheet` of the source rewrites the copy's `Data!A1` references
to `#REF!` by ADR-0009 §5's rule, as on any `Workbook`; it is an epoch-closing op that rewrites
text, so the usual hooks run.

### 7. Truncation, recovery, and the ops together

All five are logged ops like a sheet op: `truncate` to before one of them replays (§2.6), and
the replay reuses the logged ids and GUIDs. A failed save, an op refused part-way, and a
poisoned shadow recover by the same replay. Oracle 14 needs no new rule: its generators draw the
new ops, which force the replay path, and the fast path's ineligibility is asserted per op.

The ops meet each other and the existing ones only through the shadow, which applies them in
`seq` order like any `Workbook`; the Journal adds the id maps and the epoch. The pairs the
generators must reach (each is one fixed case too):

| First | Then | What must hold |
|---|---|---|
| a sheet-local name, a print reference, a tab colour | `move_sheet`, `delete_sheet` of another sheet | the logged `SheetId` resolves to the moved position at replay (§2.3) |
| `rename_sheet` | a name whose formula names the old sheet, written after | the text is the caller's, in its `born` epoch; no step map (ADR-0024 §8.1) |
| `rename_table` | `copy_sheet` of the table's sheet | the copy's table name is derived from the renamed table (`Sales2` → `Sales3`), on the shadow's state |
| `copy_sheet` | `rename_table` of the source's table | the copy's retargeted references name the copy's table and are not rewritten |
| `copy_sheet` | `delete_sheet` of the source | the copy's `Source!A1` texts become `#REF!` (ADR-0009 §5) and are stripped and flagged as the delete records; the copy's carried marks stay |
| a name `N` | `copy_sheet` of a sheet whose formulas use `N` | the copy's formulas see the shadow's `N`; a local `N` is duplicated with the copy's position |
| a name redefinition, `move_sheet` changing a 3-D span, a row op, `set_autofilter` | `copy_sheet` of a sheet those records name | the copy's cells at the recorded positions are stripped through the copy op's record (§6.2, B1) |
| `copy_sheet`, a name edit, a table rename | `truncate` before it | replay without it; the copy's ids and GUIDs are not reissued (ids never reused, ADR-0024 §5.1) |

### 8. Cost and the rebuilds

S1 shows where `copy_sheet`'s time goes. The Journal's `append` of a copy costs the sequential
call on the shadow plus the changed-set inheritance (§6.2), so the speed-up belongs in the
sequential call and serves `Workbook` users too. In order of the time each saves (S1):

| # | Change (unit C2) | Phase it removes (S1) | Expected after |
|---|---|---|---|
| 1 | `References::apply` borrows its path (`&str` pairs, no `String` per node) and skips a subtree that holds no formula location for the part kind; in a worksheet, a cell formula is visited only when a copied table's alias occurs in the part's text (a byte prefilter with the hazards of the rename prefilter: entities, `_xHHHH_`, non-UTF-8, refuse to skip) | 1.7 s | < 0.1 s when no table is copied; the walk of the formula cells when one is |
| 2 | The copy is built from the source's parsed tree (the shadow holds it parsed: it is the first visible sheet, or any sheet the session touched) and the patches are applied as lens edits, so neither the parse nor the reparse runs; a source that is not parsed is parsed once | 1.2 s | ≈ 0.6 s for an unparsed source, ≈ 0.1 s (the clone) for a parsed one |
| 3 | The `t="s"` count of the copy, before its strips, is the source's count (`sst_scan` per sheet, or the active string registry's per-sheet count), since no patch of the copy touches a `c/@t` (the strips are counted apart, as `removed_shared_refs` already is); `stage_shared_string_count` takes the same counts instead of scanning every census sheet | 0.4–0.8 s | ≈ 0 |
| 4 | The fork and the live workbook take the narrowed rebuild with the map "old sheets in place, the copy new" (C6f follow-up 5's `Change::narrow`, `None` for the copy); the copy's census slice is scanned once, on the fork, and handed to the live rebuild (the live package then holds the same tree) | 1.6–2.5 s | ≈ 0.5 s (one census scan of the copy) |
| 5 | Profile `invalidate` with the copy's whole rectangle as the seed (0.55 s for 100,000 formulas whose dependents are all on the copy) and remove what is linear in the formula count per seed, as #612 did for the row ops | 0.55 s | unknown until profiled |

With 1–4 the sequential call is expected at about **2.0–2.3 s** at 100,000 rows: what stays is
the fork (0.13 s), guards and ids (0.10), staging the preview (0.12), `formerly_everything`
(0.06), the seeds (0.05), `invalidate` (0.55, item 5), staging the live plan (0.24–0.29), the
copy's census scan (about 0.5) and the preview apply (≈ 0.3–0.4). That is under a third of
today's. **1.5 s** (about two `to_bytes` of the workbook) is reached only if item 5 removes
most of `invalidate` and the preview apply goes too (for example by applying the preview to
the fork's tree in place, which C2 may try with its own `verify_*` switch). A further step, deriving
the copy's census slice from the source's (the cells are the same; only formulas the copy
rewrote differ), would remove the scan too; it needs its own equality argument and is not
part of C2.

None of these changes an output byte; each is checked the way C6f follow-ups 5–7 were (a
`verify_*` switch on by default in tests comparing the fast path with the old one, a hand mutant
of the fast path, `read_counts` pinned where it applies).

The save after a copy re-renders nothing it did not before: the copy is a new part that the
save writes and deflates (about 0.7 s at 100,000 rows today; ADR-0030's chunked, parallel
deflate applies to it as to any re-rendered sheet). Its relationships part can name relationship
types outside the sheet-rels family (`printerSettings`, `vmlDrawing`, `comments`), and a copied
worksheet chart is not vouched (C6j): such a save takes ADR-0029's outcome 2. The unit reports
the outcome per fixture and widens the vouched set only for a part its generator reaches in more
than a few percent of saves.

### 9. Units of implementation

Each unit is one PR and passes the AGENTS.md definition of done. Each extends the generators
of the Journal oracles with the new op (in `oracle1.rs`'s `case_s` structural slot and in
`structural_case_s`, with a coverage floor), and each reports, by hand in release:
oracle 1 (`oracle1_with_structural_ops`), oracle 12 and 13 with structural ops
(`bisimulation_after_a_save_with_structural_ops`), oracle 11 across epochs
(`history_across_structural_*`), oracle 14 (truncate) at 2,000 cases, with
`PROPTEST_RNG_SEED=7`, and the default counts in CI. Every refusal the unit can reach has a
fixed `Err ⇒ byte-identical` case (bytes, `current_seq`, keys, and no rebuild ran). Every rule
below has a hand mutant that a named test kills; the PR lists the mutant, the test and that it
ran.

**N — names and print references** (`journal/op.rs`, `journal/sheets.rs` or a new
`journal/names.rs`, `sheet_ops/name_edit.rs`, `sheet_ops/mod.rs`, their tests).
- §3: the op, scope by `SheetId`, epoch, record, no-op rule, identity map for the rebuild.
- Fixed cases: the round 9 M1 shape of §3 (and its `_FilterDatabase` variant); a local name on
  a sheet that a later `move_sheet` moves, replayed; a print reference on a sheet that is later
  renamed; an identical edit not logged; a name created that a formula already uses.
- Mutants: the op does not close the epoch (`NameNoEpoch`, killed by the M1 shape); the scope
  logged by position (`NameScopeByIndex`, killed by the move-and-replay case); the record not
  kept (`NameCalcDropped`, killed by oracle 1's cache predicate on a fixed case); the narrowed
  rebuild skipped (`read_counts` pinned for the op).
- Measured: the op at 100,000 rows before and after the identity map (S3's row).

**T — tab colour** (`journal/op.rs`, `journal/mod.rs`, `sheet_ops/mod.rs`, tests). Can run in
parallel with N.
- §4: the barrier, sheet by id, no-op rule, identity map, the tab-only sheet not `touched`.
- Fixed cases: colour then `move_sheet` then replay; colour of a sheet then a save (outcome 1,
  the views-only rule taken); the same colour again (not logged: `current_seq` and the log
  unchanged); a colour set and then removed (both ops logged, and the save equals the Base in
  P); a value holding a style scan name (the style registry dropped as on a `Workbook`).
- Mutants: the sheet by index (`TabColorByIndex`); the tab-only sheet counted as touched
  (`TAB_COLOR_TOUCHED`, killed by a `read_counts` pin or the kept-index assertion);
  `TabColorNoOpLogged` (the same colour logged, killed by the "same colour again" case).

**R — table renames** (`journal/…`, `sheet_ops/table_rename.rs`, tests). After N (it reuses the
epoch-closing path for a non-sheet op).
- §5: the op, the record (product change), the header cell as a target, the identity map.
- Fixed cases: the `INDIRECT("Sales[h1]")` strip (sequential vs Journal); a header rename with
  a dependent `=Sales[[#Headers],[h1]]&"x"`; a session formula with a structured reference whose
  echo ends; a rename then `truncate` before it (replay); a rename then a column rename then a
  save under each fixture with a pivot cache or a chart (outcome 2 counted); B2's case
  (`set_string("h9")` on the header, then `rename_table_column("Sales", "h9", "h10")`: the
  echo has ended, and P and the normalized read give `h10`); a column rename on a table without
  a header row and one naming a missing column (no target; the second is the call's refusal,
  `Err ⇒ byte-identical`); a refused rename leaves no record (n1).
- Mutants: `TableRenameNoRecord` (cache predicate), `HeaderNotTarget` (the `dimension` and C7
  predicates, oracle 11), `EchoKeptOnTableRename` (oracle 7 / the echo case), `HeaderEchoKept`
  (the header's echo not ended, killed by B2's case).

**C1 — `copy_sheet` in the Journal** (`journal/…`, `sheet_ops/copy_sheet.rs`,
`comments/threads.rs`, `workbook.rs`, `workbook/state_diff.rs`, tests). After N and R (it uses their epoch path; it does
not need their rebuild work).
- §6: the op and ids, the inherited changed set (with m6's `Carry` fields), the source's
  recorded strips mapped to the copy (B1), the copy's strips recorded, the GUID log (M1).
- Generators: the structural slot draws `copy_sheet` of a Base sheet, of a sheet added in the
  session and of an earlier copy, at a random position, on the oracle fixtures (tables, notes,
  threaded comments, an image, a chart sheet; the threaded-comment fixture of oracle 11).
- Fixed cases: S2's two shapes (a pending source cache; the copy's own strip) against the
  sequential side; a copy after writes outside the Base `dimension` (C5); a copy of a sheet with
  threads, replayed and truncated (GUIDs); a copy then a write back of a source cell (the
  epoch); a copy refused by each of ADR-0018 §4.1's refusal kinds (`Err ⇒ byte-identical`);
  round 1's B1 spike (`position_workbook_flat`, `Sheet1!C4 = SUM(MyRange)` with cache 9,
  `set_defined_name("MyRange", "Sheet1!$A$1:$A$2")`, `copy_sheet(Sheet1, "Copy", 2)`, save:
  the copy's `C2` and `C4` hold no cache, as on the sequential side, and `read_range` masks
  them before the save); a copy after a `move_sheet` that changed a 3-D span's membership; a
  source cell changed only in style (a style mark, no content mark, on the copy); two copies
  that draw GUIDs in one replay (each takes its own logged GUIDs; the live source is `Draw`
  again after each); round 2's array case (`synthetic/o1_arrays.xlsx` with `B1`'s array
  formula `A1:A3*2` (ref `B1:B3`, caches 2/4/6) changed to `MyR*2` and
  `MyR = Sheet1!$A$1:$A$3`, `set_defined_name("MyR", "Sheet1!$A$9:$A$11")`, then
  `copy_sheet(Sheet1, …)`, save: the copy's `B1:B3` all hold no value, as on the sequential
  side, and `read_range` masks them before the save).
- `state_diff` (round 2 n1): `workbook/state_diff.rs` destructures `Workbook` exhaustively, so
  it names `guid_source`; it does not compare it but asserts that both sides are `Draw` (outside
  an op the source is always `Draw`, §6.3 (1)).
- Generators: a coverage floor for sequences where a recording op (a name edit, a sheet op, a
  row or column op, `set_autofilter`) precedes a `copy_sheet` of a sheet its record names.
- Mutants: `CopyRedrawsGuids` (oracle 12's replay equality), `CopyStripsDropped` (cache
  predicate), `CopyNoInheritance` (`dimension` predicate, C7 attribute order), `CopyFreshRedrawn`
  (replay draws new ids), `CopyNoEpoch`, `CopyDropsPendingRecords` (the source's recorded
  strips not mapped, killed by the B1 case), `CopyForkConsumesQueue` (the queue copied into
  the fork and not moved back, killed by the two-copies case), `CopySkipsResultCells`
  (positions without a formula cell skipped, killed by round 2's array case),
  `CopyMapsFutureStrips` (`calc_inputs()` instead of `calc_inputs_before(Some(seq))`, killed by
  oracle 12's replay equality, `assert_eq!(live.calcs, twin.calcs)`).

**C2 — `copy_sheet` speed** (`sheet_ops/copy_sheet.rs`, `sheet_ops/mod.rs`, `workbook.rs`,
tests). Independent of C1; can land before it. The items of §8, each with its verification
switch and mutant, and the S1 measurement repeated (before/after, `uptime` around each run).
Target (Q7 (A), corrected by round 1 m1): the sequential `copy_sheet` at 100,000 rows (S1's
fixture, no session and after the session) at or below **2.3 s** with items 1–4, and at or
below **1.5 s** (about two `to_bytes` of the workbook) only once item 5 and the preview apply
have been dealt with; reported, not a CI gate. The PR reports the figure and the per-phase
table (with the preview apply row) whether or not it meets the target.

**P — public methods** (Q2 (B): one unit after C1): `Journal::set_defined_name`
and the rest on the public `Journal`, and the Python binding's methods, with their tests in
`bindings/python/tests`. CI's `python` job must be green.

Order (Q1 (A), Q2 (B)): N and T in parallel, then R, then C1; C2 at any time; P after C1.
Implementer (Q6): a Claude (Opus) subagent per unit, within CLAUDE.md's ADR-0024 exception;
task specs, review and merge as for every PR.

## Alternatives considered

- **Names as a barrier, without an epoch** (as `set_autofilter` is today). Cheaper (no snapshot
  is closed), but it leaves the round 9 M1 hole of §3 open for every name edit, which a generated
  oracle 11 case can reach. Rejected.
- **Refuse `copy_sheet` of a sheet with session changes** (`Unsupported` unless its changed set
  is empty). Simple, and it covers "copy a template sheet, then fill it". It makes the op depend
  on the session's history in a way callers cannot see, and a save first is a workaround that
  costs a save. It would not remove B1's work either: an empty changed set can still have
  recorded pending strips on the source. Offered as Q3 (B); the owner chose (A).
- **Project the Commit onto the source at the op** (§6.2, last paragraph). Rejected: a second
  implementation of R3, C5 and C7 inside `append`.
- **Deterministic GUIDs in the Journal** (derived from `seq` and a counter). Replay is then
  exact without a log, but the GUIDs would repeat across the files the Journal writes (the same
  `seq` and counter give the same value in another file), where a GUID is meant to be unique.
  Oracle 1 is not the difference: with either choice its sequential side takes the Journal's
  GUIDs (§6.3 (4)). Offered as Q4 (B); the owner chose (A).
- **Refuse copies that need GUIDs** (`xr:uid`, threads). It refuses every sheet that carries
  an `xr:uid` (64 such attributes in corpus sheets, ADR-0018 §4.2) or a thread. Rejected
  unless the owner wants the smallest C1 (Q4 (C)).
- **A table id in the Journal** (`ObjectId` for tables, §5.1). Names suffice because ops replay
  in order; an id would be needed only for J4's id-addressed handles. Not now.

## Consequences

- The Journal takes the five ops of D1, and its oracles generate them.
- Two product changes reach every `Workbook` user without changing any output byte under the
  default policy: the table renames' `StructuralCalc` (§5) and the copy's own strips in the
  record (§6.2). Only the Journal reads the record (`CalcPolicy::Deferred` is `#[doc(hidden)]`
  and has no finish step of its own), so the effect is that the Journal (the `Deferred` shadow)
  strips at the save what it dropped before; the output of any other `Workbook`, `Deferred` or
  not, is unchanged (round 1 m2). A third, the GUID source (§6.3), is crate-private.
- `copy_sheet` gets faster for every caller (C2).
- Name and table-rename ops close every open snapshot, so a write-back across one of them is
  compared up to P, not in bytes (oracle 11's scope), as across a sheet op.
- The other "no op" rows of Context stay out; the table remains the list to choose from next.

## Post-acceptance notes

- **N — names and print references (PR for `impl/xlsx-journal-names`).** As §3 decides:
  `OpKind::Names(NameCall::{Set, PrintRefs})`, logged as `Op::Names(NameLogged)` with every
  scope and print-reference sheet by `SheetId`; epoch-closing; the call's `StructuralCalc` kept
  in `Journal.calcs` by seq; not fast; not on the public `Journal` (P). Details the ADR left to
  the unit:
  - *No-op.* The setters gained crate-private forms that return whether they staged
    (`Workbook::set_defined_names_staged`, `Worksheet::set_print_references_staged`); the
    public setters are those forms with the flag dropped. A call that staged nothing consumes no
    seq, closes nothing and logs nothing; its validation ran (a refusal is still the setter's).
    A replayed name op that stages nothing is `JournalInternal`.
  - *The identity map.* `commit_name_edit` (so also `set_autofilter`'s filter edit) and
    `set_print_references` pass `Change::narrow` = identity; `set_print_references` marks the
    workbook part touched. Every census sheet `invalidate` stages is touched by `commit` as
    before. `verify_narrow` runs in every test; `read_counts` pins the two calls (phase
    `names`).
  - *Q5 (`set_autofilter`).* The `_FilterDatabase` case of §3 fails on main: a cell reading
    `_xlnm._FilterDatabase`, overwritten, then written back across `set_autofilter`, saves the
    Base cache (stale). Issue #626. N moves `set_autofilter` to the epoch-closing class (it has
    no targets, so it closes after its record is kept); `remove_autofilter` keeps the name and
    stays a barrier. Oracle 11's within-epoch generator (`history.rs`) now draws the removal
    where it drew `set_autofilter`.
  - *`NameScopeByIndex`.* A position logged and replayed as a position replays the same (ops
    replay in order), so the mutant is a position read in the Base's sheet order; the
    move-then-name case kills it.
  - *Measured* (S3's fixture and session, `measure::structural_ops_cost`, release, median of
    3; load average 5.5–5.6): `set_defined_name` 545 → 138 ms, `set_print_references`
    424 → 14 ms (whole rebuild, `OOXML_NARROW_OFF=1` → the identity map). What stays in
    `set_defined_name` is its scan of every XML part for uses (ADR-0009 #597).
  - *Oracle 11 across epochs* (`history/across.rs`) does not draw name ops (its generator has
    no sheet ops either); names reach oracles 1, 7, 12, 13 and 14 through `struct_or_sheet_s`.
  - *Print references strip their readers (#628).* `set_print_references` now ends in
    `commit_name_edit`, as `set_defined_name` does: the formulas that read a changed
    `_xlnm.Print_Area` / `_xlnm.Print_Titles` (`ROWS(Print_Area)`, `S!Print_Area`: unresolved
    names, so `Everything` formulas) lose their caches under the policy, the call records its
    `StructuralCalc` (calcChain kept, no deleted cell) and resets `structural_calc` on entry.
    The Journal's `PrintRefs` already kept `take_structural_calc`, so it needed no change.
    Unlike a name edit it refuses nothing it did not refuse before (owner 2026-12-19, review
    round 1 M1/M2): it does not scan the other XML parts for literal uses (no `NameInUse`, and
    a UTF-16, DTD or malformed part does not refuse), and where the strip would refuse
    (`IterativeCalculation`, `MacroSheetDependent`, `RichValueCell`, an unreadable part) it
    stages only `xl/workbook.xml`, as before: no strip, no `fullCalcOnLoad`, no record. The
    sequential call decides, so the Journal's op equals it. A workbook in which no
    formula reads a changed reference (no `Everything` formula, and none names it or an alias
    of it) changes only `xl/workbook.xml`, as before; otherwise those formulas (`INDIRECT`, an
    unresolved name, `ROWS(_xlnm.Print_Area)`) are stripped, as a name edit strips them. A chart's
    `<c:f>S!Print_Area</c:f>` cache is not invalidated, by design (#647, owner 2026-12-27): chart caches follow ADR-0017
    §7.2/Q6 for name edits as for cell edits (never refreshed automatically; Excel recomputes them
    on open), and `refresh_chart_caches` refuses a `c:f` that is a defined name. When the graph
    is built, has no `Everything` formula and no formula's text names a changed reference or
    an alias of one, the call skips the masked graph (nothing can be stripped). *Measured* (S3's
    fixture and session, `measure::structural_ops_cost`, release, median of 3):
    `set_print_references` 14.2 ms on main, 72.5 ms with the masked graph always built, 22.8 ms
    with the shortcut (load average 7.4–9.5 over the three runs).
- **T — tab colour (PR for `impl/xlsx-journal-tab-color`).** As §4 decides:
  `BarrierCall::SetTabColor(Vec<(String, String)>)` on `OpInput::sheet`, the pairs
  `set_tab_color_attributes` takes, logged as `Op::Barrier` with the sheet by id (every barrier op
  is); no epoch, no target, no record; keyed `Key::Barrier(seq)`; never fast; not on the public
  `Journal` (P). Details the ADR left to the unit:
  - *No-op.* `Workbook::tab_color_is` (crate-private) runs the call's own checks in its order (the
    keys, `structural_guard`, the sheet, `NotAWorksheet`) and compares the attributes of the
    sheet's first `sheetPr/tabColor` with the call's (the first value given of a key, as the call
    writes it; the empty list matches no `tabColor`). `append` asks it before the op takes a seq:
    a match consumes no seq and logs nothing; a refusal is the call's. The public call is
    unchanged (it still always stages).
  - *Rebuild.* `set_tab_color_attributes` passes the identity map and its sheet as views-only
    (`commit_with_views`): not `touched`, so its census slice, context and row index are kept; it
    is recorded in `Workbook::views_only` only when it was not detached before the op, as for
    `select_tab`. No reader of `sheetPr` was found among the census, the contexts
    (`load_context`: merges, tables, pivots, query table) and the row index (`SheetIndex`: the
    `sheetData` children); a `sheetPr` the call inserts shifts no `sheetData` child.
    `verify_narrow` runs in every test. The call's `Keep` is passed on unchanged (a value with a
    style scan name, old or new, drops the style registry). This reaches every `Workbook` user:
    no output byte changes (the output is the staged tree's, as before).
  - *A sheet coloured twice, or another sheet coloured after it,* is saved as replaced, not as
    edited: the second op's rebuild clears the set and the first op detached the sheet. Correct,
    slower; as for `select_tab`.
  - *Set and removed.* Removing the colour leaves the `sheetPr` the first call created (the
    sequential call's behaviour): the save equals the Base in P when the Base's sheet has a
    `sheetPr`, and differs by an empty `<sheetPr/>` otherwise, on both sides.
  - *Generators.* Oracle 1's structural slot (`struct_or_sheet_s`, so also oracles 7, 12, 13, 14)
    draws `set_tab_color_attributes` on `Sheet1`, `Sheet2` and an out-of-range sheet with a small
    table of lists (so the same colour comes again); oracle 11's within-epoch generator
    (`history.rs`) draws it in kind 8 (even `v`; odd `v` keeps the row break with bounds), with oracle 4's allowed
    rows `sheetPr` (create) and `sheetPr/tabColor` (subtree).
  - *Measured* (S3's fixture and session, `measure::structural_ops_cost` with
    `OOXML_KR_ONLY=set_tab_color`, release, median of 3; load average 5.3 → 4.6 before, 4.6 →
    4.3 after): `set_tab_color("Sheet1", …)` 626 → 277 ms (whole rebuild, `OOXML_NARROW_OFF=1`
    → the identity map with the sheet not touched). What stays is staging the clone of the
    37 MiB sheet and applying the plan. The Journal's save after the op (outcome 1, the sheet
    taken as edited) is 963–972 ms either way.
- **R — table renames (PR for `impl/xlsx-journal-table-rename`).** As §5 decides:
  `OpKind::Table(TableCall::{Rename, RenameColumn})`, logged as `Op::Table(TableCall)` (tables
  by name, as given); workbook-scoped; epoch-closing; the call's `StructuralCalc` kept in
  `Journal.calcs` by seq; keyed `Key::Barrier(seq)`; never fast; not on the public `Journal` (P).
  Details the ADR left to the unit:
  - *The product change.* Both calls reset `structural_calc` on entry (n1) and record the
    `Invalidated` of their `invalidate` with no calcChain removal and no deleted cell, on both
    paths of `rename_table_column` (header write or not). No output byte of a `Workbook` changes
    (the record is read only by the Journal; `the_product_change_keeps_the_default_output`).
  - *No-op.* Every committed rename records, so the Journal takes "the call recorded nothing"
    as the sequential no-op (a rename to the same name; a column rename to its own name): no seq,
    no epoch, no trace. A replayed rename that records nothing is `JournalInternal`.
  - *The header target.* `Workbook::table_header_target` (crate-private) shares
    `rename_table_column`'s table lookup and column match (`column_by_name`, `header_cell`, now
    used by the call too). Before the call the op takes the header's snapshot (if none is open)
    and reads its state when its `Content` echo is live; after the call it ends that echo if the
    state changed (B2), runs R2 on the header and then closes the epoch, so a changed header is
    carried with a content mark. The snapshot and echo helpers are `accept_barrier`'s, moved into
    `echoed_states`, `end_changed_echoes` and `target_snapshots` (no behaviour change).
  - *Rebuild.* Both paths pass the identity map. Without a header write, `commit_table_rename`
    takes `rebuild_keeping_narrow` with the staged parts as `touched`; with one,
    `apply_writes_with_insertion` takes the narrowed rebuild when the plan carries
    `narrow_touched` (only `rename_table_column` sets it: the staged parts, the workbook part and
    the shared-strings part; the last is redundant, since `StringRegistry::apply` pushes the new
    item to the cache itself, so it costs only a reload and is kept as a guard). For the contexts the unit keeps
    C6f follow-up 5's rule (a staged table part drops every context; the row indexes of the
    untouched sheets are kept), the cheap default of §5; patching `TableHeader` in place was not
    tried: the reload of the first visible context after the narrowed rebuild takes about
    0.01 ms at 100,000 rows (its row index is kept), far below the 100 ms bar. The registries are still dropped after a header write, as before.
    `verify_narrow` runs in every test.
  - *Save.* The generator adds no pivot cache or chart, so its saves take outcome 1; the fixed
    case `a_rename_that_rewrites_a_pivot_source_takes_the_full_rebuild` takes outcome 2. A column
    rename of a pivot source is the call's refusal (`TableHeaderCell`).
  - *Generators.* `TableG` in oracle 1's structural slot (`struct_or_sheet_s`, so also oracles
    7, 12, 13, 14): table and column renames over a small table of names (fresh, case changes,
    taken, invalid, missing), and formulas naming the table (rewritten) or reading it through
    `INDIRECT` (stripped). The first table op of a case adds the table `Tq0` (headers) instead,
    so its renames find it. Oracle 11 across epochs (`history/across.rs`) draws the same ops
    (`AOp::Table`). `the_structural_generator_accepts_and_refuses_structural_ops` runs 150 cases
    instead of 120 to keep its floor with the smaller share of row and column ops.
  - *Oracles* (release, `PROPTEST_RNG_SEED=7`, 2,000 cases each): oracle 1
    (`oracle1_with_structural_ops`), 12 and 13 (`bisimulation_after_a_save_with_structural_ops`),
    11 across epochs (`history_across_structural_20k` at 2,000), 14 (`oracle14_structural_2k`)
    and 8 pass.
  - *Measured* (S3's fixture and session, `measure::structural_ops_cost` with
    `OOXML_KR_ONLY=rename_table,rename_table_column`, release, median of 3; load average
    5.1 → 5.4 before, 5.4 → 5.1 after): `rename_table` 2,177 → 1,787 ms, `rename_table_column`
    2,113 → 1,698 ms (whole rebuild, `OOXML_NARROW_OFF=1` → the identity map; only the medians
    were recorded, the three runs' spread was not kept). What stays is the
    closed-world scan and rewrite of every part (S3), not this unit's. The next string write
    after a column rename still pays the registry drop (480 ms), as before.
  - *A formula header (#636, PR #649).* When the header cell holds a formula, the header write
    changes the formula set, but `plan_cell_writes` treated the identity map
    (`Shift::Insert { count: 0 }`) as a shifted edit: it neither counted the formula-set change
    (calcChain kept an entry for a cell that is now a string) nor handed a shared group off when
    the header was its master (a member kept `<f t="shared" si=".."/>` with no master, written
    with `Ok`). Fixed in the shared code: an identity map is now *in place* for the formula set
    and the shared groups (`WriteIndexMap::is_identity`), so the header write removes calcChain
    (part, workbook relationship, content type; ADR-0003 §4.3: the part goes, its entries are not
    maintained) and hands the group off (§4.2) as a plain cell write does, except that calcChain
    stays under `Deferred` (C3). The hand-off reads the master's text from the staged worksheet,
    so it carries the rename's rewrite. The dependents stay the caller's (`invalidate` strips them
    in the staged parts), so they are not counted twice. No other caller passes an identity map.
    *New refusal:* a workbook whose calcChain cannot be removed (for example, a relationship of
    another type also targets it) now refuses the rename of a formula header with
    `Err(Core(RemovePartRefused { .. }))` (before: `Ok`, with the stale calcChain kept), as a plain
    write over a formula does; the package stays byte-identical.
    *New refusal:* a header that is the master of a vertical shared group whose text would leave
    the sheet when moved to the next cell (for example `ROWS(A1:A1048576)` with `ref="E1:E2"`)
    now refuses the rename with `Err(SharedFormulaMaster { .. })` (before: `Ok`, leaving a member
    with no master), as the hand-off of a plain write does (§4.2); the package stays
    byte-identical and the Journal refuses the append.
    The record is unchanged (`removes_calc_chain: false`): §5 defines the record as the product
    change, and the Journal's save finds the removal itself, since R3 sees the net change of the
    formula set from the header's carried content mark. (Oracle 1 cannot judge this choice:
    P does not compare calcChain, and `p_calc_chain` checks only that a kept calcChain has an
    unchanged formula set.) The fixed cases check that the save follows the formula set at every
    truncation cut. A header that is not a formula, and the no-header path, change no output byte.
    Tests (`journal/tests/tables.rs`): `a_formula_header_rename_removes_the_calc_chain` (calcChain
    with other entries and with `E1` alone; oracle 1, replay, and the shadow keeps calcChain at
    append), `a_shared_master_header_rename_hands_the_group_off`,
    `a_formula_header_rename_refuses_an_unremovable_calc_chain`,
    `a_shared_master_header_rename_refuses_a_hand_off_off_the_sheet`,
    `a_formula_header_rename_truncates` (two renames; a rename away and back around a formula
    naming the column), `a_string_header_rename_keeps_the_calc_chain`,
    `a_refused_formula_header_rename_changes_nothing`.
  - *Oracle 1's `dimension` for the header (#650).* A string header renamed away and back
    (`h1 → h3 → h1` on `Sales`) failed oracle 1 on the Journal side ("no cell differs, yet
    `A1:E8` is not the Base's `A1:C8`"). The library was right: the first rename's epoch closes
    with the header changed, so it is carried (ADR-0024 C5: a carried mark stays after the cell
    comes back) and the Journal grows `dimension` to `A1:E8`, as the sequential side does by its
    two header writes. The oracle was wrong: its carry model (`DimensionCarries::observe`) took
    no target from a table op and compared the epoch's targets up to the state *before* the op
    that closes it, so it never saw the header, which that op itself writes. The harness now
    takes the header (`table_header_target`, before the call) as a target of the closing op and
    observes it from the epoch's start to the state *after* the op (and not also before it, so a
    header written earlier in the epoch and renamed back to its snapshot, which R2 restores and
    nothing carries, requires no growth). No library code and no output byte changes. Fixed
    case `a_string_header_renamed_back_keeps_its_carried_dimension` (both shapes, at every
    truncation cut); the mutant that drops the header from the observation fails it on both.
- **C1 — `copy_sheet` in the Journal (PR for `impl/xlsx-journal-copy-sheet`).** As §6 decides:
  - *Op.* `SheetCall::Copy { source, new_name, position }` (input) and
    `SheetLogged::Copy { source, id, new_name, position, guids }` (log). The call is
    `Workbook::copy_sheet`, split into the guards and fork (`copy_sheet`) and the body
    (`copy_sheet_on`); `copy_sheet` moves `guid_source` into the fork and back on every path,
    and `comment_guids` is moved back too. The copy draws `[sheet, rows, cols]` through
    `new_sheet_ids`; replay takes the logged ids. The op closes the epoch (`close_epoch`, then
    `epoch += 1`) and is keyed `Key::Barrier(seq)`.
  - *Record.* `StructuralCalc` gains `copy_strips` (the copy's own strips, in copy
    coordinates); `record_structural` empties it. On a `Workbook` it is extra data only: the
    plan strips as before, and the default output is unchanged
    (`the_product_change_keeps_the_default_output`). The Journal maps the copy's strips and the
    source's recorded strips (`structural_inputs(.., Some(seq))`, array result cells included)
    to the copy's keys in the op's `LoggedCalc`.
  - *Inheritance.* The source's changed set (tracked ∪ carried, cells present in the shadow)
    becomes `Carry` marks on the copy: a content mark if the cell has a content seed, a style
    mark if it has a live style mark, `base_formula = false`, `base_s = None`.
    C7 reads `base_s = None` as §6.2 decides (#660, `fix/xlsx-copy-c7`): until that fix, C7
    skipped a clean node and read `s` from the node's source text, and the copy's cells are
    clean nodes parsed from the copy's own text, so the copy kept `s="0"` and the attribute
    order of the source's pre-save text (the bytes also depended on a save before the copy).
    Now Commit passes every carried cell with `base_s = None` to `canonicalize_cells` as
    "no Base": it is canonicalized even when clean, its `xf` 0 `s` is dropped, and its
    attributes take schema order (the node's text is not a Base order to restore). The same
    goes for a cell the session created once an op re-parses the sheet's text (a table rename
    rewriting formulas): it was a clean node that C7 skipped, keeping `s="0"`, and is now
    canonicalized as C7 decides (PR #664 round 1 m1). A carried cell with a Base cell
    (`base_s: Some`) keeps the Base rules (round 1 m2). The `no_base` list is sorted and
    binary-searched, so C7 stays linear in the changed set (round 1 M1). Tests:
    `a_copys_inherited_cells_are_canonicalized_as_the_sources` (copy then save, save then copy,
    and the sequential `Workbook`, all equal to the source's cell),
    `tables::a_session_cell_after_a_table_rename_is_canonicalized`,
    `a_carried_base_cell_keeps_its_base_s0_and_order`. A Base cell re-parsed by a table rename
    (#665): the rename serializes the sheets it rewrites and parses the text again, so a cell
    edited before it became a clean node whose open tag was the edited one; C7 skipped it and
    kept, e.g., `s="0"` on a cell whose Base had no `s`. Now the Journal takes, just before a
    table rename (`rename_table`, `rename_table_column`), the Base open tag of every edited
    cell (`Workbook::edited_cell_tags`: a dirty `c` with `r`; `None` for one the session made)
    by cell id; the first rename's tag is kept until the save or a replay. Commit passes these
    tags with the no-Base cells to `canonicalize_cells` (`bases`, sorted; no-Base wins), which
    canonicalizes such a cell even when clean and reads its `s` and attribute order from the
    given tag. A cell not edited before the rename keeps its bytes (its re-parsed text is the
    Base's). Test: `tables::a_base_cell_after_a_table_rename_is_canonicalized_against_the_base`.
    Rows and cols (#669, PR #668 round 1 m4): the rename made a row or col edited before it
    clean too, so `canonicalize_rows_cols` (which picks `own_dirty` nodes) left, e.g., a row
    given `Hidden` then `Height` as `hidden ht customHeight`. The same rename also takes the
    Base open tag of every `own_dirty` `row` (by `r`) and `col` (by `min`) of each sheet
    (`Workbook::edited_axis_tags`; `None` for a node the session made) and keeps them by row and
    col id (`rename_row_tags`, `rename_col_tags`; the first rename's wins; cleared with
    `rename_tags`). Commit maps the live ids to their current indices (a dead id drops its tag)
    and passes them to `canonicalize_rows_cols`, which orders such a node even when clean,
    against the given tag (`r` ignored for rows, as before). A col is keyed by its `min` only:
    a col split or shifted by a later column op differs from its tag and takes schema order, as
    it would without the rename. Rows and cols not edited before the rename keep their bytes.
    Tests: `tables::rows_and_cols_edited_before_a_table_rename_are_ordered`,
    `rename_tags_of_rows_and_cols_follow_their_ids`,
    `rename_tags_of_rows_and_cols_through_renames_saves_replays_and_truncates`.
  - *GUIDs.* `GuidSource::{Draw, Record, Replay}` as §6.3. A replay short of GUIDs is
    `Malformed` from the call (the Journal reports `Internal`); leftovers after the call are
    `Internal`. `state_diff` refuses a workbook not in `Draw`. In test builds only, a Journal
    copy in `Record` draws from a hash of the workbook's `comment_guids` and the GUIDs drawn so
    far (`threads::STATE_GUIDS`), so a twin Journal that appends the same copy to the same state
    (oracles 7, 8, 13, 14) draws the same GUIDs. It is off by default and on only in those
    oracles' harnesses (`StateGuids::on`), so every other replay check draws from the OS and sees
    a replay that redraws (round 1 M1). Release builds always draw from the OS.
  - *Mutants* (hand, each killed by the named test in `journal/tests/copy.rs`):
    `CopyRedrawsGuids` (`mutant_copy_redraws_guids_is_killed_by_replay`),
    `CopyForkConsumesQueue` (`two_copies_take_their_own_guids_in_one_replay`),
    `CopyStripsDropped` (`mutant_copy_strips_dropped_keeps_stale_caches`),
    `CopyNoInheritance` (`a_copy_after_writes_outside_the_dimension_grows_its_dimension`),
    `CopyFreshRedrawn` (`mutant_copy_fresh_redrawn_is_killed_by_replay`),
    `CopyNoEpoch` (`mutant_copy_no_epoch_is_killed_by_the_write_back`),
    `CopyDropsPendingRecords` (`round_1_b1_the_copy_keeps_the_sources_recorded_strips`),
    `CopySkipsResultCells` (`round_2_m1_the_copy_strips_array_result_cells`),
    `CopyMapsFutureStrips` (`mutant_copy_maps_future_strips_is_killed_by_replay`).
  - *Removed cells.* `write_cells(Clear)` keeps the `<c>`, so the "removed source cell" case
    is a cleared cell (`a_cleared_source_cell_gives_the_copy_a_content_mark`).
  - *Generators.* `SheetG` kinds 8–9 draw a copy (of any sheet, to any position; names fresh or
    taken) in the sheet slot and in a slot of its own in `struct_or_sheet_s`; the delete kind
    deletes only a sheet the session made (an add or a copy). `structural_case_s` gains
    `Fx::Thread` (oracle 11's threaded-comment fixture) so copies draw GUIDs. The floor test
    `the_structural_generator_draws_copies` (256 cases) asks for 30 logged copies, copies of a
    session sheet, copies with GUIDs, refused copies, copies with the source's recorded strips
    and with inherited marks; the older floor tests run 180, 200 and 320 cases to keep theirs.
    Oracle 11 across epochs (`AOp`) does not draw copies (a follow-up: its F and noise ops
    address Base sheets by Base ids, and a copy's cells have neither; round 1 m3).
  - *Harness.* The oracle 1 probe runs the copies (`Doc::with_copies`: the copy sheets of the
    probe join the Base as virtual sheets, formula text in Base names); a copy's targets are
    the source's, projected; strips and targets on a sheet deleted later are dropped from the
    record checks (a copy can be deleted later).
  - *Oracles* (release, `PROPTEST_RNG_SEED=7`, 2,000 cases each): oracle 1
    (`oracle1_with_structural_ops`), 12 and 13 (`bisimulation_after_a_save_with_structural_ops`),
    14 (`oracle14_structural_2k`), 8 (`oracle8_structural_20k` at 2,000), 11 across epochs
    (`history_across_structural_20k` at 2,000) and 7 (`oracle_7_structural_cases`) pass.
  - *Measured* (S3's fixture and session at 100,000 rows, `measure::structural_ops_cost` with
    `OOXML_KR_ONLY=copy_sheet`, release, median of 3; load average 4.3 before, 4.4 after; a first
    run at load 14.0 → 7.7 gave 7,095 / 6,947 / 3,127 ms): the sequential `copy_sheet` 6,960 ms
    (S1's 6.9 s), the Journal append 7,030 ms (the call on the shadow, plus the inputs and the
    record), the Journal save after it 3,057 ms against a sequential `to_bytes` of 270 ms. Of
    the save (PR #639 round 1 m2, by phase): about 1.5 s is the save counting the shared
    strings of every sheet again (`R4` 1.1 s and its first `scan_sheet` 0.4 s), because
    `commit.rs` takes a copy as a string write (`SheetLogged::Copy => true`); the other about
    2 s is the rebase over the new 100,000-row sheet (its census, `rebase_after_save`, its
    `scan_sheet` and the style registry), which any sheet of that many rows costs. The speed
    work is C2's: its item 3 also covers the Journal's `R4` (a copy adds the source's `t="s"`
    count instead of a recount, as the sequential call does), and the rebase's census is of
    item 4's kind (the copy's census slice once).
  - *Harness follow-ups (#653, #640; tests only, no library change).* Oracle 1's
    `DimensionCarries` gives a copy its source's carried cells (`Pair::step`, after the copy's
    own epoch is observed), so `[E2=9, rename Sales→Sx, E2=3, copy]` and the copy after #650's
    `h1→h3→h1` pass (`a_copy_takes_the_sources_carried_dimension`); a library mutant that skips
    carried marks on the copy's sheet in `changed_by_sheet` fails it. Oracle 11 across epochs
    draws `AOp::Copy` (`Sheet1` to the end, `StateGuids::on` for the F/L twins): noise may
    address a copy's cell (by the copy's ids), a `Sheet1` block does not span a copy, and a
    copy's formula cell takes write-back noise only when no structural op preceded the copy.
    L's record takes the copy's targets and spanned cells from the source, and its Base is
    `Doc::with_copies`. A refused splice draws ids the model does not see, so a copy after one
    is held to P only (`a_copy_after_a_refused_splice_is_held_to_p`). Floor in `across_structural_ops_reaches_every_kind`;
    `CopyNoInheritance` is killed by `the_generated_cases_catch_copy_no_inheritance`. A case
    where a copy runs after L's noise on `Sheet1` was first held to P and the predicates only:
    C1's C7 left the copy's inherited cells as the shadow held them (variant 3's round trip left
    `s="0"`; a style the noise added and dropped reordered a later style write's attributes),
    a departure from §6.2 (#659 round 1 m1), not an allowed difference. #660 (PR #664) fixed
    the library, and oracle 11 byte-asserts those cases again.
- **P — public methods (PR for `impl/xlsx-journal-public-p`).** As §9 decides: the public
  `Journal` gains `set_global_defined_name`, `set_defined_name`, `set_global_defined_names`,
  `set_defined_names`, `set_print_references(sheet, titles, formulas)`, `set_tab_color`,
  `set_tab_color_attributes`, `rename_table`, `rename_table_column` and
  `copy_sheet(source, new_name, position)`, each the `Workbook` method of the same name (the
  `Worksheet` one for print references, with the sheet as a `SheetRef`). They return `()`: the
  sequential calls' reports (`RewrittenLocation`s, `StructuralEditReport`) are not returned, as
  for `add_sheet`. Only the public layer changed (`journal/public.rs`); commit, replay and rebase
  are untouched. Details:
  - *Refusal order.* `set_tab_color_attributes` runs `Workbook::tab_color_is` on the shadow
    before resolving the sheet, so a bad key is refused before a missing sheet, as sequentially.
    `copy_sheet` with a name that names no sheet passes the call a position past every sheet, so
    the call's guards before its source lookup (the structure guard, the new name, the
    position) refuse first, and the call's `NoSuchSheet("#…")` is given back as the name's.
    `set_tab_color`'s `rgb` → attributes is `sheet_ops::tab_color_rgb`, shared with
    `Workbook::set_tab_color` (no output change).
  - *Python.* `Workbook.set_defined_name(name, formula, scope=None, comment=None)`,
    `set_defined_names(edits)` (tuples of 2–4 items), `set_print_references(sheet, titles,
    formulas)`, `set_tab_color(sheet, rgb=None)`, `set_tab_color_attributes(sheet, pairs)`,
    `rename_table`, `rename_table_column`, `copy_sheet(sheet, new_name, position=None)` (the end
    by default, as `add_sheet`) and `set_deflate_level(level)` (ADR-0030 D4, put off to this
    unit by PR #637's review), with their type stubs. A name scope given as a sheet name is
    resolved under the lock; a position is passed on (one past the sheets is the setter's
    `InvalidArgument`). The global name forms are the `scope=None` default.
  - *Tests.* `tests/journal_public.rs`: every method against the sequential `Workbook`
    (names, sheets, cells, tab colours, table part), the no-ops (no seq), 14 refusals with the
    sequential call's kind and message and `Err ⇒ byte-identical`, and truncation back to the
    entry. `bindings/python/tests/test_xlsx.py`: each op, the refusals (byte-identical), argument
    shapes, a transaction rollback, and the DEFLATE level. Hand mutants (the `tab_color_is`
    pre-check removed; the `copy_sheet` name mapping removed) fail
    `p_refusals_are_the_sequential_ones_and_change_nothing`.

- **C2 — `copy_sheet` speed, items 1, 3 and 4 (PR for `perf/xlsx-copy-sheet-c2`).** No output
  byte, refusal or public API changes. Items 2 and 5, the census handover of item 4 and the
  Journal save after a copy are left to the owner (the PR's Open questions). What the unit did:
  - *Item 1.* The retargeting walk (`References::apply`) borrows its path (`locations::find` takes
    `&[(S, S)]` with `S: AsRef<str>`), and in a worksheet's `sheetData` it visits only the cells'
    `f` children, and only when a table is copied; otherwise it skips the subtree. The only
    formula location under `sheetData` is a cell's `f` text (row 4, never prefixed), which only a
    copied table rewrites (`sheet_data_holds_only_cell_formulas` pins this on the location table).
    There is no byte prefilter on the aliases: with a table copied, every cell formula is visited
    (the walk of the formula cells, §8's "when one is"). `VERIFY_FAST_WALK` (on in tests) runs the
    whole walk too and compares the patches, the rewritten locations and the refusal.
  - *Item 3.* The string registry has no per-sheet count, so "the source's count" is not read;
    instead the copy's `t="s"` count (`added_shared_refs`) and `stage_shared_string_count`'s count of
    each census sheet are read from the parsed tree when there is one (`registry::shared_in_tree`:
    every SML `c`, at any depth, whose unprefixed `t` trims to `s`, as `scan_sheet` counts), not by
    serializing and scanning its text. A raw part is still scanned. The count is still a fresh
    count of the text (ADR-0024 F2 is unchanged). `VERIFY_TREE_COUNT` (on in tests) compares each
    tree count with a scan of the serialized tree and asserts that the scan does not fail.
  - *Item 4.* The fork and the live workbook take the narrowed rebuild with the map "old sheets in
    place, shifted past the copy; the copy new" (as `add_sheet`); the fork's `touched` is the
    preview's staged parts (the workbook part). The copy's census slice is scanned on both (no
    handover: under the default policy the copy's own strips stage the copy, so the live slice is
    not the fork's). `verify_narrow` and M6's check run in every test.
  - *Mutants* (hand, switches in `mutant_hooks.rs`, tests in `sheet_ops/copy_sheet_tests.rs`):
    `CopyWalkSkipsTables` (the fast walk skips `sheetData` although a table is copied; killed by
    `mutant_copy_walk_skipping_tables_is_killed`: the verification panics and the copied
    formula keeps `Sales`), `TreeCountRowsOnly` (the tree count stops at the rows; killed by
    `mutant_tree_count_rows_only_is_killed`, `sst/@count` wrong, and by the verification),
    `CopyNarrowUnshifted` (the old sheets keep their index; `maps_sheets` refuses the map and both
    rebuilds fall back to whole ones; killed by `mutant_copy_narrow_unshifted_is_killed`).
    `the_fast_paths_write_the_old_bytes` compares the bytes of every copy (each sheet to the
    first and the last position) of seven workbooks on the fast paths and on the old ones.
  - *Measured* (S1's fixture and session, `measure::structural_ops_cost` with
    `OOXML_KR_ONLY=copy_sheet OOXML_J1G_ROWS=100000`, release, `tools/heavy.sh`, each value a
    median of 3 within one process, three invocations alternating `main` cdb6653d and C2 on
    separate targets; 1-minute load 23.0 → 13.4 over the six, 14.4 → 15.4 over the two without
    the session):

    | Measurement | `main` | C2 |
    |---|---|---|
    | sequential `copy_sheet`, after the session | 7,178 / 7,612 / 7,798 ms | **4,015 / 4,145 / 4,369 ms** |
    | Journal append of the copy | 7,528 / 7,748 / 7,640 ms | **4,019 / 4,372 / 4,509 ms** |
    | Journal save+rebase after it | 3,184 / 3,280 / 3,340 ms | 3,149 / 3,445 / 3,389 ms |
    | sequential `copy_sheet`, no session | 8,410 ms | **4,122 ms** |
    | Journal append, no session / save+rebase | 8,776 / 2,999 ms | 4,717 / 2,944 ms |

    The output hashes (`OOXML_HASH`) of the Journal save and of the sequential `to_bytes` are
    `main`'s in every run. The target of Q7 (2.3 s with items 1–4) is not met: items 2 and the
    census handover are not done. The phases of the Journal append after C2 (one warm run, ms;
    `main`'s from the same binary with `OOXML_C2_OFF=1 OOXML_NARROW_OFF=1`, load 67 → 28, so
    only the ratios hold):

    | Phase | before | after |
    |---|---|---|
    | `fork` | 210 | 146 |
    | parse the source sheet | 894 | 697 |
    | guards, relationship ids, `Identities::apply` | 125 | 109 |
    | `References::apply` | **995** | **0** |
    | parse the patched copy again | 834 | 658 |
    | the copy's `t="s"` count | **532** | **66** |
    | stage the preview plan and the local names | 358 | 388 |
    | the fork's rebuild (census, first visible context) | **1,213** | **677** (the copy's census) |
    | seeds | 56 | 56 |
    | `invalidate` | 479 | 404 |
    | `stage_shared_string_count` | **482** | **58** |
    | stage the live plan | 507 | 432 |
    | `finish`'s rebuild | **1,229** | **696** (the copy's census) |

    The Journal save after a copy (3.3 s, unchanged) is, by phase (ms): R4 1,111 (the string
    registry's activation scanning the copy's text 407, the F2 recount walk itself 91,
    `compact_styles_deferred` 572, not profiled further), serialize 302, then the rebase over the
    new sheet: census 793, `rebase_after_save` 929, a `scan_sheet` of the copy's text 419, the
    style refresh 453.
  - *Item 2, first step (#654; owner 2026-12-20: no new `ooxml-core` API, no design change).* The
    copy reads a part of its graph from the fork's tree, instead of `read_part` and a parse, when
    the tree is unedited: `parsed_part` is `Some` and `part_rev == Original(doc.source_id())`
    (`copy_sheet::unedited_tree`). That one comparison is "not dirty, not detached, and parsed from
    this archive's entry" (ADR-0032 G1), and then `doc.source()` is the text `read_part` returns, so
    the guards, the ids, the walk and the patch spans are the same and so are the bytes. A dirty,
    detached, raw or foreign tree is parsed from its current text as before. The tree is cloned
    (`ids.apply` needs `&mut Workbook` while the tree is borrowed from its package); the patched
    copy is still parsed again ((B) of the PR's question is not taken). Without a session the
    source is the first visible sheet, parsed at open, so the copy takes this path; after a
    session writes to it, it does not until the session is saved: the save (`to_bytes`, the
    rebase) moves the tree's source id to the new archive and leaves it clean and not detached,
    so it is unedited again and the next copy reads it (review m1; `a_saved_tree_is_reused_again`
    pins it: write, `to_bytes`, `copy_sheet`, `REUSED_TREES` grows and the parts are the old
    path's).
    `REUSE_TREE_OFF` (`OOXML_C2_OFF=1`) takes the old path; `the_fast_paths_write_the_old_bytes`
    compares against it and asserts that some copy read a tree (`REUSED_TREES`).
    `only_an_unedited_tree_is_reused` pins the first visible sheet (reused), a copy (clean and
    detached: not reused) and an edited sheet (dirty: not reused). Mutants (`mutant_hooks.rs`):
    `CopyReusesEditedTree` (any parsed tree; killed by `mutant_copy_reusing_an_edited_tree_is_killed`,
    the copy loses the session's edit of the source) and `CopyReusesCleanTree` (only the dirty
    check; killed by `mutant_copy_reusing_a_detached_tree_is_killed`). A clean, non-detached tree
    with another archive's source id cannot be built through the public API; the comparison
    covers it as G1's tests cover `part_rev`. So the mutant that drops the source-id comparison
    (`Original(_)` only) survives and is equivalent (review n1): a staged tree is not detached
    only when `stage_part` found its source equal to the original entry's bytes. Oracles 7, 8, 13 and 14 (release, `--all-features`,
    `PROPTEST_RNG_SEED=7`, 2,000 cases each) pass.
    *Measured* (as above, `main` a10288ae and this change on separate targets, alternating, three
    runs each; the machine was shared and the 1-minute load was 12–58, so only the phases are
    meant to be read): the Journal append's phases without a session were parse 705 ms plus
    `read_part` 64 ms on `main`, and 109 ms (the clone) with no `read_part` on this change (one
    warm run at load 46–62). The totals (ms, main / this):

    | Measurement | `main` | this change |
    |---|---|---|
    | sequential `copy_sheet`, no session | 4,122 / 4,489 / 4,176 | 3,678 / 4,580 / 3,519 |
    | Journal append, no session | 4,005 / 4,218 / 4,479 | 3,659 / 3,494 / 8,061 |
    | sequential `copy_sheet`, after the session | 4,173 / 4,377 / 10,674 | 4,067 / 5,647 / 7,651 |
    | Journal append, after the session | 4,134 / 4,126 / 5,056 | 3,974 / 4,595 / 4,483 |

    After the session the source is dirty, so no change is expected there. The output hashes
    (`OOXML_HASH`) of the Journal save and of the sequential `to_bytes` were `main`'s in every run.
  - *The census from the tree (#655; owner 2026-12-20: no new `ooxml-core` API, no design
    change).* `formula_census` walks a census sheet's parsed tree (`scan_parsed_sheet`, as it did
    for a dirty tree) whenever the tree is what `read_part` reads (`workbook::census_tree`): a
    dirty or detached tree (`read_part` serializes it, the argument the dirty walk already relied
    on), or a clean, not detached one with `part_rev == Original(doc.source_id())` (#654's check:
    `read_part` is `doc.source()`, the text it was parsed from). A raw part, or a clean tree with
    another source id, is scanned from its text as before; orphan sheet parts are still scanned
    from text. This covers the copy (a clean, detached staged tree) on the fork and on the live
    workbook, every whole or narrowed rebuild's scanned sheets, and the rebase after a save (the
    rebased trees are clean, not detached, of the new archive). The census is not written, so no
    output byte changes. `VERIFY_CENSUS_TREE` (on in tests) scans the text beside every walk and
    panics unless the slice (cells, index, `vm`, implicit references, block) and the refusal are
    the same; `CENSUS_TREE_OFF` (`OOXML_CENSUS_TREE_OFF=1`) takes the old path.
    `the_census_walks_clean_trees` pins the copy's walk and a Journal session (write, copy, save,
    write, copy, save) whose parts equal the old path's; `the_fast_paths_write_the_old_bytes` runs
    its old side with `CENSUS_TREE_OFF`. Mutant `CensusTreeDropsText` (the walk drops the cells'
    text) is killed by `mutant_census_tree_dropping_text_is_killed` (the verification panics).
    The mutant that drops the source-id comparison is equivalent, as for #654 (n1). The census,
    like #654's copy and the text memo, now relies on a clean tree being equal to its source; the
    sheet mutant `TableNoEpoch` breaks that on purpose (it marks restored nodes clean), so its save
    runs without the verification (review m2). `the_census_walks_clean_trees` asserts that the
    saves' rebases walk rebased trees (`CENSUS_FROM_ORIGINAL`, review m1).
    *Measured* (`measure::structural_ops_cost`, `OOXML_KR_ONLY=copy_sheet OOXML_J1G_ROWS=100000`,
    release, `tools/heavy.sh`, `main` 91879434 and this change on separate targets, alternating,
    three invocations each, each value a median of 3 within one process; every invocation started
    at a 1-minute load below 4 (3.54–3.89), which rose to 5.0–5.7 during it):

    | Measurement | `main` | this change |
    |---|---|---|
    | sequential `copy_sheet`, after the session | 3,753 / 3,841 / 3,703 ms | **3,308 / 3,388 / 3,636 ms** |
    | Journal append of the copy | 3,876 / 3,783 / 3,776 ms | **2,999 / 2,977 / 3,096 ms** |
    | Journal save+rebase after it | 3,020 / 3,020 / 3,014 ms | **2,600 / 2,618 / 2,619 ms** |

    By phase (one warm Journal run, `OOXML_PHASES=1`): the fork's `formula_census` 624 → 221 ms,
    `finish`'s 632 → 217 ms, the save's rebase `formula_census` 662 → 227 ms. The output hashes
    (`OOXML_HASH`) of the Journal save and of the sequential `to_bytes` were `main`'s in all 18 runs.
  - *#656 U4: the live plan takes the copies by value.* `stage_copies` takes the `PartCopy`s as an
    iterator: the live plan, their last use, moves the copied trees in; the preview still clones
    them (taking the fork's applied tree back would need a new `ooxml-core` API, U4b, not done).
    No output byte, rejection or public API changes.
  - *#656 U1: the `sst` activation counts from the tree (owner 2026-12-20: no new `ooxml-core`
    API).* `SharedStrings::activate_inner` and `sst_counts_with`, for a census sheet the text memo
    has no entry for, take its `t="s"` count from `registry::shared_in_part`, which now walks the
    tree under the census's condition (`workbook::census_tree`: dirty or detached, or clean with
    `part_rev == Original(doc.source_id())`) and otherwise scans `read_part` as before; so does
    `stage_shared_string_count`, which walked any parsed tree. The copy of `copy_sheet` (a clean,
    detached tree with no memo entry) is no longer serialized and scanned at the Journal save's R4.
    The tree count is **not** written into the text memo (ADR-0032 §3: an entry describes a source
    text, and a detached copy has none). No output byte changes. `VERIFY_TREE_COUNT` (on in tests)
    now also compares each such count with a scan of `read_part` (the text the old path read) and
    panics on a difference; the existing mutant `TreeCountRowsOnly` breaks the walk. The read pins
    (`journal/tests/read_counts.rs`) gain a `copy` sequence whose save reads no `sst_sheet` (was 1),
    and the `full` sequence's full-rebuild save and next string write walk the 2 re-rendered
    (dirty or rebased) sheets instead of scanning them (`sheet_scan` and `sst_sheet` 2 → 0).
  - *#656 U2: the style activation reads the census sheets from the tree (owner 2026-12-20: no
    new `ooxml-core` API).* In `scan_parts`, a census sheet that takes nothing from the text memo
    (no entry, no style delta) and whose tree the census walks (`workbook::census_tree`) takes its
    largest `s` and its `t="s"` count from one walk of the tree (`style_value` of every element:
    `c/@s`, `row/@s`, `col/@style`, SML namespace, unprefixed attributes, trimmed), not from
    `scan_sheet`. Its `numFmtId`/`dxfId` ids are still read from the text (`part_ids`). Other
    sheets are scanned as before. **What goes into the text memo** (ADR-0032 §3): a walk is
    recorded as the scan it replaces was, under `TextMemo::record`'s rule (only under the source id
    of the part's current text, and only an id of the package's archive). So the walk of a clean,
    non-detached tree (`part_rev == Original(doc.source_id())`: parsed from that entry, so its text
    is that source) is recorded, and the style delta and the `sst` activation keep taking it; a
    dirty tree's text has no id, and the detached copy of `copy_sheet` has a fresh id
    (`parse_with`), not one of the package's archive, so nothing of either is recorded (after the
    rebase the copy is a clean `Original` tree, and its walk is recorded). The Journal save's R4
    style activation (the copy is detached) and its deferred
    `refresh_styles_registry` (the copy is `Original` after the rebase) no longer scan the copy. No
    output byte changes. `VERIFY_TREE_COUNT` (on in tests) compares each walk with a scan of
    `read_part` and panics on a difference. The read pins (`journal/tests/read_counts.rs`): every
    open scans one sheet fewer (`sheet_scan` 3 → 2: the sheet parsed at the open is walked), the
    `copy` sequence's save scans none (2 → 0), and a style write after it, new in the sequence,
    reads as on `main` (nothing; its save `style_part` 2).
  - *#656 U3: `copy_sheet` keeps both registries (owner 2026-12-21: "keep them", the ADR-0024 C6f
    pattern).* A copy adds no `si` and no `xf` and repeats only ids the package already holds, so a
    fresh activation of the new package gives the registries the op started from, except the
    string registry's `refs`: it goes up by the copy's `t="s"` cells less the cells the op strips
    (`Change::refs_to_lower` is now `removed_shared_refs − added_shared_refs`, the same delta the
    staged `sst/@count` takes). The copy sets `Change.keep` to `Keep::ALL`, with the style registry
    dropped when the new name or a rewritten formula or local name has a scan name
    (`unless_style_scan_text`, as `rename_sheet` does: a local name `numFmtId='900'!$A$1` repointed
    at a copy named `950` moves the scan's `numFmtId` maximum); the strips go through
    `style_removal` as for the other ops. No output byte and no refusal changes.
    `VERIFY_COPY_KEEP` (on in tests, off in the measurements) compares, after every copy, a kept
    string registry with a fresh activation in full, and for a kept style registry, the fresh
    activations before and after the copy in full (`Styles::dump`), and the kept registry with the
    fresh one when it equalled one before the copy (a registry writes used holds `max_ref` as a
    memo). Pins: `journal/tests/keep.rs` gains three copy cases and the scan-name cases;
    `journal/tests/read_counts.rs` pins the sequential string and style writes right after a copy
    at no read (the mutant `STRUCTURAL_DROPS_REGISTRIES` reads the sheets again), and the Journal
    `copy` sequence's save reads less (see the PR).
  - *#656 U6a: the copy's row index is the source's (no new `ooxml-core` API).* After the fork's
    narrowed rebuild, `copy_sheet` inserts a clone of the source's row index (when the fork has
    one) as the copy's, so `invalidate`'s `plan_strip` no longer builds it with `ensure_index`. The
    copy's tree is a parse of the source's current text with only attribute values and formula text
    patched, so its `sheetData` and rows hold their items where the source tree does, except where
    an edit or a rebase left an empty or two adjacent text items (a reparse drops or merges them):
    `copy_index` checks the source's `sheetData` and rows for that and then leaves the index to
    `ensure_index`. No output byte, refusal or public API changes. `VERIFY_COPY_INDEX` (on in
    tests, off in the measurements) compares the taken index with a fresh `SheetIndex::build` of the
    copy's tree and panics on a difference; `copy_sheet_tests` pins the path (no index build in the
    copy of an edited source, one after `prune_empty_cells` left adjacent text items), and the read
    pin of the Journal `copy` sequence's `copy_sheet` drops the copy's index build (`index` 1 → 0).
- **#778 — an inherited mark's `base_formula` is the source cell's base one
  (`fix/xlsx-778-fullcalc`, PR #783).** §6.2 gave every inherited mark `base_formula = false`
  ("missing in the Base"), so a copied formula cell counted as a formula the session added:
  Commit's live-cell test (a content mark, `commit.rs`) and the dying-cell test of a row or column
  delete and of `delete_sheet` (`formula_changed_among`) set `fullCalcOnLoad` where the
  sequential side does not (a formula written over a Base formula, then the copy; a style-only
  change, the copy, then the copy's cell deleted). R3 judges the session net, and the net base of
  a copy cell is its source cell's base, not the source's state at the copy: `copy_inputs` takes
  the source mark's base formula-ness as `formula_changed_among` reads it (the carried mark's
  `base_formula`, else the tracked `base_p`), and `copy_marks` gives it to the copy's mark
  (a copy of a copy passes it on); `base_s = None` stays. The copy's own record
  (`removes_calc_chain`) is decided at the copy, though: a content-marked source cell whose
  formula-ness at the copy differs from its base one is a sticky formula-set change
  (`dead_fx_changed`, set once the copy succeeds; PR #783 round 3 M1), or a formula later written
  on the copy's cell would be neither in the copy's record nor a change against its base (the
  Journal kept calcChain without the cell and set no flag). So the Journal flags only when a write
  on the source or on the copy changed a cell's formula-ness, against its base or as the copy saw
  it, which the sequential side flags too (at that write):
  a formula written on an empty source cell, the copy, then the source cell written back to no
  formula leaves the copy's formula an added one, and both sides flag (PR #783 round 2 M1).
  `formula_changed_among` also skips a cell with no content mark (no tracked or carried
  `content_seq`), as Commit does: such a cell has its base formula-ness. A number written over
  the copy's formula now sets the flag on both sides (on main the Journal missed it); a formula,
  number, formula round trip on the copy sets the sequential flag (sticky) and not the Journal's
  (oracle 1's allowed direction). Pins: `oracle1::full_calc_after_a_copy`,
  `structural::a_dead_cells_formula_change_is_kept` (a carried content mark under a style-only
  tracked entry).
- **#791 — the coverage floors split between the oracles' generator and focused ones
  (`test/xlsx-791-floors`, PR #805).** §9's "a coverage floor on `structural_case_s`" was one
  deterministic stream of `structural_case_s` that each test drove and counted, with floors near
  what the stream gave, so adding or reweighting an unrelated arm pushed them under. Now
  `oracle1::the_oracles_generators_draw_every_arm` draws 480 cases of `structural_case_s` without
  driving them and floors how often each unit's arm is drawn (structural ops, copies, name ops,
  tab colour, table and column renames, the Thread fixture's removal at `B2`) and every step of
  `fault_s`, at about a third of what it draws. What follows a draw (accepted, refused or no-op,
  GUIDs, inherited marks and recorded strips, `B2`'s path) is floored by the unit's coverage test
  on `focused_case_s(Some(Focus::…))`: `structural_case_s` with that arm weighted six times and
  the structural slot twice the keyed ops (or the Thread fixture only); `focused_case_s(None)` is
  `structural_case_s`, its stream unchanged. No floor was lowered.

## Open questions for the owner (decided 2026-12-17)

All eight are decided (§0). The options are kept for the record; the chosen one is marked
**chosen**.

1. **Order.** (A) N and T in parallel, then R, then C1; C2 at any time (**chosen**; recommended: the
   small units first prove the epoch-closing path for non-sheet ops that C1 needs). (B) C2 and C1
   first, because `copy_sheet`'s cost is the largest user-visible gain.
2. **Public methods** on the public `Journal` and in the Python binding. (A) each unit adds
   its own; (B) one unit P after C1 (**chosen**; recommended: the units stay in `ooxml-xlsx`, and the
   binding's names and argument forms are designed once); (C) the op set only, no public method
   for now.
3. **`copy_sheet` of a source the session changed.** (A) the copy inherits the source's
   changed set (§6.2, **chosen**, with B1's recorded strips); (B) `JournalUnsupported` while the source's changed set is
   not empty (smaller C1; callers save first).
4. **GUIDs of a copy.** (A) logged and fed back at replay (§6.3, **chosen**: a GUID stays unique across files); (B)
   deterministic GUIDs in the Journal (oracle 1 is handled the same way as for (A), §6.3 (4)); (C)
   refuse copies that need GUIDs.
5. **`set_autofilter`'s name edit without an epoch** (§3, *Interactions*). (A) N decides it
   with a fixed case and moves the call to the epoch-closing class only if the case fails
   (**chosen**, by Claude; a failing case is a main bug and gets an Issue at once, m7); (B)
   move it now.
6. **Implementer.** CLAUDE.md's exception for ADR-0024 (a Claude subagent instead of Codex)
   reaches these units, as it did for ADR-0029 and ADR-0030, because they extend ADR-0024's op
   set. Which model: (A) Sonnet, as for ADR-0024's units; (B) Opus, as for ADR-0029 and ADR-0030;
   (C) Codex. **Chosen** (owner): a Claude (Opus) subagent, as (B).
7. **C2's target.** (A) reported, not a gate: ≤ 2.3 s at 100,000 rows with items 1–4, ≤ 1.5 s
   once item 5 and the preview apply are dealt with (§8, m1) (**chosen**, by Claude); (B) a
   gate in CI's measurement job.
8. **Everything else stays out.** The other "no op" rows of Context stay unreachable through
   the Journal until a later ADR names them (**chosen**, by Claude), or the owner names the next
   ones now.

## Appendix A. The spike patch

Not committed. On `8f159641`:

- `sheet_ops/copy_sheet.rs`: `tick`/`prof` phase timers around `fork`, the part loop (and inside
  it: `read_part`, parse, guards and relationship ids, `ids.apply`, `refs.apply`,
  `patches.apply`, reparse, `scan_sheet`), staging the preview, `formerly_everything`, the
  preview apply, the fork's `rebuild`, the seeds, `invalidate`, `stage_shared_string_count`,
  staging the live plan and `finish`.
- `sheet_ops/mod.rs`: timers around `pkg.apply` and the rebuild inside `finish`.
- `journal/tests/measure.rs`: `spike_copy_sheet_cost` (`large_workbook(100_000)`, with and
  without the 2,000-write session; the copy, then `to_bytes`) and
  `spike_copy_sheet_strips_by_policy` (S2).
- `measure::structural_ops_cost` unchanged, run with
  `OOXML_KR_ONLY=add_sheet,set_tab_color,set_defined_name,set_print_references,rename_table,rename_table_column`
  and `OOXML_PHASES=1` (S3).
- **ADR-0039 M3 DN (§3 `NameEdit`).** `NameEdit` gained `hidden: Option<bool>` (`None`: leave it, or write none on
  a new name; `Some(true)`: set; `Some(false)`: remove the attribute on an existing name) and `clear_comment: bool`
  (remove the `comment` attribute of an existing name when `comment` is `None`). Both are logged and replayed as
  part of the edit; no new op kind. `Journal::replace_defined_name` uses them to replace a name in place, so
  attributes the native cannot read and the name's position stay. Oracle 1's `NameG` draws both.
