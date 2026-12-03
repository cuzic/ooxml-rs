# PR #328 Round 1 — Opus

- 対象: perf/xlsx-lazy-journal-style-growth @ b31316c30deaa9a9b9b94d0d1414df6bd07cb357
- Base: 02501307b18d99876060aed2f99527cdf7ddb6a1
- converged: yes
- Blocker 0 / Major 0 / Minor 2 / Nit 2

Opus verified the actual style-plan predicate, the seven growth counts
and the per-reapply growth fallback. The merge's remerge diff was empty.
Value-only appends leave a cold style registry inactive. The growth mark
recorded at append still stays with the original log operation.

- m1: Report the observed first-append difference and activation counts.
  Replay measurements under unequal load are inconclusive. Fast cut and
  save latency were outside the timing run.
- m2: Add fixed post-insert coverage for font/border growth, raw style
  indices after a growth cut, and fault recovery with a cold registry.
- n1: Document that a subsequent style write or save can still activate
  the registry, and shared strings have their own activation.
- n2: Optional simplification of the test-only extra mark observations.
