# PR #317 — Opus review, round 1

対象: fix/docx-ac-paragraph-properties @ 62b5bfc90dbab5dcf1b71994bcf26cc6b7c4ed8d

converged: yes. Blocker 0, Major 0, Minor 0, nit 2.

Opus confirmed that the shared paragraph-property lookup now applies the existing run-property branch rule. Direct and tracked Clear formerly returned success and left the branch value unchanged. The new guard refuses before any write, and byte-identical tests cover direct alignment, spacing and paragraph style changes and a tracked Clear. The positive control still edits a direct paragraph property beside an unrelated wrapper.

- n1: Optional tests for a Clear of a property absent from the branch and direct and branch paragraph-property containers coexisting. The all-Keep case already covers the container-level refusal.
- n2: The PR body records refusal for direct and branch containers coexisting.

The Word package all-feature tests completed with 296 passes and 4 ignores. Package Clippy passed. Exact GitHub CI remains required.

Recorded by Codex from validated read-only Opus review job `01a23ae1-6ad6-7229-a558-da4435af89e2`.
