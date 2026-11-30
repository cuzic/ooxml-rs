# PR #178 review round 2 (Opus via herdr-cocla)

- range: edc10f8..776dbbe
- verdict: YES (A1/A2 fixed; non-blocking B1)
- job: 01a22aba-b6aa-76fd-8b59-f6c2ed2d7683

SUMMARY: A1 (Major) and A2 (Minor) are fixed. Probes of dynamic arrays, shared formulas and dead fids found nothing. New finding B1 (Minor) is an ADR/J1 follow-up and does not block.

## Round 1 findings

- A1, FIXED. Before `plan_strip`, `deps.results.retain` drops only the rects whose anchor (census sheet/at) is in `exclusion`. `cached_array_write_order_decides` is byte-equal to sequential in both orders: input first keeps H2=3.0, cached array first gives H2=Empty, and both set the flag. With the retain removed, that test fails, and only that test.
- A2, FIXED. `debug_assert!(written keys == seeds set)`. Probe: adding B1 to `written` when it is not a seed fires "written keys must be exactly the content-changed seeds". The doc comment and ADR note say restored and style-only cells are left out of `written`, which matches the code.

## Probes (no issue)
- Dynamic arrays: `CellOp::DynamicFormula(text, cm)` never carries a cache, so they are never excluded.
- Shared formulas have no result rects; the cell exclusion alone covers them.
- A dead fid is not in the census, so `is_some_and` gives false: its rect is kept and stripped, which is the safe side.

## B1 (Minor, ADR/J1 follow-up, not this PR's defect)
**A set_formula_with_result that keeps the Base formula text and changes only the cache is an R2 restore, so the supplied cache never reaches finish_calc**

Evidence: §4.4/R2 state equality ("A formula's cached value is not compared (R2 restores it)"), and the new `debug_assert` that makes `written` equal the content-changed seeds.

Example: on `cached_pair` (B1 = A1*2 holding 2), `set_number(A1, 2)` followed by `set_formula_with_result(B1, "A1*2", 4)` is restored by R2 to the Base node, so B1 is neither a seed nor cached, and `finish_calc` strips it. Sequential keeps B1=4. The output is conservative (no stale value), but it fails oracle 1's subset clause. `written_cache_survives_unless_an_input_was_written_later` and `identical_rewrite_sets_no_flag` pass that write as a seed, which J1 cannot produce.

Check: record this as a J1 open question (should R2 compare a supplied cache when the op carries one?) and cover it with an oracle-1 fixed case.

## Verdict
converged: **yes** (Blocker 0 / Major 0 / Minor 1 (non-blocking) / nit 0)
