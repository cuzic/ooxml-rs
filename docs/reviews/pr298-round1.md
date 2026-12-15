# PR #298 — Opus review, round 1

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
対象: test/pptx-numeric-category-caches @ 488544025abe346506f3b4910955dd270b32afb5

converged: yes

PR #298 round 1, test/pptx-numeric-category-caches @ 488544025abe346506f3b4910955dd270b32afb5. converged: yes (Blocker 0 / Major 0 / Minor 0 / nit 0). Test-only. I independently reproduced the clean run, the Absent mutation and the real-deck readback. The main CI job, libreoffice and both Python jobs were in progress at last check; the PR is a draft.

## Findings

No findings.

## Verification

- Scope (read): one commit, crates/ooxml-pptx/tests/chart_cache.rs only (+41). No product code, generated code or external file.
- Assertions (read): ChartSource::Ref with the exact formula, ChartCache::Numbers, declared count 3, format General, and three points in XML order with index, raw string and f64. Not asserted by this test: series idx/order and per-point formatCode (existing tests cover order and sparse points).
- Save locality (read): the shared read() helper compares to_bytes before and after the read, not with the input zip.
- INDEPENDENT, clean: scratch clone at the exact SHA with my own target, chart_cache 8 passed, 0 failed, 1 ignored (pinned_chart_cache needs the corpus).
- INDEPENDENT, mutation: cat/numRef returning Absent gave 7 passed, 1 failed; only the new test failed, with 'expected numeric categories, got Absent'. This also shows that the 7 earlier tests pass under the mutation.
- INDEPENDENT, second mutation: dropping only the category numRef cache also failed only the new test.
- INDEPENDENT, real deck: the local ShapeCrawler 021 file has SHA-256 ac4029ba6e48ebc34d81cc15562d2e2101f2b25962225d553dbde8d3a26fb65a, as in Issue #297. Its first slide is slide1.xml and frame 4 resolves to charts/chart2.xml. bar_chart(0, 4) returned the formula, count, format and points that the test asserts, and the saved bytes were unchanged.
- Real-deck scope: chart2 is a barChart plus lineChart combination; its one bar series has idx 0 and order 0. The committed test copies only the category cache shape into a bar-only chart with the POI fixture helper (series idx 3, order 2). The PR text claims no more than that.
- AUTHOR LOGS, observed: survives.log 7 passed, 1 ignored, without the new test; killed.log new test FAILED at chart_cache.rs:273 with 'got Absent'; clean.log 8 passed, 1 ignored; real.log 1 passed. real.log does not name the deck, and the author's scratch tree was already restored to the PR source, so those two points rest on my own runs.
- CI on this SHA at last check: 5 of 9 jobs green, including the PowerPoint T3 oracle; 'test, clippy, codegen --check', libreoffice and both Python binding jobs in progress. Mergeable.
- Not run: workspace tests, clippy, codegen check, Python tests, the ignored pinned_chart_cache sweep.
