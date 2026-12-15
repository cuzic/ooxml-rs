# PR #326 review round 1

対象: test/core-copy-recreated-relationship-ids @ aeb8403c7484362dff224ac4090c5b506ebe2936

- Reviewer: Claude Opus via herdr-cocla, read-only
- Recorded by: Codex
- Date: 2026-12-03
- Base: `674d91818ab9aead902ff200e30d3fed9d1dfe22`
- Job: `01a23b58-eedc-7972-9073-5049dbdfffc0`
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 0
- converged: yes

Opus checked the one-file test change against #325 and the ADR-0001
exception documented by #316. The copied `rId1` overlaps the removed
destination's ID. The allocated `rId10` comes from the removed `rId9`,
since the copied relationship and source XML use only `rId1`. The saved
package is reopened to verify both relation types and targets, the exact
XML reference, and the relationship count.

Earlier registry tests exercised fresh-copy and exact recreation
separately. The author mutation logs show all 51 earlier tests in the
four registry integration suites passed, with the new case alone failing
at the copy call. The reviewer verified the source restoration and did
not rerun the build, mutations or tests. Merge awaits green CI.
