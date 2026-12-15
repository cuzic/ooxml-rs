# PR #490 Opus review round 2

- 対象: fix/docx-builtin-docproperty-opc @ fe04678bf9baf753317ecf2b0e445a7756437668
- converged: yes
- Reviewer: Claude Opus via herdr-cocla
- Validated job: 01a23f38-b834-7157-9a13-5ef7032f7e3c
- Base: 7894d5fda60ec947fad1840c03d83fb928a56682
- Product tree: 8f4c4917193c8dde8253bb7252b0a9b241d1aa62
- Findings: 0 Blocker, 0 Major, 0 Minor, 0 Nit

Round 1 on `d483e0af70ca378a30cf7681758f54d1efbfd3df` (job
`01a23f37-3a3c-7649-9c06-50804d7f23e7`) confirmed the built-in-only
lookup, canonical custom precedence, existing fallback and error
behavior, and raw preservation of unrelated ZIP entries and both
surrounding main XML spans. The R2 delta adds a percent-only test case
and leaves executable code identical. Aliased custom property parts
remain outside the accepted implementation scope.

Local phase3d and phase3e all-features suites passed 34 tests with one
existing ignore. DOCX Clippy passed. Two directed mutants failed and
were restored. Workspace gates and oracles run against the final head.
