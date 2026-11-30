# PR #175 review round 2 (Opus via herdr-cocla)

- head: 029677f
- verdict: NO (N1 exclusion scope)
- job: 01a22a48-8a08-76c5-be07-3634008aeed2

SUMMARY: Round 2 of PR #175 does not converge (NO). Fixed: m1, m2, m4, n1, n2. M1 is fixed for the three write orders, but the fix excludes every written cell from the strip and from the flag's others, which is new Major N1: a style-only or restored written cell keeps a stale Base cache with no fullCalcOnLoad (probes confirm). M2's code is right, but its test survives the removal mutant (N2). m3 is partial: the grid calcChain gate mutant survives (N3). N4 (Minor): the strip-later loop is quadratic. The Everything-closure, empty-seed and manual-mode checks found no issue.

## N1 (Major) 
**The exclusion set covers every written cell, so a written cell holding a Base cache (a style-only write, or an R2/content-restored write) keeps a stale <v> with no fullCalcOnLoad**

R3 subtracts nothing so that style-only, content-restored and R2-restored cells are stripped like any other dependent (review round 7 B1, round 9 M2). Only cells whose last write supplied a cache need the order rule. Excluding every written cell brings back the round-7 B1 stale-cache bug, and it also suppresses the flag, so non-Excel readers and Excel both show the stale value. ADR note (a) itself says 'a written cell holding f+<v> ...', which does not match the code. The existing test style_only_write_strips_only_when_sensitive passes a style-only cell in `written`, so callers are invited to do the same.

Evidence: `crates/ooxml-xlsx/src/edit.rs:1245` — let exclusion = written_keys.difference(&strip_later)...; let strip = self.plan_strip(&deps, &exclusion)?; ... let others = deps.cells.iter().any(|k| !exclusion.contains(k));

Check: Out-of-tree probes on cached_pair. (1) set_number(A1, 2), then set_format(B1) as two calls; finish_calc(seeds=[A1], written=[(A1,1),(B1,2)]): sequential gives B1=Empty with the flag; Deferred gives B1=Number(2.0) with no flag. (2) set_number(A1, 2), then B1 written away and back (restore emulated by listing B1 as written at seq 3): sequential gives B1=Empty with the flag; Deferred gives B1=2.0 with no flag. Fix: limit the strip exclusion to cells whose last write supplied a cache (formula, array or shared writes with Some(cache)) and that have no later input; never exclude style-only or restor

## N2 (Minor) 
**deferred_write_refuses_like_sequential does not exercise the new validity arm**

AGENTS.md requires every new piece of code to have a mutant that a test catches. Mutant A (Deferred arm back to StripPlan::default()) passes this test.

Evidence: `crates/ooxml-xlsx/src/edit.rs:3115` — Rows are swapped in xl/worksheets/sheet1.xml, the same sheet as the A1 target, so the target sheet's index refuses before plan_strip runs

Check: Put the dependent formula on Sheet2, scramble Sheet2's rows, and write Sheet1!A1. Confirm that mutant A then fails the test.

## N3 (Minor) 
**The grid calcChain gate under Deferred is still untested**

Mutant B (sheet_ops/grid.rs 'if chain && !deferred && let' changed to 'if chain && let') survives, because the op neither moves nor deletes a formula cell, so `chain` is false.

Evidence: `crates/ooxml-xlsx/src/edit.rs:3042` — def.worksheet_by_index(0).unwrap().delete_rows(8, 1).unwrap(); ... assert!(def.pkg.contains("xl/calcChain.xml"));

Check: Use an op that moves a formula cell (for example insert_rows above a formula) and assert that calcChain is kept under Deferred.

## N4 (Minor) 
**The strip-later loop is quadratic in the session's distinct seqs**

It makes one transitive dependency pass per distinct write seq, each over all later seeds. A session of N writes costs O(N x deps) at every save, even when no cell was written with a cache.

Evidence: `crates/ooxml-xlsx/src/edit.rs:1229` — for &s in &seqs { let later = seeds...filter(seq > s)...; let after = self.dependents_of_seeds(&[], later); ... }

Check: Loop only over the seqs of written-with-cache cells that are in deps (this also falls out of the N1 fix), or walk seeds in descending seq order with an incremental dependency set.