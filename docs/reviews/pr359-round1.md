# PR #359 review round 1

対象: test/core-registry-zip-entry-membership @ 8c8e70bb527bf3b9b4800b24904aef17b17105c5

- Reviewer: Claude Opus via herdr-cocla, read-only
- Recorded by: Codex
- Date: 2026-12-03
- Base: `bfce1b0b0c2aa36a425bea751c5f4ad4eb892456`
- Job: `01a23c56-3e9c-7714-be9c-4f8f6988666c`
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 1
- converged: yes

The expected names are derived from the original ZIP and declared
changes. The order check makes each subsequent comparison pair the same
entry. All unchanged survivors compare name, method, CRC and compressed
bytes. Opus reviewed all five existing call sites and the synthetic
missing-entry case. The old helper passed that case, while the corrected
expected-panic test passed as part of the 17-test suite. The reviewer
read the author logs, did not rerun them and did not verify CI.

- n1: The full entry assertion prints both compressed payloads if a
  tuple differs. Codex kept the reviewed assertion and test unchanged.
