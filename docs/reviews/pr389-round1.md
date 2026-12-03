# PR #389 Review Round 1

対象: impl/pptx-table-cell-text-layout @ 77c962a1b895fce97b998e11fb522a30802d1595
reviewer: Claude Opus via herdr-cocla (read-only)
job: 01a23cf8-856d-7a0f-85cd-8f8f900b022a
converged: yes

0 Blocker / 0 Major / 1 Minor / 2 nits. The setter types and behavior,
the locality of the addressed covered cell, the existing table-comment
edit distinction and the shared editing helper match Accepted ADR-0013.

- m1. Record the public API and behavior. Include the setter argument
  types, clear without creating properties, equal boolean values with
  different lexical spellings, covered-cell addressing and the existing
  property API behavior. The PR body can record these.
- n1. Optional direct coverage for clearing a missing attribute on an
  existing tcPr. The code leaves the save unchanged.
- n2. The independent oracle verifies the three attributes on the
  addressed cell plus the python-pptx text and merge model. Clearing,
  replacing and exact locality on surrounding cells are covered by Rust.
  The reviewer did not request broadening the independent oracle.

The complete crate suite, the two then-pending mutations and exact-head
CI were outside the review result.
Recorded by Codex from the validated CoCla result.
