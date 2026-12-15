# PR #344 review round 1

対象: fix/core-incomplete-relationship-source-scan @ 518cfcd02a84cb05ab0ecd86c8edcde024500113

- Reviewer: Claude Opus via herdr-cocla, read-only
- Recorded by: Codex
- Date: 2026-12-03
- Job: `01a23c17-2dea-7fd3-a911-e58646a7dbac`
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 3
- converged: yes

The reviewer verified the three-file change, the shared streaming checker
and all call sites against ADR-0001 and issue #343. XML structure checking
uses the current effective media type. Non-XML media behavior, VML ID
reservation and staged reads follow the existing rules. The clean focused
suite and the four mutation logs showed the intended tests. The reviewer
read the logs and did not rerun tests.

- n1: A reference inside a second root can now report SourceNotScannable.
  Multi-ID removals can also report the first source scan failure before a
  later ID is checked. Both paths refuse. Clarify early refusal wording.
- n2: Add a non-XML source control for remove_parts.
- n3: Add this review record before merging.
