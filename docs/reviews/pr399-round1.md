# PR #399 Review Round 1

Reviewer: Claude Opus via herdr-cocla (read-only)
対象: test/core-atomic-path-save @ 698531d9f312e4aa0410efd19341014c16ceca77
Base: cd5e56a33c0b550b48fa5fd09c32340a367305ef
CoCla job: 01a23d33-c92e-7305-ace4-2685a22ce95b
converged: no

Blocker 0 / Major 0 / Minor 1.

- m1 (Minor): An assertion failure can leave the per-PID directory in the Cargo target directory. If a later run reuses the same PID, directory creation fails with AlreadyExists and masks the test result. Remove the per-PID directory before creating it, as the existing test helper does.
- The test observes that the hard-linked original retains all bytes after save, the saved destination can be reopened with the edit, and no temporary file remains after a successful save. The reviewer confirmed from logs that direct overwrite passes the older same-path test and fails the new test.
- macOS and Windows/NTFS were assessed by API semantics. The reviewer did not run tests. No file-sync, crash-injection, or temporary-file placement validation is claimed.

Recorded by Codex from the validated CoCla result.
