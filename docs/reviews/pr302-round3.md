# PR #302 — Opus review, round 3

対象: impl/xlsx-ej-j3d @ 8e4d1da1ce94ef0f1884c9c97f6bbdfcb5c72fd7

converged: yes. Blocker 0, Major 0, Minor 1 carried, nit 3.

The review distinguishes the branch's committed round 2 from the supplementary read-only review of the same source. Committed m2 and supplementary r2-m1 cover the same counterexample: an omitted fills table must grow even when a write reuses an existing cellXf. The new test kills `OnlyCellXfsMark` and agrees with replay. Supplementary r2-m3 now counts real immediate byte comparisons and distinguishes different refusal payloads. The deterministic 400-draw coverage had 356 immediate successful comparisons, 43 through the fast path.

The ADR identifies the defensive fallback, append-time mark, and lifecycle of shared strings. The performance cost measured by committed m1 is carried to #324 without a product change. R3 n1 corrects the test comment. R3 n2 is addressed in the PR body. Product comments from R3 n3 remain within #324's follow-up.

The read-only reviewer checked exact source 8e4d1da. The subsequent main sync from #321 changes only the separate Oracle 11 history test and its review records, with an empty remerge diff. Required checks run on the pushed head.

Recorded by Codex from validated Opus job `01a23b27-ac98-78d3-8687-3ceda475d794`.
