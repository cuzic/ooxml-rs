# PR #180 review round 5 (Opus via herdr-cocla)

- range: 2ae7cd58..a803fdd0
- verdict: NO (new K1 Major; K2 Minor; K3 nit)
- job: 01a22b15-cc55-73d1-bfcf-aa04ab654faf

SUMMARY: The author's own uniqueCount gap is CONFIRMED for the write-then-drop case: sequential appends and writes the item count, while the old m1 kept the stale Base bytes. The new test kills the dropped-conjunct mutant. But the fix over-reaches: since compact re-activates for every session, a stale-uniqueCount Base now re-renders the sst even for a session that never touched a string (K1).

## Author's gap (u1)
- CONFIRMED. `main` rewrites `uniqueCount` only on append (`SharedStrings::apply`: `if !plans.is_empty() && reg.has_unique`). In the write-then-drop case, sequential therefore holds the item count, while the old m1 reset kept the stale value.
- The mutant that drops `unique_accurate` from the m1 condition fails `stale_unique_count_re_renders_repaired`, and only that test.

## K1 (Major)
**Regression: on a stale-uniqueCount Base, every session now re-renders the sst, including one that never touched a string, while sequential leaves the part alone**

Evidence: `crates/ooxml-xlsx/src/registry/strings.rs:432`: `let unique_accurate = base.unique_count.is_none_or(|u| u == base.entries as i64); if order.is_empty() && counted == base.refs && unique_accurate { reset_part ... }`.

Repro (out-of-tree): `base_one_string` with `uniqueCount="7"`, a session that does only `set_number(D1, 1)`, then `compact_sst`. Sequential keeps the Base sst bytes; the Journal re-renders it (`uniqueCount="1"`, `Parsed { dirty: true }`). Before this delta, the part raw-copied. This breaks locality (a registry part is in the allowed diff only when it keeps a session item) and byte-equality with sequential.

Fix: repair only when the session appended (main's rule): `let appended = reg.entries > base.entries`, taken before compaction, and m1 fires on `... && (!appended || unique_accurate)`.

## K2 (Minor)
**An unparsable Base uniqueCount reads as accurate**

Evidence: `strings.rs:318`: `root.attr("uniqueCount").map(|v| parse_i64(v).unwrap_or(entries as i64))`.

Repro: `uniqueCount="abc"`, `set_string(C1, "y")` then `set_number(C1, 2)`, then `compact_sst`. The Journal keeps the Base bytes with `uniqueCount="abc"`; sequential writes `"2"`. This is the same class as the author's gap. Fix: treat an unparsable value as inaccurate.

## K3 (nit, from round 1)
**The non-m1 path always repairs uniqueCount, including removals-only sessions, where main keeps the Base's value**

Evidence: `strings.rs:495`, an unconditional `if reg.has_unique { sst.set_attr("uniqueCount", ...) }`. Gate it on `appended` too, if the J1 oracle holds a side that appended nothing to its Base value. Note for C4b: the styles registry counts (cellXfs, fonts, fills, borders, numFmts `@count`) are the same class.

## Verdict
converged: **no** (Blocker 0 / Major 1 / Minor 1 / nit 1)
