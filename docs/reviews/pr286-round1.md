# PR #286 Opus review, round 1

Validated read-only Opus review, recorded by Codex.

- Reviewed commit: `281abf558f41a8b5fefd57899974fb1d32eebf49`

PR #286 @ 281abf558f41a8b5fefd57899974fb1d32eebf49, base c69884c7: NOT converged. Blocker 0 / Major 1 / Minor 3 / nit 2. M1: read_range panics on the same Worksheet handle after a structural edit on a sheet other than the first visible one; U3 already handles that state. The cache-mask hook cannot call would_strip as #281 describes (m1). Source reading only; nothing was executed. No merge recommendation.

## M1 (Major) — read_range panics on a Worksheet handle after a structural edit on a sheet other than the first visible one

`crates/ooxml-xlsx/src/read_range.rs`

Book [First, Data]; let mut s = wb.worksheet_mut("Data"); s.merge("D3:E8"); s.insert_rows(1, 1); s.read_range(D4:E9, default). rebuild_with_empty clears contexts and indexes and reloads only first_visible (workbook.rs:445-449). checked_merged_ranges then sees no context, so it reports Malformed and drops the merge roles; cells_in_range calls index(), whose expect("indexed when the worksheet was opened") panics (worksheet.rs:716).

U3 handled the same state: extent_index (worksheet.rs:1300-1307) and tests/range_extent.rs extent_reads_keep_working_on_the_same_handle_after_a_grid_edit. cells() has the same older panic, but read_range is a new public API that must return a Result. Found by reading; not executed.

Call self.wb.load_context(self.sheet)? after the size guard; it is a no-op when the context is present, and restores merges and the index. Add the U3-style test asserting values and merge roles on the same handle.

## m1 (Minor) — The cache-mask hook cannot call would_strip

`crates/ooxml-xlsx/src/read_range.rs`

would_strip takes &mut Workbook and returns Result<bool> (edit.rs:1644). The hook is FnMut(CellIndex) -> bool, called while the reader holds the workbook through the cell iterator, so U4c cannot borrow the shadow inside it and has no way to return an error.



Either state that U4c builds pending_strips(inputs) (edit.rs:1614) once and passes a set lookup, or split the reader so candidate cells are collected first and asked afterwards. ADR-0024 §6.1 and #281 ask for would_strip per cell, not the whole set (§6.1's reason is the cost of a set per getter, which a single dense read does not repeat), so the pending_strips form needs a recorded decision. Settle this before U4c. No runtime effect in U4a.

## m2 (Minor) — Acceptance cases from #281 without an assertion

`crates/ooxml-xlsx/tests/read_range.rs`

No assertion for: ReadValue::Time from a numeric cell (only ISO), Time format with serial >= 1 giving DateTime, Unavailable("untranslatable"), vm/rich_value, a stored merge member, a cached date on a formula cell, t="d" in a 1904 workbook. Returning DateTime for every numeric Time cell would pass: formats 18-21, 45 and 47 check date_kind only.



Add these cases. Put mutation results, with the failing test, in the PR body; it says the 1904 epoch mutation is still running.

## m3 (Minor) — The no-op oracle differs from ADR oracle 1 without a record, and skips silently

`crates/ooxml-xlsx/tests/read_range.rs`

Oracle 1 says to_bytes is byte-identical to the input; the test compares with a pre-read save because 30 archives already differ. A book that fails to open, or a sheet whose used_range errs, is skipped without a count, and the floor is 50 of 272 reads.

The proof is sufficient for the claim that reading changes nothing: whole saved archive before == after, original entry records unchanged, same package generation, no dirty part. The 30 envelopes are a Layer 1 matter and need no change here.

Record the baseline rule in the ADR U4a note. Assert the exact read count (272), the four refusals and the number of skipped books and sheets.

## n1 (nit) — A time just below 1 reads as 00:00

`crates/ooxml-xlsx/src/read_range.rs`

Serial 0.999999999 with format 21: from_serial rounds to the next day at 00:00, and from_hms drops the day, giving Time(00:00:00).



Document it, or return Number or DateTime when rounding carries into the next day.

## n2 (nit) — Typed and Serial disagree on ISO dates outside the serial range

`crates/ooxml-xlsx/src/read_range.rs`

t="d" 1800-01-01 (or a 1903 date in a 1904 book): Typed returns DateTime, Serial returns InvalidValue and fails the whole range. ISO fractions over 3 digits and offsets such as +09:00 also fail the whole read.



State these in the U4a note; they follow the ADR's unparsable rule only loosely.

## Questions

- For U4c: is one pending_strips set per read_range acceptable instead of would_strip per cached cell (m1)?
- The LibreOffice-pinned formula fixture stays open, as the PR body says.
