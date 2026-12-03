# PR #276 Opus review, round 1

The review was produced by Claude Opus via a read-only delegated job. Codex recorded the validated result.

- Reviewed commit: `a2a37fa2d6d8bd01147a55e7f0e0d4c9ad56d4af`
- Base commit: `470fd2c04ffd266fe24f4082dcf7209ef565df00`
- Delegation job: `697ee1bc-6e10-44f0-a260-b3cd79d73050`

PR #276 @ a2a37fa2d6d8bd01147a55e7f0e0d4c9ad56d4af, base 470fd2c04ffd266fe24f4082dcf7209ef565df00: NOT converged. Blocker 0 / Major 3 / Minor 7. M1: bare table names (ROWS(Sales)) on the copy still refer to the source table. M2: the copied fallback note keeps author tc={old thread id}. M3: several refusals required by the ADR-0018 §2.2 Copy column are missing. All findings are from source reading; none was executed. At 2026-12-02T23:57:51Z the main Rust job, libreoffice and both Python binding jobs were pending.

## M1 (Major) — Bare table names on the copy keep pointing at the source table

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet/references.rs`

References::rewrite breaks out of the table loop when the formula has no '['. structured::rewrite_formula does rewrite bare Name tokens, and rename_table relies on it (tests/phase7_table_rename.rs:23,49: ROWS(Sales) -> ROWS(Revenue)). ADR-0018 §4.4 requires references to a source table to become references to the copy's table.

Sheet Data with table Sales and a cell =ROWS(Sales) (or a CF/DV/local name using it). After the copy the cell still says ROWS(Sales), the source's table, while =SUM(Sales[Q]) becomes Sales2.

Remove the '[' early exit; the alias-contains check is already the pre-filter. Test a bare name in a cell, CF/DV and a local name.

## M2 (Major) — The fallback note's author keeps the old thread id

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs`

Identities::comments rewrites only comment/@xr:uid. ADR-0017 (Fallback note) pairs the thread with the note by author tc={thread id} AND xr:uid, and AddThread writes that author (comments/mod.rs:318). The copied <author> keeps tc={source thread id}. The crate's own is_fallback checks only xr:uid, so the new test, which checks only xr:uid, passes.

The test's own workbook: after copy_sheet the copied comments part has xr:uid = new id but <author>tc={old id}</author>. Excel's behaviour was not checked.

In the copied comments part, rewrite author text tc={id} through thread_ids (case-insensitively); assert it in copy_preserves_people_and_rekeys_threads_and_vml.

## M3 (Major) — Refusals required by the ADR-0018 §2.2 Copy column are missing

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet/parts.rs`

validate_content checks only direct worksheet children (AlternateContent, scenarios, dataConsolidate, webPublishItems) and chart externalData. Not refused: L31 AlternateContent in sheetData or a row; L70 x15 webExtensions (XX); L42 VML x:FmlaLink/FmlaRange/FmlaTxbx/FmlaPict/FmlaGroup (XX); L59 ActiveX parts in the package (XX, BinaryReferencesPossible; only rename/delete/table paths check it); L63 webPublishObject naming the sheet (X). The 'Extensions (G1 and copy)' rule, refusing reference-shaped content under an unknown ext URI or unknown path, is not applied. L58 is covered by structural_guard.

A worksheet with an unknown-URI ext holding <x:f>Data!$A$1</x:f>, or a VML shape with x:FmlaLink and no ctrlProp relationship: copy_sheet succeeds and silently duplicates a reference the ADR says must refuse.

Add these checks before staging, reusing the LOCATIONS/EXTENSIONS data, each with an Err => byte-identical test.

## m1 (Minor) — Internal '#Sheet!A1' hyperlinks in a drawing or sheet .rels refuse the copy

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet/parts.rs`

copy_target accepts hyperlink only when External; Internal falls through to SheetHasUnsupportedParts. Registry row L71 (sheet and drawing .rels, Internal Target="#Sheet!A1") says Copy: kept. §4.1's table lists only External, so the ADR is not fully consistent. Core copy_relationships keeps such a target verbatim in the same folder. ADR review round 2 (lines 188-190) asked for this row with 'Copy: kept', which supports L71.

A shape with an in-workbook link: Type=.../hyperlink Target="#Data!A1". Safe over-refusal.

Accept Internal hyperlink from Worksheet/Drawing when the target starts with '#', as a kept relationship; add a test.

## m2 (Minor) — Drawing and chart-shape textlink (L46) is never processed

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet/references.rs`

References::apply returns early for Drawing and ChartDrawing. L46's Copy column is R. §4.4 does not say whether the source prefix is retargeted or only structured references are, so this is partly an ADR question. Corpus count is 0.

A text box with textlink="Data!$A$1" on Data: the copy's box still shows the source cell.

Have the owner settle the rule, then route both kinds through FormulaScan; record it in the P7d note.

## m3 (Minor) — A 3-D span in a copied local name has its endpoint renamed

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet.rs`

References::rewrite uses PrefixEdit::Rename, which rewrites an endpoint of A:Z. Copying does not remove the source, so this changes the span's membership. §4.4 speaks only of references to the source.

Sheets Data, Mid, End; local name =SUM(Data:End!$A$1) on Data; copy Data to position 3. The name becomes Copy:End, i.e. End and Copy, losing Data and Mid.

Leave 3-D spans unchanged, or refuse with UnrewritableReference; record the choice in the ADR note.

## m4 (Minor) — StructuralCalc record breaks its documented contract

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet.rs`

sheet_ops/mod.rs:109 says strips are in pre-op coordinates and sst_cells_removed counts t="s" cells the op deleted. copy_sheet records post-insertion coordinates, including cells on the new sheet, and passes the strip count, though it deletes no cells (add_sheet passes 0). Latent: the Journal does not call copy_sheet yet.

Copy to position 0: a strip on source sheet 0 is recorded as sheet 1, which a pre-op reader maps to another sheet.

Map strips back for existing sheets, define how new-sheet cells are recorded, pass 0; extend structural_calc_tests.

## m5 (Minor) — Many tables with short names cannot be copied

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs`

The generated name is <base><n> and then valid_name rejects cell-like names; the search does not skip them.

Table 'Tbl' -> 'Tbl2' is a cell reference (column TBL), so the whole copy fails with InvalidTableName. Safe, but an unrecorded refusal.

Choose a fallback form (owner decision), or record the refusal in the ADR and test it.

## m6 (Minor) — Position-dependent formulas on the copy keep their caches

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet.rs`

§4.5 says every position-dependent formula on the copy is stripped, and §3.7 notes that =ROW() has no precedents and must be found by lexing. copy_sheet seeds only 3-D/SHEET callers, former Everything formulas and the sheet rectangle; grid.rs position_dependent is not used. ROW/COLUMN/ADDRESS values do not change in a copy, and CELL is absent from the function table, which I read as Everything, so I found no wrong value.

=ROW() on the copy keeps <v>, contrary to the ADR text.

Seed position_dependent formulas of the copied sheet, or record the deviation.

## m7 (Minor) — Required test evidence is incomplete

`crates/ooxml-xlsx/tests/copy_sheet.rs`

Byte-identical refusal tests cover only lockStructure and a pivotTable (plus one collect-level unit test). No test for: AC/scenarios/dataConsolidate/webPublishItems, externalData, malformed VML, dangling or duplicate relationship ids, conflicting part roles, IterativeCalculation/MacroSheetDependent/RichValueCell, CalcPolicy variants, 3-D or newly resolving references on other sheets, xr:uid regeneration, sparklines, chartStyle/chartColorStyle/themeOverride/chartUserShapes, legacyDrawingHF, app.xml, activeTab. Faults are injected only as Err at StructuralRebuild/StructuralReindex: no panic or StalePlan. The corpus sweep checks only reopen and sheet name, not oracles 1, 4 and 6, and is #[ignore]. The PR body reports no mutation table and no corpus acceptance/refusal counts, both required by #275; it says those runs are pending.

AGENTS.md requires an Err => byte-identical test per new refusal.

Add the refusal table test and the feature fixtures above; publish mutation results and corpus counts against the ADR's 773/813.

## Verification

- gh head and the clean implementation checkout both a2a37fa2; main tip is the base 470fd2c0
- Read all new source and tests, the shared sheet-insertion refactor, ADR-0018 §2.2 (copy column), §3.7, §4, §8 and Test oracles, #255 and #275. The four ADR review files were searched for copy-related findings, not read in full: M5 (codeName removal) is implemented; round 2 added L71 with 'Copy: kept' (see m1); rounds 2-3 settled the extension rule and L42/L70 rows (see M3)
- No problem found by reading in: relationship-ID preservation and target remap, shared media, External hyperlinks, part closure and conflicting roles, VML renumbering and block high-water, thread id/parentId/xr:uid mapping, table ids, local-name localSheetId shift, codeName/tabSelected removal, app.xml and sheet insertion shared with add_sheet, post-copy graph invalidation, planning on a fork before the live package changes, SST net delta with absent count kept, calcChain removal, Err at rebuild poisons
- Insertion refactor: add_sheet now remaps names and views after add_part/add_relationship instead of before; both only stage changes, so I expect the same output (not executed)
- CI at 2026-12-02T23:57:51Z: 5 pass; pending: test/clippy/codegen, libreoffice, Python ubuntu and windows
- Not run: build, tests, corpus, mutations, Excel (out of scope). No review file committed (read-only job)
