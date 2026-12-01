# PR #195 review round 1

Claude Opus reviewed head `198cdc15` under ADR-0018 P7c. This record is transcribed from the validated, read-only herdr-cocla review.

PR #195 @198cdc15: no Blocker. 1 Major (plausible): column rename rewrites the column specifier of an external or sheet-qualified structured reference ([1]!Sales[Q1] -> [1]!Sales[Q9]) in implicit contexts (own-table calculatedColumnFormula/totalsRowFormula, cells inside the table). 2 Minor: [0]!Sales is neither rewritten nor refused on table rename, and incidental word matches in non-formula text (chart titles, drawing text, pivot records, header/footer) refuse the rename. 2 nits. CI: all 7 checks green on 198cdc15.

## Findings

### M1 (Major)

`crates/ooxml-xlsx/src/formula/structured.rs:205`

Column rename rewrites external/sheet-qualified structured refs. The lexer splits `[1]!Sales[Q1]` and `Sheet1!Sales[Q1]` into Name{prefix External/Sheet} + Opaque `[Q1]`. rewrite_reference sees an empty table name, and with implicit=true it rewrites the specifier as if it were a local table-less ref.

Own table Sales (column Q1) has a calculatedColumnFormula or an in-range cell formula `[1]!Sales[Q1]` pointing to another workbook's table. rename_table_column("Sales","Q1","Q9") silently changes it to `[1]!Sales[Q9]`, corrupting the external reference. table_rename.rs:589-601 forces implicit=true for row 37, and Scan::visit sets it for cells inside own_range. Reproduced at the function level: rewrite_formula("[1]!Sales[Q1]", Column{tables:[sales],old:q1,new:Q9,implicit:true}) == Ok(Some("[1]!Sales[Q9]")), and the same holds for "Sheet1!Sales[Q1]". Rated plausible because the PR's own tests assume the external form `[1]Sales[Q1]` (no '!'), which is preserved. Not confirmed whether Excel writes `[n]!Table[Col]`.

In rewrite_formula, an Opaque bracket token directly adjacent to a preceding Name/Ref token with a non-None prefix should be skipped (external) or refused, never treated as table-less. Add a test for `[1]!Sales[Q1]` in a calculatedColumnFormula.

### m1 (Minor)

`crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:604`

`[0]!Sales` (same-workbook prefix) is neither rewritten nor refused on table rename. The lexer yields Name{prefix: External}, rewrite_formula returns Ok(None), mentions() is true, and the scanner accepts it silently.

A chart c:f, defined name or other formula location containing `[0]!Sales` keeps the old table name after rename_table("Sales","Revenue"), leaving a dangling name. Reproduced: rewrite_formula("[0]!Sales", Table{sales->Revenue}) == Ok(None). The new lexer test already treats [0] as this workbook for `[0]Sales[Q1]` (refused), but not for the `[0]!` form.

Rewrite or refuse a Name with External prefix whose index is 0 and whose name matches an alias.

### m2 (Minor)

`crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:625`

Over-refusal: the `_ if mentions(text, edit)` arm also applies to registry rows that table rename leaves unaffected and to plain data text (chart titles and strCache c:v, drawing a:t, pivotCacheRecords s@v, cacheField@name, worksheet oddHeader). Any word equal to the table name refuses with UnrewritableReference.

A table named Sales with a chart titled 'Sales' or a pivot cache record value 'Sales': rename_table refuses. The output is byte-identical (safe) but blocks common workbooks. Found by code reading, not reproduced at runtime.

Exempt known non-formula text locations (chart/drawing text and caches, pivot records) from the closed-world mention check, or document the refusal in the ADR note.

### n1 (nit)

`crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:617`

Error::ColumnInUse reports the case-folded key rather than the caller's spelling.

rename_table_column(..,"Q1",..) with an unparseable reference reports ColumnInUse("q1").

### n2 (nit)

`crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:632`

A rewritten text node is re-escaped as a whole with partial_escape, so untouched raw '>' characters elsewhere in the formula become '&gt;'. The meaning is unchanged, but this contradicts the 'copies surrounding spelling' claim at the byte level.

<f>IF(A1>0,ROWS(Sales),0)</f> becomes <f>IF(A1&gt;0,ROWS(Revenue),0)</f>.

## Verification

- gh pr view 195: head 198cdc15; all 7 checks SUCCESS (test/clippy/codegen, libreoffice, pptx/docx/xlsx read-back, python ubuntu/windows)
- git diff a45ba987 198cdc15: read lexer.rs, structured.rs, locations.rs, styles.rs, tables.rs, table_rename.rs, ADR note, and the test list
- Scratch copy via git archive 198cdc15 outside the worktree; appended a #[cfg(test)] probe module to the scratch copy of structured.rs; ran CARGO_TARGET_DIR=<scratch> cargo test -p ooxml-xlsx --lib review_probes -- --nocapture. Outputs support M1 and m1
- Reviewed by reading only, not run: header protection (row customFormat honored, missing cell counts as locked, unstable cellXfs refuses), invalidate seeds with the header Rect, staged-commit path
- Worktree not modified; no comments posted; no push or merge
