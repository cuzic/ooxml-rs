# PR #291 — Opus review, round 1

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
対象: test/docx-tracked-readback @ abe7f7025dacc7f488abadf7d7e894728bc9bb71

converged: yes

PR #291, test/docx-tracked-readback @ abe7f7025dacc7f488abadf7d7e894728bc9bb71. converged: yes (Blocker 0 / Major 0 / Minor 1 / nit 0). Test-only; the docx-rs oracle and the deletion-date mutation work as claimed. The PR does not run T-REV on poi-delins and says so. The main CI job was still in progress.

## Findings

- m1 (Minor, docs/adr/0015-docx-phase3-review-features.md): ADR-0015 section 11 T-REV still names a tracked edit of poi-delins with trackRevisions on as the docx-rs read-back case. My probe confirms W2 refuses that edit, so the literal clause stays unmet. Only the PR body and task scope record this. Record it in an ADR-0015 post-acceptance note in a follow-up, since this PR is scoped to one test file. Do not cite #291 as evidence for poi-delins. Not blocking.

## Verification

- Scope: one commit over merge base 9359c31d, one file, crates/ooxml-docx/tests/phase3c.rs (+50).
- Independence: the test reads the saved bytes with the pinned dev-dependency docx-rs =0.4.22 and compares with literal expected values: exactly one Delete then one Insert, author and date on each, and one old and one new text run.
- Date: 2026-10-11T09:10:11Z with a +540 offset is the ADR rule (local wall-clock time written with Z).
- Settings: the input has w:trackRevisions and word/settings.xml is compared byte for byte. The W1 refusal of an untracked edit is asserted by the existing text_views_w1_attributes_id_union_and_locality, not by the new test.
- My scratch clone at the exact SHA: the new test passed. Probe on poi-delins.docx: settings contain trackRevisions, and tracked set_run_text(0, 0) returned StaleFieldRisk { codes: ["<revised instruction>"] }. Only that run was tried.
- Author’s phase3c test log (observed complete): phase3c 26 passed, 0 failed.
- Author’s deletion-date mutation log (observed complete): the new test FAILED at phase3c.rs:238, with docx-rs giving 1970-01-01T00:00:00Z for the deletion date. I compared the crate with the PR worktree while that build was running: the only difference was the date skipped for del in revisions.rs.
- Not run: my own repeat of the deletion-date mutation and an insertion-date or author mutation (my build finished too late), workspace tests, clippy, codegen check and Python bindings.
- CI at last check, on this SHA: 8 of 9 jobs green; 'test, clippy, codegen --check (Rust 1.99)' in progress.
