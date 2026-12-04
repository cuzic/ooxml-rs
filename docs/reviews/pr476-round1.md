# PR #476 round 1

- 対象: fix/core-save-long-basename @ 50a20811447478f357f53bf8d6dcaf2df29f4b07
- Reviewer: Claude Opus via herdr-cocla, read-only job `01a23eef-6f2c-71dd-89b7-77ca7ac84262`
- Record prepared by Codex from the validated review result.
- Blocker: 0
- Major: 0
- Minor: 2
- Nit: 2
- converged: yes

The reviewer confirmed a 38-byte maximum for the temporary filename, no lossy conversion of the destination string, exclusive creation with bounded retry, and unchanged same-directory sync, rename, and error-path cleanup. The short token and per-process sequence limit accidental overlap among concurrent saves.

- m1: Exercise the alternate leading byte on a dot-prefixed destination.
- m2: Probe filesystem support for a non-UTF-8 name before running the long non-UTF-8 case.
- n1: Record visibility of a crash leftover for a dot-prefixed destination and the absence of the destination basename in temporary names.
- n2: Use a distinct collision-test directory on each run.
