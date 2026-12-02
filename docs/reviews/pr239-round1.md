# PR #239 Opus review, round 1

- Reviewed implementation head `26e5cb749ac4ecc07bf81133b1a089479dd90081` against Core base `4c6f17b78de1e624e65532b9eae96a005392b774`.
- Read-only Herdr CoCla review job `5830f9fc-84d7-4a7b-9bce-d543f88c1317`, completed 2026-12-01T07:42:03Z.
- Verdict **needs change**. One Major, two Minor, and one nit.

## M1 (major)

`crates/ooxml-docx/src/replace.rs:370`

For an empty text flow, set_paragraph_text does not refuse a non-text run outside the range. The NonTextRun edge check only runs when !range.is_empty() (line 370), and the code then writes into the first settable run (386-398). ADR-0007 §3.1 says any element outside the matched range that is neither a text run, transparent nor an anchor refuses with ParagraphNotSimple, and the nonempty path does refuse it. The part-3 ADR note covers only the zero-width children of the settable run itself, not separate non-text runs. The test empty_flow_reuses_first_settable_run_and_preserves_zero_width_content (tests/whole_text.rs:111-117) fixes the deviation in place.

<w:p><w:r><w:drawing/></w:r><w:r/></w:p>, set_paragraph_text("new") returns Ok and leaves the drawing before "new". The same drawing run after any text ("<w:r><w:t>old</w:t></w:r><w:r><w:drawing/></w:r>") refuses with ParagraphNotSimple (whole_text.rs:155-160). The same applies to an empty complex field or an object run next to an empty plain run.

Drop the !range.is_empty() guard so a NonTextRun at the edges also refuses in the empty case, and change the test to expect a byte-identical ParagraphNotSimple. Otherwise, record an explicit ADR-0007 §3.1 revision that the owner or reviewer accepts.

## m1 (minor)

`crates/ooxml-docx/src/tables.rs:532`

table_paths now lists tables in pre-order (document order). Before, it listed sibling tables before the tables nested in them. That is a fix against the existing 'document order, nested included' docs, but it silently changes which table an existing TableRef index means for the Phase2 table APIs (insert_rows, delete_rows, insert_column, delete_column, merge_cells, table_row_count, table_grid_columns) in any story that has a nested table. Neither the ADR note nor the README records this as a behaviour change, as AGENTS.md requires.

Body [T1 containing nested N, T2]: TableRef(story,1) used to mean T2 and now means N. A caller's insert_rows(TableRef(...,1)) edits a different table after upgrading.

Add a line to the part-3 ADR note and the README saying TableRef indices of the existing table APIs now follow pre-order, and add one regression test that addresses T2 through an existing table API in that shape.

## m2 (minor)

`crates/ooxml-docx/src/document.rs:899`

Paragraph::container now returns Container::Cell before the Note/Comment branches. A paragraph in a table inside a footnote, endnote or comment therefore loses its note or comment id, and the separator flag the Note variant documents. The ADR says only 'closest enclosing cell' and does not mention that it replaces the story-level container.

<w:footnote w:id="1"><w:tbl>…<w:p/>…</w:tbl></w:footnote>: container() used to return Note{kind:Footnotes,id:"1"} and now returns Cell(..), so the caller can no longer tell which note holds the paragraph.

Document the precedence in the ADR note and the Container docs, or carry the enclosing note or comment through, for example by checking Note/Comment first in non-main stories.

## n1 (nit)

`crates/ooxml-docx/src/tables.rs:766`

set_cell_text finds the cell's paragraph with a linear pointer scan over story.paragraphs(), and cell_reference (705-717) recomputes table_paths for every container() call. Both are O(n) per call, which is quadratic over fixture-sized loops.

Calling container() for every paragraph of a large document recomputes table_paths for each paragraph.

Acceptable for Phase1. Note it or cache the table paths for each index generation later.
