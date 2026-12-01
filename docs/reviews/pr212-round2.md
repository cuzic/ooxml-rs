# PR #212 review round 2

Claude Opus reviewed head `250cb2cf` under ADR-0018 P7b §3.6.4. This record is transcribed from the validated, read-only herdr-cocla review.

PR #212 round 2 @250cb2cf: m1 fixed, n1 covered except one optional case, n2 documented. No Blocker, Major or Minor. An unqualified chart reference is now treated as possibly on the edited sheet. It is kept when shift_area reports Unchanged, and refuses with UnrewritableReference (byte-identical) when it would move, shrink, be deleted or go off-sheet. New tests cover both branches, [1] external kept, [0] and 3D refusal, a CDATA shrink, and a chart on a chartsheet. One residual nit: no test for formula text split around a comment. CI was in progress when checked.

## Findings

### n3 (nit)

`crates/ooxml-xlsx/tests/phase7_chart_grid.rs:145`

The n1 item 'text split around a comment' has no test. chart_formula puts the whole replacement in the first Text child and empties the later ones, so <c:f>Data!$B$2<!--c-->:$B$3</c:f> becomes Data!$B$3:$B$4<!--c-->. That is valid and correct in meaning, but it is the one splice shape still untested.

A mutation that writes the replacement into every Text child (duplicated formula text) would pass all current tests. Optional; not blocking.

## Verification

- Compare 18a7db74...250cb2cf via gh api (head not fetchable locally): 2 commits, the review record and 'Refuse ambiguous grid edits for unqualified chart references (m1, n1, n2)'
- grid.rs FormulaContext::rewrite_formula: preserve_target renamed to chart. unqualified_chart = chart && Prefix::None makes applies true. Unchanged -> continue (kept; the lexical rewrite closure still maps Prefix::None to own==edited, false, so the text is untouched). Changed or Deleted -> UnrewritableReference. A shift_area error -> UnrewritableReference instead of ShiftOffSheet. Non-chart callers pass false and behave as before
- Tests read: ambiguous_unqualified_chart_reference_refuses_when_its_position_could_change (refusal byte-identical, then insert_rows(3,1) on the same session keeps the chart text). qualified_external_references_keep_their_position_and_ambiguous_references_refuse ([1] kept byte-identical; [0] and Data:Plot refuse byte-identical). deleting_some_rows_shrinks_a_chart_range_inside_cdata (the CDATA span is replaced by plain escaped text). chart_on_a_chartsheet_can_reference_the_edited_worksheet (chartsheet host, L1 locality except DATA/CHART)
- n2: the ADR note now states that entity spelling may change within a replaced span (accepted)
- CI at 250cb2cf: test, clippy, codegen --check (Rust 1.99)=IN_PROGRESS/, libreoffice=IN_PROGRESS/, pptx T3 read-back (python-pptx 1.0.2)=IN_PROGRESS/, docx registry read-back (python-docx 1.2.0)=IN_PROGRESS/, xlsx table read-back (openpyxl 3.1.5)=IN_PROGRESS/, Python binding (ubuntu-latest)=IN_PROGRESS/, Python binding (windows-latest)=IN_PROGRESS/
- No build was run. Read-only: no edits, comments, pushes or merges
