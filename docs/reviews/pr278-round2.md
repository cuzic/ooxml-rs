# PR #278 — Opus review, round 2

対象: fix/xlsx-ej-chart-after-structural @ 271119a1e53f3dcd62ac2825fc4209c36111ebfd

converged: no. The bounded cache-projection repair converged. The PR as a whole has one open Major owner decision from round 1. No new Blocker or Major findings.

## Findings

- M1 remains open. A normalized net-zero content or style change can leave a cache visible to ChartSheet in the Journal after the sequential operation already cleared it. A policy decision is needed before claiming P parity in this case. Add a tracked reproduction and describe the decision in the PR.
- M2 is closed. A chart shares one batch strip plan, and only falls back per referenced cell when that plan fails.
- m1 is closed. Projection inputs and failure handling live within the operation.
- m2 is partially closed. An invalid strip elsewhere no longer refuses a chart. A source-local projection error or an error assembling projection inputs is still classified as a public operation refusal in the reviewed head. Classify it distinctly and cover the Journal path.
- m3. Update the PR description and record both open owner questions.
- n1. Additional panic and full-log recovery cases are optional. Rebuild and recovery share replay.

The reviewer inspected the exact head and observed 11 focused tests passing, plus the isolated #279 compatibility result. Exact CI was still running.

Recorded by Codex from the validated, read-only Opus result.
