# PR #308 review round 1

- Reviewer: Claude Opus via herdr-cocla, read-only
- Recorded by: Codex
- Date: 2026-12-03
- Target: `a5ed74594f8116ad956a27ed08519286f8bac185`
対象: test/pptx-chart-direct-mc @ a5ed74594f8116ad956a27ed08519286f8bac185
- Base: `4e14ad6dcab9c156f0dfc39134a3fe221be1cbbd`
- Job: `01a23aaa-3871-7d4b-bdd4-5dc37d622bc2`
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 2
- converged: yes

Opus verified that the three cases independently exercise the direct
`chart`, `plotArea`, and `barChart` scope guards. Each has a complete
compatibility wrapper and an otherwise readable bar group. The read helper
compares the two serialization results even on error. The author mutation
logs show each isolated omission failing only the new test at its named
scope. The reviewer did not independently run builds or tests. Merge awaits
green CI.

- n1: The wrapped title in the chart case follows plotArea, while the XSD
  orders it before plotArea. A late child like plotVisOnly would match XSD
  order. This does not affect the scoped guard or result.
- n2: A failure in the shared byte-equality assertion would not print the
  scope name. The refusal and mutation diagnostics name it.

Codex left both optional nits in place to keep the reviewed test unchanged.
