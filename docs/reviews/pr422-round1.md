# Review round 1

対象: impl/xlsx-grid-threaded-comment-insert @ d1eab81d7af496d6c9d7353c37613a2b1cbff34b
Reviewer: Claude Opus via herdr-cocla
Job: 20ba3728-bf8b-4115-8652-749653c71b60
converged: yes

Blocker 0 / Major 0 / Minor 1 / Nit 0

- m1. Detection based solely on an orphan fallback marker changed what legacy deletion allowed. The legacy implementation can move such a note when its cell and VML corners survive deletion. Preserve that behavior and document the insertion refusal.

Reviewed the single grid plan, stable thread and fallback identity, direct-only shape and compatibility checks, lexical coordinate patches, and the generic object guard. The reviewer inspected logged target and mutation results without running tests.
