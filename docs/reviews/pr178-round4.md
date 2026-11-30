# PR #178 review round 4 (Opus via herdr-cocla)

- range: 15638fa..9e6fef9 (docs only)
- verdict: YES (optional nit D1)
- job: 01a22abd-a16d-7adf-a044-3bf0f54e2cf0

SUMMARY: CONFIRMED. 9e6fef9 only rewords the B1 note, and no code has changed since 776dbbe (`git diff --stat 776dbbe...` touches only the ADR). Every C1 point is addressed.

## C1
- ADDRESSED: "state equals its snapshot's (§4.4; the cache is not compared)".
- ADDRESSED: both input cases are covered. With a changed input, `finish_calc` strips the cell and the subset clause fails; without one, the snapshot's cache is kept and oracle 1 passes.
- ADDRESSED: the two seed tests are named (`written_cache_survives_unless_an_input_was_written_later`, `identical_rewrite_sets_no_flag`).

## D1 (nit, optional)
**Two small imprecisions in the reworded note**

Evidence: `docs/adr/0024-xlsx-edit-journal.md:448`, "(still 2 vs 4, but oracle 1 passes)" and "Two finish_calc tests pass such a write as a seed anyway".

"2 vs 4" relies on values the note never introduces (`cached_pair`'s B1 Base cache 2 and the supplied 4). `identical_rewrite_sets_no_flag` rewrites the same text with `CellValue::Empty`, so it supplies no cache; it is a same-text rewrite that R2 restores, not a write that drops a supplied cache.

## Verdict
converged: **yes** (Blocker 0 / Major 0 / Minor 0 / nit 1)
