# PR #402 Review Round 1

Reviewer: Claude Opus via herdr-cocla (read-only)
対象: test/pptx-duplicate-self-jump @ 4729359e6f92130cbd9e0ab39e1565d9ac2e5f4a
Base: cd4fbcc4ea1c99a8c35edc8477569a5a8ea20450
CoCla job: 01a23d46-e9a9-7675-99bf-9965ea424b8d
converged: yes

Blocker 0 / Major 0 / Minor 0 / Nit 0.

- The test-only diff satisfies #401 and ADR-0012 §4.4 N8. The checked patch anchors build a valid synthetic self-jump without changing the fixture. The new relationship ID is unused in the input slide.
- After saving and reopening, the original and duplicate click actions retain the relationship ID, action and original destination. The relationship API confirms the duplicate slide targets the original and the copied notes target the duplicate.
- The reviewer inspected logs for all 43 clean tests and all 42 pre-existing tests under the mutant. The additional test detects the mutant by reading slide 258, index 1 instead of slide 256, index 0.
- The reviewer did not run builds, tests, or CI checks. Microsoft PowerPoint's own duplication behavior remains an ADR manual-check item.

Recorded by Codex from the validated CoCla result.
