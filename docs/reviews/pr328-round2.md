# PR #328 Round 2 — Opus

- 対象: perf/xlsx-lazy-journal-style-growth @ bfe23b95957f5838c96dacaa19120e99e529e1b3
- Base: 02501307b18d99876060aed2f99527cdf7ddb6a1
- converged: yes
- Blocker 0 / Major 0 / Minor 0 / Nit 1

The read-only follow-up confirmed m1 in the PR body and m2/n1 in the
fixed tests and ADR. Tests compare valid and invalid StyleIndex calls
against replay, and fail/recover at the Registries and Target steps
with a cold registry. The product code is unchanged from round 1.

n2 retained by choice: production value-only calls skip the mark
observations, while tests keep an independent consistency assertion.
Opus accepted this choice.
