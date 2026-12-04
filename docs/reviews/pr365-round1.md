# PR #365 Opus review round 1

- 対象: test/docx-bound-list-roundtrip @ 15410be0e58443e0639dcc5fb5a719414a63b4ad
- converged: yes
- Blocker 0, Major 0, Minor 0, nit 0
- Review provenance: validated read-only Opus job `01a23c7f-da42-7c20-a880-1ce69b032d3e`.

The reviewer confirmed the ADR-0015 T-SDT round trip for a list selection
with cross-story peers. The selected key reaches the store and plain text,
while each list retains its own display label and updates its existing
lastValue. A different leaf and unrelated parts are compared with their
original bytes. The reopened document displays the expected text.
The reviewer inspected both directed mutant failures.

Finish the main integration after #358 and verify the Word package and
final required CI checks.
