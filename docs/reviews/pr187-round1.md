# PR #187 review round 1

Claude Opus reviewed head `f14fb321` under ADR-0020 U2. This record is transcribed from the validated, read-only herdr-cocla review.

PR #187 (head f14fb321, ADR-0020 U2) has no Blocker or Major findings. It meets the U2 acceptance list in ADR-0020 §9 and Delivery. The new refusals are decided before the apply phase, and the tests check full-byte equality. The lifted inserts are local, and CI is fully green. There are two Minor findings: the implicit calcPr write in the cell-edit path does not apply the §9 general rule that the public setter now applies, and the PR body overstates the regression evidence (4 of the 8 new tests already pass on origin/main). The PR still needs a review file, docs/reviews/pr187-round1.md, before merge.

## Findings

### m1 (Minor)

crates/ooxml-xlsx/src/edit.rs:471 (fn set_full_calc_on_load, called from apply_writes:1049 and apply_writes_with_insertion:1084)

The §9 general rule (review M2) is applied to the public Workbook::set_full_calc_on_load (edit.rs:519-523) but not to the internal calcPr write used by cell edits. When workbook.xml has a direct <calcPr/> and a calcPr inside an mc:AlternateContent branch, the public setter refuses with UnresolvedSibling. A cell edit that triggers recalculation instead returns Ok and writes fullCalcOnLoad="1" only on the direct calcPr, leaving the branch copy unchanged. A probe at PR head confirmed this: set_formula and then set_number on A1 both returned Ok, and the output was <calcPr fullCalcOnLoad="1"/><mc:AlternateContent>…<calcPr calcMode="manual"/>…. The behaviour already exists on main and the shape is unusual: a consumer that takes the branch sees two calcPr elements. The PR still sets up the rule for one caller and not the other. Suggested fix: move the branch_has_child check into the shared helper, or into planning (plan_writes, where full_calc_on_load is decided), so it applies to every caller. Add an Err-is-byte-identical test for a cell edit on that shape.

### m2 (Minor)

PR #187 body; crates/ooxml-xlsx/tests/alternate_content_rank.rs:133 (adds_note_to_macro_fixture_with_wrapped_controls)

The regression evidence is overstated. With the new test file applied to origin/main, 4 of the 8 tests already pass: autofilter_creates_defined_names_next_to_absolute_path, recalculation_inserts_calc_pr_next_to_absolute_path, adds_note_to_macro_fixture_with_wrapped_controls and inserts_legacy_drawing_before_wrapped_controls. The U1 core rule already lifted those cases. The 62629_target.xlsm test does not exercise an insert next to the AC: the Report sheet (sheet2.xml) already has <legacyDrawing>, and the test asserts that the sheet part is unchanged. The legacyDrawing lift is covered only by the synthetic test. The 4 tests that fail on main are the real U2 regressions: inserts_sheet_data_before_wrapped_controls, cannot_clear_a_recalculation_flag_in_a_branch, autofilter_refuses_when_a_direct_defined_names_has_a_wrapped_peer and wrapped_singletons_refuse_without_changes. Together they cover the new code in branch_has_child, range.rs and edit.rs, so mutation coverage is in practice sufficient. The PR body should say which tests are regressions and which are lock-in or characterization tests, and should record the mutation evidence for the new branch refusals, not only the index.rs guard.

## Verification

- Read AGENTS.md and ADR-0020 sections 3, 5 and 7-10, the test oracles, and the U2 acceptance list in Delivery. Read the full diff of origin/main...f14fb321 (9 files).
- gh pr view 187: all 7 CI checks are SUCCESS (test/clippy/codegen on Rust 1.99, libreoffice, the pptx, docx and xlsx read-back jobs, and the Python bindings on ubuntu and windows). The PR does not touch ooxml-core or ooxml-pptx, so the python-pptx oracle is not required.
- Ran the PR's alternate_content_rank.rs against an export of origin/main in scratch: 4 passed and 4 failed. The failures are the sheetData lift and the three branch-singleton refusals, which shows those tests depend on U2's code.
- Ran a probe test at an export of the PR head in scratch: a cell edit with a direct calcPr plus a branch calcPr returns Ok and edits only the direct calcPr (finding m1).
- Checked that the new refusals in set_full_calc_on_load and set_autofilter happen before poisoning or apply, and that the tests assert full to_bytes equality. phase2.rs was strengthened from L1 equality to byte equality.
- Checked that wrapped grids at worksheet level are still refused through contains_wrapped_grid and check_edit, and that the SST and style-table refusals are unchanged.
- Remaining gate: no docs/reviews/pr187-roundK.md has been committed yet. This job was read-only and did not write one.
- The scratch exports and build target have been deleted. The worktree is unchanged.
