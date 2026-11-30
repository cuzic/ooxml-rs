# PR #180 review round 6 (Opus via herdr-cocla)

- range: a803fdd0..5b4c8c34
- verdict: YES at 5b4c8c34 (no findings)
- job: 01a22b25-c338-73be-9e73-62997fc2a823

SUMMARY: K1, K2 and K3 are fixed. Each revert mutant fails exactly its intended test. The appended gate holds across restores and structural resets. The ADR note matches the code.

## Round 5 findings
- K1, FIXED. `let appended = reg.entries > base.entries` is taken before any mutation; m1 fires on `order.is_empty() && counted == base.refs && (!appended || base.unique_accurate)`. `untouched_strings_keep_stale_bytes` passes (a numbers-only session on a `uniqueCount="7"` Base keeps the Base bytes, part Raw). The revert mutant fails exactly that test.
- K2, FIXED. `unique_accurate` holds when the attribute is absent or `parse_i64(v) == Some(entries)`, so an unparsable value is inaccurate. The revert mutant (`unwrap_or(entries)`) fails exactly `unparsable_unique_count_re_renders_repaired`.
- K3, FIXED. The non-m1 write is gated on `reg.has_unique && appended`. The revert mutant fails exactly `removals_only_keep_a_stale_unique_count` (uniqueCount stays 9, `@count` goes to 0).
- Existing tests: unchanged in intent. Only their `BaseSstCounts` literals changed (`unique_count` became `unique_accurate`). All 21 compact_tests pass out-of-tree.
- ADR note: ACCURATE.

## Probes (no issue)
- Restores: R2 restores cells but never removes appended si, so `appended` stays true, as on sequential, which also appended.
- Structural reset: re-activation reads the part including session si. A stale Base, then an append, then `delete_rows` over the cell gives `si=[a]`, `uniqueCount="1"`, `count="1"` (repaired).
- An R1-skipped string write forgets its activation without appending.

## Verdict
converged: **yes** at 5b4c8c34 (Blocker 0 / Major 0 / Minor 0 / nit 0)
