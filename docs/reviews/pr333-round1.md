# PR #333 Opus review round 1

- 対象: fix/docx-table-format-wrapper-namespace @ ca7cbb8bee5f27efc34d134434d098b9d6b2ec2c
- converged: yes
- Blocker 0, Major 0, Minor 0, nit 2 (optional)
- Review provenance: validated read-only Opus job `01a23b95-7cd7-7e25-b8be-4226827b2d57`.

The reviewer confirmed that the namespace guard applies to all seven existing
wrapper names and follows ADR-0004 §§3.1 and 3.4 and ADR-0015 §8.1. The regression
checks the exact visible paragraphs, the first-row and first-column toggles,
horizontal-band color with table-style provenance, WML aliases in row and
cell wrappers, and byte-identical serialization after reading. The reviewer
inspected the focused suite and guard-removal mutant results.

- n1 (optional): A genuine WML SDT positive control and an explicit last-row
  check could extend coverage. The test covers WML aliases through
  `customXml` and tests the changed namespace boundary for both row and cell
  traversal. The existing list of WML wrapper names is retained.
- n2 (optional): The ADR note could spell out that a foreign lookalike named
  by `mc:ProcessContent` also follows the existing opaque traversal. The
  resolver's markup compatibility treatment remains outside this change.

The reviewed source is converged. Finish the DOCX package tests and confirm
every required CI job succeeds on the merge candidate.
