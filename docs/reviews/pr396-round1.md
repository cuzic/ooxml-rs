# PR #396 Opus review round 1

- 対象: test/docx-comment-reply-order @ 8abc480d51d721f50a7059633e7bef8c6f09d6a3
- converged: yes
- Blocker 0, Major 0, Minor 0, nit 1
- Review provenance: validated read-only Opus job `01a23d2d-436d-7ee8-9bfd-8f9c2749cbd8`.

The new test verifies ADR-0015 §3.3 placement, exact bytes outside the
inserted references, and reopened reference-only parent linkage. The
mutation passed the 17 old tests, then failed the new test with reversed
sibling order. The restored suite passed all 18 tests.

Optional n1 suggests pinning the total number of direct runs in addition
to the existing reference order, original prefix/suffix, and text checks.
