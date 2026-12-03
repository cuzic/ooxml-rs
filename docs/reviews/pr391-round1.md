# PR #391 Review Round 1

対象: fix/core-main-part-opc-equivalence @ dd27133cf13e568195bc42e56bd43f7e1620bf17
reviewer: Claude Opus via herdr-cocla (read-only)
job: 01a23d01-5c93-7df5-8fec-2ecf5d7a04ef
converged: yes

0 Blocker / 0 Major / 0 Minor / 2 nits. The accessor preserves the
exact-name path, resolves an OPC-equivalent stored name when present,
and retains the existing missing and external outcomes. The tests cover
single and double percent escapes and retain the original relationship
bytes. All three formats open, save the same bytes and reopen.

- n1. Optionally add a write after opening to verify that the format
  caller edits the stored ZIP entry. No write test was required by the
  task, which specifies the open and unchanged round-trip path.
- n2. Optionally restate each format's error mapping for missing
  targets. The Core regression pins the fallback and there is no
  format-side error mapping change.

The reviewer did not run mutations or required CI. Recorded by Codex
from the validated CoCla result.
