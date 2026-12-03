# PR #288 — Opus review, round 1

対象: fix/xlsx-chart-followups @ 52b7199ce64e074cb44f5124c228c6f08fbe0762

converged: yes. Blocker 0, Major 0, Minor 0, nit 1.

Issue #287's five requirements were met. The exact chart test run passed 48 cases with three ignored. In the invalid oversized-range probes, refresh returned the chart-specific refusal and preserved all workbook bytes. Sequential insert retained its error behavior. Independent overlay and axis-element order mutations and the refresh error-class regression were detected.

Offline case 53 contains one named series and omits the title and autoTitleDeleted. Its Excel VM behavior and any resulting policy change belong to the separate follow-up. Both Python binding jobs, LibreOffice and the remaining exact GitHub jobs were green.

- n1 (nonblocking). The explicit count guard rejects values above u32::MAX. Below that point the allocation-dependent limit remains, as it did before this change. A later cap or ADR note can clarify this.

Recorded by Codex from the validated, read-only Opus result.
