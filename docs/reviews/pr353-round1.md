# PR #353 review round 1

対象: test/pptx-bar-chart-grouping @ e8b2e4ba6bbaecb04a38db4a95274a80719975c0

- Reviewer: Claude Opus via herdr-cocla, read-only
- Recorded by: Codex
- Date: 2026-12-03
- Base: `bfce1b0b0c2aa36a425bea751c5f4ad4eb892456`
- Job: `01a23c46-a6b5-7ccd-b1a4-18db05411468`
- Blocker: 0
- Major: 0
- Minor: 1 (off-tree mutation script)
- Nit: 0
- converged: yes

Opus confirmed the POI chart stores clustered grouping and that all six
synthetic cases follow ADR-0027. The shared test reader compares full saved
bytes before and after the chart-cache read. The code change is test-only.
The reviewer did not run tests or infer results from unfinished logs.

- m1: The first version of the off-tree constant-clustered mutation did not
  infer the old grouping enum type. Add the explicit type in the mutation.
  Codex made that correction outside the branch. Both compiling mutants
  passed the old suite (10 pass, 1 optional ignore) and failed on the new
  coverage. The clean new suite passed (11 pass, 1 optional ignore).
