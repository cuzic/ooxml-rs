# PR #461 Review Round 1

Reviewer: Claude Opus via herdr-cocla (read-only)
対象: fix/pptx-notes-opc-target @ a2bb987f7a10d9c7c75867c24fd4aad3a19d13c3
CoCla job: 01a23ec8-d601-7115-9226-2c8aac8a324c
converged: yes

- Blocker 0, Major 0, Minor 2, nit 1. The five notesSlide entry points use one exact-first resolver. Other relationship kinds keep their existing behavior.
- m1 addressed in the PR body, which records the notes visibility, copying, backlink, validation and cascade effects.
- m2 addressed by four failing mutation runs. The regressions reject keeping the exact-only provisioning guard, applying fallback to every cascade type, admitting external notes relationships and reverting the duplicate lookup.
- Optional n1 asks for an app.xml Notes count assertion. Deferred.

Codex recorded the validated read-only result.
