# Review round 2

対象: impl/xlsx-grid-threaded-comment-insert @ e98522f5dcf6575ffc2385c534795e4bb87fb03c
Reviewer: Claude Opus via herdr-cocla
Job: 814056fd-a029-402d-8136-566cb50223b4
converged: yes

Blocker 0 / Major 0 / Minor 0 / Nit 0

- m1 resolved. Insertion refuses an orphan fallback marker before any edit is staged. Deletion matches by existing thread cells or IDs, restoring the legacy rule when only an orphan marker is present. The regression covers byte-identical insertion refusal and legacy movement of the note and its two VML row corners.

Reviewed the exact committed follow-up and compared deletion matching with the original implementation. The reviewer did not run tests.
