# PR #331 Round 2 — Opus

- 対象: test/xlsx-oracle1-sheet-moves @ 83799cdac0993cad54f2aabf11a889a9c69b9dbe
- Base: 02501307b18d99876060aed2f99527cdf7ddb6a1
- converged: yes
- Blocker 0 / Major 0 / Minor 0 / Nit 4

Opus confirmed m1, m2, m3 and n1. The generator can keep inserted lines
after a Move, the restored-formula case detects the probe-only stale order,
and the default case count is 64. The ADR identifies the dedicated profile.
n2 (style-sensitive fixture), n3 (a generator tally), and n4 (the surviving
line fixed case's final sheet position) are optional. The PR body includes
the n5 updates to the case count and the probe-only mutant evidence.
