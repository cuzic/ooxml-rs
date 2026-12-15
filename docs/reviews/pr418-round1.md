# PR #418 Opus review round 1

- 対象: fix/xlsx-manual-page-break-count @ 57db2edd6c4d2f59282e77a197d182a1fe11b084
- Blocker 0 / Major 0 / Minor 0 / nit 1
- converged: yes

R1 converged: Blocker 0 / Major 0 / Minor 0 / nit 1. add_break now counts a break as manual only when ooxml_core::value::parse_bool(man) is Some(true), the parser the generated BreakView uses. count, the written man="1", the exists path and the AC refusal are unchanged. One public test drives add_row_break, add_row_break_span and add_col_break over padded true/1, padded false/0, missing, NBSP and invalid values, pins the whole worksheet XML, checks L1, reopens, and checks the no-op paths keep bytes. Only gap: the agreed record of the rule in the PR body or an ADR-0014 note.

- n1 (nit, docs): the agreed scope asks to record that man is read as xsd:boolean when counting, in the PR body or an ADR-0014 post-acceptance note; the commit has none, so put one sentence in the PR body

n1 is addressed in the PR body, which records the xsd:boolean rule.
