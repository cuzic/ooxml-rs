# PR #294 Opus review, round 2

Validated read-only Opus review, recorded by Codex.

- Reviewed commit: `3b044b7c821428e4036e61b2c9b373c58241341d`
- Base: `56e9c63ef6c7027d9b4b743df7eefbae69df6ef8`

PR #294 @ 3b044b7c821428e4036e61b2c9b373c58241341d, base 56e9c63e: 0 Blocker / 0 Major / 0 Minor / 1 nit. m1, m2, m3 and n1 are resolved; n2 is deferred and recorded. n3: the PR body is out of date. Reading only; CI was still mostly pending, and main has moved to b98d4ed0. No merge recommendation.

## Prior findings

- m1: resolved: the decision to move uses anchor.text() and the two markers on the edited axis; the spelling and eight-integer checks run only when the note or a corner moves. A fractional offset and an XML comment in an unaffected anchor are tested with the note and VML records unchanged
- m2: resolved: cells and ids of all threadedComment entries are indexed once, and either a cell match or a uid match refuses. The box-only test covers no uid, the matching uid and a different uid, each with exact part and place and identical bytes. A fallback with no thread entry on its cell or with its id still moves as a regular note. An unparsable thread ref refuses before any change
- m3: resolved: each shape case asserts part and place, both shared-part cases assert PartNotEditable. Group, AlternateContent, orphan Note, shared comments, column deletions (cell and either corner) and column off-sheet were added; the column deletions match StructureBlocked without a place. Both mutant logs show a failing test: inserting_between_note_and_box_moves_only_the_box on the exact anchor, and row_insert_and_column_delete_keep_note_markup_and_offset_fields on StructureBlocked at 'anchor'
- n1: resolved: BTreeMap, so the part named is deterministic
- n2: deferred as a performance follow-up, recorded in the review file; acceptable, it was not a gate

## n3 (nit) — PR body verification

The PR body records 11 focused tests and both failing tests under the one-corner mutation of `85a43c2c`.
