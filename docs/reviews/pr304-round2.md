# PR #304 — Opus review, round 2

対象: test/xlsx-journal-renamed-reference-oracle @ e0a135bf1a42c9a3f05bc730dd66af69c4d87b16

converged: yes. Blocker 0, Major 0, Minor 0, nit 3.

Round 1 (26ee5b88) confirmed the reported failure, the absence of chart changes, and the unchanged bidirectional cache-flag contract. It found m1 when a newly added sheet reused the original name. Round 2 confirmed that this case now checks the saved sheet ID. It also confirmed that the new fixed test covers both missing and reused names, the original seed passes, and disabling only the sheet-ID check breaks the reused-name case.

One optional nit concerns direct coverage for 3-D and defined-name qualifiers. Two existing normalizer limitations remain outside this change. The first endpoint of a 3-D rename and an automatic rewrite after a full name swap can already be classified as changed on main. The new retired-reference check does not cause either limitation.

Exact package tests and required CI are separate gates.

Recorded by Codex from validated read-only Opus jobs `01a23a7a-3a1d-70cc-a936-675d88ac587a` and `01a23a81-3b2f-745d-8528-4b485e2d63bf`.
