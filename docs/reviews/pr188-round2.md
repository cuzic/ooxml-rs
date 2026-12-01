# PR #188 — Claude Opus review, round 2

Reviewed head: `37b0d583`. Range: `e982d65c..37b0d583`.
This file records the validated read-only CoCla review.

PR #188 round 2 (head 37b0d583, diff e982d65c..37b0d583, tests and docs only): m1, m2, m3 and n1 are fixed. No new findings, and no Blocker or Major remains. m1: phase3c.rs has tracked set_run_properties tests. One covers a drawing run with and without an existing rPr, checking locality, both branches kept, rPrChange snapshot equivalence and a stable round-trip. The other covers the NotDetachable(AlternateContent) refusal with a byte-identical check. Restoring the old any-AC refusal in run_container would fail the success test. m2: structure.rs has an A2 append test next to a body-level same-slot AC that expects UnresolvedSibling(w:body) and checks byte-identical output. m3: roadmap docx.md updated. n1: the ADR-0007 U3 note now records the conservative refusal for editing an existing direct property. All 7 CI jobs pass on 37b0d583. Converged by the Blocker/Major rule. Merge gate: PR #187 (U2) is still OPEN, so keep the delivery order.

## Verification

- Read docs/reviews/pr188-round1.md and ADR-0020 §9 and the U3 acceptance criteria
- Reviewed git diff e982d65c..37b0d583 (phase3c.rs, structure.rs, ADR-0007 note, roadmap docx.md, review file)
- Checked how strong each new regression test is against the round-1 code paths (run_container lift, detach refusal, the A2 positional refusal at structure.rs:743)
- gh pr view 188: head 37b0d583, 7/7 checks SUCCESS; gh pr view 187: OPEN
- No local builds, tests or mutations run (read-only)
