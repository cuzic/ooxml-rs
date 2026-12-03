# PR #283 — Opus review, round 1

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
対象: test/pptx-plot-group-coverage @ 34c5b2faa0edfed0d56a6c980b9240d867c65717

converged: yes

PR #283, test/pptx-plot-group-coverage @ 34c5b2faa0edfed0d56a6c980b9240d867c65717. converged: yes (Blocker 0 / Major 0 / Minor 0 / nit 0). Test-only change covering all 15 non-barChart CT_PlotArea plot groups in a fixed non-schema order. Merge still requires all exact-head CI to be green.

## Findings

No findings.

## Verification

- Scope: one commit over merge base 3f99e496, one file, crates/ooxml-pptx/tests/chart_cache.rs (+38).
- Variants: script comparison with the vendored dml-chart.xsd CT_PlotArea: 15 schema names other than barChart, 15 expected names, same set, no duplicates.
- Order: the expected list is neither schema, reverse-schema nor alphabetical order; barChart sits between entries 6 and 7; the whole list is compared, so layout, catAx, valAx and extLst are shown to be excluded. bar3DChart coexists with barChart.
- Byte preservation: the test uses the existing read() helper, which compares to_bytes() before and after bar_chart.
- My scratch clone at the exact SHA: chart_cache 7 passed, 1 ignored (pinned corpus). Dropping stockChart made the new test fail with stockChart missing. Sorting the names made it fail too. In both runs the other 6 tests passed.
- The author’s targeted test log: 7 passed, 1 ignored. It names the worktree path but no SHA.
- The author’s initial mutation attempt: the new test PASSED (1 passed, 7 filtered). It is not evidence of a killed mutant and does not show which source was compiled; the mutant source file is dated 00:55, after this log's last write at 00:54.
- The author’s corrected mutation log (not named in the task; written during this review): the new test FAILED with stockChart missing. The mutant directory's source differed from the PR worktree only by the removed stockChart when I compared them. Cite r2, not the first log.
- Not run here: workspace tests, clippy, codegen check, python-pptx oracle, Python bindings.
- CI at time of writing: 34c5b2faa0edfed0d56a6c980b9240d867c65717: test, clippy, codegen --check (Rust 1.99)=IN_PROGRESS; libreoffice=SUCCESS; XLSX package types (TypeScript 5.9.3)=SUCCESS; XLSX package tests (Node 26)=SUCCESS; pptx T3 read-back (python-pptx 1.0.2)=SUCCESS; docx registry read-back (python-docx 1.2.0)=SUCCESS; xlsx table read-back (openpyxl 3.1.5)=SUCCESS; Python binding (ubuntu-latest)=SUCCESS; Python binding (windows-latest)=SUCCESS
