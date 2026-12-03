# PR #307 Opus review, round 1

Validated read-only Opus review, recorded by Codex.

対象: test/core-nested-relationships-depth @ 8a479c8e2700c7a3c4aac7e09dadccff543bc6f7

converged: yes. Blocker 0, Major 0, Minor 0, nit 1. Required CI remains a separate gate.

- Reviewed commit: `8a479c8e2700c7a3c4aac7e09dadccff543bc6f7`
- Base: `4e14ad6dcab9c156f0dfc39134a3fe221be1cbbd`

PR #307 @ 8a479c8e2700c7a3c4aac7e09dadccff543bc6f7, base 4e14ad6d: 0 Blocker / 0 Major / 0 Minor / 1 nit. The test covers the nested .rels depth floor, the design findings are followed and the nested-only mutant evidence holds. n1: sorting the entries drops the order check. Reading only; CI still mostly pending. No merge recommendation.

## Findings

### n1 (nit) — Sorting both entry lists drops the order check

`crates/ooxml-core/tests/package.rs`

unchanged_package_is_passed_through compares entries(&out) with entries(&input) in order on the same fixture, and write_to documents that part order is preserved. #305 asks for a comparison by part name, so the test meets its specification; the sort only makes it weaker than its neighbours.

Optional: replace the sort with assert_eq!(entries(&pkg.to_bytes().unwrap()), entries(&input)). It is shorter too.

The regression checks entries by part name, as scoped by #305 and the ADR-0001 Layer 1 guarantee. The existing in-order package test remains available for the separate behavior documented by `write_to`.

## Verification

- max_depth() == DEFAULT_MAX_DEPTH for parse_part, parse_part_with at 1 and xml_part, all under package limit 1; the worksheet control is TooDeep { limit: 1 }, so the cap is active
- after the uncached reads: Raw, same generation, to_bytes() equal to the save before them. After the cached read: Parsed { dirty: false }, same generation, every entry's name, method, CRC and compressed bytes equal to the input
- the expected XML comes from a direct ZIP read of the input, not from pkg.read_part
- M1 (nested-only mutant, whole Core suite first) followed; m2 (one fixture, no release or plan steps, one control) followed; m1 (.rels naming) left out of this PR, and no test pins that behaviour
- the base log has 19 result lines totalling 269 passed, 0 failed, 1 ignored, without the new test. The regression log fails only the new test, at the first uncached read, with TooDeep { limit: 1, position: 141 }; offset 141 is the first <Relationship in that part. The panic comes before the parse_part_with result is checked and before the cached read, so those two are not shown to fail separately; they share parse_current
- package log: 47 passed, 1 ignored, new test ok. The commit changes only tests/package.rs (+36) and the checkout is clean, so no mutation is left in the PR
