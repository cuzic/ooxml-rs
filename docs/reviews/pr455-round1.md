# PR #455 Review Round 1

Reviewer: Claude Opus via herdr-cocla (read-only)
対象: test/core-registry-copy-late-refusal @ 05345e76ff38492589a97959c7cd4cbd74c93f00
CoCla job: 01a23e9b-d2f9-7d7a-ba35-a2e2b66b122e
converged: yes

- Blocker 0, Major 0, Minor 0, nit 1.
- The XML orders the valid image edge first. The fragment-only second edge is refused across directories after the first edge is pushed into the temporary plan.
- Bypassing the temporary plan leaves destination relationships behind. The retry on the same plan then fails with NameInUse instead of matching the control result.
- The test checks the control package bytes and reopens the destination relationships. #344 is an ancestor and the diff is test-only.
- n1 is optional: comment on the first edge's ordering and on the immediate package check versus the final plan comparison. Deferred.

Codex recorded the validated read-only result.
