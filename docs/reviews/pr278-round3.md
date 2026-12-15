# PR #278 — Opus review, round 3

対象: fix/xlsx-ej-chart-after-structural @ 643c038a36f813df7752beef8b6626492f557809

converged: no. The m2 and m3 repairs converged with no new Blocker, Major or Minor. The full PR is held on the round-1 owner decision M1.

- m2 is closed. A projection failure is tracked locally for the AddChart operation and mapped to a Journal internal error. A normal chart input refusal remains an operation error. Tests cover internal classification, unchanged bytes and scope-limited strip validation.
- m3 is closed. The PR records both open questions and keeps J2 acceptance open.
- M1 remains open. The ignored regression sets A1 to 9, restores it to 1 and adds a chart over C1. The direct run reproduced the P mismatch in chart1.xml (1612 bytes sequential, 1645 Journal). Choose net semantics with a documented difference in P, or an explicit prefix rule for sequential parity.
- Optional nits remain. The reproduction covers a reverted value and the projection-error test checks classification and byte preservation. A reverted sensitive-style case and explicit retry after the injected assembly failure can provide further coverage.

Recorded by Codex from the validated, read-only Opus result.
