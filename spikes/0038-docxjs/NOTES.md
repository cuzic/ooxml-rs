# Spike S1 for ADR-0038: upstream `docx` 9.21.0 measurements

Throwaway scripts plus the numbers they gave (2026-12-27). Nothing downloaded and no output is committed.
All paths below are relative to `OUT` (outside the repo).

> **Safety.** Upstream demo code ran only inside a `node:26-slim` container with `--network none`,
> `--read-only`, the source mounted read-only (owner approval 2026-12-27). Fetching and `npm install --ignore-scripts`
> ran on the host and executed nothing. Python reading outputs uses `python3 -I` and python-docx / lxml, which do not
> resolve entities; parts with a DOCTYPE are skipped by the diff scripts.

## Environment

- Upstream: GitHub tag `9.21.0` tarball, sha256 `ff3b2622c2a07ad6f11779a9cae00a224e07750156b7e92bdee084f1b553771c`
  (tag object `71d62f64d3db7b304450e77aec0bf043bd2a7275`, commit `1d3f2939a40346a825143378a41bf58406676abb`).
- Runner: `tsx` 4.23.16 with a generated tsconfig mapping `docx` and `docx/<entry>` to `src/*/index.ts`.
  npm deps (pinned): fflate 0.8.3, nanoid 6.0.1 (the two runtime deps of `package.json`), and for `docx/html`
  css-select 7.0.0, css-what 8.1.0, parse5 8.0.1, domhandler 6.0.1, parse5-htmlparser2-tree-adapter 8.0.1 (devDependencies of the tag).
- Container: `node:26-slim` (node v26.15.1, digest `sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e`).
- Reader: python 3.15.2, python-docx 1.2.0, lxml 6.2.1, Pillow 13.0.0 (venv in `OUT/venv`).
- Renderer: the 0037 Dockerfile unchanged (LibreOffice 25.2.7.2, ubuntu:24.04, `pdftoppm -r 96`), run with `--network none`.
  Load average during the LibreOffice batches: 6.1 (renders are deterministic, see item 3).
- Images: every demo image (png/jpg/jpeg/gif/bmp/svg, 11 files) replaced by a generated stand-in of the same format and
  pixel size (`make-images.py`; byte sizes differ: e.g. cat.jpg 158008 -> 24894, dog.png 194981 -> 1262). OFL fonts, the
  `.docx`/`.dotx` templates, xlsx/wav/vbaProject used by the template/embedded-file/macros demos were used as they are inside the
  sandbox only (their licence was not checked; they are not in the repo).

## How to run

```sh
OUT=...   # outside the repo
spikes/0038-docxjs/fetch-upstream.sh $OUT          # tarball + sha256 + deps + run/ copy (needs $OUT/venv with Pillow)
spikes/0038-docxjs/run-demos.sh $OUT               # every demo twice -> $OUT/run1, $OUT/run2
spikes/0038-docxjs/run-probes.sh $OUT              # blank + measure probes twice -> $OUT/probes/run{1,2}
python3 -I normalize.py $OUT/probes/run1/blank.docx $OUT/blank-base/blank.docx
$OUT/venv/bin/python -I normcheck.py $OUT          # normalized copies in $OUT/norm/<demo>/
python3 -I determinism.py $OUT                      # raw run1 vs run2
python3 -I classify.py $OUT/run/demo > $OUT/classification.json
./dump-all.sh $OUT                                  # python-docx dumps -> $OUT/dumps/
$OUT/venv/bin/python -I partsdiff.py $OUT          # parts vs blank base
# item 3: copy norm docs to $OUT/lo/in/, then
tools/heavy.sh spikes/0038-docxjs/lo-docker.sh $OUT/lo -- bash /work/lo-batch.sh   # lo-batch.sh copied to $OUT/lo/
$OUT/venv/bin/python -I summarize.py $OUT
```

## Demo run (item 6, part 1)

182 demo files (the ADR says 183: that count includes `demo/index.ts`, the interactive runner, which is not a demo).
All 182 exit 0 in both runs and write one document (180 `.docx`, 2 `.docm`); stderr is empty everywhere.
`dump.py` dumps all 182 normalized outputs: **182 / 182 succeed** (the two `.docm` need the macro-enabled main content
type rewritten in memory, because python-docx refuses it). One run of 182 demos takes about 3 minutes (one tsx process each).

## 1. Blank base

Upstream output for `new Document({ sections: [{ children: [] }] })`, run twice, normalized by `normalize.py`
(rules in item 2). Normalized file: `OUT/blank-base/blank.docx` (9326 bytes, sha256
`f3a2813aaf06c0b0fae536fd1af4bfdbac968c2a5f15599d0447c4919a5e903b`; raw upstream 9442 bytes). The two runs are
byte-identical after normalization. 17 parts (`OUT/blank-base/parts.txt`):

| part | bytes | sha256 (normalized) |
|---|---|---|
| [Content_Types].xml | 2088 | 7052d2df1dd93d4e297d715d56bf08fbc5b2072cc6a75e7a5b73c4406ab1e52c |
| _rels/.rels | 718 | 641d22a23aa9eb550103a7a01471eaeda5e84c69413e6e03e7fd290b4811a756 |
| docProps/app.xml | 230 | 579eba9a8d602575736c3880cf5b529aabbadee0e8cc0e4df8573db0ceadbd4b |
| docProps/core.xml | 635 | 912fef11f99b29d2f5e36b19b72fcb95592d771e8da1c352c9b3e0e9a3efea56 |
| docProps/custom.xml | 228 | 8ec73cc7ce297e42cc652a1d1884d4ffb18ffa0ba7a6502a36f8da90d1be61a1 |
| word/_rels/document.xml.rels | 1058 | e721c4894c4be106f6a1805824f5ec4ef98759fd42bb27c397b0145e96303fde |
| word/_rels/endnotes.xml.rels | 123 | bf64631f0bc7bd46712fef822bcfb22e069fa5779e133980ca0c9d81f00efc09 |
| word/_rels/fontTable.xml.rels | 123 | bf64631f0bc7bd46712fef822bcfb22e069fa5779e133980ca0c9d81f00efc09 |
| word/_rels/footnotes.xml.rels | 123 | bf64631f0bc7bd46712fef822bcfb22e069fa5779e133980ca0c9d81f00efc09 |
| word/document.xml | 2611 | 49c6a37f122614c171980c924b80a9ea2050666092522bbc2aae48a8e5893473 |
| word/endnotes.xml | 1682 | 52f6c33e62c233e0d9f9c41ec259ffd943ea9cdc413293d43e6ffb213682a5cf |
| word/fontTable.xml | 835 | a746dbb577ec5d68983d659707c0750ca89d40b9d3316e31af331d5e1c736bad |
| word/footnotes.xml | 1709 | 774ce254f01cde1079d43e81a0db30ac82b3b2bae875b07c4fe28403ba30b6a9 |
| word/numbering.xml | 3154 | 805a1aa1e744da8e1f3c9ec8d38fba424865f9b3a9c0eb104578ed74f7f8637b |
| word/settings.xml | 1426 | 8229735081fc1cf77a4586707176296a4744ff9702e50fbcfd69b92a4ee0f723 |
| word/styles.xml | 7903 | b06e0e8e5c0b135348110b0b77897dd73d2a6282e5cc8da399114c3ba4627afa |
| word/theme/theme1.xml | 8138 | 14d6fc4b249d866d8ab97f1ee68e6601c3feedc56857db791418573bf378f6de |

Facts: `document.xml` body is only a `sectPr` (A4 11906x16838, margins 1440, header/footer 708, `pgNumType`, `docGrid linePitch=360`);
no `webSettings.xml`; no rsids; `core.xml` has creator/lastModifiedBy `Un-named`, revision 1; the three `_rels` files for
footnotes/endnotes/fontTable are empty `<Relationships/>` (123 bytes each); `[Content_Types].xml` lists Defaults for png, jpeg, jpg, bmp,
gif, svg, rels, xml, odttf. Upstream writes `[Content_Types].xml` last; the base puts it first.

### Parts outside document/header/footer/footnotes/endnotes that differ from the blank base

`partsdiff.py` compares each demo's normalized parts with the blank base (children keyed by styleId / num id / font name, c14n bytes).
Excluded from the comparison: document, header*, footer*, footnotes, endnotes and their rels, `[Content_Types].xml`, media, embeddings, fonts,
charts, drawings, comments parts. 19 of 182 demos start from a template (`patchDocument`/`editDocument`, no `new Document`); they are M2 or
outside and listed separately. Of the other **163 generated documents, 86 have no difference at all** outside those parts.
The remaining 77 (some in several parts):

| part | demos | options that cause the difference (read from the diff and the demo source) |
|---|---|---|
| word/styles.xml | 44 | `styles.default.*`: 32 modify `docDefaults` (document run/paragraph defaults), `heading1..6`/`title`/`hyperlink`/`listParagraph` default styles modify `Heading1` (24), `Heading2` (17), `Hyperlink`, `Normal`, `Caption`, `TableNormal`; `styles.paragraphStyles`/`characterStyles` add ids (38 distinct ids added in 15 demos) or replace ones in the base; 26 demos replace `TOC2`-`TOC9` (a paragraph style named "TOC N" under id `TOCN`, i.e. the ADR's rule (a)); `externalStyles` (`styles/xml-styles`, `tables/table-xml-styles`, `tables/table-look`) adds `latentStyles`/`NoList` and table styles. No demo removes a style from the base. |
| word/numbering.xml | 17 | `numbering.config` (adds `abstractNum`+`num`; 1-8 pairs per demo; 17 demos), numbering instances (`numbering: { reference, level, instance }`) add `num`; the base's default bullet stays; `externalNumbering` (`styles/xml-numbering`) rewrites abstractNum 0/1 and num 1. Some demos (e.g. `footnotes-and-endnotes/footnotes`, `headers-and-footers/header-and-footer`) get one extra abstractNum/num pair; the cause was not traced. |
| word/settings.xml | 14 | `features.trackRevisions` (3), `features.updateFields` true/false (2: adds `updateFields`), `evenAndOddHeaderAndFooters` (replaces `evenAndOddHeaders val=false`), `defaultTabStop` (replaces 720), `compatibility` (rewrites `compat`), `documentProtection`, section `mirrorMargins`, `fonts` embedding (adds `embedTrueTypeFonts`, 4 demos). |
| word/fontTable.xml | 4 | `fonts` (embedded fonts: adds a `w:font` per family, plus obfuscated `word/fonts/fontN.odttf` parts and a rels file). |
| word/theme/theme1.xml | 3 | `externalStyles` with a theme (`styles/theme`, `theme-colors`, `theme-from-a-document`): `themeElements` replaced. |
| docProps/core.xml | 8 | `creator`, `title`, `description`, `subject`, `keywords`, `lastModifiedBy` (and `revision`). |
| docProps/custom.xml | 1 | `customProperties` (adds `property` elements). |
| docProps/app.xml, _rels/.rels | 0 | never differ in generated documents (they differ only in template-based ones). |
| added parts | 5 | `comments` (adds `word/comments.xml` + rels), `bibliography` (customXml item + props), `macros` (vbaProject.bin, vbaData.xml, rels; main content type becomes macro-enabled). |
| removed parts | 0 | (template-based documents drop `custom.xml` or `numbering.xml` as their template lacks them.) |

Among the template-based 19 demos, `webSettings.xml`, `customXml`, `app.xml`, `theme`, `fontTable` and `.rels` differ because the
template's parts are kept (M2 territory, not diffed further). Options outside the ADR's M1 list that change these parts: \`externalStyles\`, \`externalNumbering\`, \`customProperties\`, \`compatibility\`, \`fonts\`, \`comments\`,
\`trackRevisions\`, bibliography, macros. The M1 plan needs fields for \`styles.replace/add\`, \`numbering.add\`, settings (\`updateFields\`, \`evenAndOddHeaders\`,
\`defaultTabStop\`, \`mirrorMargins\`) and core properties.

## 2. Determinism

Two runs of each of the 182 demos (separate processes), raw outputs compared (`determinism.py`, `determinism.json`):

- **zip**: entry names, order, compression (deflate), `flag_bits`, `external_attr` (0), `create_system` (0), extra and comment are
  identical in all 182 pairs. **Entry mtimes differ in 182 / 182** (current time, 2-second DOS resolution; all entries of one file
  share a time). This confirms the ADR's "unverified" remark.
- **core.xml**: `dcterms:created`/`modified` differ in 171 files (both set to `new Date()` at pack time); the other 11 are template-based
  documents that keep their template's dates.
- **relationship ids**: ids of the form `rId<21 random chars>` (nanoid) for hyperlinks, images, headers/footers, footnotes rels, charts, embedded files, in
  `document.xml.rels` (17 files), `document.xml` r:id (15 files), chart rels (33), header/footer/footnotes rels. Ids such as `rId1`-`rId7` for
  styles/numbering/etc. are sequential and equal.
- **other random ids**: `EmbeddedFile<nanoid>`, `WordPictureWatermark<nanoid>`, `PowerPlusWaterMarkObject<nanoid>`, `SignatureLine<nanoid>`, bare 21-char
  `id="..."` of text boxes, `{GUID}` for `w:fontKey` and `ds:itemID`, `w:salt`/`w:hash` in document protection, `w:date` in comments.
- **content that stays random**: obfuscated fonts `word/fonts/fontN.odttf` (bytes depend on the random fontKey; 4 demos) and the nested
  `word/embeddings/Microsoft_Word_Document1.docx` (1 demo). Embedded xlsx (33 chart demos) differ only by zip mtimes.
- Counters: docPr/shape/bookmark ids were identical between runs (each demo is a fresh process). The ADR's note that some ids come from
  module-global counters that persist across documents was **not exercised** (no demo builds two documents in one process; not measured).

Normalization proposed for the dump (and used for the blank base), `normalize.py`: zip entries sorted with `[Content_Types].xml`
and `_rels/.rels` first, mtime 1980-01-01, deflate, fixed attrs; dates -> `2000-01-01T00:00:00Z`; non-`rId<digits>` relationship ids
-> `rId<n>` per rels file (n above the largest numeric id); the id families above renumbered sequentially in sorted-part order; salt/hash
fixed; nested zips normalized. Result (`normcheck.py`): **177 / 182** normalized pairs byte-identical; the other five are the four
`odttf` fonts and the nested docx (excluded from comparison: compare fonts by name/size in the dump instead). The dump itself (python-docx)
does not read dates, ids or zip fields, so it needs only the id handling that the dump script already does (rIds are resolved to targets).

## 3. LibreOffice render noise for Word documents

All 182 normalized outputs (180 `.docx`; the 2 `.docm` excluded) plus the two measure probes, 182 inputs. For each: (A) the same file rendered
twice in separate soffice runs, (B) upstream file vs its LibreOffice re-save (`--convert-to docx`) rendered again, page by page at 96 dpi (794x1123
for A4). Metrics as in 0037: mean absolute RGB difference (0..1) and fraction of pixels whose max channel difference exceeds 0.1;
nearest-rank percentiles (`summarize.py`).

| set | docs | pages | metric | max | p95 | p99 |
|---|---|---|---|---|---|---|
| A (rerender), all | 176 rendered | 386 | mean | 0.000000 | 0.000000 | 0.000000 |
| A (rerender), all | | 386 | frac | 0.000000 | 0.000000 | 0.000000 |
| B (resave), all | 176 | 385 | mean | 0.0641 | 0.0412 | 0.0568 |
| B (resave), all | | 385 | frac | 0.1146 | 0.0777 | 0.1011 |
| B (resave), M1 demos | 67 | 84 | mean | 0.0287 | 0.0060 | 0.0287 |
| B (resave), M1 demos | | 84 | frac | 0.0509 | 0.0108 | 0.0509 |

- Rendering is deterministic: noise A is exactly 0 on all 386 pages, page count identical in all pairs.
- Page counts (A, 176 rendered docs): 1 page 118, 2 pages 25, 3-5 pages 17, 6-23 pages 16 (max 23). Page count changed by the re-save in
  one document (`shapes/shapes`, 2 -> 1; not planned); in all 67 rendered M1 demos the page count is unchanged.
- 17 pages exceed mean 0.05 or frac 0.08 in B; all are in three `layout/*` demos (`tables-across-pages` 14, `table-formatting` 2,
  `tables-lists-and-pictures` 1), all "not planned" (docx/layout).
- **6 documents cannot be rendered**: LibreOffice 25.2.7.2 exits with "Unspecified Application Error" and writes no PDF, for the raw
  upstream file too: `footnotes-and-endnotes/endnotes`, `notes-with-their-content`, `tables-in-notes`, `layout/footnotes-and-endnotes`,
  `html/footnotes`, `templates/footnotes-and-endnotes` (all contain endnotes; `footnotes-and-endnotes/footnotes` renders). Three of them are M1 demos. Cause not
  investigated (LibreOffice or the upstream endnotes part). The rendering gate needs a skip list for these until the cause is known.

**Proposed threshold** (as 0037 S1a derived it from noise B): per page, mean abs RGB diff <= **0.05** and changed fraction <= **0.08**,
page count equal. It leaves 1.7x / 1.6x headroom over the largest M1 re-save noise (0.0287 / 0.0509) and passes every page of every
M1 demo; non-M1 documents may exceed it (the 17 pages above) and need their own gate if they enter the scoreboard. Noise A being 0
means any difference between two renders of the same file is real, not render jitter. A re-save is a pessimistic proxy for "our output vs
upstream output" (it rewrites all XML); the real comparison of our output is only measurable once the implementation exists.

## 4. Universal-measure strings

`probe.mts`: the same layout twice, once with strings (`indent.left: "1in"`, `"2.5cm"`, `"12pt"`, `hanging: "12pt"`, `firstLine: "2.5cm"`, `TextRun.size: "12pt"`,
cell and table width `"1in"`/`"2.5cm"` with `WidthType.DXA`, page size `"21cm" x "29.7cm"`, margins `"1in"`) and once with integers (1440, 1417, 240, 24, 11906x16838).
`measure-check.py` output is in `OUT/probes/measure-check.txt`.

- Upstream writes the strings through unchanged: `<w:ind w:left="1in"/>`, `<w:pgSz w:w="21cm" w:h="29.7cm">`, `<w:pgMar w:top="1in"...>`, `<w:sz w:val="12pt"/>`,
  `<w:tcW w:w="1in" w:type="dxa"/>`, `<w:tblW w:w="1in">`. (It did not convert `21cm` to 11906.)
- python-docx 1.2.0: `paragraph_format.left_indent`/`first_line_indent` read `1in` -> 1440, `2.5cm` -> 1417, `12pt` -> 240 twips (same as the integers);
  `section.page_width` reads `21cm` as 7560000 EMU = 11906 twips (integer 11906 gives 7560310 EMU, also 11906 twips), margins `1in` -> 1440;
  `run.font.size` reads `12pt` as 12.0 pt. Rounding: python-docx converts via EMU and `.twips` rounds, so no tolerance was needed for these values.
  **But `cell.width` raises `ValueError: invalid literal for int()` for `w:tcW w:w="1in"`/`"2.5cm"`** (and `table.columns[0].width` still works from the grid).
  The dump therefore reads `tcW`/`tblW` from the XML (kept as the raw string) and must compare strings on both sides by normalizing a measure to twips
  itself (`1in`=1440, `1cm`=567 rounded the python-docx way via EMU).
- LibreOffice 25.2.7.2: the string document and the integer document render **pixel-identically** (mean 0, frac 0, one page, 794x1123).
  Caveat: the table's `tblGrid` (1440 x 2) was written as integers in both, so this does not prove LibreOffice parsed `tcW="1in"`.
  Word's behaviour with these strings in `tcW`/`pgMar` was not measured (no Word).

## 5. Wasm size

Not measured: no `ooxml-docx-wasm` crate exists yet.

## 6. Demo classification (draft)

`classify.py` reads each demo's source (comments and strings stripped, regex only): `new X(` classes, names imported from `docx` and its sub-entries, option
keys (identifier before `:`). A demo takes the latest of: M1 < M2 < later < not planned. The M1 contract used is the draft list from ADR-0038 § Milestones
(no generated table exists); names outside it that are not listed as later/not-planned are counted "later (unlisted)". This is a first approximation
(a key-name regex cannot see which object an option belongs to).

| class | demos |
|---|---|
| M1 | 70 |
| M2 | 9 |
| later | 69 |
| not planned | 34 |
| total | 182 |

Most frequent reasons: `pageNumbers` option 25 (outside M1 per ADR), `estimatePageNumbers` from `docx/layout` 21 (not planned), `patchDocument`/`PatchType` 16
(M2), `floating` 12, `HorizontalPositionRelativeFrom`/`VerticalPositionRelativeFrom` 11, `docx/shapes` 11+, `docx/html` 6, `docx/charts` 5, columns 8, comments 3,
`trackRevisions` 3. Not planned by folder: layout 20, html 6, editor 2, macros 2, bibliography 1, signature-lines 1, fields 1 (`table-of-contents` uses `docx/layout`), page-numbers 1.
M2 (9): templates/{custom-placeholder-delimiters, field-trip-form, footnotes-and-endnotes, keep-original-styles, patch-document, patches-from-data, repeated-placeholder, sections, table-rows}
(the other 7 `patchDocument` demos also use a later/not-planned class and take the later class).

M1 demos (70): exporting/base64-string, exporting/node-stream, fields/sequential-captions, footnotes-and-endnotes/endnotes, footnotes-and-endnotes/footnotes, footnotes-and-endnotes/notes-with-their-content, footnotes-and-endnotes/tables-in-notes, getting-started/basic-document, getting-started/cv, getting-started/readme-example, headers-and-footers/continuous-header, headers-and-footers/header-and-footer, headers-and-footers/header-and-footer-margins, headers-and-footers/new-headers-in-new-section, headers-and-footers/odd-and-even-headers-and-footers, images/base64-images, images/image-from-buffer, images/image-in-header-table-cell, images/image-in-merged-table-cell, images/image-in-table-cell, images/images-in-header-and-footer, images/scaling-images, images/several-images-in-header, links-and-bookmarks/bookmarks, links-and-bookmarks/hyperlinks, lists/lists-with-their-own-definitions, lists/multi-level-number-text, lists/numbered-lists, lists/numbering-and-bullet-points, lists/numbering-instances-and-starting-number, lists/numbering-level-paragraph-style, lists/parent-number-in-sub-levels, lists/restarting-a-list, page-layout/landscape, page-layout/page-borders, page-layout/page-sizes, page-layout/section-types, page-numbers/page-numbers, paragraphs/page-break-before, paragraphs/paragraph-borders, paragraphs/paragraph-spacing, paragraphs/tab-stops, styles/character-styles, styles/default-and-paragraph-styles, styles/default-styles, styles/paragraph-style-with-shading-and-borders, styles/paragraph-styles, styles/table-styles, styles/theme-from-a-document, tables/basic-table, tables/cell-alignment-and-text-direction, tables/cell-text-that-doesnt-wrap, tables/diagonal-cell-borders, tables/keep-merged-rows-together, tables/merge-and-shade-cells, tables/merge-many-cells, tables/percentage-width-table, tables/table-cell-borders, tables/table-from-data-source, templates/generate-template, text/chinese, text/fit-text, text/highlighting-text, text/japanese, text/languages, text/right-to-left-text, text/shading-text, text/thai-distributed, text/thai-distributed-with-indent, text/word-wrap.

Classes used by the 70 M1 demos (number of demos): Document 70, Paragraph 70, TextRun 36, Table/TableRow/TableCell 19, ImageRun 12, Header 12, Footer 11, Tab 5,
FootnoteReferenceRun 4, EndnoteReferenceRun 3, PageBreak 3, SequentialIdentifier, InternalHyperlink, Bookmark, PageReference, ExternalHyperlink 1 each.
The ADR's headline counts (Paragraph 1183 ...) were not recomputed.

Python-docx dump (`dump.py`, `OUT/dumps/<demo>.json`): 182 / 182 succeed. It contains core properties without dates, body blocks with
direct properties as canonical dicts, effective run properties (docDefaults + style chain + direct), numbering resolved to format/level/text/start,
tables with grid/spans/cells, sections with page settings and header/footer/first/even content, footnotes/endnotes, images with size and a content hash,
hyperlink targets, bookmarks, fields.

## Not measured

- Wasm size, initialization and `Packer` time (item 5); a 200-page loaded document.
- Word's opening/repair behaviour of upstream or normalized outputs; Word's reading of universal-measure strings.
- Cross-document id counters (module-global state) in one process.
- Why LibreOffice crashes on the six endnote documents.
- Whether `classify.py`'s option-key regex mislabels demos (spot checks only: macros-from-docm needed a special case).
- The rendering comparison of any ooxml-rs output (none exists).

## Points that differ from ADR-0038

1. "183 demos": 182 demo files (183 with `demo/index.ts`).
2. Upstream zip mtimes ("unverified"): confirmed, they differ in every output.
3. python-docx and universal measures: it reads `w:ind`, `pgSz`, `pgMar`, `sz` strings fine, so "±1 twip" is not needed for them, but it **raises on `tcW`** strings;
   the dump must not call `cell.width` on those.
4. The blank base contains three empty rels parts (footnotes, endnotes, fontTable) that the ADR's part list does not mention.
5. LibreOffice 25.2.7.2 cannot render documents with endnotes (upstream raw output included), three of them M1 demos; the rendering gate cannot be unconditional.
6. Part-level non-determinism also includes obfuscated font bytes and nested embedded documents, which byte-level normalization cannot remove.
