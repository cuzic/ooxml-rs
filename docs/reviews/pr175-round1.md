# PR #175 review round 1 (Opus via herdr-cocla)

- base: main 450193b, head: cb0413e
- verdict: NO (M1 order-aware strips + M2 validity)
- job: 01a22a28-09ae-7667-bb48-72633ba9e39b

SUMMARY: PR #175 does not converge (NO). Two Majors. M1: finish_calc's 'nothing subtracted' strips session-written formulas with a supplied cache (set_formula_with_result, table totals) that sequential keeps; a probe confirms it, and the fix needs an R3/ADR decision on write order. M2: the Deferred write arm skips plan_strip's refusals (§4.5), which the shadow currently keeps through validate_strips. The deliberate others-rule for the flag is accepted, but it is one-batch-equivalent only and must be recorded (m1). Write-path suppression is complete on the cell-plan, grid, invalidate and delete_sheet paths. The 9 PR tests pass, and so do the probes for Everything-closure and the sst count. J2 structural records are correctly left out.

## M1 (Major) 
**finish_calc strips session-written formulas that carry a caller-supplied cache (set_formula_with_result, array/shared formulas with a cache, table totals); sequential Strip keeps them**

The invariant behind 'nothing subtracted' (also R3's own argument) is false for formula writes with a result. The Journal strips caches sequential keeps, which breaks oracle 1 (Journal strip set must be a subset of sequential's) and byte equivalence. It also strips a written cell without setting the flag, because others excludes written cells. Fixing it needs the write order (strip a written-with-cache cell only if an input seed was written after it), so R3 needs an ADR revision or an owner decision.

Evidence: `crates/ooxml-xlsx/src/edit.rs:1221` — // Nothing is subtracted: a content-changed cell's last write left it without `f`+`<v>` ... let strip = self.plan_strip(&deps, &HashSet::new())?;  -- but CellWrite::FormulaWithResult -> CellOp::Formula(text, formula_cache(..)) keeps <v> (worksheet.rs:947, :1041); tables.rs:1138/1489/1495 use it

Check: Out-of-tree probe on cached_pair: (a) write_cells([A1: 2, B1: FormulaWithResult("A1*2", 4)]): sequential gives B1=4 with no flag; Deferred+finish_calc gives B1=Empty, and the bytes differ. (b) set_number(A1, 2), then set_formula_with_result(B1, "A1*2", 4) as separate calls: sequential gives B1=4; Deferred gives Empty. Both probes fail assert_eq on to_bytes. identical_rewrite_sets_no_flag uses CellValue::Empty, which hides this.

## M2 (Major) 
**Under Deferred the cell-write plan never runs plan_strip, so its refusals are lost at write and come back as a failure at the save**

plan_strip -> strip_positions refuses on a dependent's sheet with index.check_edit() (UnresolvedSibling for a wrapped grid), index.rows() (OutOfOrder / MissingReference / InvalidReference) and the census/tree Malformed check. Sequential refuses the op. A Deferred shadow accepts it, and finish_calc fails the whole save. This breaks ADR §4.5 (refusals at append) once J1 switches the shadow from KeepStaleCaches+validate_strips to Deferred, which is the stated purpose of C3.

Evidence: `crates/ooxml-xlsx/src/edit.rs:950` — CalcPolicy::KeepStaleCaches if self.validate_strips => { self.plan_strip(&deps, &written)?; StripPlan::default() } ... CalcPolicy::Deferred => StripPlan::default(),  -- journal/replay.rs: 'the strip is deferred (C3's), its refusals are not: ADR §4.5'

Check: Fix: in the Deferred arm, run plan_strip(&deps, &written)? for validity and discard the plan, as KeepStaleCaches+validate_strips does. Test: a dependent on a sheet whose rows are out of order; under Deferred, the write must return Err and the output must stay byte-identical.

## m1 (Minor) 
**The others-rule for the flag equals one-batch sequential, not multi-call sequential; the PR body's claim of an exact match with sequential is wrong**

Probe: set_number(A1, 2), then set_formula(B1, "A1*3") as two calls. Sequential sets fullCalcOnLoad; Deferred+finish does not. The deviation is defensible: R3 says 'as if the session were one edit', and oracle 1's per-side condition ('a cache of a cell the side did not write was stripped') holds for it. Main already ships 'formula without <v>, no flag' for a one-batch rewrite. So I accept the deviation, but it differs from R3's wording ('strip set has a cell') and needs recording.

Evidence: `crates/ooxml-xlsx/src/edit.rs:1239` — let others = deps.cells.iter().any(|k| !written.contains(k));

Check: Add an ADR-0024 post-acceptance note on R3's flag clause, correct the PR body, and add a multi-call pin test.

## m2 (Minor) 
**style_sensitive() is evaluated at the save, not at the time of the style write, so the Journal can strip more than sequential**

Probe: set_format(A1), then set_formula(F6, CELL("row",Z9)). Sequential keeps B1=A1*2's cache, because the workbook was not sensitive at the style write. Deferred strips B1. This breaks oracle 1's subset clause. The result is conservative (no stale value), but R3's 'when the workbook is style-sensitive' does not say at which time.

Evidence: `crates/ooxml-xlsx/src/edit.rs:1217` — if self.style_sensitive()? { rects.extend(style_seeds...) }

Check: Clarify the timing in ADR R3, or pass per-seed sensitivity recorded at append; add a test.

## m3 (Minor) 
**The structural-suppression test is weak: it asserts only the flag**

It does not assert that B1 keeps its <v> or that calcChain is kept. cached_pair has no calcChain. The grid.rs 'chain && !deferred' path and the delete_sheet keep_chain path (sheet_ops/mod.rs:1598) have no test, so a mutant removing !deferred there survives.

Evidence: `crates/ooxml-xlsx/src/edit.rs:3010` — def.worksheet_by_index(0).unwrap().insert_rows(0, 1).unwrap(); assert!(!def.calc.full_calc_on_load);

Check: Add asserts for the cache and calcChain on a fixture with calcChain (o1_arrays) for delete_rows of a formula cell and for delete_sheet.

## m4 (Minor) 
**The public Deferred variant has no public way to finish**

A library user who calls set_calc_policy(Deferred) gets stale caches with no fullCalcOnLoad, which is worse than KeepStaleCaches. The doc also links to a pub(crate) item.

Evidence: `crates/ooxml-xlsx/src/workbook.rs:89` — Deferred, /// ... [`Workbook::finish_calc`] applies R3 once at the save  (finish_calc is pub(crate))

Check: Use #[doc(hidden)] or crate-only gating until J1, or document the variant as Journal-internal; remove the intra-doc link.

## n1 (nit) 
**plan_strip's doc comment is now attached to finish_calc**

plan_strip loses its doc, and finish_calc's doc starts with the wrong text.

Evidence: `crates/ooxml-xlsx/src/edit.rs:1197` — /// One pass over each affected sheet's `sheetData` ... /// Applies R3 once ... pub(crate) fn finish_calc

Check: Move the first 3 lines back above plan_strip.

## n2 (nit) 
**Uses allow instead of expect**

AGENTS.md prefers #[expect(...)].

Evidence: `crates/ooxml-xlsx/src/edit.rs:1208` — #[cfg_attr(not(test), allow(dead_code))]

Check: Use #[cfg_attr(not(test), expect(dead_code))].