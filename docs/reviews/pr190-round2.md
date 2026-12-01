# PR #190 review (Claude Opus, round 2)

Claude Opus performed the read-only review through herdr-cocla on `ed28a4d2`. Codex transcribed the result without changing its findings.

PR #190 round 2 at ed28a4d2: Blocker 0, Major 0, Minor 0, nit 2. All round-1 findings are resolved. M1: set_comment_text now refuses an extLst on the parent thread or on the target reply, and new tests show both refusals leave the bytes unchanged; a thread edit is still allowed when only a reply has an extLst. m1/m2: the new tests cover child order (thread and reply), LegacyCommentsInDeck, CommentNotFound (unknown id and wrong slide), empty and invalid text, an invalid reply author, a Random failure after the new author is staged, and closed whole-thread edit and delete. m3–m5 and n1/n2 are addressed in the PR body and the code comment. The owner-approved M10 substitute is recorded. Converged on Blocker/Major. The one remaining gate is CI on ed28a4d2: all 7 jobs were still pending when checked.

## Findings

### n1 (nit) — The reply-extLst refusal is stricter than the wording of ADR-0019 §5

Location: `crates/ooxml-pptx/src/slides/comments.rs:1153`

§5 refuses an edit when 'the thread has a p188:extLst'. The code now also refuses when the target reply has one. This is the intended round-1 fix, and the PR body records it. Consider one line in the ADR's P4a-2 note so the §5 text matches.

### n2 (nit) — The test does not check what the PR body says is preserved

Location: `crates/ooxml-pptx/src/slides/comments.rs:1712`

The PR body says replying to a resolved thread preserves both its resolved state and its completion value. replying_to_resolved_thread_preserves_its_status checks only status. It could also check complete="100000" in the part.

## Verification

- Read docs/reviews/pr190-round1.md, the PR body and the [codex] task spec comment (gh)
- Diff e57f63d6..ed28a4d2: only comments.rs, manual_check.rs and the review file changed
- M1: the guard checks child(thread, extLst) || child(target, extLst); the branch that wrote a missing txBody before an extLst became unreachable and was simplified to an append
- Checked the test patches against the fixture: the first <p188:txBody> occurrence is the reply's when a reply exists (replyLst comes before the thread's txBody), so the order test reaches both thread and reply
- Random test: the first draw allocates the author and the second fails, so the refusal after staging is byte-identical
- M10 owner substitution recorded in the PR body and the task spec acceptance
- Office evidence now names the input commit e57f63d6 and the fixtures
- gh pr checks 190: all 7 jobs pending on ed28a4d2; did not run cargo locally (read-only)

## Remaining gates

- All 7 CI jobs green on ed28a4d2 (python-pptx oracle and Python binding included)

Converged: yes.
