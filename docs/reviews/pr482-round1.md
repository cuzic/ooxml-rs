# PR #482 round 1

- 対象: fix/pptx-smartart-cache-markup @ 12935bcba3d6aeef44245de1c4d240a046d27084
- Reviewer: Claude Opus via herdr-cocla, read-only job `01a23efd-c58d-7085-9731-1985552afaca`
- Record prepared by Codex from the validated review result.
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 1
- converged: yes

The reviewer verified that the typed list selected for editing has the same QName as the list discovered by the cache-reference lookup. Only the cache extension's item is removed. The list is pruned only when every remaining child is ordinary XML whitespace and every attribute is a namespace declaration. A retained list preserves its original start tag and other child bytes. ADR-0013 §4 and ADR-0001 T2 are satisfied, with unchanged relationship ownership checks and registry application.

The test compares the complete data part to the expected XML and covers processing instructions, comments, meaningful text, ordinary whitespace, whitespace character references, whitespace CDATA, a nonbreaking space, a prefixed namespace declaration, a foreign attribute, another extension, normal pruning and repeated deletion. A separate case confirms a package byte no-op for an existing empty list without a cache.

- n1: An explicit default namespace declaration case would be optional. The namespace predicate covers both kinds of declaration. The existing prefixed case remains the deliberate coverage choice.

Codex ran all 24 SmartArt tests, focused Clippy, and three separate mutations with an independent build target. The restored source passed all 24 tests again.
