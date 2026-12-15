# PR #286 Opus review, round 2

Validated read-only Opus review, recorded by Codex.

- Reviewed commit: `46de1940cf6d4dc7b596d8cbca44b0f41c5e356a`
- Base commit: `9359c31db4044671e151e1f2b8a6d0adf8e6de0c`

PR #286 @ 46de1940cf6d4dc7b596d8cbca44b0f41c5e356a, base 9359c31d: Blocker 0 / Major 0 / Minor 1 / nit 1. Converged on Blocker/Major. Round 1's M1, m2, m3 and n1 are resolved; m1 is resolved for lifetime and errors, with its candidate rule now m4; n2 is documented, with n3 left. Main sync is clean. Source reading only; CI was still mostly pending. The LibreOffice formula fixture and whole-archive acceptance remain open. No merge recommendation.

## Prior findings

- M1, m2, m3 and n1 are resolved. The baseline save already rewrites ZIP envelope data in 30 inputs, and the fixture checks keep that measurement separate from the Layer 1 comparison.
- m1's lifetime and error propagation are resolved. The U4c twin oracle also needs an invalid-cache case: the range seam can hide an invalid cached value on a masked candidate, while `read_settled` currently projects the value before consulting the mask.

## m4 (Minor) — The mask's candidate cells are narrower than the cells would_strip can strip

`crates/ooxml-xlsx/src/read_range.rs`

anchor_result_rects (graph.rs:132-141) also records c.range for an anchor cached as #SPILL!, whatever its kind. Take a shared master B1 with ref B1:B3 cached as #SPILL!, and B2 holding a plain <v>5</v>. When B1 is in the strip set, strip_positions selects B2 as well. B2 has no f and no ArrayMember role (result_range is Array/DataTable only), so the mask is never asked and the range read returns 5. read_settled (journal/normalized.rs:126-127) asks for every nonempty cell. One ref-less array on the sheet also removes every ArrayMember role, and with it the deferral of those members; whether the Journal accepts edits on such a sheet was not checked.

With a mask, defer every cell that holds a value, as read_settled does, or test has_formula or membership in anchor_result_rects over the census, independent of arrays_complete. Can be fixed here or be an explicit first item of U4c with a twin-oracle case.

## n3 (nit) — The n2 note reads as if only Serial mode refuses offsets and fine fractions, and the boundary has no test

`docs/adr/0023-xlsx-range-io-and-python-binding.md`

'Serial mode refuses it with InvalidValue, as it does for an unsupported ISO offset or fractional precision': Typed mode refuses those two as well. No test reads a t="d" date outside the serial range in both modes; the task comment asked for n1/n2 boundary coverage.

Say 'both modes refuse an unsupported offset or finer fraction', and add one 1903 date in a 1904 book: Typed is DateTime, Serial is InvalidValue.

## Disposition

- m4 is a U4c twin-oracle task. U4a has no mask callers and runs the verified sequential path.
- n3 has a focused pre-epoch ISO regression and the ADR clarifies the shared parser limits.
