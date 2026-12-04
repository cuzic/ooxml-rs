# PR #476 round 2

- 対象: fix/core-save-long-basename @ 0359c57eb66d4dc8a46143e9650782517eaa7a85
- Reviewer: Claude Opus via herdr-cocla, read-only job `01a23ef0-d461-7a2b-840c-fe6def90e628`
- Record prepared by Codex from the validated review result.
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 0
- converged: yes

The reviewer verified that production code matches round 1 and that the new checks cover m1 and m2. The test now creates temporary files for ordinary and dot-prefixed destinations and verifies the different leading byte and 38-byte limit. A short non-UTF-8 filename probe checks filesystem support separately from the long-name case. A token in the test directory name addresses n2. The public PR description records n1.

Codex separately ran all 286 Core tests and Core Clippy. Independent targets caught mutations that make the temporary basename depend on the destination length, make file creation nonexclusive, or always select the dot prefix. The restored controls passed. Both reviewed files match this commit after the main integration.
