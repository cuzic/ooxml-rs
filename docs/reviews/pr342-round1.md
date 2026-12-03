# PR #342 Opus review round 1

- 対象: fix/docx-zero-table-band-size @ e44aec4e5c566d734295786a15aea3515a76bcaf
- converged: yes
- Blocker 0, Major 0, Minor 1, nit 2
- Review provenance: validated read-only Opus job `01a23c14-c701-7af9-a3d8-cd3359f5e99e`.

The reviewer confirmed zero suppresses the two bands of its respective axis
and division is performed only for a nonzero value. Positive and omitted
sizes and precedence continue through the existing path.

- m1: Extend the regression to protect edge and corner formatting when sizes
  resolve to zero.
- n1: Distinguish both column bands and cover a derived positive size over a
  base zero size.
- n2: State Word's documented default for omitted sizes in the ADR note.
