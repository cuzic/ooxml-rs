# PR #423 Review Round 1

Reviewer: Claude Opus via herdr-cocla (read-only)
対象: fix/pptx-opc-slide-targets @ 254ebbf5e3022e9c8bd6bc785aee3dd0539726b5
Base: 1e82cfa8395ea7c683d66d9e0d5451026e5f7097
CoCla job: 01a23d98-3fa5-7592-9598-b17ae06a1856
converged: yes

Blocker 0 / Major 0 / Minor 1 / Nit 2.

- m1. Check exact ZIP names before performing the equivalent-name lookup that canonicalizes each examined entry.
- n1. Assert the specific refusal in the exact-plus-alias multiple-claim case.
- n2. Exercise the issue's reproduction where only the custom show's additional relationship uses the alternate spelling.

Opus traced the read and edit paths, including section-position guards, viewProps cleanup and registry deletion. The reviewer inspected the exact commit and ran no builds or tests. Recorded by Codex from the validated CoCla result.
