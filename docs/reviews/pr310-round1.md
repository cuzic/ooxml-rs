# PR #310 Opus review, round 1

対象: test/docx-theme-shade-fixture @ b65efec2752e505874be56d83d46bb7e2a5cb1c2
converged: yes

Validated read-only Opus review, recorded by Codex.

PR #310 @ b65efec2752e505874be56d83d46bb7e2a5cb1c2, base 88bbd6bc: 0 Blocker / 0 Major / 0 Minor / 1 nit. The sentinel closes the fallback gap, both directed mutants are caught, and nothing claims more than two fixture values. n1: the mutants' baseline ran phase3a only. Reading only; CI still mostly pending. No merge recommendation.

## n1 (nit) — The surviving-mutant baseline covers phase3a

Each mutant was applied individually. The previous phase3a tests passed (15 passed, one ignored). The new test failed in each run. The PR body states this baseline scope. The unmutated Word package tests are a separate gate.

## Verification

- The expected colors come from the original document.xml through roxmltree. The resolver runs on a copy whose six selected w:val values are 123456, and the fallback mutant returned 123456, so the patch reaches the attribute the resolver reads
- Only range_value spans of the six selected w:color/@w:val are replaced, from last to first; sdtPr, paragraph-mark and other colors keep their caches. Other zip entries are raw-copied by with_part
- All w:r elements in document order against paragraphs().flat_map(runs); both lists are asserted to be 9 and the fixture has no text boxes. The mapping is by position, without a text comparison
- Exactly five 76923C then one 7F7F7F; any other shaded color in a run fails assert_matches, so the set cannot become empty or grow silently
- Color value and Provenance::Direct for all six runs
- roxmltree::Document::parse uses default options, which refuse a DTD; the fixture is committed and its document.xml has none
- A plain #[test] in tests/phase3a.rs, no ignore or environment variable, so the workspace test job runs it
- One commit, only tests/phase3a.rs (+58); no product code, fixture or dependency change, no mutant left, checkout clean
- ignore-shade passes None for shade and keeps tint: baseline green, new test fails with 9BBB59 against 76923C. fallback returns None for shaded colors: baseline green, new test fails with 123456 against 76923C. Both stop at the first run, so the background1 value is not shown failing separately
- The PR body calls it a regression for two known fixture values; it does not claim Word's arithmetic in general
