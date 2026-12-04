# PR #467 review (Opus, round 1)

対象: fix/xlsx-journal-array-table-refusal @ 8fe7a3084ac58699d8660403b63bce00da8bbb28

converged: yes

Validated exact-source Opus result from herdr-cocla job `01a23ed8-e73a-7bcb-a199-71e045c9f0de`.
The bounded review was read-only. This record summarizes the result.

- Blockers 0, Majors 0, Minors 0, nits 2.
- The candidate is scoped to #430 on #336 at `1a6f9a2d`. The reviewed implementation matches the previously converged product commit `03771669`, with test-only projection fault injection and extra regressions.
- The planner uses the ordinary prefix only for a cached array-result occupancy read. Existing planner order is preserved, including later occupied literals. Prefix recovery drops any partially applied refused splice. R3 still uses the net changes for saved caches.
- Assertions cover exact refusal fields, byte and state equality, saved Base behavior, truncate and recovery, future input exclusion, projection failure as JournalInternal, and raw session XF replay.
- The comparison allowance and obsolete fixed case specific to #430 are removed. #336's chart comparison remains in use.
- The two nits need no change. The 2,000-case release run belongs to scratch composition `5fb2ad21`; its console output alone does not print the configured count. Historical #336 reviews preserve the description of the superseded allowance.

Local verification for the exact source subsequently completed with six focused tests and package Clippy passing. The scratch release composition passed Oracle 1 with `OOXML_J1_CASES=2000`. The scratch also had the disjoint then-main #452 and #453 changes.
