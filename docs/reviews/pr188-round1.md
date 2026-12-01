# PR #188 — Claude Opus review, round 1

Reviewed head: `e982d65c` (ADR-0020 U3).
This file records the validated read-only CoCla review. Finding IDs are assigned in review order.

PR #188 (ADR-0020 U3, head e982d65c): no Blocker or Major findings. The PR meets the §9 docx lifts and the U3 acceptance criteria. Each dry run now matches its write: check_one uses check_insert, which agrees with get_or_insert, and slot_index ignores AC children, so the new insertion test also kills a mutation of that check. Clear, Set and attribute removal refuse when a branch supplies the property, and these refusals are byte-identical. The image and hyperlink cross-slot guards still apply. Locality is covered by the T2 sweep over 19 fixtures and by the drawing-run byte diff. Three Minor findings and one nit. Remaining gates: PR #187 (U2) is still OPEN, and the PR says to merge after it to keep the delivery order; no docs/reviews/pr188-round*.md exists yet; CI is green.

## Findings

### m1 — minor (`crates/ooxml-docx/src/revisions.rs:540`)

Tracked set_run_properties shares run_container, so this PR also lifts its refusal on drawing runs. ADR-0020 §9 names it, but no test covers it. Add a test for the drawing-run success and for refusal when w:rPr already has an AC; the second case fails in the edit closure through detach_as and should be checked for byte-identical output.

### m2 — minor (`crates/ooxml-docx/src/document.rs:660`)

Removing the A1 body-AC check makes append_moving_section (A2: body with no body-level sectPr, last paragraph with sectPr) reachable when the body has an mc:AlternateContent child. structure.rs:743 check_insert_at::<P> then refuses with the core same-slot positional rule. The ADR-0004 note asserts this, but no test has the Err => byte-identical check that AGENTS.md requires for a newly reachable refusal.

### m3 — minor (`docs/roadmap/docx.md:246`)

This line is stale: it still says an mc:AlternateContent child of w:body makes append Err(UnresolvedSibling). U3 lifts that refusal (sdk-HelloO14), so update it or point to the ADR-0004 U3 note.

### n1 — nit (`crates/ooxml-docx/src/format.rs:375`)

Planner::existing still refuses a Clear or Set on an existing direct property whenever the container has any AC, even if no branch supplies that QName. This is safe, but it is broader than the §9 general rule, and the ADR-0007 U3 note only mentions branch-supplied refusal. Document the over-refusal or narrow it.

## Verification

- Read AGENTS.md, ADR-0020 §3-§10 (U3 acceptance), and the full diff origin/main...HEAD (2 commits, 8 files)
- Traced format.rs dry-run vs write paths (check_one/check_insert vs get_or_insert, write_run_plans, write_para_plan) and core place_skipping
- Traced append_paragraph -> ends_with_section_break -> append_moving_section with body-level AC
- Checked revisions.rs edit() clones the part, so the tracked path keeps Err => byte-identical
- gh pr view 188: all 7 CI checks SUCCESS; PR #187 still OPEN
- No tests or mutations run locally (read-only review; CI results used)
