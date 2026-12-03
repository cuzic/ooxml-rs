# PR #276 Opus review, round 2

The review was produced by Claude Opus via a read-only delegated job. Codex recorded the validated result.

- Reviewed commit: `4b7598fd249dfe7a62f94642d0ffac12d3e49b10`
- Base commit: `470fd2c04ffd266fe24f4082dcf7209ef565df00`
- Delegation job: `ee23f91e-b954-4c7a-970c-ee79ec5ba05b`

PR #276 @ 4b7598fd249dfe7a62f94642d0ffac12d3e49b10, base 470fd2c0: NOT converged. Blocker 0 / Major 1 / Minor 2. Round 1 M1 and M2 are closed, M3's listed refusals are in place, and m1, m4 and m6 are fixed. New Major M4: the extension guard refuses c15 chart references that ADR L47 says to retarget, a regression from a2a37fa2. m7 is partly open; new m8 over-refuses AlternateContent in shapes. All from source reading; nothing was executed. No merge recommendation while the three policy questions are undecided.

## M4 (Major) — The new extension guard refuses c15 chart references that L47 says to retarget (regression from a2a37fa2)

`crates/ooxml-xlsx/src/sheet_ops/copy_sheet/guards.rs`

Chart on Data with a c:ext (any uri) holding <c15:f>Data!$B$2:$B$3</c15:f>, e.g. data labels from cells or a filtered series. GuardScan treats the chart's c:ext as an extension; registered_extension_field requires its URI in EXTENSIONS, which holds only worksheet URIs. copy_sheet returns UnrewritableReference. At a2a37fa2 the L47 rows retargeted it.

ADR L47 (line 642) lists c15:f/sqref/fullRef/formulaRef/datalabelsRange/... with Copy R (§4.4). tests/phase7_chart_grid.rs chart_extension_text_uses_the_same_splices expects row insertion to rewrite these under uri={test}. The safe direction (byte-identical refusal), but L47's extension half becomes unreachable. ADR line 493 ('every ext/@uri, at any depth') can be read the other way; the EXTENSIONS table (527-529) is the worksheet list, and L47 and G1 behaviour support the retarget reading. 0 such charts in the vendored fixtures (2 chart parts).

Replace registered_extension_field with locations::find(kind, path, attr, Some(uri)).is_some(), which accepts rows with no extension and still requires EXTENSIONS for rows that name one. Add a copy test with c15:f and c15:sqref under a c:ext, asserting the retarget, plus an unregistered c:ext path that refuses.

## m7 (Minor) — Still open: tests and evidence for the new behaviour are incomplete

`crates/ooxml-xlsx/tests/copy_sheet.rs`

Not covered: textlink structured rewrite (new dispatch); missing xmlMaps part, duplicate Map ID and two xmlMaps relationships; L45 drawing AlternateContent; externalData; SharedWorkbook; a volatile entry for another sheet being accepted; StructuralCalc coordinates for m4 (structural_calc_tests unchanged). The corpus counts in the PR body predate these guards.



Add the listed cases, rerun the corpus at the final head, and publish counts and the mutation table. AGENTS.md requires a byte-identical test per new refusal.

## m8 (Minor) — AlternateContent inside any xdr:sp refuses even without textlink

`crates/ooxml-xlsx/src/locations.rs`

registered_element passes row.attr as the attribute, so L46 (xdr:sp, @textlink) matches every xdr:sp. A shape whose text holds mc:AlternateContent (e.g. an a14 equation) and no textlink is refused with StructureBlocked. ADR L31 refuses AC inside a registry element; whether an sp without textlink counts is not stated. Safe over-refusal.



For attribute rows, count the ancestor only when it carries the attribute, or record the refusal in the P7d note.

## Verification

- PR head is 4b7598fd; git diff a2a37fa2..HEAD read in full for crates/ooxml-xlsx/src, tests/copy_sheet.rs and the ADR note
- The checkout was clean at the start; at 2026-12-03T00:16:54Z tests/copy_sheet.rs had an uncommitted edit, not read. Some unchanged-context source was read from the working tree
- CI at 2026-12-03T00:16:54Z: 6 pass; pending: test/clippy/codegen, libreoffice, Python windows
- ADR-0018 §2.2 extension rule and L47 read; tests/phase7_chart_grid.rs used as the G1 precedent
- One read-only script counted c15 references in the vendored fixtures. Not run: build, tests, corpus, mutations, Excel
