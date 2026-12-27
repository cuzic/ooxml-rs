# ADR-0038 — A `docx`-compatible JavaScript API over ooxml-docx

- Status: **Proposed** (draft 1)
- Date: 2026-12-27
- Repository baseline: `d81f09d5`
- Owner decisions of 2026-12-27 are recorded in § "Owner decisions".
- Tracks [#726](https://github.com/cuzic/ooxml-rs/issues/726) (§ "Rust gaps", G1–G10)
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (locality),
  ADR-0007/0011/0015 (Word template filling, structure, review features; on their PR branches),
  [ADR-0021](0021-xlsx-browser-js-compatibility.md) (compatibility-API principles),
  [ADR-0028](0028-pptx-template-fill-wasm.md) (Wasm package layout),
  [ADR-0037](0037-pptxgenjs-compatible-api.md) (the PptxGenJS line this ADR follows closely)
- Does not depend on ADR-0025 (#196, blank Word documents); see § 3.
- Spike: `spikes/0038-docxjs/` (S1, not yet run; every number this ADR leaves open is measured there)

## Context

[`docx`](https://github.com/dolanmiu/docx) (npm `docx`, MIT) is the most used JavaScript library
for generating Word files: about 13.4 M downloads in the week to 2026-12-27, against 8.4 M for
`pptxgenjs` (npm download API). It builds documents from a declarative object tree
(`new Document({ sections: [...] })`, `Packer.toBuffer(doc)`). For existing documents it offers
`patchDocument`, a `{{placeholder}}` filler, and a newer address-based `docx/editor`; both
re-serialize every part they touch from a parsed tree and rewrite the zip
(`src/patcher/document-package.ts:86,338-352`), so formatting they do not model can change in
touched parts.

ooxml-docx is the reverse: it edits existing documents losslessly (ADR-0001) — find/replace,
formatting, structure, comments, revisions, notes, bookmarks, content controls — but creates almost
nothing from scratch and has no blank-document constructor and no JS surface.

The ADR-0021 and ADR-0037 lines did this for xlsx and pptx. This ADR applies the same principles
to Word: pin one upstream release, keep the upstream calling conventions in JS, put OOXML decisions
in Rust, fail closed on anything not verified, and measure compatibility with a harness built from
the upstream demos.

### Owner decisions (2026-12-27)

1. **Target**: `docx` **9.21.0** (git tag `9.21.0`, released 2026-12-24), pinned. Upstream
   releases every few days; moving the pin is an ADR note with a harness rerun.
2. **Differentiator**: (a) open an existing `.docx` and append content with the upstream classes,
   losslessly (`Document.load`, § 4); (b) `patchDocument` with the upstream calling conventions,
   changing nothing outside the replaced spans (M2). Creating from blank is also supported.
3. **Blank base**: the parts upstream always writes (styles, theme, settings, numbering,
   fontTable, footnotes/endnotes, docProps) are vendored with MIT attribution and used as the blank
   document. ADR-0025 is not waited for.
4. **Pass criterion**: as ADR-0037: the python-docx reading of our output means the same as that of
   upstream's output, and the LibreOffice renderings differ by no more than a threshold. Byte or
   XML equality is not a goal; upstream's non-deterministic ids and dates are normalized away.
5. **Milestones**: M1 the core (§ "Milestones"); M2 `patchDocument` and the rest of the `load`
   extension; comments, tracked changes, floating objects, text boxes, shapes, math, charts and the
   remaining modules each in their own ADR.
6. **Demos and execution**: upstream's `demo/` is vendored with MIT attribution as the
   compatibility corpus. Implementation units go to the herdr-cocla loop; review and merge follow
   the usual process. npm publication is decided separately, as for `@ooxml-rs/pptx`.

## Upstream comparison

References are to the `docx` git tag `9.21.0` (`src/`, about 125 k lines of non-test TypeScript).

### API structure

- `Document` (`src/file/file.ts:181`, class `File`) takes everything in its constructor:
  `sections[]` (`{ properties, headers, footers, children }`), `styles`, `numbering`,
  `footnotes`/`endnotes`, `comments`, `features`, `creator`/`title`/…, `customProperties`,
  `compatibility`, `fonts`, `background`, and more (`src/file/core-properties/properties.ts:64-131`).
- Content classes are constructed before the document: `Paragraph`, `TextRun`, `ImageRun`,
  `Table`/`TableRow`/`TableCell`, `Header`/`Footer`, `ExternalHyperlink`/`InternalHyperlink`,
  `Bookmark`, `TableOfContents`, `FootnoteReferenceRun`, `PageBreak`, `Tab`, field runs.
- `Packer.toBuffer/toBlob/toBase64String/toArrayBuffer/toStream/toString`
  (`src/export/packer/packer.ts:66-177`) serialize; this is the only point where output exists.
- Sub-entries (`docx/shapes`, `/charts`, `/math`, `/layout`, `/html`, `/macros`, `/editor`, …)
  are separate modules; none is in M1 or M2.

Usage in the 183 demos (`new X(` counts): Paragraph 1183, TextRun 648, TableCell 360,
TableRow 155, Table 71, ImageRun 55, Header 38, Footer 27, TableOfContents 23, PageBreak 20,
FootnoteReferenceRun 16, ExternalHyperlink 13. ShapeRun (80), MathRun (65) and ChartRun (33) are
in sub-modules outside M1/M2.

### Option interpretation (JS-side)

- Lengths are twips (indent, spacing, margins, page size, table widths), half-points
  (`TextRun.size`, or `"12pt"`), eighth-points (borders) and **pixels at 96 dpi** for images
  (×9525 to EMU, `src/file/paragraph/run/image-run.ts:80`).
- `convertInchesToTwip` / `convertMillimetersToTwip` floor (`src/util/convenience-functions.ts:30,47`).
- Universal-measure strings (`"1in"`, `"2.5cm"`, `"50%"`) are validated and **written through as
  text** (`src/util/values.ts:26-82,282`), not converted.
- Colours: 6-hex or `"auto"`, `#` stripped (`values.ts:373`); highlight uses a fixed name list.
- Defaults: A4 portrait 11906 × 16838 twips, margins 1440, header/footer 708
  (`section-properties.ts`); `creator`/`lastModifiedBy` `"Un-named"`, `revision` 1
  (`file.ts:230-232`); Title/Heading1–6 styles from `src/file/styles/factory.ts`; a default bullet
  numbering always present (`numbering.ts:215`).
- Lenient inputs: `new Paragraph("text")`; `orientation: LANDSCAPE` swaps width and height
  (`page-size.ts:128`); `heading` maps to a style id; numeric strings coerced (`values.ts:245`).
- Most inputs are not validated; the constructor throws only for a non-CFB macro project
  (`file.ts:216`).

### Output quirks

- Always written: `styles`, `numbering`, `settings`, `fontTable`, `theme1`, `footnotes`,
  `endnotes`, `docProps/core|app|custom` (`src/export/packer/next-compiler.ts`). No
  `webSettings.xml`, no rsids.
- Not deterministic: `core.xml` dates are `new Date()` at pack time
  (`core-properties/properties.ts:228`); hyperlink relationship ids and several part ids are random
  (nanoid); some ids come from module-global counters that persist across documents
  (`convenience-functions.ts:141,174`) and are partly renumbered at pack time
  (`export/packer/drawing-ids.ts`, `bookmark-ids.ts`). Zip entries carry the current time
  (unverified; S1 checks).

These are not reproduced. Our output is deterministic for a given plan (§ 1).

## Decision

Provide an ESM entry `@ooxml-rs/docx/docxjs` (new package `packages/docx`, new crate
`ooxml-docx-wasm`) that exports the M1 classes with the 9.21.0 constructors and `Packer`, plus one
extension (`Document.load`). JS owns the object model, option interpretation and validation of
option shapes. Rust owns validation of values against OOXML, all package changes, and
serialization.

```js
import { Document, Packer, Paragraph, TextRun, HeadingLevel } from '@ooxml-rs/docx/docxjs'; // was: 'docx'

const doc = new Document({
  sections: [{ children: [
    new Paragraph({ text: 'Report', heading: HeadingLevel.HEADING_1 }),
    new Paragraph({ children: [new TextRun({ text: 'Hello', bold: true })] }),
  ] }],
});
const bytes = await Packer.toBuffer(doc);
```

```js
// Extension: append to an existing document (§ 4).
const doc = await Document.load(templateBytes, {
  sections: [{ children: [new Paragraph({ text: 'Appendix', style: 'Heading1' })] }],
});
const bytes = await Packer.toBuffer(doc);
```

### 1. Record in JS, build once in Rust

Constructors only record normalized options. `Packer.*` walks the tree into one **document plan**
and makes one Wasm call:

```ts
build(base: Uint8Array | null, plan: DocPlan): Uint8Array   // Wasm
inspect(bytes: Uint8Array): DocInfo                            // Wasm, read-only, for load
```

`base` is `null` for a blank document (Rust then uses the vendored blank base, § 3) and the loaded
bytes otherwise. Rust opens a private `Document`, applies the plan through ooxml-docx's **public
API only**, and returns the package. Nothing outlives the call: on any `Err` no bytes are returned
and the caller's `base` is untouched, so `Err ⇒ byte-identical` holds by construction (ADR-0037 §1).

As in ADR-0037: the plan carries `created` (UTC, from JS `Date`, second precision) and Rust never
reaches `SystemTime::now()` on wasm32; `inspect` returns the base's SHA-256, the plan carries it,
and `build` refuses a different base (`BaseMismatch`) and re-resolves every reference against the
opened base. Ids (relationship, bookmark, drawing, footnote, numbering) are allocated by Rust in
plan order, so equal plans give equal bytes.

`inspect` returns what the JS side needs before `Packer` runs: style ids with type and name,
existing numbering ids, the last section's page size and margins (for `"%"`-free layout defaults
such as table width), header/footer kinds of the last section, bookmark names, and footnote count.

#### Plan sketch (version 1)

Lengths are twips integers (EMU for drawings), font sizes half-points, colours normalized hex.
`media` is an array of `Uint8Array` referenced by index; the transfer form (serde-wasm-bindgen or
JSON text plus bytes) is decided by S1, as in ADR-0037.

```jsonc
{
  "version": 1,
  "base": { "sha256": "…" },                     // null for blank
  "created": "2026-12-27T09:30:00Z",
  "props": { "title": "…", "creator": "…", "description": "…", "keywords": "…" },  // loaded: explicit only
  "settings": { "updateFields": true, "evenAndOddHeaders": false, "defaultTabStop": 720 },
  "styles": { "docDefaults": { … }, "add": [ { "id": "MyStyle", "type": "paragraph", "name": "…", "basedOn": "Normal", "pPr": { … }, "rPr": { … } } ] },
  "numbering": [ { "ref": "my-list", "levels": [ { "ilvl": 0, "fmt": "decimal", "text": "%1.", "start": 1, "jc": "left", "pPr": { … }, "rPr": { … } } ] } ],
  "footnotes": [ { "key": "1", "blocks": [ … ] } ],
  "sections": [
    { "page": { "w": 11906, "h": 16838, "orient": "portrait", "margin": { "top": 1440, … } },
      "type": "nextPage", "titlePage": false, "columns": { "count": 1, "space": 708 },
      "pageNumbers": { "start": null, "fmt": "decimal" },
      "headers": { "default": { "blocks": [ … ] }, "first": null, "even": null },
      "footers": { … },
      "blocks": [
        { "kind": "paragraph", "style": "Heading1", "pPr": { "jc": "center", "spacing": { … }, "ind": { … },
            "numbering": { "ref": "my-list", "ilvl": 0, "instance": 0 }, "pageBreakBefore": false, "keepNext": false,
            "border": { … }, "shading": { … }, "tabs": [ … ] },
          "inlines": [
            { "kind": "run", "text": "Hello", "rPr": { "b": true, "i": false, "u": "single", "color": "FF0000", "sz": 24, "font": { "ascii": "Arial" } } },
            { "kind": "break", "type": "page" }, { "kind": "tab" },
            { "kind": "image", "media": 0, "type": "png", "cx": 1905000, "cy": 952500, "alt": { … } },
            { "kind": "hyperlink", "url": "https://…" /* or "anchor": "bm1" */, "inlines": [ … ] },
            { "kind": "bookmark", "name": "bm1", "inlines": [ … ] },
            { "kind": "field", "field": "page" /* numPages, pageRef, seq */ },
            { "kind": "footnoteRef", "key": "1" } ] },
        { "kind": "table", "width": { … }, "columnWidths": [ … ], "layout": "autofit", "borders": { … },
          "rows": [ { "height": null, "header": false, "cantSplit": false,
                      "cells": [ { "width": { … }, "span": 1, "vMerge": null, "shading": { … }, "vAlign": "top", "blocks": [ … ] } ] } ] },
        { "kind": "toc", "alias": "Table of Contents", "range": "1-5", "hyperlink": true }
      ] }
  ]
}
```

The JSON Schema of the plan is generated from the Rust types; a JS unit test checks the
normalizer's output against it.

### 2. Upstream semantics in JS, OOXML validity in Rust

Each JS option rule cites the upstream `src/<file>:<line>` it reproduces and has a unit test.
Constructors refuse options outside the contract at construction time with `UNSUPPORTED_OPTION`
and the option path (upstream accepts them silently). Rust validates every value against the
schema ranges and refuses with `{ code, path, message }` (JSON Pointer into the plan). The
compatibility table (supported classes and options) is generated from the code (`--check`), as in
ADR-0021.

**Universal-measure strings.** Upstream writes `"1in"` through as text. We convert to integer twips
(half-points for sizes) in JS, rounding half away from zero, because python-docx and our own
reader expect integers. This is a known difference with no semantic effect; S1 checks that
LibreOffice renders both the same. Percentages stay percentages where the schema allows them
(table and cell widths).

### 3. The blank base

The blank document is upstream's output for `new Document({ sections: [{ children: [] }] })`,
produced once by the spike in the sandbox (network none), normalized (fixed dates, sequential ids,
no random relationship ids, fixed zip times), reviewed as data, and committed under
`crates/ooxml-docx-wasm/blank/` with the MIT notice. Rust opens it with `Document::from_bytes`.

Upstream varies these parts with options (`styles.default`, `features`, `compatibility`, default
bullet numbering); the plan carries those as edits applied through ooxml-docx APIs, never as a
second template. S1 diffs upstream's parts for every demo against the blank base and lists each
option that changes a part outside `document.xml`; each needs a plan field or a refusal.

ooxml-docx gains no public `Document::new()` here: the base lives in the Wasm crate. ADR-0025
remains the place for a Rust blank-document constructor; if it lands, this base can be revisited by
a note.

### 4. Existing documents: `Document.load`

`await Document.load(bytes, options)` returns a `Document` whose output is the base with
`options.sections` appended after the existing body. Allowed options: `sections`, `styles.paragraphStyles`,
`styles.characterStyles`, `numbering`, `footnotes`, and the document properties; any other option is
refused (`UNSUPPORTED_OPTION`).

- **Sections**: the base's final body `w:sectPr` stays the properties of its last section; Rust
  inserts a section break so the base keeps its layout, and the appended sections carry their own
  properties. A section with no `properties` takes the base's last-section page settings from
  `inspect` (not upstream's A4 defaults). Headers/footers given for an appended section create new
  parts; omitted ones inherit, as in Word.
- **Styles** referenced by appended content (`style`, `heading`) must exist in the base or be added
  by the same call. Adding a style whose id or name exists in the base is refused (`STYLE_EXISTS`);
  upstream's default styles are not injected into a loaded document. `heading: HEADING_1` resolves
  to the base's style with the built-in name `heading 1`, refused if absent.
- **Numbering**: new abstract and concrete numbering get fresh ids; `reference` names are JS-only and
  never clash with the base. Two `numbering.config` entries with the same `reference` are refused.
- **Footnotes, bookmarks, ids**: new ids start above the base's maxima; a bookmark name that exists
  in the base is refused.
- **Document properties** are written only when assigned (ADR-0037 M4).
- **Locality**: nothing before the insertion point changes except the section break and the
  registries (styles, numbering, notes, relationships, content types), which change append-only
  (ADR-0001 T1/T2, ADR-0011). Test (a) of § "Conformance" checks this with a span diff.

### 5. `patchDocument` (M2)

`patchDocument({ outputType, data, patches, keepOriginalStyles, placeholderDelimiters, recursive })`
with the upstream semantics for `PatchType.PARAGRAPH`, `DOCUMENT`, `TABLE_ROWS` and `DRAWING`
(images only), built on ooxml-docx's find/replace engine (ADR-0007) so that only the placeholder
spans and the registries change. Options outside that set (`sections` patches, chart data,
`pageNumbers`, `comments`) are refused until a later ADR. Its detailed plan (how a placeholder split
across runs maps to a replace match, `keepOriginalStyles`, table-row repetition) is an ADR note
written before the first M2 unit, after M1's plan types exist.

### 6. Placement: only the public API of `ooxml-docx`

`ooxml-docx-wasm` translates the plan into calls to `ooxml-docx`'s public API; it does not edit XML
itself. Missing capabilities are added to `ooxml-docx` first, as public APIs with their own tests
(§ "Rust gaps"), so Rust and Python users get them too.

### 7. Initialization and asynchrony

As ADR-0037 §6: the Wasm module initializes at import (top-level await); `Packer.*` keep upstream's
promise-returning signatures; `Document.load` is async. Node is a supported target (`node` export
condition, `nodebuffer` output, `Packer.toStream` on Node only).

## Rust gaps

What M1 needs and ooxml-docx lacks today (inventory at baseline `d81f09d5`). Each becomes a child of
the gap Issue and goes ahead of the JS units, as #676 did for pptx.

| Id | Gap | Today | Size |
|---|---|---|---|
| G1 | Open the blank base; wire `ooxml_core::doc_props` into ooxml-docx (core/app/custom properties) | `doc_props` exists in core, unused by docx | S |
| G2 | Create a paragraph from runs: multi-run insertion with full `RunFormat` (caps, smallCaps, dstrike, spacing, kern, lang, border, shading) and `ParagraphFormat` (pageBreakBefore, borders, shading, tabs, outline level, widow control, bidi); explicit breaks and tabs | text-only `insert_paragraph`, partial formats (`format.rs:196,225`) | M |
| G3 | Create a table: widths, layout, borders, shading, cell margins, spans, vertical merge, header row, row height, nested content | edit only (`tables.rs`) | L |
| G4 | Section properties: page size, orientation, margins, columns, section type, page numbering, title page | `insert_section_break` only (`structure.rs:411`) | L |
| G5 | Create headers and footers (default/first/even), attach to a section, even-and-odd setting | read and text edit only | L |
| G6 | Custom numbering: abstractNum with levels (format, text, start, alignment, indent, run props) | two fixed templates (`numbering.rs:121`) | M |
| G7 | Styles: docDefaults, full pPr/rPr on new styles, `next`/`link`/`quickFormat` | `add_style` with partial props (`styles.rs:341`) | M |
| G8 | Inline image options: gif and bmp, rotation, flip; content inside table cells, headers and notes | inline PNG/JPEG (`images.rs:213`) | M |
| G9 | Footnotes and endnotes with block content (formatted paragraphs) | plain-text paragraphs (`notes.rs:103`) | S |
| G10 | TOC as upstream writes it (SDT wrapper, `\h \z \u`, range, `updateFields` setting) | TOC field exists (`insert_field.rs:116`) | S |

Hyperlinks, bookmarks, page/numPages/pageRef/seq fields, and find/replace (M2) exist.
Comments and tracked changes exist in ooxml-docx but are outside M1 (owner decision 5).

## Milestones

- **M1** (`Packer` and `Document.load` for new content): `Document` metadata, `sections` with page
  properties, headers/footers with `PageNumber`, `Paragraph` (text, heading, style, alignment,
  spacing, indent, numbering/bullet, border, shading, tabs, pageBreakBefore, keep), `TextRun`
  (contract list in the generated table), `Tab`, `PageBreak`, `ImageRun` (inline png/jpg/gif/bmp,
  `transformation`), `Table`/`TableRow`/`TableCell`, `ExternalHyperlink`/`InternalHyperlink`/`Bookmark`,
  `PageReference`, `SequentialIdentifier`, `FootnoteReferenceRun`/`EndnoteReferenceRun` with
  `footnotes`/`endnotes`, `TableOfContents`, `styles` (default, paragraph, character), `numbering`,
  `features.updateFields`, `convertInchesToTwip`/`convertMillimetersToTwip`.
- **M2**: `patchDocument` (§ 5); `Document.load` with headers/footers on appended sections, if M1
  ships it without them.
- **Later, each with its own ADR**: comments, tracked changes, floating images and text boxes,
  `docx/shapes`, `docx/math`, `docx/charts`, checkboxes, table styles, watermarks, embedded fonts.
  Not planned: `docx/layout` (pagination engine), `docx/html`, `docx/macros`, bibliography,
  signature lines, `docx/editor`.

## Conformance

### Inputs

Upstream's `demo/` at the pinned tag (183 TypeScript demos, 31 folders), vendored under
`packages/docx/test/docxjs/upstream/` with the MIT notice. Vendoring is owner work (downloaded code
is reviewed before it runs; ADR-0037 owner-inbox item 5). Assets: only redistributable ones are
vendored (the OFL fonts with their licence files, our own images); the sample templates whose
origin is not stated are replaced by templates we generate. Each demo is classified M1, M2, later or
not planned by the classes it uses; the classification is generated from the demo source.

### Semantic comparison (CI, every PR touching `packages/docx` or `crates/ooxml-docx-wasm`)

A python-docx dump (`python3 -I`, no entity resolution) of both outputs: paragraphs with style,
alignment, indents, spacing, numbering (resolved to format and level), runs with effective
properties, tables with grid, spans and cell text, sections with page settings and header/footer
text, images with size, hyperlinks with targets, bookmarks, footnote text, core properties. Dates,
ids, relationship ids, part names and zip metadata are excluded. Differences are compared after
applying `known-differences.json` (each entry cites its reason). Upstream outputs are produced in
the spike's sandbox and committed as golden dumps, so CI does not run upstream.

### Rendering comparison (separate job, LibreOffice)

Page-by-page PNG difference under the threshold S1 fixes (noise of repeated renders, as ADR-0037
S1a). Page count must match.

### Existing-document tests (the extension)

On at least three fixtures, one made in Word with two sections, headers/footers and a custom list:
(a) appended output's spans before the insertion point are unchanged except § 4's registries;
(b) python-docx reads base content unchanged; (c) Word opens without repair (milestones);
(d) each § 4 refusal leaves no output and the base unchanged.

### Scoreboard

Per-milestone counts of demos passing semantic and rendering comparison, generated and committed with
each M1/M2 unit PR.

## Spike S1 (numbers this ADR leaves open)

`spikes/0038-docxjs/`, run in the sandbox (network none after fetching the pinned tag):

1. The blank base (§ 3) and the list of options that change parts outside `document.xml`.
2. Upstream's determinism in practice: which ids, dates and zip fields differ between two runs of
   the same demo; the normalization the dump needs.
3. Rendering noise and the threshold for Word documents in LibreOffice (page-level).
4. Universal-measure strings: python-docx and LibreOffice behaviour on `w:w="1in"` and the like.
5. Wasm size (raw, gzip), initialization and `Packer` time on the demos and on a 200-page
   loaded document.
6. Initial scores: the python-docx dump of upstream's outputs for every demo, classified M1/M2.

## Alternatives and consequences

- **Wrap upstream and post-process its output in Rust**: keeps exact upstream XML, but inherits its
  non-determinism and validation gaps and gives no lossless path for existing documents. Rejected.
- **Port upstream's XML writers to Rust**: the fastest way to match bytes, but bypasses ooxml-docx and
  gives Rust and Python users nothing. Rejected (§ 6).
- **Wait for ADR-0025**: blocked on Word evidence since 2026-12-01, and its Word-UI defaults (A4
  Japanese) would differ from upstream's styles, adding known differences. Rejected (owner decision 3).
- Consequence: ooxml-docx gains a creation API set (G2–G10) usable from Rust and, later, Python.
- Consequence: a second blank base (this one, upstream-shaped) exists beside a future ADR-0025 one.

## Acceptance criteria for implementation

1. S1 has run and its numbers are recorded here before M1's first JS unit merges; the rendering
   threshold changes only by an ADR note.
2. Every JS option rule has a unit test citing the upstream `file:line`, including unit conversions
   (twips, half-points, pixels to EMU, universal-measure strings), `LANDSCAPE` swapping, colour
   forms (with and without `#`, `auto`, invalid → refused) and numeric strings.
3. Rust refuses each class of invalid plan with a plan path (unknown version or field, bad enum,
   range bounds both sides, invalid XML character, dangling media/numbering/footnote/bookmark
   reference, media of the wrong kind, oversize plan or media) and each § 4 base check; each refusal
   test asserts no bytes and an unchanged base; each new check has a hand-made mutation shown to fail
   a test.
4. Options outside the contract are refused at construction with `UNSUPPORTED_OPTION`; the generated
   compatibility table is current (`--check`).
5. The semantic harness runs in CI; M1 is complete when every demo classified M1 passes it, known
   differences applied; likewise M2.
6. The rendering job has run for the milestone with all compared pages under the threshold.
7. The existing-document tests (a)–(d) pass on three fixtures, one made in Word.
8. The installed-tarball checks of ADR-0021 criteria 2 and 6 pass for the new entry.
9. Word opens the milestone outputs without repair.
10. New public Rust APIs (G1–G10) are recorded in the ADR notes of the area they extend.
11. No code path of `ooxml-docx-wasm` reaches `SystemTime::now()`; the output's `dcterms:created`
    equals the plan's `created`; two builds of the same plan are byte-identical.

## Open questions

None for the owner at draft 1; the owner's 2026-12-27 answers are in § "Owner decisions".
Left to S1: § "Spike S1" items 1–6.

## Sources

- `docx` `9.21.0`: `src/file/`, `src/export/packer/`, `src/patcher/`, `src/util/values.ts`,
  `src/util/convenience-functions.ts`, `demo/`. MIT licence, Copyright (c) 2016 Dolan.
- npm download API, week to 2026-12-27.
- ooxml-docx at `d81f09d5`; ADR-0037 and its review rounds.
