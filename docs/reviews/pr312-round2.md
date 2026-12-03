# PR #312 Round 2 — Opus

- 対象: test/xlsx-j3e-chart-oracle @ f6b8eba7c91ff70774626f61c443277ba0d69b6e
- Base: 44fed2d315955f5f6b6bab1f66328bb0eadfd2a4
- converged: yes
- Blocker 0 / Major 0 / Minor 0 / Nit 1

Opus verified that m1, n1 and n2 are resolved and m2 is resolved within
the scoped fixture. The strict comparison is used whenever the prefix
inserted a row or retained a changed input. Only the unshifted restored
input profile uses the owner-approved Base cache point allowance. The
review was read-only.

R2-n1: Update the PR body to describe the four profiles, inserted row
counts and exact verification SHA. This is a metadata follow-up.

The inserted-row profiles exercise a moved chart source with structural
cache invalidation. Their affected cache points were already stripped by
the insertion, so they do not isolate a moved keyed seed. Rebuild
and operations after the chart remain covered by the existing fixed tests.
