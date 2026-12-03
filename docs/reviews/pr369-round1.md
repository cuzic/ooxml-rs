# PR #369 Review Round 1

対象: impl/pptx-text-box @ 14789ee13eb99f7803b297491c215d4c653e2d6f
reviewer: Claude Opus via herdr-cocla (read-only)
job: 01a23c99-6198-7f54-b0d9-f0f704684850
converged: yes

## Summary

add_text_box at 14789ee13eb99f7803b297491c215d4c653e2d6f: 0 Blocker / 0 Major / 1 Minor / 1 nit. Converged at this SHA. m1 is a test gap: no test fails if the initial text uses the slide guard. Full pptx test, mutation, python oracle and CI results are not confirmed.

## m1 (minor)

crates/ooxml-pptx/tests/structure.rs:1254

No text_box test has a comment lock that covers every shape (the one unreadable-comment case is refused earlier, at id allocation). By reading, replacing Guard::unlocked(id) with Guard::new(&self.refs, &[id]) for the initial text, or returning an unlocked guard, would pass every text_box test.

Add a slide whose modern-comment relationship targets a missing part, or a readable part with an unknown anchor. add_text_box(rect, "text") must succeed, and text_body_mut().set_text on the returned handle must give CommentAnchoredText. Use this as a mutation pair.

## n1 (nit)

crates/ooxml-pptx/src/write/text_box.rs:18

The doc comment has no Errors list, unlike the Phase 0 text setters, and [TextBodyMut::set_text] lacks backticks. The ADR-0012 note has no date, and manual_check.rs gained a double blank line.

Recorded by Codex from the completed CoCla result.
