# PR #346 review round 1

対象: test/pptx-opaque-chart-extensions @ 4a4ade83806604e8e6309e75c9caeb7c36001e63

- Reviewer: Claude Opus via herdr-cocla, read-only
- Recorded by: Codex
- Date: 2026-12-03
- Base: `2e70c5aa66690e6d7451ac2a15884e2e79733755`
- Job: `01a23c1d-2705-764b-9567-e6cc94cdb25b`
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 1
- converged: yes

Opus compared the test with Accepted ADR-0027 and issue #345. The
positive cases place an opaque extension at chart, bar group and numeric
cache level, compare the complete BarChart against the original fixture,
and compare the package's save before and after the read. This
complements the direct-path refusal coverage in #308.

The reviewer read the author logs and did not rerun any tests. The clean
targeted result was 10 pass and one optional skip. All three overvalidation
mutants failed at the matching scope and the previous nine tests passed.
The provenance of the first extension was supplied by the author. The
reviewer did not independently locate that LibreOffice fixture.

- n1: The chart-level payload contains a series element but no bar group.
  It catches payload overvalidation at chart level. It does not catch a
  different mutant that collects bar groups recursively. Adding a shadow
  bar group was optional and Codex kept the reviewed test unchanged.
