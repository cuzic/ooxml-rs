# PR #368 Opus review round 1

- 対象: test/xlsx-unmerge-existing-values @ e005fa86d6368aacd4f9cc9a6fa0b30f445aa929
- Blocker 0 / Major 0 / Minor 0 / nit 0
- converged: yes

Code review converged: Blocker 0 / Major 0 / Minor 0 / nit 0. The test pins ADR-0014 sections 2 and 3 for unmerge: values survive save and reopen, and only the target mergeCell and count change. Package tests, clippy, codegen --check and CI results were not supplied and are still required.

- Scope: one new test (+29 lines) in crates/ooxml-xlsx/tests/phase4.rs, no product change
- Reopened public readback pins A1 Number(7), B1 inline String(covered), B2 Number(42)
- merged_ranges() after reopen must be exactly D1:E1
- The whole sheet part must equal the input with only the mergeCells block replaced (A1:B2 removed, count 2 to 1), so any other sheet change fails, including an added A2
- A replace that matched nothing cannot pass: expected would equal the input, while the reopen check requires A1:B2 to be gone
- assert_l1_except exempts only the sheet part; part list, order and every other entry must match
- remove_merges edits only mergeCells and the session merge list; it does not touch sheetData
