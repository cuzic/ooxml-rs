# PR #321 Round 1 — Opus

- 対象: test/xlsx-j3e-oracle11-charts @ 639a53fa82a4e327dd0a5139f9758f0e612abb8d
- Base: f7d17740553c34139fd484a80f731d5fcd7b706e
- converged: yes
- Blocker 0 / Major 0 / Minor 0 / Nit 2

Opus checked the full 30-class fixture matrix against the accepted Oracle 11
rule. The driver preserves the existing history profile. The checks cover
same-side package byte equality, strict P equality for disjoint straddles,
and exact chart-only differences for overlaps, including unchanged chart
metadata and expected cache points. The reviewer confirmed that the local
classification mutation failed on a straddling precedent edit.

- n1: Explicitly state that Oracle 4 is outside this profile.
- n2: Use an escaped newline in the same-side byte difference message.
