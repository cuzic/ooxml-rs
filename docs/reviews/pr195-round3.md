# PR #195 review round 3

Claude Opus reviewed head `aabf37f4` under ADR-0018 P7c. This record is transcribed from the validated, read-only herdr-cocla review.

The scratch test run was pending when the reviewer submitted the result.

## Findings

### n4 (nit)

`crates/ooxml-xlsx/tests/phase7_table_rename.rs:613`

The fixture inserts <customSheetViews> after <headerFooter>, but CT_Worksheet requires customSheetViews before headerFooter. The scanner doesn't care, but the fixture is schema-invalid.

Only matters if the test later reads the output back with a schema-checking reader.

### n5 (nit)

`crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:556`

ChartEx cached string points are stored as text of cx:pt (cx:strDim/cx:lvl/cx:pt), not cx:v, so a table name there still refuses. This is over-refusal only; output stays byte-identical.

A ChartEx with a category label 'Sales' makes rename_table("Sales",..) return UnrewritableReference.

## Verification

- git diff a2c58348..aabf37f4: structured.rs test, table_rename.rs is_display_data, phase7_table_rename.rs fixture
- M2: the input now uses Other!Unrelated (kept, sheet-qualified name that is not an alias) and adds assert_eq!(rewrite_formula("Other!Sales"), Err(RewriteError::Qualified))
- n3: (ChartEx, CHART_EX_NS, v) added. The header/footer branch now accepts Worksheet|Other kinds (chartsheets map to PartKind::Other via locations::additional_part) when the root is SML worksheet|chartsheet and the parent is SML headerFooter, which covers customSheetView/headerFooter. Formula positions (c:f, cx:f, cacheField@formula, textlink) are unchanged and other unknown mentions still reach the `_ if mentions` refusal
- CI at aabf37f4 when checked: test job QUEUED, libreoffice IN_PROGRESS, others QUEUED
- Scratch run (git archive aabf37f4, scratch CARGO_TARGET_DIR): PENDING (preliminary result; tests still running)
- Worktree not modified; no comments, commits, pushes or merges
