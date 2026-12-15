# PR #294 Opus review, round 1

Validated read-only Opus review, recorded by Codex.

- Reviewed commit: `85a43c2c48e0b8d13bd2869f67b3c99ae0609b57`
- Base: `56e9c63ef6c7027d9b4b743df7eefbae69df6ef8`

PR #294 @ 85a43c2c48e0b8d13bd2869f67b3c99ae0609b57, base 56e9c63e: 0 Blocker / 0 Major / 3 Minor / 2 nit. Converged on Blocker/Major. m1: an unaffected note with an unusual anchor now blocks edits. m2: a box-only move misses a threaded cell without a matching uid. m3: no caught mutant is shown, and some refusals lack tests. Source reading only; CI was still mostly pending. No merge recommendation.

## m1 (Minor) — A note the edit does not touch can now block an edit that used to succeed

`crates/ooxml-xlsx/src/comments/grid.rs`

Note in A1, anchor '1, 15.5, 0, 2, 3, 15, 4, 4' (or an Anchor holding an XML comment, entity or CDATA), then insert_rows(100, 1). On main, check_object reads node.text() and parses only the two markers on the edited axis, both before the band, so the edit succeeds. Here text_span or the i32 check on all eight fields returns StructureBlocked before anything is known to move.

Read the two axis markers first and decide whether anything moves. If not moved and no marker changes, continue and leave the node to check_object. Apply the spelling and eight-field checks only to a shape that will be rewritten. Add this case as a test.

## m2 (Minor) — A box-only move on a threaded cell is recognised only through xr:uid

`crates/ooxml-xlsx/src/comments/grid.rs`

C3 has a threadedComment whose fallback note lacks xr:uid or has a different one. insert_rows(3, 1) leaves C3 in place and moves only the box. The generic threadedComment guard looks at the ref, which is before the band, and is_fallback finds no match, so the fallback's shape is changed. ADR-0017 §4.1 treats any cell with a thread as threaded, and the task keeps affected threads refused.

Also refuse when the thread part has an entry on this cell (threads::at, or a set of entry cells). Build the id and cell sets once; the current scan is notes x entries. Test box-only with a matching uid and without one.

## m3 (Minor) — The mutation evidence does not show a caught mutant, and several refusals are untested

`crates/ooxml-xlsx/tests/phase7_note_grid.rs`

The local mutation log ran only insert_then_delete_restore_original_note_and_box_bytes, and it passed. That test cannot catch a one-corner mutant, because the unmoved corner is restored trivially. The mutation checkout is clean at 85a43c2c, so I could not tell what was mutated. The affected_unsupported_shapes test uses is_err() alone, so a refusal for the wrong reason passes.

Run the one-corner mutant against the whole file (the row/column, box-only tests compare exact anchors and should fail) and record the failing test in the PR. Assert kind and place per case. Add: shape in v:group and in mc:AlternateContent, orphan Note shape, shared comments part, column insert off the grid, and column deletion of a cell and corner.

## n1 (nit) — The leftover-ownership error can name either part

`crates/ooxml-xlsx/src/sheet_ops/grid/features.rs`

When both patches are left over (for example both parts have an unexpected content type), HashMap iteration order picks the part in the error. The success report is deterministic: entries follow part order, then cell order.

Keep the patches in a BTreeMap, or report the smallest name.

## n2 (nit) — Every grid edit now reparses comments and VML

`crates/ooxml-xlsx/src/comments/grid.rs`

plan_note_grid parses both parts on each edit, even when no note is affected. Changed parts are parsed again in objects() and once more after patching. On main the cached xml_part tree was used. A loop of single-row inserts on a sheet with many notes pays this each time.

Return early when no comment cell or shape marker reaches the band, or pass the parsed document along with the patch. Not a gate.

## Disposition

- m1 and m2 have focused regressions. The note planner checks only active anchors for rewriteable lexemes and indexes thread cells and IDs once.
- m3 tests exact refusal kinds and locations. The one-corner mutant fails `inserting_between_note_and_box_moves_only_the_box` and `row_insert_and_column_delete_keep_note_markup_and_offset_fields`.
- n1 uses deterministic part order. n2 stays a performance follow-up.
