# PR #312 Round 1 — Opus

- 対象: test/xlsx-j3e-chart-oracle @ 16cc6f2a10e8717047d86886f0a7acd72024dfad
- Base: 44fed2d315955f5f6b6bab1f66328bb0eadfd2a4
- converged: yes
- Blocker 0 / Major 0 / Minor 2 / Nit 2

Opus verified exact chart bytes against the plain Workbook over the validated
prefix save, the existing bound on permitted cache point differences, intact
Oracle 1 save predicates, and the stale-cache mutation check. The review was
read-only.

- m1: Require no differences for profiles without a revert. The existing
  exact prefix comparator already prevents a stale point passing in these cases.
- m2: The initial numeric generator has six strip-relevant profiles. A row
  insertion invalidates the affected cache before the subsequent keyed edit.
  More lengths and insert-plus-revert would broaden coverage.
- n1: Cache the sequential projection within the ordinary finish comparator.
- n2: Refer to a fresh Journal when describing the second save. The test
  does not run the rebuild path.
