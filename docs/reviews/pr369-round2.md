# PR #369 Review Round 2

対象: impl/pptx-text-box @ e144cbe1ed5a79b51b4f2fdd367b67b40a4c1e54
reviewer: Claude Opus via herdr-cocla (read-only)
job: 01a23c9b-f0ea-7cd0-90d1-59244b22ea4e
converged: yes

## Summary

0 Blocker / 0 Major / 1 Minor / 0 nit. R1 m1 and n1 are fixed, with no
behavioral product change. The new m1 is in the off-tree mutation script,
not the reviewed commit.

The new regression uses a readable modern comment with an unrecognized
anchor, which locks later edits while still permitting ID allocation. It
checks both the initial text and the subsequent `CommentAnchoredText`
refusal, the saved text, and the unchanged comment XML. The public API's
error notes, ADR date, and checklist spacing were addressed.

## m1 (off-tree verification)

The scratch script's initial-guard mutation matched a spelling that
rustfmt no longer emits. Update the match to `Guard::unlocked(id),` and
replace it with `Guard::new(&self.refs, &[id]),`. No change to the
reviewed commit is required. The review did not run the mutation suite
or confirm exact-head CI or native PowerPoint.

Recorded by Codex from the validated CoCla result. After the review,
Codex corrected the scratch script and confirmed that the test detects
each of the initial-guard and returned-guard mutations independently.
