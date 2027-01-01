# PR #196 — Claude Opus review, round 1

Reviewed head: `444cb33`. ADR-0025, Proposed.
This file records the validated read-only CoCla review. Finding IDs are assigned in review order.

ADR-0025 (PR #196, head 444cb33) is not ready to accept: 2 Major, 9 Minor, 3 nit findings. The template, OPC and settings-order design is sound: the CT_Settings order in §5.2 matches the XSD, the code claims checked out (styles.rs, structure.rs:532, notes.rs settings writes, effective.rs, the zip feature at Cargo.toml:24, part_modified), and the lazy-part choices match the code. The Majors: (1) the option-to-value mapping is incomplete, so mixed paper/language combinations produce hybrid layouts, and the docGrid trigger contradicts §11.1; (2) the owner's acceptance criteria include tables, which the ADR drops while labelling three items as owner out-of-scope. Owner decisions: D2 and D3, bundled with M1's tags-only versus layout-profile choice, and the tables question. D1 is a cheap confirmation. D4-D8 are ADR or engineering decisions (D7 has a concrete effective.rs consequence; D8 waits on W4). Evidence still blocks acceptance: the PENDING-M1/M2/M3 values need a Japanese-profile measurement and a factory baseline. The single en-US Flat OPC profile is preliminary, and the saved-DOCX hang means the ADR should state whether Flat OPC is an acceptable measurement source.

## Findings

### M1 — major (§2.1 step 3; §5.1; §5.2; §6)

The mapping from options to written values is incomplete. Step 3 writes only pgSz/pgMar, w:lang and themeFontLang (plus docGrid@type). The ADR itself marks other values as language- or locale-dependent and leaves them PENDING: cols@space, docGrid@linePitch, defaultTabStop, characterSpacingControl, and the docDefaults sz/kern/spacing. As written, new_with(A4 + english_us()) or new_with(Letter + japanese()) would mix one locale's layout with another's language tags. The docGrid@type trigger (profile has east_asian) also contradicts §11.1: the en-US profile had eastAsia=ja-JP and no grid type.

Add a normative table: each option, every attribute it writes, and the value for each preset. Then decide whether LanguageProfile carries only language tags (and every other value is fixed by the template and Paper) or a layout sub-profile (grid, tab stop, character spacing, default size and spacing). Make docGrid type an explicit preset field, not inferred from east_asian. The tags-versus-layout choice needs the owner, bundled with D2 and D3.

### M2 — major (§1 Out of scope; §9.7 smoke matrix)

The owner's acceptance criteria list tables (表) among the edit round-trip operations. The ADR drops tables because no creation API exists, and lists 'a table-creation API', '.dotx to .docx' and 'a page-setup/language setter for existing documents' under 'Out of scope (owner)'. The owner's 初回対象外 list contains none of these.

Ask the owner to choose: drop tables from the U-acceptance list (proposed), or add a minimal table-creation API to scope. Relabel the three items as 'Out of scope (this ADR)', not owner decisions.

### m1 — minor (§7 Shared time helper)

Revision 1 adds a new ooxml-core helper w3cdtf_utc inside this ADR. The owner input says extracting a shared time helper is a separate Core task. A core change also brings in the python-pptx oracle gate (AGENTS.md).

Keep a docx-local W3CDTF formatter with the §7 range check, and record the core helper as the separate Core task. Otherwise list the core change and the oracle gate explicitly.

### m2 — minor (§6 language tags)

The ADR takes a length limit 'from ECMA ST_Lang' with the evidence pending. In the bundled Transitional XSD, ST_Lang is an unrestricted xsd:string (reference/ecma-376-transitional-xsd/shared-commonSimpleTypes.xsd:6-8), so no ECMA limit exists.

Cite RFC 5646 for the syntax and choose an explicit limit, for example the 35 characters RFC 5646 §4.4.1 recommends. Remove 'evidence pending'.

### m3 — minor (D7; §2.1 step 3)

effective.rs resolves minorBidi/majorBidi through settings/themeFontLang@w:bidi (crates/ooxml-docx/src/effective.rs:284-286). If the template mirrors Word, which omits themeFontLang@bidi (§11.1), effective complex-script font resolution falls back to the empty a:cs and returns None. D7 is therefore an engineering rule with a testable consequence, not an owner question.

State the rule. Either write bidi to both places (effective.rs resolves the cs font), or mirror Word and record that effective cs font resolution is None. Add a §9 assertion on the effective font for each preset.

### m4 — minor (§4.1/§4.2 vs §11.2)

§11.2 has preliminary measured values: heading spacing 360/80, 160/80 and 160/80; sizes 40/32/28; docDefaults sz 24, kern 2, spacing after 160, line 278. §4 still shows them as PENDING-M2. Heading2/3 'as Heading1' (all four major font references) contradicts the measurement that Heading3 declares only the eastAsia and cs major references. H2/H3 were semiHidden before use.

Fill §4 with these values as provisional and name their source column (en-US Flat OPC). Mark Heading3 rPr and the semiHidden state either as measured or as a deliberate difference, and state that the color fallbacks come from the chosen theme.

### m5 — minor (§9.7 add_comment row)

'Allowed parts: as ADR-0015 §3.2' is too loose for a locality test. add_comment also creates the annotation text/CommentText styles in styles.xml (crates/ooxml-docx/src/comments.rs:974-986), along with people.xml, the rels and the Content Types.

List the allowed parts explicitly: document, comments, commentsExtended, commentsIds, commentsExtensible, people, styles, document.xml.rels, [Content_Types].xml.

### m6 — minor (§9.5 locality baseline)

The owner's criterion uses as baseline 'the output with all explicit options applied'. §9.5 uses an unspecified o.

Fix the baselines: o_all = created(fixed).paper(Letter).language(the non-default preset), plus the default options. Run the matrix on both.

### m7 — minor (§5.1 A4 pgSz; §11)

'The measured value wins' does not say which measurement when profiles disagree. The en-US object model and Flat OPC gave 11907 x 16839; the nominal value is 11906 x 16838.

Bind pgSz to the same profile that D2 picks for the A4 margins. Derive §9.1, the python-docx EMU check and the L1 expectations from that one value.

### m8 — minor (§6 theme)

The theme is derived from the pptx template theme, which uses Calibri Light/Calibri (Office 2013-2022). Word in §11.1 used Aptos Display/Aptos (2023+). This choice decides whether the fonts are installed on older Word versions (Aptos is a cloud font) and what the heading and hyperlink colour fallbacks are. It appears only as 'PENDING-M3', but it is a choice, not a measurement.

Add D9, Word theme generation. Proposed: keep the repository's Calibri theme (fonts present on Word 2013+), with Aptos as an option for a later revision. The owner may confirm.

### m9 — minor (§11 measurement; Evidence pending)

SaveAs2 and SaveAs hung, so Flat OPC (WordOpenXML) is the only artefact. The ADR does not say whether Flat OPC is an acceptable source for M1-M3. The measured profile is not factory default: an en-US UI profile with eastAsia=ja-JP, whose blank already contains Heading 1-9 and their linked Char styles. Normal.dotm provenance is unknown.

Declare Flat OPC acceptable for part-level XML values (M1-M3), with ZIP-level facts out of measurement scope since the template defines them. Record the Normal.dotm state, or measure with a fresh profile or Word started without Normal.dotm (verify the /a switch first). Owner-saved B-ja-A4 and B-en-Letter remain required for D2/D3. W2 evidence could come before acceptance by opening a sectPr-only document read-only (Documents.Open plus WordOpenXML, no save).

### n1 — nit (§2 API)

#[non_exhaustive] has no effect on a struct whose fields are all private. Default captures SystemTime::now() when the options are built, not at creation.

Drop #[non_exhaustive] on NewOptions. Store created as Option<SystemTime> and resolve now() in new_with.

### n2 — nit (§3.4 template_has_no_mc)

'No non-w/r/a/package namespace' is vague.

List the allowed namespace URIs: w, r, a, cp, dc, dcterms, dcmitype, xsi, extended-properties, vt, and the relationships/content-types namespaces.

### n3 — nit (§8 build)

cargo xtask docx-template --check is not in the AGENTS.md definition of done. pptx-template --check is a CI step (.github/workflows/ci.yml:28-29).

Add the CI step and an AGENTS.md note to U1's acceptance.

## Owner questions

- Owner: does LanguageProfile carry only language tags, or a locale layout profile (grid, tab stop, character spacing, default size and spacing)? (M1, with D2 and D3)
- Owner: drop tables from the acceptance criteria (no creation API), or add a minimal table-creation API to scope? (M2)
- Owner: D2 (A4 preset from the ja-JP measurement) and D3 (default japanese()); D1 confirmation of headings 1-3.

## Verification

- Read ADR-0025 in full at 444cb33 and the owner-approved input file
- Checked styles.rs:105-128/345-375 (resolve_style latent_only, DuplicateStyleName before BuiltInStyleName), structure.rs:529-533 (Hyperlink by name), notes.rs:356-388 (settings footnotePr/endnotePr), comments.rs:974-986 (comment styles), effective.rs:258-303 (themeFontLang eastAsia/bidi resolution)
- Checked Cargo.toml:24 (zip without time feature), package.rs:314 part_modified, xtask pptx-template and ci.yml:28-29
- Checked the CT_Settings child order and ST_Lang in the bundled Transitional XSD
- Read ADRs 0007/0011/0015 only through the cross-references cited in ADR-0025; no builds or tests run; read-only
