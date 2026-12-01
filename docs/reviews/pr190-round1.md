# PR #190 review (Claude Opus, round 1)

Claude Opus performed the read-only review through herdr-cocla on `e57f63d6`. Codex transcribed the result without changing its findings.

PR #190 (head e57f63d6) vs origin/main, ADR-0019 P4a-2: Blocker 0, Major 1, Minor 5, nit 2. The core operations follow §5/§6, and the refusals that have tests leave the bytes unchanged. Editing is local: replies, text edits and deletes splice bytes, status edits go through the lens, and deleting the last thread removes only the extension that names its relationship ID. All 7 CI checks pass on the head commit. Major: the §5 extLst refusal for comment text edits has no test, so deleting the check fails nothing, and a reply's own p188:extLst is never checked. Remaining gate: the M10 repeat after changing the account display name is not done (owner input; the PR is still a draft). Not converged.

## Findings

### M1 (Major) — The §5 extLst refusal has no test, and the reply's own extLst is not checked

Location: `crates/ooxml-pptx/src/slides/comments.rs:1153`

set_comment_text refuses with CommentBodyNotPlain when the thread has a p188:extLst, but no test triggers this. Deleting `child(target.thread(), extLst).is_some() ||` fails no test (the only existing p188:extLst test is an add test on cmLst). The check also looks only at the thread: editing a reply whose own p188:extLst carries mention or task data (CT_CommentReply allows extLst) is accepted. Fix: refuse on the target's extLst as well as the thread's, and add Err ⇒ byte-identical tests for a thread extLst and a reply extLst.

### m1 (Minor) — The check_order refusal has no test

Location: `crates/ooxml-pptx/src/slides/comments.rs:770`

LocatedComment::check_order refuses with CommentPartNotEditable for a p188:cm or p188:reply with children that are unknown, out of order or duplicated (a §9 row), but no test triggers it, so a mutation that skips it survives.

### m2 (Minor) — §11.2 Err ⇒ byte-identical tests are missing for some lifecycle refusals

Location: `crates/ooxml-pptx/src/slides/comments.rs:1513`

There are no lifecycle-operation tests for: LegacyCommentsInDeck (for example delete_comment or set_comment_text on 45545_Comment.pptx); CommentNotFound for an unknown id or the wrong slide; EmptyCommentText and InvalidXmlChar from set_comment_text; a forced Random failure and InvalidCommentAuthor on reply_to_comment; CommentClosed on deleting or editing a whole thread.

### m3 (Minor) — Only one of the §11.7 mutations for P4a-2 is recorded

Location: `PR #190 body`

The PR records only the relationship-ID predicate mutation. The current tests appear to catch the other P4a-2 mutations (replyLst after txBody, an empty replyLst kept, resolve without complete, unresolve that keeps complete), but they are not shown failing. Run them and record the results in the PR body.

### m4 (Minor) — Behaviour outside the ADR is not recorded as a post-acceptance note

Location: `crates/ooxml-pptx/src/slides/comments.rs:1045`

Two behaviours are not in ADR-0019. A duplicate id in the slide's comment parts is refused as CommentPartNotEditable('ambiguous comment id'), which is not a §9 row. reply_to_comment accepts a resolved thread without reopening it, and PowerPoint's UI requires reopening first. Record both (or decide them) in the ADR note or the PR body.

### m5 (Minor) — The Office evidence does not say which commit and fixture each result came from

Location: `PR #190 body`

M4–M8 were first run on sample.pptx, whose removePersonalInfoOnSave=1 anonymised the authors. e57f63d6 switched to picture-transparency.pptx. The body does not say whether M5–M7 were rerun on the files from the new fixture. Name the commit and fixture for each M result. Also, the body still says 'CI is rerunning', but all 7 checks are green on e57f63d6.

### n1 (nit) — The comment reads as if the new fixture has removePersonalInfoOnSave

Location: `crates/ooxml-pptx/examples/manual_check.rs:60`

The comment says 'PowerPoint honors removePersonalInfoOnSave on the source deck.' just above the switch to a fixture that does not set it. Reword it, for example: 'chosen because it lacks removePersonalInfoOnSave, which PowerPoint honors'.

### n2 (nit) — An empty line written by an edit differs in form from one written by an add

Location: `crates/ooxml-pptx/src/slides/comments.rs:922`

replacement_paragraphs writes an empty line as an empty <p>, but add writes <a:p><a:endParaRPr lang=…/></a:p> (§5). Both are valid and read back the same.

## Questions

- M10 (Delivery 2 acceptance): the repeat after changing the signed-in account's Office display name has not been done. Does the owner run it, or accept the stored-label variation as a substitute? The PR cannot merge until this is decided.

## Verification

- Read AGENTS.md, ADR-0019 (§3–§11, Delivery, post-acceptance notes) and pr144-round1 for how findings were graded
- Read the diff origin/main...e57f63d6: comments.rs, error.rs, the binding error table, comment_sweep.rs, oracle comments.py and comment_lifecycle_case.rs, manual_check.rs, expected.json
- Checked the p188 CT_Comment/CT_CommentReply particles in the SDK JSON against check_order
- Checked the BOM and UTF-8 handling of XmlDocument::source used for byte splicing (BOM preserved; UTF-16 refused)
- gh pr checks 190: all 7 jobs pass on e57f63d6; the PR is a draft
- Did not run cargo tests locally (read-only review; CI results used)

## Remaining gates

- M10 display-name repeat (owner)
- M1 fix plus another review round

Converged: no.
