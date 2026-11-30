# PR #180 review round 3 (Opus via herdr-cocla)

- range: 2299eea3..dd9b340e
- verdict: YES (optional nit H1)
- job: 01a22b03-9105-703c-95a8-b660687e9e10

SUMMARY: CONFIRMED. dd9b340e only adds the G1 debug_assert inside the activation-Err arm (`strings.rs`, +24/-1); no other behavior changed.

## G1
- ADDRESSED. Part resolution mirrors `base_sst_counts` (same relationship type, `resolve` and `contains` filter), and the si count uses the same direct-child filter. A part with AlternateContent parses, and only direct si are counted, so `unusable_sst_without_writes_keeps_bytes` passes with 1 <= 1.
- The flipped-comparison mutant (`>` instead of `<=`) fails `unusable_sst_without_writes_keeps_bytes`, and only that test.

## H1 (nit, optional)
**The assert fails (rather than passes) when the part does not parse, against the comment "when it parses"**

Evidence: `strings.rs:361`, `self.pkg.xml_part(&part).is_ok_and(|doc| ...)`. This is unreachable today: `base_sst_counts` propagates the same parse error, so a caller never holds a `BaseSstCounts` for such a part. Suggestion: `.map_or(true, |doc| ...)`.

## Verdict
converged: **yes** (Blocker 0 / Major 0 / Minor 0 / nit 1)
