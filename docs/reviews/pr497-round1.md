# PR #497 · Opus review

- 対象: fix/docx-sdt-id-xml-space @ b9c2659ecd6ab161e0b02bdc6e271b2080720fb2
- converged: yes
- Reviewer: Claude Opus via herdr-cocla
- Validated job: `01a23f5a-722f-7b8a-b504-6865ff007c62`
- Findings: 0 Blocker, 0 Major, 0 Minor, 2 nits
- Reviewed tree: `8e513ac0c9b76ebc7fcfa787b580102da5c132ca`

Both SDT ID reads now share Core's boundary XML-whitespace parser. The registry traversal, signed range, nonzero allocation rule, existing duplicate tolerance, and public edit gates are preserved. The enumeration and allocation regressions independently detect reversion at each site. The tests verify original bytes after read-only save and preservation of the header part after editing.

- n1 (optional). Add an allocation-only NBSP negative control to catch broad Unicode trimming in that site independently.
- n2 (optional). Fold the parser import into the existing Core import group.

Design consultation `01a23f57-2c7d-7416-9b88-16b8820eb923` found the scope covered by Accepted ADR-0015 §2 and §6.3.
