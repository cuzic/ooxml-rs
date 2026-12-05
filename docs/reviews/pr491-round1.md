# Opus review round 1

対象: perf/xlsx-journal-resolved-xf-cache @ 9dbe1fd1ca2d58dc3cd2021120530dd11699d189
Reviewer: Claude Opus through herdr-cocla, validated job 01a23f30-85c8-7ce5-a20c-294642c4d05b
converged: yes (B0/M0/m1/n2).

The cached style comparison kept #322's resolved-equivalence rule, including unresolved styles, the last custom numFmt match and the first named style match. The component fast path only proves inequality. Registry growth, same-count style remapping at save, failed recovery and replay all invalidate the cache. The batch worksheet locator preserves the single-cell lookup checks and reuses sheet coordinates without changing their mapping.

- m1. If two different cell lookups fail, batch collection can return a later content error before an earlier style error. Round 2 checks the correction.
- n1. Pair and XF cache size grows with the pairs and indices used during the styles version.
- n2. AddChart output equivalence is tested. An extra warm-hit assertion on this path is optional.

Read-only source review. No reviewer builds or tests.
