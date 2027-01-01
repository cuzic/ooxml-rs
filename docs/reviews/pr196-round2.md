# PR #196 — Claude Opus review, round 2

Reviewed head: `f2526cf`. ADR-0025 revision 3, Proposed.
This file records the validated read-only CoCla review. Finding IDs are assigned in review order.

ADR-0025 rev 3 (PR #196, head f2526cf), diff 444cb33..f2526cf. Round-1 M1 and M2 are resolved as owner decisions: §2.2 makes LanguageProfile tags-only, Paper owns pgSz, pgMar and cols, and docGrid is decoupled from the East Asian tag (four-way combination tests at 142-145 and 469); tables are covered by a test-only seeded table plus the existing insert_rows, with no creation API and the out-of-scope list relabelled. Mechanical items m1-m9 and n1-n3 are addressed: docx-local W3CDTF, the RFC 5646 35-character limit, D7 written to both targets, explicit comment allowed parts, two baselines, A4 pgSz bound to B-ja-A4, D9 Calibri, Flat OPC marked preliminary with template provenance, Option<SystemTime>, the URI allowlist, and the CI/AGENTS step. Remaining: 1 Major (the owner's 'fixed layout from the Japanese source' is neither recorded nor reflected: §4.1/§4.2 carry en-US values and §5.2 still says language-dependent), 5 Minor (anchorless matrix rows, D7 ineffective without an Arab theme entry, B-en-Letter editing languages unspecified, table seed unspecified, other EA tags unresolved) and 2 nits. Engineering decisions (no owner input needed): D4, D5, D6, D7, D9, and D8 once W4 is in. Empirical gates blocking acceptance: the saved B-ja-A4 and B-en-Letter owner blanks (none exist yet) to fill every PENDING-M1/M2/M3 value, plus the XSD validation run. W1-W7 and L1/L2 are implementation and Word gates. The SDK assets in §11.3 are corroboration only and are labelled as such. Not marked Accepted.

## Findings

### M1 — major (lines 126-138, 242-257, 265-277, 321-322, 329-333, 776-782)

§2.2 makes docGrid, defaultTabStop, characterSpacingControl and the docDefaults sizes, kerning and spacing 'fixed measured template values', but no text names their source. The owner chose a fixed layout matching the Japanese source. That decision is not in 'Recorded owner decisions' (776-782), which lists only tags-only, paper geometry, the Japanese A4 and default language, tables and D1. The draft also contradicts it. §4.1 fills docDefaults with the en-US Flat OPC values kern 2, sz 24 and after 160 / line 278 (242-257). §4.2 fills heading values and TableNormal cell margins from en-US (265-277). §5.2 rows 2-3 still say 'language dependent (u)' and 'PENDING-M3' (332-333). A test written from this text could encode the en-US layout.

Record the owner decision: every fixed layout field (docGrid type and linePitch, defaultTabStop, characterSpacingControl, docDefaults rPr/pPr, the heading and TableNormal properties) comes from B-ja-A4. Add a 'Source' column to §2.2 that says B-ja-A4. Relabel the §4.1 and §4.2 numbers 'en-US placeholder, replaced by B-ja-A4', or set them to PENDING-M1/M2. Change §5.2 rows 2-3 to 'fixed, B-ja-A4'.

### m1 — minor (lines 482-487, 495-515)

The two locality baselines have 0 paragraphs (§3.3), and each matrix row 'opens the saved baseline and runs one operation'. Most rows need an existing paragraph or run: insert_paragraph 'after the first', format_run/format_paragraph, the style setters, add_bookmark, insert_section_break, wrap_in_control, add_comment, insert_hyperlink, insert_image, the notes, and the track_changes edit. The matrix does not say how that anchor is created or which baseline the locality comparison uses after it.

Define a third saved baseline per option set: baseline plus append_paragraph('…') with one run, saved and reopened. Anchored rows use it as their comparison input. append_paragraph itself stays against the empty baseline.

### m2 — minor (lines 355-357, 382-385, 518-519, 767-768)

D7 writes the Bidi tag to themeFontLang 'so the resolver can select theme script faces'. script_for_language maps ar-* to 'Arab' (crates/ooxml-docx/src/effective.rs:382), but the theme carries only a Jpan script entry (385) and an empty a:cs. The effective complex-script face is therefore None for the Japanese (ar-SA) preset whether or not D7 applies, and the §9.7 assertion (518-519) has no defined expected value.

Either add a measured `a:font script="Arab"` entry to the major and minor fonts (from B-ja-A4's theme), or state that the expected effective complex-script face is None until a script entry exists. Write the expected value into §9.7.

### m3 — minor (lines 586, 361-364)

english_us() takes its tags from B-en-Letter, but the measurement inputs do not fix that profile's editing languages. §11.1 showed an en-US UI profile writing eastAsia=ja-JP. If the owner's en-US machine also has Japanese editing enabled, english_us() inherits ja-JP.

Specify B-en-Letter as en-US UI with English (United States) as the only editing language and an untouched Normal.dotm. Record the editing languages in the provenance table (already required at 581-582).

### m4 — minor (lines 521-526)

'Minimal Transitional table' does not say how it is seeded or what its required children are. CT_Tbl requires tblPr and tblGrid, and each tc must contain a block-level element (a w:p). The ADR also does not say whether the seed is a byte splice of the saved XML or a core-lens insert.

Specify the seed literally: <w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="…"/>×2</w:tblGrid><w:tr><w:tc><w:p/></w:tc>×2</w:tr></w:tbl>, inserted before the body sectPr by a test-only byte splice of document.xml, then reopened with from_bytes. State that the seed is test-only and not a product writer.

### m5 — minor (lines 385)

With only a Jpan script entry, a caller-supplied East Asian tag such as zh-CN or ko-KR resolves minorEastAsia to the empty a:ea (effective font None, reader fallback). This behaviour of the tags-only API is not stated.

Record it as a limitation in §6 and §13, or add the measured Hans, Hant and Hang entries (§11.1 observed them).

### n1 — nit (lines 172, 290, 635, 741)

Revision references are stale for draft revision 3: 'revision 2 of this ADR' (172, 635) and 'revision 1' (290, 741).

Change them to 'a later revision' or 'revision 3'.

### n2 — nit (lines 774-776)

'### Recorded owner decisions' follows the D9 bullet without a blank line and sits under 'Open Questions'.

Add a blank line and move it to its own '## Recorded owner decisions' section.

## Verification

- Read docs/reviews/pr196-round1.md and the full ADR-0025 at f2526cf; reviewed the diff 444cb33..f2526cf (3 commits)
- Checked each round-1 finding against the revised sections (§1, §2, §2.1, §2.2, §3.4, §4, §5.1, §5.2, §6, §7, §8, §9, §11, the decisions list)
- Checked crates/ooxml-docx/src/effective.rs:369-394 (script_for_language ar->Arab) and the tables.rs/comments.rs/structure.rs/bookmarks.rs/controls API names used in §9
- Read-only; no builds or tests; nothing posted, merged or edited
