# PR #457 Opus review round 1

- 対象: fix/docx-glossary-bookmark-scope @ 6cf594f3f98b122aaf06b3963cb53a4b548c06bb
- converged: yes
- Reviewer: Claude Opus via herdr-cocla
- Validated job: 01a23ebc-2eb0-7f4c-9d6d-9704452dc481
- Findings: 0 Blocker, 0 Major, 1 Minor, 1 Nit

Opus checked that bookmark name, field and hyperlink reference lookup, and marker removal all use the shared main annotation story scope. Glossary IDs still count for allocation. The #453 comment deletion behavior is preserved.

m1 requested tests for glossary-only field and hyperlink targets. n1 suggested duplicating the ambiguous-ownership scenarios already covered by the shared classifier's comment deletion tests.
