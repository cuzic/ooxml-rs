# PR #212 review round 1

Claude Opus reviewed head `18a7db74` under ADR-0018 P7b §3.6.4. This record is transcribed from the validated, read-only herdr-cocla review.

PR #212 @18a7db74 (ADR-0018 §3.6.4/L47): no Blocker or Major. Sheet-qualified local references shift correctly in any standard chart part, including charts on other sheets. 3D and [0]-external references that would change refuse, and [n>0] external references are untouched. A wholly deleted area refuses with ReferenceDeleted before staging, and the splice touches only the formula text span (CDATA spans include delimiters, so escaped output stays valid). Repeated edits in the same session reread the current part bytes. One Minor: an unqualified chart reference ($B$2:$B$3) is silently left unshifted because chart formulas are rewritten with own=None. Two nits on test coverage and reporting. CI was partly in progress when checked (3/7 green, none failed).

## Findings

### m1 (Minor)

`crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:425`

chart_formula calls ctx.rewrite_formula(before, None, None, ..., true). In FormulaContext::rewrite_formula, Prefix::None with name=None evaluates `own == Some(self.edited)`, which is false for own=None. An unqualified reference in a chart formula is therefore neither shifted nor refused, which breaks the closed-world rule for L47.

A chart hosted on Data has <c:f>$B$2:$B$3</c:f> (written by some non-Excel producers). Data.insert_rows(1,1) succeeds, the chart still points at B2:B3, and the report lists no chart rewrite. Expected: refuse with UnrewritableReference, or resolve against the hosting sheet using the ownership map that objects() already computes.

### n1 (nit)

`crates/ooxml-xlsx/tests/phase7_chart_grid.rs:1`

Missing tests for paths the PR relies on:

A mutation that drops the Sheets/External refusal, or that escapes inside the CDATA delimiters, is not caught by the five new tests.

- an external [1]Data!$B$2 kept byte-identical
- a 3D Data:Plot!B2 or [0]Data!B2 that would change refuses
- a chart hosted in a chartsheet
- CDATA formula text and text split around a comment (the first Text child receives the whole replacement and later Text children are emptied, so a comment moves to the end)
- a delete that only shrinks a series range

### n2 (nit)

`crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:433`

record() runs before the text spans are checked, and partial_escape rewrites untouched '>' as '&gt;'. A refusal after record() is harmless because the whole operation fails, but the spelling claim in the ADR note ('retain their bytes') holds only outside the replaced span.

<c:f>IF(Data!$B$2>0,...)</c:f> is spliced as IF(Data!$B$3&gt;0,...).

## Verification

- gh pr view 212 / gh pr diff 212 (392 lines) / gh issue view 208 read; head 18a7db74, base 233449f3
- Read FormulaContext::rewrite_formula at 18a7db74 (grid.rs 205-300). Prefix handling: Sheet applies to the edited sheet; Sheets/External refuse if changed; [n>0] is unaffected; RefError tokens are skipped; Deleted with preserve_target gives ReferenceDeleted
- Read features.rs objects() at 18a7db74: charts detected by content type *chart+xml and planned as PartKind::Chart; fresh parse from read_part for same-session staged bytes; chart_edits spliced into change.bytes. The only other Chart-kind row is L49 pivotSource (refuse), so dropping planner.edits for chart parts loses nothing
- ooxml-core parse.rs: CDATA RawText span is the full <![CDATA[...]]> range and merged text spans are contiguous, so splicing escaped text over a span is well-formed
- CI at 18a7db74 when checked: pptx/docx/xlsx read-back SUCCESS; test/clippy/codegen, libreoffice and both python jobs IN_PROGRESS
- No build was run for this job. Read-only: no edits, comments, pushes or merges
