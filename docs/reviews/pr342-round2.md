# PR #342 Opus review round 2

- 対象: fix/docx-zero-table-band-size @ 88cae0946920e437ec67baaa8ca115f803fdfb98
- converged: yes
- Blocker 0, Major 0, Minor 0, nit 0
- Review provenance: validated read-only Opus job `01a23c17-0434-70d3-9efc-bd0dd3b2b7a2`.

The reviewed production source is unchanged from round 1. The updated
regression verifies both column bands, restoration of a positive inherited
band size, and edge and corner formatting when both sizes are zero. The
early-return mutant fails the first-row formatting assertion. All five
cases compare the saved bytes with their inputs. The ADR note records
the difference between the library's omitted-size default and Word's
documented default. Round 1 findings m1, n1, and n2 are resolved.

Confirm all required CI on the final head before merging.
