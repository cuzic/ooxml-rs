# PR #195 review round 2

Claude Opus reviewed head `a2c58348` under ADR-0018 P7c. This record is transcribed from the validated, read-only herdr-cocla review.

PR #195 round 2 @a2c58348: M1, m1, m2, n1 are fixed, and n2 is resolved by a documented spelling change. One new Major: a unit test the fix did not update now fails, so `cargo test --workspace` (the completion requirement) is red. formula::structured::tests::table_rename_copies_brackets_and_nonlocal_tokens still expects `Other!Sales` to be kept, but the new fail-closed rule correctly returns Err(Qualified). Two nits: ChartEx cx:v and chartsheet/customSheetView headerFooter text are not exempt (over-refusal, safe). No correctness or locality regression found in the rewrite logic.

## Findings

### M2 (Major)

`crates/ooxml-xlsx/src/formula/structured.rs:306`

Stale unit test fails at the new head. table_rename_copies_brackets_and_nonlocal_tokens rewrites an input that contains `Other!Sales` and expects it to be kept. The new qualified-name rule (structured.rs rewrite_formula, `if let Some((prefix, name)) = qualifier`) intentionally returns Err(RewriteError::Qualified) for a sheet-qualified alias, so the test's unwrap() panics.

cargo test -p ooxml-xlsx --lib structured at a2c58348 fails with: panicked at structured.rs:309:44: called `Result::unwrap()` on an `Err` value: Qualified. The CI job 'test, clippy, codegen --check' should fail the same way; it was still IN_PROGRESS when checked.

Remove `Other!Sales` from that input/expected pair and add an assert that it returns Err(RewriteError::Qualified). Keep the behaviour.

### n3 (nit)

`crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:540`

The display-data exemption leaves some literal positions out. ChartEx cached/literal values (`cx:v`, e.g. under cx:txData or cx:strDim/cx:lvl/cx:pt) and headerFooter text in chartsheets or customSheetView (path length != 3) still refuse when they contain the table name.

A table named Sales and a chartsheet footer reading 'Sales': rename_table returns UnrewritableReference. The output stays byte-identical, so this is safe.

## Verification

- git diff 198cdc15..a2c58348: read the structured.rs qualified-sequence logic and names_current_workbook, the table_rename.rs is_display_data and PIVOT_RECORDS mapping, ColumnInUse spelling, the n2 comment, the ADR note and the new tests
- Scratch export (git archive a2c58348) outside the worktree with a scratch CARGO_TARGET_DIR; ran 17 function-level probes. Results: external [1]!Sales[Q1] / [[#This Row],[Q1]] / [1]Sheet1!Sales[Q1] preserved in both modes. [0]!Sales and [00]!Sales refuse on table rename; [0]!Sales[Q1] refuses on column rename. Sheet1!Sales, 'My Sheet'!Sales[Q1] and Sheet1:Sheet2!Sales refuse. Local [Q1] after a space or operator following a qualified token is still rewritten (correct). Unqualified Sales in the same formula as an external one is rewritten while the external one is kept
- cargo test -p ooxml-xlsx --test phase7_table_rename at a2c58348: 13 passed, 1 ignored
- cargo test -p ooxml-xlsx --lib structured at a2c58348: 5 passed, 1 FAILED (table_rename_copies_brackets_and_nonlocal_tokens, Err(Qualified)) -> M2
- m2 exemptions checked: they apply only to a:t (chart/drawing/chartex/chartshapes), c:v (chart), pivot cacheField@name and s@v (definition and records), and worksheet/headerFooter/* text. Formula fields such as c:f, cacheField@formula and textlink still go through the registry, and unknown mentions still refuse
- n1: Rename::Column now carries the caller's spelling and is folded inside rewrite_column_specifiers; the ColumnInUse test passes
- n2: not changed in code; documented in the ADR note and a code comment (accepted)
- CI at a2c58348 was in progress when checked (test job IN_PROGRESS)
- Worktree not modified; no comments, commits, pushes or merges
