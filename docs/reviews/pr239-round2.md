# PR #239 Opus review, round 2

対象: impl/docx-paragraph-cell-text @ 33ffa37db1a71d1d685b8e4b0e056c543a27afab
converged: yes

- Reviewed implementation head `33ffa37db1a71d1d685b8e4b0e056c543a27afab`. The #237 Core merge was outside this review.
- Read-only Herdr CoCla review job `1efd716c-a3ff-4502-b79e-4bc882221391`, completed 2026-12-01T07:50:10Z.
- Verdict **ready**. No Blocker, Major, or Minor remains.

| Finding | Disposition |
| --- | --- |
| M1 | Closed. The edge boundary check now refuses a non-text run alongside an empty text run. Tests cover both empty and nonempty replacements and assert byte-identical refusal. Eligible empty runs still preserve their zero-width children. |
| m1 | Closed. The README and ADR record how table ordering changes indices. The existing row-count API distinguishes the nested table from the following sibling in a regression test. |
| m2 | Closed. The paragraph's container keeps the note or comment identity. `cell_ref` independently supplies the table-cell address. The footnote test verifies both lookups and a cell write. |
| n1 | Acceptable for Phase1. The lookup still scans table paths and paragraph records. T8 reopens the accepted edits once per fixture and verifies each refusal against that fixture's original ZIP. |

The revised sweep covers 667 cells with 633 accepted. The two cells the prototype additionally accepted are under a content control in `sdk-coverpage1`. The production context gate refuses them as required by ADR-0007 §3. The review was read-only and verified the production and test changes by inspection.
