# PR #471 round 1

- 対象: fix/pptx-tab-measure-noop @ 264a186e01db1bbd4838cf849119443d0c94032b
- Reviewer: Claude Opus, read-only through herdr-cocla, job `01a23ee5-ed99-74c1-acb6-8c2db2901547`
- Record prepared by Codex from the validated review result.
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 2
- converged: yes

The reviewer verified the strict `ST_UniversalMeasure` grammar and all six unit factors, including `pc` and `pi` equivalence. The bounded decimal carry computes fractional EMU exactly. Checked arithmetic and the final i32 range conversion route failures to the existing replacement comparison. The prior numeric branch and comparisons of count, element name, alignment, and order remain intact. The reviewer independently compared the arithmetic against exact fractions on 200,000 generated inputs with zero mismatches. The review confirmed that the existing compatibility/refusal guards are untouched and that the tests exercise ZIP byte equivalence, the existing processing instruction, the six-digit fractional boundary, and sibling XML locality during replacement.

- n1: Optional coverage for a negative fractional value and negative overflow. The reviewer confirmed the current sign/range code handles both. No change in this round.
- n2: Record the updated equality behavior in the PR body or ADR. The PR body records exact comparison and continued integer EMU writes.

Codex separately ran the 21 formatting tests and confirmed three caught mutations for integer-only matching, fractional truncation, and the wrong pica conversion. The two reviewed files remain byte-identical with the latest main integrated.
