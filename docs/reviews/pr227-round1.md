# PR #227 review round 1

Claude Opus reviewed head `e2ed7b4b` under ADR-0023 U3. The read-only herdr-cocla review found no Blocker or Major.

PR #227 (head e2ed7b4b, ADR-0023 U3, #223) has no Blocker or Major found by reading the code. Worksheet::used_range and first_free_row follow ADR-0023 §3 and §4: Values counts formulas, explicit empty strings and merges with a content-bearing anchor, and ignores style-only cells; Stored delegates to stored_extent; the column variant counts merges that span the column; a full sheet returns None. Two plausible Minor findings were not confirmed: a malformed t="d" value counts as content and is never decoded, and content_extent indexes contexts[&sheet] directly. A third point is a nit: the Stored column variant can return InvalidValue. The scratch probe meant to confirm them did not compile (merge_cells is not a Worksheet method), and the result was requested before a rerun. The release measurement on 1M cells and CI were pending.

## Findings

### m1 (Minor)

crates/ooxml-xlsx/src/worksheet.rs CellRef::has_extent_content (arm CellValues::Error | String | Date)

ADR-0023 §3 says a value that cannot be decoded is an error (InvalidValue), not silently skipped, and that the content rule matches ADR-0021's `formula().is_some() || value != Empty`. has_extent_content treats every t="d" cell with a <v> as content without parsing it. Scenario: <c r="B2" t="d"><v>garbage</v></c>. used_range(Values) returns B2:B2, while CellRef::value() probably returns InvalidValue for the same cell, so the two rules disagree. Not confirmed by a probe. Suggested fix: run the same ISO-date check that value() uses, and add the case to the malformed-values test.

### m2 (Minor)

crates/ooxml-xlsx/src/worksheet.rs content_extent: `self.wb.contexts[&self.sheet].merges`

content_extent indexes the per-sheet context map directly. Workbook::rebuild_with_empty clears contexts after a structural edit and reloads only the first visible sheet. If a Worksheet handle on another sheet calls an operation that rebuilds (for example a sheet-level structural op) and then used_range(Values) or first_free_row on the same handle, the index panics instead of returning an error. Worksheet::index() uses the same expect pattern, and it is unverified whether every rebuilding path reloads the context for the handle's sheet. Other readers such as range.rs:511 (`merged_ranges`) use contexts.get(..).map(..).unwrap_or_default(). Suggested fix: use the same defensive get, or return an error, and add a test that calls used_range after a structural edit through the same handle on a non-first sheet.

### n1 (nit)

crates/ooxml-xlsx/src/worksheet.rs content_extent (Stored with a column)

first_free_row(Some(c), Stored) checks the content of merge anchors and always loads the shared-string index. A malformed merge anchor therefore makes the Stored column variant return InvalidValue, while used_range(Stored) and first_free_row(None, Stored) never decode values. This matches the letter of ADR §4 ('merge with content'). It is worth a sentence in the ADR note or a test.

## Verification

- gh pr view 227: head e2ed7b4b, base aaa5bc2a, one commit, 6 files (merge-base 6257d57a). Read the three-dot diff: journal/extent.rs, worksheet.rs (UsedRange, has_extent_content, used_range, first_free_row, content_extent), lib.rs export, tests/range_extent.rs (head only) and the ADR-0023 U3 note. Read ADR-0023 §3 and §4, oracles 6 and 8, and the U3 delivery row via git show of the merge-base.
- Code check: Values includes f, t=str with <v/>, inlineStr with <is>, t=s with any valid index and t=e, and excludes style-only cells. Number, shared-string and bool values are validated and return InvalidValue. Merges are keyed by anchor and widened only when the anchor has content. The column filter keeps merges that span the column. first_free_row returns None at MAX_ROWS and validates the column with CellIndex::new.
- Journal: used_range and first_free_row return Broken when the journal is broken, otherwise settle() and read the shadow. Content checks do not depend on cached values, so pending strips do not change the answer (ADR §3, last bullet). Workbook wrappers are deferred to #209 as the task allows.
- Performance: one pass over cells() plus a HashMap of merges per call. Shared strings use the per-generation cached item index, with no string clones. The column variant still scans every cell of the sheet (O(N)), which fits ADR m6. The PR body says the release measurement on 1M cells was still running.
- Scratch probe for m1, m2 and the merge, same-session and decode cases did not compile, because merge_cells is not a Worksheet method. The result was requested before a rerun, so m1 and m2 remain PLAUSIBLE, not CONFIRMED.
- CI on e2ed7b4b at review time: IN_PROGRESS or QUEUED.
- Scratch export, build target and the temporary pr/227 ref deleted. No project files, comments, pushes or merges.

## Follow-up reproduction

At `9fc2cc70`, opening a second worksheet, merging `D3:E8`, inserting a row, and calling `used_range(Values)` on the same worksheet handle panics because the grid rebuild cleared its context. `CellRef::value()` accepts the stored ISO-date string as `CellValue::Date`, which matches the U3 content check.
