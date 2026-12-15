# PR #301 — Opus review, round 1

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
対象: test/core-stored-opc-metadata @ 93fc0997b645d8e54c2bf86d9ec349b61a3d8b8f

converged: yes

PR #301 round 1, test/core-stored-opc-metadata @ 93fc0997b645d8e54c2bf86d9ec349b61a3d8b8f. converged: yes (Blocker 0 / Major 0 / Minor 0 / nit 0). Test-only; it meets Issue #300 and resolves the scope review's m1, m2 and n1. My clean run passed. The mutation evidence is the author's logs; my own mutation run timed out without output. CI was still running at last check.

## Findings

No findings.

## Prior scope dispositions

- m1 resolved: Issue #300 and the PR body cite ADR-0001 Layer 1 for passthrough and ADR-0010 section 4 for the Stored rule.
- m2 resolved: the XLSX case checks the reopened content type and part content; the DOCX case checks the relationship by id, its type and its resolved target.
- n1 resolved: described as two checks, one per fixture.

## Verification

- READ, scope: one commit, crates/ooxml-core/tests/package.rs only (+53). No product code or fixture change. No compression level, container order or Deflated payload of an edited entry is asserted.
- READ, Stored rule: write_with_compression keeps Stored for fresh bytes of a Stored part when no method is requested. The test requires the edited entry to be Stored before and after, with a changed payload.
- READ, Layer 1: every other original entry must match on name, method, CRC-32 and compressed payload, looked up by name.
- READ, inputs: include_bytes of the committed reference/fixtures/xlsx/poi/59746_NoRowNums.xlsx and reference/fixtures/docx/poi-Bug60341.docx.
- INDEPENDENT: scratch clone at the exact SHA with my own target, ooxml-core tests/package.rs 46 passed, 0 failed, 1 ignored, including both new tests.
- NOT COMPLETED: I started the Stored-to-Deflated mutation over all ooxml-core suites. It hit my 270-second limit and I have no output from it, so it counts for nothing.
- AUTHOR LOGS, observed: pr-tests.log 46 passed, 1 ignored; each of the two mutation logs shows its own case FAILED at package.rs:59, Deflated instead of Stored; the earlier old-mut log shows 44 passed, 1 ignored for the prior package tests. I did not inspect the mutated source.
- Limit: 'prior tests miss it' is shown for tests/package.rs only, which is all the PR body claims.
- CI on this SHA at last check: 6 of 9 jobs green, including the PowerPoint oracle and Python ubuntu; 'test, clippy, codegen --check', libreoffice and Python windows in progress. Mergeable.
- Not run by me: workspace tests, clippy, codegen check, Python tests.
