# PR #377 Opus review round 1

- 対象: fix/docx-format-depth-atomic @ b20cfc4d977cbbb630ad8b5a7ae6f31dcdd5f531
- converged: yes
- Blocker 0, Major 0, Minor 0, nit 2
- Review provenance: validated read-only Opus job `01a23cd9-c8ec-7449-a892-9b4df7f45f40`.

The depth check matches Core's convention and accepts the exact limit. The
new check follows the old outer check, preserving error order, and appears
only when a property container must be created. Both style setters use these
planners, and each run is checked before the multi-run write loop.

- n1: add a regression for a later run whose depth makes the whole call
  refuse and an exact-limit successful run.
- n2: record the corrected ADR-0007 §7 assumption about writing children
  into new containers in the PR body.
