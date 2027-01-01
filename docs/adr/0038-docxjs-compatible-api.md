# ADR-0038 — A `docx`-compatible JavaScript API over ooxml-docx

- Status: **Accepted** (2026-12-27, draft 5; owner decisions of 2026-12-27, review converged in round 4)
- Review: [round 1](0038-opus-review-round1.md) found seven Majors; draft 2 addresses them and the Minors. [Round 2](0038-opus-review-round2.md) found three Majors; draft 3 addresses them and the Minors. [Round 3](0038-opus-review-round3.md) found one Major; draft 4 addresses it and the Minors. [Round 4](0038-opus-review-round4.md) converged with one Minor and one nit; draft 5 addresses them (§ "Revision history").
- Date: 2026-12-27
- Repository baseline: `d81f09d5`
- Owner decisions of 2026-12-27 are recorded in § "Owner decisions".
- Tracks [#726](https://github.com/cuzic/ooxml-rs/issues/726) (§ "Rust gaps", G1–G12)
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (locality),
  ADR-0007/0011/0015 (Word template filling, structure, review features; on their PR branches),
  [ADR-0021](0021-xlsx-browser-js-compatibility.md) (compatibility-API principles),
  [ADR-0028](0028-pptx-template-fill-wasm.md) (Wasm package layout),
  [ADR-0037](0037-pptxgenjs-compatible-api.md) (the PptxGenJS line this ADR follows closely)
- Does not depend on ADR-0025 (#196, blank Word documents); see § 3.
- Spike: `spikes/0038-docxjs/` (S1, not yet run; every number this ADR leaves open is measured there)

## Revision history

- **Draft 5** (round 4, converged): m1 criterion 9 says what happens if Word ignores a dirty-only
  field; n1 the reason for keeping note numbering is `insert_section_break`'s behaviour.
- **Draft 4** (round 3): N4 — line numbering keeps its element and `newSection` becomes
  `continuous`; note numbering settings are kept, as `insert_section_break` does. Minors: m1 the
  dirty-field behaviour is cited and checked in Word (criterion 9); m2 `Caption`, `Bibliography`
  and `LineNumber` join the built-in id list.
- **Draft 3** (round 2): N1 — fields that ooxml-docx gates behind `updateFields` (`TOC`,
  `PAGEREF`, `SEQ`, `REF`) are written dirty, as upstream does, through a new G12 mode; settings
  change only for `features.updateFields`. N2 — G7 gains "add a built-in style" (latent names
  allowed, no `customStyle`, references resolved by built-in name); § 4 states the rule. N3 —
  restart settings (`pgNumType/@w:start`, `lnNumType` restart, note `numRestart`/`numStart`) are
  never inherited. Minors: m1 the TOC-style and default-mark rules and same-name styles (§ 3);
  m2 which references resolve by name (§ 4); m3 appended sections that do not end in a paragraph;
  m4 the strictest gate among the plan's operations decides.
- **Draft 2** (round 1): M1 — `TableOfContents` entries are generated as upstream does (G10, §1b);
  in `load` the TOC is written empty and refreshed by Word. M2 — § 4 rewritten with the direction
  of the section break stated, optional section fields meaning "inherit", and bases that end in a
  table, a content control or a section break. M3 — implicit style references and the default bullet
  numbering are resolved by built-in name in `load` (§ 4). M4 — replacing default styles is a plan
  operation for blank documents and G7 gains it. M5 — `instance`/`restart` produce numbering
  instances with per-level start overrides (G6, plan `nums`). M6 — write gates in `load` (§ 4).
  M7 — demos are classified by classes **and** options against the generated contract. Minors:
  m1 `created` only for blank documents (criterion 11); m2 custom properties out of M1; m3 settings
  writes gathered in G11, `even` headers in `load`; m4 rounding checked in S1; m5 G3/G8 wording.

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

Lengths are twips integers (EMU for drawings), font sizes half-points, colours hex as given (`#` stripped, case kept; upstream `hexColorValue`).
`media` is an array of `Uint8Array` referenced by index; the transfer form (serde-wasm-bindgen or
JSON text plus bytes) is decided by S1, as in ADR-0037.

```jsonc
{
  "version": 1,
  "base": { "sha256": "…" },                     // null for blank
  "created": "2026-12-27T09:30:00Z",
  "props": { "title": "…", "creator": "…", "description": "…", "keywords": "…" },  // loaded: explicit only
  "settings": { "updateFields": true, "evenAndOddHeaders": false, "defaultTabStop": 720 },   // null = keep
  "styles": { "docDefaults": { … },                  // blank only
              "replace": [ { "id": "Heading1", "pPr": { … }, "rPr": { … } } ],   // blank only (§ 3)
              "remove": [ "TOC1" ],                         // blank only, rule (a) of § 3
              "add": [ { "id": "MyStyle", "type": "paragraph", "name": "…", "basedOn": "Normal", "next": null, "link": null, "quickFormat": true, "pPr": { … }, "rPr": { … } } ] },
  "abstractNums": [ { "ref": "my-list", "levels": [ { "ilvl": 0, "fmt": "decimal", "text": "%1.", "start": 1, "jc": "left", "pPr": { … }, "rPr": { … } } ] } ],
  "nums": [ { "abstract": 0, "startOverrides": [ [0, 1], [1, 1] ] } ],   // one per (reference, instance) and per restart, computed in JS

  "footnotes": [ { "key": "1", "blocks": [ … ] } ],
  "sections": [
    // Every field is optional; in `load` an omitted field keeps the base's last-section value (§ 4).
    // For a blank document JS fills upstream's defaults, so Rust never sees an omitted field there.
    { "page": { "w": 11906, "h": 16838, "orient": "portrait", "margin": { "top": 1440, … } },
      "type": "nextPage", "titlePage": false, "columns": { "count": 1, "space": 708 },
      "pageNumbers": { "start": null, "fmt": "decimal" },
      "headers": { "default": { "blocks": [ … ] }, "first": null, "even": null },   // null = no reference written
      "footers": { … },
      "blocks": [
        { "kind": "paragraph", "style": "Heading1", "pPr": { "jc": "center", "spacing": { … }, "ind": { … },
            "numbering": { "num": 0, "ilvl": 0 },   // "custom": true paragraphs get no ListParagraph style "pageBreakBefore": false, "keepNext": false,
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
        { "kind": "toc", "alias": "Table of Contents", "switches": { "range": "1-5", "hyperlink": true, … }, "fill": "fromHeadings" /* or "empty" */ }
      ] }
  ]
}
```

The JSON Schema of the plan is generated from the Rust types; a JS unit test checks the
normalizer's output against it.

### 1b. Table of contents entries

Upstream fills every `TableOfContents` that has no `cachedEntries` at pack time
(`src/file/document/body/body.ts` `prepForXml` → `fillTablesOfContents`,
`src/file/table-of-contents/heading-entries.ts`): it collects the headings its switches select,
adds a bookmark to each (named from the heading's position, avoiding existing names), and writes
one entry per heading as an `InternalHyperlink` with a `PAGEREF`. This is reproduced:

- **Blank documents**: the plan's `fill: "fromHeadings"`; Rust (G10) collects the headings of the
  built document, adds the bookmarks and writes the entries with upstream's naming and entry shape.
  Page numbers are not estimated: the `pageNumbers` option (upstream's layout estimator) is outside
  the contract, so entries carry what upstream writes without it.
- **Fields are written dirty, settings unchanged.** ooxml-docx refuses to insert `TOC`, `PAGEREF`,
  `SEQ` and `REF` unless `w:updateFields` is on (`insert_field.rs:76-84,144-150`), because their
  cached results would be stale. Upstream instead writes such fields with a dirty `w:fldChar`
  (`table-of-contents.ts:91-113`; its comment: written dirty "so Word updates the table when it opens
the document, after asking to") and sets `w:updateFields` only for `features.updateFields`
  (`file.ts:279`). G12 adds an `insert_field` mode that writes the field dirty and is accepted by
  the gate without the setting (Word recomputes a dirty field on open, which is the gate's
  concern); the compat layer always uses it, in blank and `load` alike. `settings.xml` changes
  only when the caller passes `features.updateFields`. The gate change is recorded in the note of
  the ADR that introduced it. ADR-0015 §7 left Word's handling of `w:dirty` alone unverified;
criterion 9 now checks it. A document written this way and reopened by ooxml-docx is still gated
for later edits (the scan does not distinguish dirty fields), which errs on the safe side.
- **`load`**: `fill: "empty"`. The TOC field is written dirty with no entries, so Word fills it on
  open. No bookmark is added to the base's headings (§ 4 locality). There is no
  upstream output to compare against in `load`, so this is not a known difference.
- `cachedEntries` given by the caller are written as given in both modes.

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
second template.

**Style precedence.** Upstream builds the style list as: its defaults, then `styles.default.*`,
then `paragraphStyles`/`characterStyles`, a later definition replacing an earlier one with the same
id (`src/file/file.ts:297-319`). JS resolves this order and emits, for each id that exists in the
blank base, one `styles.replace` entry (the full definition, replacing the base's pPr/rPr and
attributes), and for each new id one `styles.add` entry. Rust applies `replace` through G7's
replace API. Two more upstream rules (`src/file/styles/styles.ts:163-204`) are applied by JS:
(a) a paragraph style named `toc N` under another id removes upstream's `TOCN` (a `styles.remove`
entry for the blank base's style); (b) the default mark (`w:default="1"`) stays on `Normal`,
`DefaultParagraphFont` and `TableNormal` unless the caller marks another style default. A caller
style whose name equals an existing style's under a different id, outside rule (a), is refused
(`DUPLICATE_STYLE_NAME`, a known difference: upstream writes both). `externalStyles` and
`externalNumbering` are outside the contract. S1 diffs upstream's parts for every demo against the blank base and lists each
option that changes a part outside `document.xml`; each needs a plan field or a refusal.

ooxml-docx gains no public `Document::new()` here: the base lives in the Wasm crate. ADR-0025
remains the place for a Rust blank-document constructor; if it lands, this base can be revisited by
a note.

### 4. Existing documents: `Document.load`

`await Document.load(bytes, options)` returns a `Document` whose output is the base with
`options.sections` appended after the existing body. Allowed options: `sections`,
`styles.paragraphStyles`, `styles.characterStyles`, `numbering`, `footnotes`, `endnotes`,
`features.updateFields`, and the core document properties; any other option is refused
(`UNSUPPORTED_OPTION`).

**Write gates.** `inspect` reports ooxml-docx's write gate for the base (`document.rs:46-55`):

- tracked changes on (`w:trackRevisions`) → refused, `TRACK_CHANGES_ON`;
- document protection → refused, `DOCUMENT_PROTECTED`;
- stale-field risk (the base has `TOC`, `PAGEREF`, `REF` and similar fields, `fields.rs:753-786`) →
  refused with `STALE_FIELDS` unless the caller passes `features: { updateFields: true }`, upstream's
  own option; then Rust calls `enable_update_fields_on_open` (`styles.rs:260`) before editing, and
  that `settings.xml` change is one of the registry changes below.

The gate is evaluated for the strictest operation the plan uses (style and structure edits are
stricter than appends, `fields.rs:779-786`), so a plan that only appends may still be refused on a
base with risky fields; this errs on the safe side.

**Sections.** In WordprocessingML the body-level `w:sectPr` describes the document's **last**
section. Appending therefore works as `insert_section_break` does (`structure.rs:384-`):

1. The base's last section keeps its properties by moving into a section break: Rust copies the
   body-level `w:sectPr` into the `w:pPr` of the base's last body paragraph. If the base ends in a
   table, a block content control, or a paragraph that already ends a section, Rust first appends
   one empty paragraph to carry the break (upstream's `Body.addSection` does the same for a section
   that does not end in a paragraph). A base with no body-level `w:sectPr` is refused
   (`NO_SECTION_PROPERTIES`).
2. Each appended section but the last ends with a paragraph carrying its `w:sectPr`; the body-level
   `w:sectPr` becomes the last appended section's. An appended section that does not end in a
   paragraph (it ends in a table, or has no children) gets one empty paragraph, as upstream's
   `Body.addSection` does.
3. An appended section's omitted fields take the base's last-section values (from `inspect`); a
   given field replaces it. `titlePage: false` given explicitly removes `w:titlePg`. **Restarts
   are not inherited**, exactly as `insert_section_break` treats its later half
   (`structure.rs:391-399`): `w:pgNumType/@w:start` is dropped (page numbering continues unless the
   section gives `pageNumbers.start`; upstream writes no `start` unless given); a `w:lnNumType`
   restart of `newSection` is rewritten to `continuous`, keeping the element (an absent `restart`
   means `newPage`, ECMA-376 Part 1 §17.6.8); footnote and endnote `w:numRestart`/`w:numStart` are
   kept, as `insert_section_break` keeps them on both halves.
4. Headers and footers: a kind given for an appended section creates a new part and its
   reference; an omitted kind writes no reference, so Word inherits it from the previous section
   (ECMA-376 Part 1 §17.10.5). An `even` header or footer is refused (`EVEN_HEADERS_OFF`) unless the
   base already has `w:evenAndOddHeaders`, because turning it on would change the base's even pages.

**Styles.** Content refers to styles explicitly (`style`, `heading`) and implicitly: upstream uses
`ListParagraph` for numbered and bulleted paragraphs (`src/file/paragraph/properties.ts:415`),
`FootnoteReference`/`EndnoteReference` for note references
(`src/file/footnotes/footnote/run/footnote-ref-run.ts:24`), `Hyperlink` for hyperlinks, and
`TOC1`–`TOC9` for entries. Resolution:

- Upstream's own built-in ids (`Heading1`–`Heading6`, `Title`, `ListParagraph`,
  `FootnoteReference`, `EndnoteReference`, `FootnoteText`, `EndnoteText`, `Hyperlink`,
  `TOC1`–`TOC9`, `Strong`, `Caption`, `Bibliography`, `LineNumber`) are resolved by Word's built-in name (`heading 1`, `List Paragraph`,
  `footnote reference`, `toc 1`, …; `style_ids_by_name`, `styles.rs:104-107`), so a base whose ids
  are localized still resolves. Any other id is resolved by id only.
- A name that matches more than one style, or a style of the wrong type, is refused
  (`STYLE_AMBIGUOUS`).
- A built-in style the base lacks (absent, or present only in `w:latentStyles`, the usual state of
  a Word-saved document) is added through G7's built-in-style API with upstream's definition from
  the blank base: no `w:customStyle`, the latent name allowed, and `basedOn`/`next`/`link`
  resolved by built-in name in the base (`Normal` → the base's style named `Normal`, id `a` in a
  Japanese Word document); a reference that does not resolve is omitted. If upstream's id is taken
  by a style of another name, the style is added under a fresh id and references use that id.
- `basedOn`/`next`/`link` of caller styles in `paragraphStyles`/`characterStyles` resolve the same
  way (upstream built-in ids by name, others by id); an unresolved one is refused (`UNKNOWN_STYLE`). A style given in `paragraphStyles`/`characterStyles` whose
id or name exists in the base is refused (`STYLE_EXISTS`); styles of a loaded base are never
replaced.

**Numbering.** New abstract and concrete numbering get fresh ids above the base's; `reference`
names are JS-only. The default bullet list upstream always creates is added only when a paragraph
uses `bullet`. Two `numbering.config` entries with the same `reference` are refused.

**Footnotes, bookmarks, ids**: new ids start above the base's maxima; a bookmark name that exists
in the base is refused (`BOOKMARK_EXISTS`).

**Document properties** are written only when assigned (ADR-0037 M4); the plan's `created` is then
written as `dcterms:modified`, and `dcterms:created` is kept.

**Locality.** Outside the appended content, only these change: the base's last body paragraph's
`w:pPr` (or one appended empty paragraph) for the section break; the body-level `w:sectPr`; and the
registries — styles (append only), numbering, notes, relationships, content types, and
`settings.xml` when `updateFields` is set. Test (a) of § "Conformance" checks this with a span diff
against this list.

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
| G1 | Open the blank base; wire `ooxml_core::doc_props` into ooxml-docx (core and app properties; custom properties are outside M1) | `doc_props` (core/app text only) exists in core, unused by docx | S |
| G2 | Create a paragraph from runs: multi-run insertion with full `RunFormat` (caps, smallCaps, dstrike, spacing, kern, lang, border, shading) and `ParagraphFormat` (pageBreakBefore, borders, shading, tabs, outline level, widow control, bidi); explicit breaks and tabs | text-only `insert_paragraph`, partial formats (`format.rs:196,225`) | M |
| G3 | Create a table: widths, layout, borders, shading, cell margins, spans, vertical merge, header row, row height; tables inside cells, headers/footers and notes; first content of an empty container (new cell, new header part, new note) | edit only (`tables.rs`); insertion is relative to an existing paragraph (`structure.rs:306`) | L |
| G4 | Section properties: page size, orientation, margins, columns, section type, page numbering, title page | `insert_section_break` only (`structure.rs:411`) | L |
| G5 | Create headers and footers (default/first/even), attach to a section, even-and-odd setting | read and text edit only | L |
| G6 | Custom numbering: abstractNum with levels (format, text, start, alignment, indent, run props); a `w:num` on an existing abstractNum with per-level `lvlOverride/startOverride` (upstream `numbering.ts:404-447`) | two fixed templates, one `w:num` without overrides (`numbering.rs:121`) | M |
| G7 | Styles: docDefaults, full pPr/rPr on new styles, `next`/`link`/`quickFormat`; replace and remove an existing style's definition; add a built-in style (latent name allowed, no `customStyle`, references by built-in name) | `add_style` with partial props; refuses existing ids, latent built-in names (`BuiltInStyleName`) and unknown `basedOn`; always writes `customStyle` (`styles.rs:341-417`) | M |
| G8 | Inline image options: gif and bmp, rotation, flip; images in table cells, headers/footers and notes (with their own part relationships) | inline PNG/JPEG (`images.rs:213`) | M |
| G9 | Footnotes and endnotes with block content (formatted paragraphs) | plain-text paragraphs (`notes.rs:103`) | S |
| G10 | TOC as upstream writes it: SDT wrapper, switches, and entries generated from the built document's headings with bookmarks (§ 1b) | TOC field exists (`insert_field.rs:116`) | M |
| G11 | Settings writes: `updateFields`, `evenAndOddHeaders`, `defaultTabStop` | `enable_update_fields_on_open` only (`styles.rs:260`) | S |
| G12 | Insert `TOC`/`PAGEREF`/`SEQ`/`REF` written dirty, accepted by the stale-field gate without `updateFields` (§ 1b) | refused without `updateFields` (`insert_field.rs:144-150`) | S |

Hyperlinks, bookmarks, page/numPages/pageRef/seq fields, and find/replace (M2) exist.
Comments and tracked changes exist in ooxml-docx but are outside M1 (owner decision 5).

## Milestones

- **M1** (`Packer` and `Document.load` for new content): `Document` metadata, `sections` with page
  properties, headers/footers with `PageNumber`, `Paragraph` (text, heading, style, alignment,
  spacing, indent, numbering/bullet with `instance`, `restart` and `custom`, border, shading, tabs,
  pageBreakBefore, keep), `TextRun`
  (contract list in the generated table), `Tab`, `PageBreak`, `ImageRun` (inline png/jpg/gif/bmp,
  `transformation`), `Table`/`TableRow`/`TableCell`, `ExternalHyperlink`/`InternalHyperlink`/`Bookmark`,
  `PageReference`, `SequentialIdentifier`, `FootnoteReferenceRun`/`EndnoteReferenceRun` with
  `footnotes`/`endnotes`, `TableOfContents`, `styles` (default, paragraph, character), `numbering`,
  `features.updateFields`, `convertInchesToTwip`/`convertMillimetersToTwip`.
  Outside M1: `customProperties`, `externalStyles`/`externalNumbering`, paragraph-level numbering
  definitions (`numbering: { reference, levels }`), `pageNumbers`, floating images.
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
not planned by the classes it uses **and** the options it passes: a demo is M1 only if every class
and every option path it uses is inside the M1 contract of the generated compatibility table
(criterion 4); otherwise it takes the latest milestone among them. The classification is generated
from the demo source and the table, so it changes only when the contract changes; S1 records the
resulting M1 and M2 lists.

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

On at least three fixtures, one made in Word with two sections, headers/footers, a custom list and
a table of contents (so the stale-field gate and `updateFields` are exercised), and one that ends in
a table:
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
4. Universal-measure strings: python-docx and LibreOffice behaviour on `w:w="1in"` and the like,
   and python-docx's rounding, so the dump compares both sides with the same conversion (or a
   ±1-twip tolerance recorded in `known-differences.json`).
5. Wasm size (raw, gzip), initialization and `Packer` time on the demos and on a 200-page
   loaded document.
6. Initial scores: the python-docx dump of upstream's outputs for every demo, and the generated
   M1/M2 classification with its counts.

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
9. Word opens the milestone outputs without repair, and, after its prompt, updates a dirty-only
   `TOC` and `PAGEREF` written through G12 (blank and `load`). If Word does not, G12 is not used
   for `load`: appending these fields there then requires `features.updateFields` (refused with
   `STALE_FIELDS` otherwise), recorded as an ADR note; blank output stays as upstream writes it.
10. New public Rust APIs (G1–G12) are recorded in the ADR notes of the area they extend.
11. No code path of `ooxml-docx-wasm` reaches `SystemTime::now()`; for a blank document the
    output's `dcterms:created` and `dcterms:modified` equal the plan's `created` (for `load`, § 4);
    two builds of the same plan are byte-identical.
12. `load` tests: each write-gate outcome, each section-append shape of § 4 (ends in a paragraph, a
    table, a content control, a section-ending paragraph; no body `w:sectPr`; appended sections
    ending in a table or empty), a base whose last section has `pgNumType/@w:start` (appended pages
    continue), `lnNumType restart="newSection"` (becomes `continuous`) and footnote
    `numRestart="eachSect"` (kept), inherited and given header kinds, built-in style resolution with a Japanese Word base
    (Normal id `a`, `List Paragraph` only latent), and each § 4 refusal code.

## Open questions

None for the owner at draft 1; the owner's 2026-12-27 answers are in § "Owner decisions".
Left to S1: § "Spike S1" items 1–6.

## Sources

- `docx` `9.21.0`: `src/file/`, `src/export/packer/`, `src/patcher/`, `src/util/values.ts`,
  `src/util/convenience-functions.ts`, `demo/`. MIT licence, Copyright (c) 2016 Dolan.
- npm download API, week to 2026-12-27.
- ooxml-docx at `d81f09d5`; ADR-0037 and its review rounds.

## Post-acceptance notes

### Acceptance (2026-12-27)

The owner chose the recommended option for every question on 2026-12-27 (§ "Owner decisions"),
and the review converged in round 4 with no Blocker or Major. Next: spike S1, then the G1–G12
specs (#726), then the M1 JS units.

### Spike S1 (2026-12-27, PR #736)

Measured in `spikes/0038-docxjs/` (upstream code ran only in a `--network none` container, with
owner approval). Numbers and method are in its `NOTES.md`; this note fixes what § "Spike S1" left open.

1. **Blank base**: 17 parts, 9,326 bytes after normalization; two runs normalize to identical
   bytes. Committed as `spikes/0038-docxjs/blank-base/blank.docx` with the MIT notice (sha256
   `f3a2813a…`); the first JS unit moves it to `crates/ooxml-docx-wasm/blank/`. Besides the parts
   § "Output quirks" lists, it has empty relationship parts for footnotes, endnotes and fontTable.
   Of 163 generated documents, 86 differ from the base only in document, header, footer and note
   parts; the rest differ in `styles.xml` (44), `numbering.xml` (17), `settings.xml` (14),
   `core.xml` (8), `fontTable.xml` (4), `theme1.xml` (3) and `custom.xml` (1), with the causing
   options listed in `NOTES.md`. 26 demos replace `TOC2`–`TOC9` (§ 3 rule (a)).
2. **Determinism**: zip mtimes differ on every run; after normalization 177 of 182 demo pairs are
   byte-identical (the rest: obfuscated fonts, one embedded docx). The dump normalization is the
   one in `normalize.py`.
3. **Rendering threshold (fixed)**: per page, mean absolute RGB difference ≤ 0.05 and
   changed-pixel fraction ≤ 0.08, with equal page counts. Same-file re-renders differ by exactly 0
   (386 pages); LibreOffice re-save noise on M1 demos peaks at 0.029 / 0.051. Changed only by a
   note. LibreOffice 25.2.7.2 crashes on six documents with endnotes, upstream's own output
   included (three M1 demos); the rendering job skips them by a listed skip set until the cause is
   known, and the semantic comparison still covers them.
4. **Universal measures**: python-docx reads `w:ind`, `pgSz`, `pgMar` and `sz` strings as the
   same twips as integers, so no tolerance is needed; it raises on `w:tcW="1in"`, so the dump reads
   `tcW` from the XML. LibreOffice renders the string and integer probes identically. § 2's
   conversion stands.
5. **Wasm size and timings**: not measured (no crate yet); measured with the first JS unit.
6. **Demos**: 182 demo files (the earlier 183 counted the runner `demo/index.ts`); the python-docx
   dump succeeds on all. Draft classification against the M1 contract as written here: M1 70,
   M2 9, later 69, not planned 34. The generated compatibility table replaces this draft
   (§ "Conformance").

### M1 units (2026-12-29)

All G1–G12 gaps are merged (#726 closed). M1's JS side is split into the loop tasks `du1`–`du13`
(`docs/tasks/du*.md`; shared rules in `du-common.md`):

- **Foundation:** du1 (plan v1 core, `inspect`/`build` in `ooxml-docx-wasm`, blank base moved from
  the spike), du2 (object model and normalizer), du3 (the `@ooxml-rs/docx/docxjs` entry, `Packer`,
  the Wasm build, e2e and CI).
- **Features**, each on top of du3: du4 (run and paragraph formats), du5 (styles), du6 (numbering),
  du7 (tables), du8 (images), du9 (sections, headers and footers), du10 (links, bookmarks and
  fields), du11 (notes), du12 (TOC).
- **du13** (`Document.load`) comes after du5, du6, du9 and du11.
- **Owner work, not in the loop:**
  - the semantic and rendering harness against upstream's demos, which needs the vendored demos and
    golden dumps
  - the Word-made fixture
  - opening the M1 outputs in Word (criterion 9)

### M1 unit du1 (plan core)

New crate `crates/ooxml-docx-wasm`: `inspect(bytes) -> DocInfo` and `build(base, plan) -> bytes`
(native `ooxml_docx_wasm::{inspect, build}`; Wasm `inspect(bytes) -> string`, `build(base, plan) ->
bytes`; a refusal is the JSON `{ code, path, message }`). The blank base moved here from the spike
(`crates/ooxml-docx-wasm/blank/`, sha256 `f3a2813a…`); `build(None, plan)` opens it. Only
ooxml-docx's public API is used, so no ooxml-docx change.

- **Plan fields**: `version`, `base` (key required, `null` or `{sha256}`), `created`, `props`
  (`title` `subject` `creator` `keywords` `description` `lastModifiedBy`), `sections[]` (exactly one:
  `page {w,h,orient,margin{top,right,bottom,left,header,footer,gutter}}`, `type`, `titlePage`,
  `blocks[]`). Blocks: `paragraph` (`style`, `pPr` `jc` `spacing{before,after,line,lineRule}`
  `ind{left,right,firstLine,hanging}` `keepNext` `keepLines` `pageBreakBefore`, `inlines[]`).
  Inlines: `run` (`text`, `rPr` `b` `i` `u` `strike` `color` `sz` `font{ascii,hAnsi,eastAsia,cs}`
  `highlight`), `break {type: line|page|column}`, `tab`. `plan.schema.json` is generated from the
  Rust types by a test (`OOXML_UPDATE_SCHEMA=1 cargo test -p ooxml-docx-wasm` rewrites it; the
  default run fails if it is stale). `schemars` is a dev-dependency, so it is not in the Wasm.
- **Refusals** (all before any change; `Err` returns no bytes and `base` is a borrowed slice):
  `PlanTooLarge` (16 MiB, provisional as in ADR-0037), `InvalidPlan` (bad JSON, bad enum, array where an object is expected, bad `created`, `color`, empty run text, `w`
  without `h`, `firstLine` with `hanging`, `lineRule` without `line`, zero or malformed sections),
  `UnsupportedVersion`, `ValueOutOfRange` (both bounds; twips fields 0..=31680, signed ±31680, page
  size 1..=31680, `sz` 1..=3276), `InvalidXmlChar` (any string in the plan), `BaseMismatch` (digest
  differs, or a plan without `base` given a base and the reverse), `UnsupportedInUnit` (any field or kind outside this subset, e.g. a second
  section; section settings on a base with several sections or without a trailing body section;
  `settings` `styles` `abstractNums` `nums` `footnotes`, section `columns` `pageNumbers`
  `headers` `footers`, `pPr` `numbering` `border` `shading` `tabs`; block kinds `table` `toc`;
  inline kinds `image` `hyperlink` `bookmark` `field` `footnoteRef`). Errors raised while applying
  carry ooxml-docx's `Error::kind()` as the code (for example `UnknownStyle` at `…/style`).
- **Dates**: a blank document gets `created` as both `dcterms:created` and `dcterms:modified`; a
  loaded base only gets `modified`, and only when a property was assigned (§ 4).
- **`inspect`** returns `sha256`, `styles[{id,type,name}]`, `numIds` (`Document::numbering_ids`,
  dg13), the last section's `page` (`Section::format`, dg13; `null` when the base has no body-level
  section) and `headers`/`footers` kinds (after inheritance, from public `SectionUse`), `bookmarks`
  (`Document::bookmark_names`, dg13; every story, hidden `_GoBack`/`_Toc…` names included),
  `footnoteCount` (distinct non-separator notes of the footnotes story, through public paragraph
  containers; a paragraph-less note is not counted) and `writeGate {ok, errors[{code,message}]}`.
- **Open questions**: numbering ids, bookmark names and the page settings now come from the dg13
  readers (PR #857). A paragraph-less footnote still needs a read API for an exact count. `inspect`
  reports what the base holds, which can lie outside the plan's ranges (for example `w:w="0"`, or
  explicit `w:cols` without `w:equalWidth`); du13 must not copy `page` into a plan unchanged.
- **Known differences**: a run with empty `text` is refused (upstream writes an empty run);
  `\n` and `\t` inside `text` become `w:br` and `w:tab`, as ooxml-docx does everywhere.
- **Wasm size** (S1 item 5, `cargo build --release --target wasm32-unknown-unknown -p
  ooxml-docx-wasm`, the `.wasm` before wasm-bindgen or wasm-opt): 2,782,432 bytes raw, 751,428 bytes
  gzip -9. Timings are measured when the JS entry exists (du3).

### M1 unit du2 (object model and normalizer)

New package `packages/docx` (`@ooxml-rs/docx`, private for now, no dependencies). `src/docxjs/` holds
`contract.mjs` (the supported classes and option paths, `DocxJSCompatError`), `normalize.mjs` (the
value rules, each citing upstream `src/<file>:<line>`) and `index.mjs` (`Document`, `Paragraph`,
`TextRun`, `Tab`, `PageBreak`, `HeadingLevel`, `AlignmentType`, `UnderlineType`, `LineRuleType`,
`HighlightColor`, `PageOrientation`, `SectionType`, `convertInchesToTwip`,
`convertMillimetersToTwip`, `toPlan`). Pure JS; Wasm is not called (du3).
`docxjs-option-contracts.mjs` is generated from the code by `node scripts/gen-contracts.mjs`;
`--check` and a unit test fail when it is stale. Tests: `node --test test/*.test.mjs`.

- **Constructors record only.** Each constructor stores its normalized plan fragment in a private
  `WeakMap`; `toPlan(doc, created)` assembles `{ version: 1, base: null, created, props, sections }`.
  A refused option throws before anything is recorded: `UNSUPPORTED_OPTION` (key, enum value or
  shape outside the contract) or `INVALID_VALUE` (malformed value), both with `api` and `option`.
- **Defaults**: A4 11906×16838, margins 1440 (header/footer 708, gutter 0), `orient` `portrait`,
  `creator` and `lastModifiedBy` `"Un-named"`. The page and all seven margins are always written
  (upstream always writes `pgSz` and `pgMar`).
- **Units**: numbers floor, numeric strings are read as numbers, universal-measure strings (`mm cm in
  pt pc pi`) become integer twips (half-points for `size`), rounding half away from zero. Unsigned
  fields (page size, side margins, header/footer/gutter, `firstLine`, `hanging`, `size`) refuse
  negatives with `INVALID_VALUE`, as upstream throws; the sign of a measure string is read before
  rounding, so `"-0.01pt"` is refused. The signed ones (top/bottom margin, `left`, `right`, `line`)
  leave the bounds to Rust. `before` and `after` are also refused when negative: upstream does not
  check them (`wholeNumber`), but `ST_TwipsMeasure` and `plan.schema.json` are unsigned.
- **Enums are exported whole.** `AlignmentType`, `LineRuleType`, `SectionType` and the others have
  every upstream member (`AlignmentType.START`, `LineRuleType.EXACTLY`, `SectionType.NEXT_COLUMN`, …;
  `NOT_IN_PLAN` in `contract.mjs` and `enumValuesNotInPlan` in the table list the ones without a plan
  value). Such a value is refused with `UNSUPPORTED_OPTION` and its path, never dropped.
- **Page-number fields.** A `TextRun` child string `"CURRENT"`, `"TOTAL_PAGES"`,
  `"TOTAL_PAGES_IN_SECTION"` or `"SECTION"` is a field upstream (`run.ts:129-154`); it is refused
  with `UNSUPPORTED_OPTION` at `children[i]` until du9, not written as text. As `text` it is text.
- **Refusal paths** for section properties start with `sections[0].properties.`.
- **`toPlan` returns a deep copy** of the recorded plan.
- **Accepted as upstream does (JS coercion)**: `creator`/`lastModifiedBy`/`title`… `null` (`??`
  gives `"Un-named"`), `break: true` (1) and `break: "2"` (2), `underline: true` (single),
  `orientation: null` (portrait). Still refused: `bold: null` and other `null` booleans (upstream
  writes a `w:b` whose `val` is an unset attribute).
- **`LANDSCAPE`** swaps the converted width and height in JS and writes `orient: "landscape"`.
- **Colours**: `auto`, or six hex digits with or without one leading `#` (case kept); anything else
  `INVALID_VALUE`; theme colours are outside the contract.
- **Paragraph**: `style` wins over `heading`; `text` becomes the first run, then `children`
  (`TextRun`, `PageBreak`); in a `TextRun`, `children` wins over `text`.
- **Known differences** (beyond du1's empty-run refusal): an empty `text` or child string writes no
  run; a `Tab` and the strings of one `TextRun` are one run with its `rPr`, and so is a `break` followed by a
  string of the same `TextRun` (M1 fixes B and D below); a `break` with no string after it in the `TextRun`
  (`children` starting with a field, or a break-only `TextRun`) is still a plan inline without the run's `rPr`; `bCs`/`iCs` follow whatever
  Rust does for `b`/`i`. Refused where upstream accepts: `alignment` values without a plan `jc`
  (`start`, `end`, kashida…), `LineRuleType.EXACTLY`, `lineRule` without `line`, a measure string for
  `line` under `auto`, `firstLine` together with `hanging`, `underline.color`, font `name`/`hint`/
  `theme`, `NEXT_COLUMN`, more or fewer than one section.
- **`TextRun.break` is capped at 100,000** (`INVALID_VALUE`, path `break`), checked before the loop.
  One break is at least 31 bytes of plan, so more than 541,187 always exceeds the 16 MiB plan
  limit; without a cap `break: 1e9` exhausts the heap before the plan exists. Upstream loops
  without a cap and would also fail; the cap makes the refusal immediate and catchable.
  The total over the document is capped at 541,187 too (round 3 M1; a reused run counts every
  time): runs keep a break count, `toPlan` sums the counts and refuses (`INVALID_VALUE`, `break`)
  before it creates any break object.
- **Empty `creator`/`lastModifiedBy`/`title`/`subject`/`keywords`/`description`** are left out of
  the plan, so core.xml has no element (`properties.ts:182-203` tests truthiness). The exported
  enum objects are frozen.

### Linear build (#859)

`ooxml-docx-wasm::build` was quadratic in plan elements: every single append, format or run insert
re-walked the whole story, and each run insert rescanned its paragraph. `build` now appends all
paragraphs with `Document::append_paragraphs_at` (ADR-0011 note). A refusal names the item and the
step (append, style, pPr, inlines), which `build` maps to the same `path` and code as the
one-by-one loop; nothing is replayed, so a plan that fails late is rejected in about the time a
good plan takes (release, 4000 paragraphs: 0.07 s against 0.16 s). A base that the batch cannot
place into (`Document::can_append_paragraphs` is false: alternate content in the body, or a story
ending in a section break) takes the one-by-one loop, as before #859: it is quadratic (4000
paragraphs: 8 s with alternate content, 24 s with a closing section break) but never writes twice.

Known limit (owner decision 2027-01-01): a build whose body contains a table is still quadratic.
A body with a table is written block by block (du7), and each block re-walks the story like the
one-by-one loop. Measured: 4,000 paragraphs plus one table took 9 s, and a 1,000 x 4 table took
11 s. A body with no table keeps the linear batch. The follow-up is #945 (batch block API).

Known limit (du11, owner decision 2027-01-01): a build with notes is quadratic in the number of notes.
`add_footnote_blocks` / `add_endnote_blocks` write one note per call, and each call scans every part for
the highest note id, clones `document.xml` and re-indexes the stories; a paragraph with a reference also
takes the one-by-one loop (an item, like a hyperlink). Measured (Node, Wasm, one paragraph and one note
each): 100 notes 110 ms (6 ms for the same body with no notes), 400 notes 978 ms (16 ms), 1,600 notes 14.1 s
(51 ms). The follow-up is #942 (a batch note API in ooxml-docx).

Post-acceptance note (#942, 2027-01-01, decisions taken as recommended while the owner was away): ooxml-docx has
`Document::add_notes_at(&[NoteItem { at, endnote, blocks }])` (and `add_notes` without the item index), the
note counterpart of dg15's `append_paragraphs_at`. One scan for the highest id per kind, one clone and one
re-index for the whole batch; every refusal is decided before the first write (`Err` writes nothing, `NoteBatchError`
names the item); ids go in item order after the highest id of the kind; the bytes are those of the one-by-one
calls, which are now a batch of one (`add_footnote_blocks` and friends share the code). Positions refer to the
document before the batch: any number of `EndOf` in a paragraph, and `After` distinct runs (two notes `After` the
same run are refused, `InvalidValue`, since the one-by-one calls would shift the second). `ooxml-docx-wasm` takes
the batch when a plan has no table and every paragraph holds only runs and note references, each reference after
a run and at most one after the same run (references after the last run go at the end); a paragraph that
starts with a reference, or has two after one run, or holds any other item takes the one-by-one loop as before.
When a plan has several refusals the batch may report a different one than the loop (the paragraphs are checked
before the notes); each refusal is still byte-neutral. Measured (release, Rust `build`, one paragraph and one
note each, main and PR alternated three times): 1,600 notes 7.8 to 8.2 s before, 0.14 s after; 5,000 notes more than
115 s before, 0.83 s after; 10,000 notes 2.8 s after. Linear since #997: each item's structure check
(`revisions::check_path`, which scans the siblings of every ancestor, here the body) reads a per-batch cache of each
ancestor's verdict (`Document::check_path_at`), so the body is scanned once for the batch (the duplicate-`After`
check is a hash set, linear). Measured for #997 (release, `add_notes` only, not the wasm/`build` path; 10,000 notes): main 0.58 s, PR 0.25 s. The 2.8 s above is #993's whole Rust `build` (document build plus notes), so the two numbers do not compare. The wasm classifier sends a reference after a run that is not text, tab or line break only (a page or column break, which `After` refuses with `RunNotTextOnly`) to the loop (PR #993 M1). The body with a table (du7) is the separate limit of #945.

Post-acceptance note (#945, 2027-01-01, decisions taken as recommended while the owner was away): ooxml-docx has
`Document::append_blocks(&[NewBlock])`, with `NewBlock::Paragraph(NewParagraph)` and
`NewBlock::Table { spec, cells: Vec<(row, cell, Vec<NewBlock>)> }` (a cell may hold tables, so nesting works),
the table counterpart of `append_paragraphs_at`. `ooxml-docx-wasm` takes it for a body with a table when every
paragraph, in the body and in cells, holds only runs, and no block is a TOC or ends a section; anything else (notes,
images, links, bookmarks, fields, page fields, TOCs, sections) keeps the block-by-block loop of du7, as does a base
whose `can_append_paragraphs` is false. The batch is tried first and its `Err` (which wrote nothing) sends the build to
the loop, so a refusal is always the loop's own (same code and path). Measured (release, Rust `build`, a paragraph and a 2 x 3 table per step, main and PR alternated three
times): 1,000 tables 11.2 to 13.8 s before, 0.16 to 0.19 s after; 5,000 tables 0.97 to 1.07 s after (near-linear; main was
not run at 5,000, it is quadratic). Not batched yet (still the du7 loop): notes, images, links, bookmarks, fields, page
fields, TOCs and sections in a body with a table.

### M1 unit du3 (entry, `Packer`, Wasm, e2e)

`@ooxml-rs/docx/docxjs` is now importable: `exports["./docxjs"]` maps `node` to `src/docxjs-node.js`
(reads the `.wasm` from disk) and everything else to `src/docxjs.js`; both initialize the Wasm at
import (top-level await) and re-export `src/docxjs/index.mjs` plus `Packer` (`src/docxjs/packer.mjs`).
`packages/docx/build.sh` builds `ooxml-docx-wasm` for wasm32 and runs `wasm-bindgen --target web`
into `packages/docx/wasm/` (git-ignored); it needs cargo and wasm-bindgen only, no `npm ci`.
`src/docxjs.d.ts` types the M1 contract; the document classes carry a private brand so they are not
interchangeable. `docxjs-node.d.ts` (the `node` condition) types `toBuffer` as `Promise<Buffer>`; the browser
file says `Promise<Uint8Array>`. `test/imports.mts` and `test/imports-node.mts` are type tests that
`ci-node.sh` checks with tsc under nodenext and bundler. `toPlan` is internal (`normalize.mjs`), not exported.

- **`Packer`**: `toBuffer` (a `Buffer` on Node, a `Uint8Array` where there is no `Buffer`), `toBlob`
  (the docx MIME type), `toArrayBuffer`, `toBase64String`, `toString` (a binary string, one character
  per byte, as JSZip's `string` output) and, on Node only, `toStream` (one `Buffer`, then the end, as
  upstream). The upstream `prettify` and `overrides` arguments are
  refused with `UNSUPPORTED_OPTION` (`option` `prettify` / `overrides`), except for the values upstream
  treats as not set (`false`, `PrettifyType.NONE` = `""`, `undefined`, and `[]`), which are no-ops. Each call makes one
  `build(null, plan)` call with `created` from `new Date()` at second precision in UTC. A Rust
  refusal becomes an `Error` (`name` `DocxJSBuildError`) with `code`, `path` and `message`; a JS refusal
  stays a `DocxJSCompatError` and is thrown by the constructor, as before. `toStream` throws at the call
  rather than emitting `error` on the stream (known difference).
- **Tests** (`node --test test/*.test.mjs`, run by `test/ci-node.sh` after `build.sh`): `docxjs-e2e`
  writes a document through every output form and reads it back with python-docx (`python3 -I`,
  `docxjs-readback.py`; paragraphs, styles, alignment, run formatting, page size and margins, core
  properties, `created`); without a Wasm build the import fails, so the suite is not skipped.
  `docxjs-pack` packs with `npm pack`, unpacks into a scratch directory and imports from there
  (criterion 8, no network). CI job `docx-node` runs it for `packages/docx/**`,
  `crates/ooxml-docx-wasm/**` and `crates/ooxml-docx/**`.
- **Timings** (S1 item 5, remainder; Node 25, one run, the machine under load average ~60, so
  indicative only): the `.wasm` after wasm-bindgen is 2,464,924 bytes raw, 568,953 bytes gzip -9;
  importing the entry (compile and initialize) 93 ms; `Packer.toBuffer` of a one-paragraph document
  5 ms (median of 7; the first call 45 ms), of 200 paragraphs with a bold run each 83 ms (first call
  98 ms). They are re-measured on a quiet machine when S1 runs.
- **Not done**: the generated option-contract table has no per-option entry for `Packer`, only
  `packerRefusedArgs` (`['prettify', 'overrides']`); the
  browser entry `docxjs.js` is covered by the same Wasm but is not exercised in a browser here.

### M1 unit du4 (run and paragraph formats)

Plan v1 gains the G2 `RunFormat` and `ParagraphFormat` fields that upstream's `TextRun` and `Paragraph`
write. Rust uses only `docx::RunFormat`/`ParagraphFormat` (no ooxml-docx change).

- **Plan fields**: `rPr` `bCs` `iCs` `caps` `smallCaps` `dstrike` `spacing` (character spacing, signed twips) `kern`
  (half-points 1..=3276) `szCs` (1..=3276) `vertAlign` (`superscript|subscript`)
  `lang{val,eastAsia,bidi}` `bdr{val,sz,space,color}` `shd{val,color,fill}`; `pPr` `widowControl` `bidi`
  `outlineLvl` (0..=9) `pBdr{top,left,bottom,right,between}` `shd` `tabs[{val,pos,leader}]` (`pos` signed
  twips, at least one stop). `bdr.sz` is 0..=96 (eighth-points), `bdr.space` 0..=31 (points). The plan's
  `bdr` omitted `sz`, `space`, `color` are written `0`, `0`, `auto`; `shd` omitted `val`, `color`, `fill` are
  `clear`, `auto`, `auto`.
- **Refusals**: out-of-range numbers are `ValueOutOfRange` at the field's path (both bounds tested); an
  empty `tabs`, `pBdr`, `lang`, a bad language tag (letters, digits, hyphen), a bad colour, an unknown
  enum value and a wrong type are `InvalidPlan`; `pBdr.bar`, `emphasisMark`, `contextualSpacing`, `ind`
  `start`/`end` are `UnsupportedInUnit`. `tabs` leaves the later-fields list (`border`, `shading` stay: the
  plan spells them `bdr`, `pBdr`, `shd`).
- **JS options** (each with an upstream line in `normalize.mjs` and a test): `TextRun` `allCaps` (ignored when
  `smallCaps` is set, as upstream) `smallCaps` `doubleStrike` `characterSpacing` `kern` (both truthy: 0 is not
  written) `language{value,eastAsia,bidirectional}` `border` `shading` `superScript` `subScript`
  `sizeComplexScript`; `Paragraph` `border{top,bottom,left,right,between}` `shading` `tabStops[{type,position,
  leader}]` `leftTabStop` `rightTabStop` (written right, `tabStops`, left) `outlineLevel` `widowControl`
  `bidirectional` (with it `alignment` left and right swap, properties.ts:526-528) `thematicBreak` (a `bottom`
  border `single`, 6, 1, `auto`, in place of `border.bottom`). Enums `BorderStyle`, `ShadingType`,
  `TabStopType`, `LeaderType` and `TabStopPosition.MAX` (9026) are exported with upstream's values.
- **Behaviour change**: `size` now also writes `w:szCs` with the same value (run/properties.ts:395-399);
  `sizeComplexScript: false` or `0` writes none, a value writes that value. Likewise `bold`/`italics` now also
  write `w:bCs`/`w:iCs` with the same value, `false` included (run/properties.ts:313-323);
  `boldComplexScript`/`italicsComplexScript` stay outside the contract (`UNSUPPORTED_OPTION`).
- **Known differences**: a colour given as a ThemeColor object, `superScript` with `subScript` both true (upstream
  writes two `w:vertAlign`), an empty `language: {}` (upstream writes an empty `w:lang`; here no element) and a
  fractional `outlineLevel` (upstream writes it as given) are refused or dropped as stated; the omitted border
  and shading attributes above; the Rust ranges are tighter than upstream's unsigned numbers (`bdr.sz` 96).
  Also refused (`INVALID_VALUE`, in JS as in Rust): a `kern` that floors to 0 (`0.5`; upstream writes `w:kern 0`) and a
  `language` tag with other than letters, digits and hyphens (`en_US`). `thematicBreak` together with `border.bottom`
  checks that `bottom` too, which upstream ignores (safe-side over-rejection).
- **Open questions** (ooxml-docx has no API; the options are refused with `UNSUPPORTED_OPTION` until it has):
  `Paragraph.contextualSpacing` (`w:contextualSpacing`) and `indent.start`/`indent.end` (`w:ind/@w:start`, `@w:end`;
  `ParagraphFormat` only has `indent_left`/`indent_right`). The `VerticalAlign` enum upstream exports is the
  section/table `w:vAlign`, which has no plan field in M1 yet, so it is not exported.

### M1 unit du5 (blank document styles)

- Plan v1 accepts optional `styles` with `docDefaults {rPr,pPr}`, `replace[]`, `add[]` and
  `remove[]` (only TOC1–9 displaced by a same-name paragraph). Definitions carry `id`, `type`,
  `name`, optional `basedOn`, `next`, `link`, `quickFormat`, du1 `rPr` and `pPr`, and factory
  metadata `uiPriority`, `semiHidden`, `unhideWhenUsed` and `superscript`. G7 reserves ids before
  resolving references so linked styles can point to one another. Loaded bases refuse styles
  with `UnsupportedInUnit`. Invalid removals and repeated operations return `InvalidPlan`.
  Format and G7 errors retain their codes except for duplicate names.
- JS applies shallow factory overrides from `styles.default`, then paragraph and character
  definitions in order. After merging, JS omits empty references and self-referential
  `basedOn`, preserving self-referential `next`. Only final ids participate in name checks. Document size sets the TOC
  indentation in ten twips per normalized half-point. G7 preserves the blank default flags
  on Normal, DefaultParagraphFont and TableNormal. The upstream paragraph and character
  constructors pass only type and styleId as attributes, so a per-style `default` flag is
  outside the contract, as are table and external styles.
- Known differences (see `packages/docx/known-differences.json`): `DUPLICATE_STYLE_NAME` for
  ambiguous display names after TOC displacement, and `TRAILING_EMPTY_PARAGRAPH` (du7: the empty paragraph after a body that ends in a table). An omitted name uses the id because G7
  requires a name. Empty `styles: {}` remains unsupported. Factory colours use literal RGB
  without theme metadata. G7 enforces reference existence and kind and marks custom additions
  as custom styles. Replacing an id with a different kind is refused.

### M1 unit du10 (links, bookmarks, `PAGEREF`, `SEQ`, `features.updateFields`)

**JS.** New classes (all in the generated compatibility table): `ExternalHyperlink` (`children`, `link`),
`InternalHyperlink` (`children`, `anchor`), `Bookmark` (`id`, `children`), `PageReference(bookmarkId,
{ hyperlink })`, `SequentialIdentifier(identifier)`; and `Document.features` (`updateFields` only, a
boolean). They are `Paragraph.children` (and `Bookmark.children`) like a `TextRun`. Refused with
`UNSUPPORTED_OPTION`: `tooltip` (no ooxml-docx API), `PageReference`'s `useRelativePosition` (`\p`),
`features.trackRevisions`, and a hyperlink whose children are not exactly one `TextRun` with text (a
break, a page break, a bookmark, two runs: ooxml-docx writes a hyperlink around the text of one run).

**Plan** (version 1, only added fields): `settings: { updateFields: true }`; inlines
`{ kind: "hyperlink", url | anchor, inlines: [run] }`, `{ kind: "bookmark", name, inlines }` (nests) and
`{ kind: "field", field: "pageRef", bookmark, hyperlink? }` / `{ kind: "field", field: "seq", identifier }`.
`field: "page" | "numPages"` stays `UnsupportedInUnit` until du9. `features.updateFields: false` writes no
`settings` (upstream writes `w:val="0"`, `settings.ts:353`): a known difference.

**Rust** (`ooxml-docx-wasm`, public API only). Fields use `insert_dirty_field` (G12), so `settings.xml`
changes only for `settings.updateFields`, which calls `enable_update_fields_on_open` before any edit
(a base with fields then passes the stale-field gate). A paragraph with a link, field or bookmark is
built item by item (the whole plan then leaves the batch path). A bookmark is added with `add_bookmark`
over the text of its inlines when it closes (a nested one waits for the outermost, and all are added in
plan order, so ids follow plan order as upstream's counter does); fields are added last, each after the run that ends at its text offset. Refusals, with the
JSON Pointer of the inline: `BookmarkExists` (a name used earlier in the plan, or one the base has;
compared ignoring case), `UnknownBookmark` (an `anchor` or `PAGEREF` target that does not exist),
`UnsupportedInUnit` (a hyperlink without exactly one run; a field or link to a later bookmark before the first
text of a paragraph that also has text, inside a bookmark, or right after a bookmark boundary with more text behind), `InvalidPlan` (both or neither of `url`/`anchor`; a bookmark with no text; bad
field combinations), plus ooxml-docx's own (`InvalidValue` for a name over 40 characters or not made
of letters, digits and `_`, a URL without a scheme, a bad `SEQ` identifier; `InsideField` for a
bookmark around a field).

**Hyperlink style (§4).** A blank base keeps upstream's unstyled link: the `Hyperlink` character style
that `insert_hyperlink` adds is removed again. A loaded base keeps ooxml-docx's default (the style found
by name). `TextRun` has no `style` option yet, so a blank-base link cannot be styled until it has.

**Known differences.** (1) A reference to a bookmark in a *later paragraph* is allowed (references
resolve against the whole plan; links and fields are added after all paragraphs). The limits are
positional (`UnsupportedInUnit`): a deferred link or field cannot come before the first text of its
paragraph, inside a bookmark, or right after a bookmark boundary with more text behind it. (2) The `instrText` is `PAGEREF "name"
\h` and `SEQ "id"` (ooxml-docx quotes the argument) where upstream writes the bare name. (3) A field
copies the formatting of the run before it (ooxml-docx), where upstream's field runs carry none. (4) An
external URL is stored whole in the relationship; upstream moves a `#fragment` to `w:anchor`. (5)
Bookmark names are limited as Word limits them (no leading `_`, 40 characters); upstream writes any
string. (6) Bookmark ids follow plan order, nested ones included, as upstream's counter does. (7) The
URL scheme is not restricted (ADR-0011 §4, as upstream's `hyperlink.ts` does no check): `javascript:` and
`file:` URLs are written as external relationships. Whether to add a deny list is the owner's decision.

**Open questions (ooxml-docx gaps).** (a) `insert_runs` and `insert_hyperlink` refuse any paragraph
that already holds a field (`check_structure_neighbour`), so a field cannot come first in a paragraph
with text; (b) a field cannot be added right after a hyperlink (`UnsupportedContext`: the anchor run is
inside `w:hyperlink`); (c) a hyperlink cannot hold several runs, or a picture; (d) no run `style`. (e) A `Bookmark` around an `ExternalHyperlink` or `InternalHyperlink`
(at any depth) cannot be written: ooxml-docx refuses to bookmark a run inside `w:hyperlink`
(`UnsupportedContext`). JS refuses it at construction (`UNSUPPORTED_OPTION`, `children[i]`).

**Error codes.** `UnknownBookmark`, `BookmarkExists`, `AmbiguousStyle` (a Hyperlink or Default Paragraph
Font style that is ambiguous or of the wrong type in the base) and `UnsupportedContext` reach JS as
`UNKNOWN_BOOKMARK`, `BOOKMARK_EXISTS`, `STYLE_AMBIGUOUS`, `UNSUPPORTED_CONTEXT`. Codes shared with older
units (`UnsupportedInUnit`, `InvalidValue`, `UnknownStyle`, ...) keep their Rust names for existing callers;
unifying them is a du-wide decision.

### M1 unit du12 (TableOfContents)

- A section block with `kind: "toc"` carries `alias`, `switches` (the 16
  field-instruction options under their JS names, including `headingStyleRange`
  as a string and `stylesWithLevels` as ordered `{styleName, level}` pairs),
  optional `beginDirty` and `tabLeader` (default dot). JS exports
  `TableOfContents`, `StyleLevel` and `LeaderType`. Custom `contentChildren`
  are outside M1 (`UNSUPPORTED_OPTION`). Invalid JS values give `INVALID_VALUE`.
- `fill: "fromHeadings"` on blank runs G10 after the paragraph batch.
  A loaded plan uses `"empty"` to protect the base's headings. Supplying
  `cachedEntries` selects `"cached"` in either mode, with title, level and
  optional page and href. An empty `cachedEntries` array counts as absent, as
  upstream (`table-of-contents.ts:123`), so it fills from headings. The public
  load entry follows in du13.
- Bad ranges, types and inconsistent fill/cache/base combinations give
  `InvalidPlan`, unknown keys give `UnsupportedInUnit`, and invalid XML gives
  `InvalidXmlChar`. G10 errors point to the block, including `InvalidValue`
  for unsafe arguments, levels or bookmark names, `UnknownStyle`,
  `AmbiguousStyle` and `StaleFieldRisk` for a clean field without opt-in.
- JS passes the supplied style name verbatim for `\t`. G10 uses that same
  value as a style id for cached overrides, so a display name differing from
  its id can fail there. Undefined IndexLink is omitted. A TOC-only section
  or multiple consecutive TOCs at the end get one extra empty paragraph
  because G10 requires a body paragraph as anchor and cannot anchor on an SDT.

Known differences from upstream (du12):

- **`_Toc` numbering across several TOCs**: upstream numbers the union of all
  TOCs' headings in body order (`heading-entries.ts:540-546`). G10 inserts one
  TOC at a time, so a document with `[TOC {headingStyleRange:'2-2'}, TOC, H1, H2]`
  gets H2=`_Toc1`, H1=`_Toc2`. Links stay correct (existing bookmarks are
  reused). Fixing it needs a batch-insert API in ooxml-docx, which is not part of M1.
- **Refused at construction** (upstream writes them): `beginDirty: false` (a clean
  field needs `settings.updateFields`, which M1 cannot pass), and any quoted
  field argument or `StyleLevel.styleName` that is blank or contains `"`, a curly
  quote, `\` or a control character (G10 cannot quote it).
- `cachedEntries[].href` is read only when `hyperlink` is on (as upstream); a name
  outside the ADR-0011 bookmark syntax is refused then (since #935 a leading `_` is accepted; see the
  2027-01-01 #935 note). Not rejectable in JS:
  a `StyleLevel.styleName` that is not a style name or id in the base document
  (`UnknownStyle`/`AmbiguousStyle` at Packer time).

### M1 unit du6 (numbering)

- Plan v1 accepts `abstractNums[{ref, levels}]`, `nums[{abstract, startOverrides}]` and
  `pPr.numbering{num, ilvl}`. Each level has `ilvl, fmt, text, start, jc` and optional
  `pPr, rPr` using the same formats as paragraphs and runs. Indices are zero-based.
  G6 allocates package ids in plan order. Each override is a pair of level and start.
- JS resolves references when constructing the document. Explicit instances ignore restart.
  An implicit restart changes the current list for that reference alone. Every new instance
  overrides every configured level, including default starts of 1. Explicit style and heading
  precede implicit ListParagraph, which custom numbering suppresses.
- `UNKNOWN_NUMBERING` reports a missing reference. Duplicate references or levels, absent
  levels and out-of-range starts give `INVALID_VALUE`. The built-in reference
  `default-bullet-numbering` is reserved. Inline definitions, simultaneous bullet and numbering,
  and LevelFormat.CUSTOM give `UNSUPPORTED_OPTION`. Rust reports `InvalidPlan` for dangling indices
  or duplicate references, `ValueOutOfRange` for integer bounds, `UnsupportedInUnit` for nested
  numbering in a level, and forwards G6 validation errors at the levels or overrides array.
- Marker alignment accepts every AlignmentType. CENTER maps to center, END and RIGHT to
  right, and all others to left. JS ignores marker run highlight while retaining TextRun
  highlight. Direct plans reject other level jc values with InvalidPlan and marker
  rPr.highlight with UnsupportedInUnit.
- Known differences. Only a bullet paragraph requests the nine-level default in the plan.
  The committed blank already has this list with a single level-zero override. Rust reuses it
  on an exact match. The unused original stays in the blank even without bullets because G6
  cannot delete definitions. Loaded bases always get fresh ids. For missing format or text,
  G6 writes decimal or empty text explicitly. Starts are limited to
  0 through 2147483647. Levels are 0 through 8 in JS and Rust; upstream throws only above 9,
  so level 9 (writable upstream, Word's tenth level) is refused (`INVALID_VALUE`).
  Numbered paragraphs ride the dg15 batch (`NewParagraph.list`): one re-index for any number of
  them (3000 numbered paragraphs, see the PR for timings). A base the batch cannot place into
  appends one at a time. `numbering: false` (upstream writes numId 0) and an object as
  `numbering.reference` give `UNSUPPORTED_OPTION`. `numbering` and `bullet` are not paragraph
  style options (`UNSUPPORTED_OPTION` under `styles`). An explicit reference to
  `default-bullet-numbering` works with or without a `bullet` paragraph.

### M1 unit du7 (tables)

A `table` block carries `columnWidths` in twips, `width`, `indent`, `layout`, `alignment`,
`margins`, `borders` and `rows`. Each row has `height {value, rule}`, `header`, `cantSplit`
and physical `cells`. Cells have `width`, `span`, `vMerge`, `shading`, `vAlign`, `margins`,
`borders` and recursive `blocks`. JS expands rowSpan in grid order, copying formatting
and the last paragraph's alignment (docx 9.21.0 src/file/table/table.ts:147-178).
JS resolves grids against the section or parent cell before packing. G3 writes each table
through `insert_table` and `TableSpec`. Each cell's initial paragraph is reused. A table
at the end of a cell or appended section leaves one empty paragraph (§4).

Widths use `{type, size}` for dxa and pct (integer fiftieths, including percentage strings).
G3 writes zero for auto and nil, so these carry only `type`. Explicit border defaults are
single, size 4, space 0 and auto color. Only physical sides and RGB/auto colors are supported.
The contract excludes logical start/end borders, theme colors and table styles.
JS refuses unsupported options with `UNSUPPORTED_OPTION`, malformed or incomplete grids
and spans extending beyond the last row with `INVALID_VALUE`. Normalized columns must
be positive. The du1 twips bound applies, and spans are limited to 16384 columns.
Rust reports `InvalidPlan`, `ValueOutOfRange`, `UnsupportedInUnit` or the public API
error (including `InconsistentGrid` and `InvalidValue`) at the offending field or table.
Rust refuses a restart without a same-column, same-span continuation in the next row
with `InvalidPlan` at the restart cell’s `vMerge`. Before copying each row, the JS Table constructor
charges 23 bytes per explicit or continuation cell (minimum JSON with a separator).
If the cumulative lower bound exceeds 16 MiB it returns `INVALID_VALUE` at
`rows[i].children`. Before resolving widths, JS caches
a lower bound on serialized size per block and charges every occurrence, including
reused nested tables. A bound above 16 MiB yields `INVALID_VALUE` at
`sections[0].children`. Rust still enforces the exact serialized byte limit.
Paragraph-only sections retain the batch path. A section with a table is resolved as a tree
before the document is opened (so refusals keep their paths), then written block by block:
every paragraph, at any depth, takes the same list (`NewParagraph.list`), hyperlink, bookmark
and field (`Item`) path as the one-by-one loop. Deferred items and TOC anchors are paragraph indices,
so an insertion shifts the ones at or after it; cells are written last to first.
JS copies tables that hold lists when numbering is resolved, so the records stay reusable.

TOC placement (du12) in such a section: a TOC goes before the next paragraph, after the
last paragraph when a table follows, and before the empty paragraph a final table leaves.
Several TOCs in a row keep plan order. A TOC directly before a table with no paragraph before it
(first, or after another table), and a TOC inside a cell, are refused with `UnsupportedInUnit`
(G3 has no place between two tables).

Percentage widths size the grid from the given ratio, as upstream's `resolvePreferredWidth`
does (`(size / 100) * reference`, rounded once at the end); only the wire `w:w` is rounded to
fiftieths. Tables nested more than 16 deep give `INVALID_VALUE` at `rows` (the plan decoder stops
at 128 JSON levels and a table adds six). A negative `indent` is refused (`INVALID_VALUE`; the
plan's twips are unsigned); upstream accepts it.

A new document containing only tables starts with the table, as upstream does (owner
decision 2027-01-01, replacing the 2026-12-31 one): there is no leading paragraph and one
trailing paragraph (G3's rule for the last block of a body; §4 is the section-break rule and does not apply to a final section). The trailing paragraph is a known difference (`known-differences.json`). This needs no new ooxml-docx API because `write_nodes` keeps its own
placement paragraph. Tests: `a_table_only_body_has_no_leading_paragraph` (Rust) and the
body-order read-back test.

### M1 unit du8 (ImageRun)

- **Plan**: `media: [{ "len": n }]` (optional) lists the byte lengths; the bytes cross in one buffer, back to back, as the
  third argument of the Wasm `build(base, plan, media)` (Rust: `build_media`). Inline `{ "kind": "image", "media", "type":
  "png"|"jpg"|"gif"|"bmp", "cx", "cy" (EMU), "rotation"? (60,000ths), "flipH"?, "flipV"?, "alt"?: { name, description, title } }`.
  One `ImageRun` used twice is one media entry; ooxml-docx also reuses a part with equal bytes.
- **JS** (`new ImageRun({ type?, data, transformation: { width, height, rotation, flip }, altText })`): px → EMU
  `Math.round(px * 9525)`, degrees → `Math.round(deg * 60000)` (image-run.ts:68-82). `data` is `Uint8Array`/`Buffer`/`ArrayBuffer` or a base64
  string or data URI, copied at the constructor; a missing `type` is read from the signature (image-data.ts). Refused with
  `UNSUPPORTED_OPTION`: `floating`, `outline`, `solidFill`, `crop`, `locks`, `run`, `insertion`, `deletion`, `link`, `decorative`,
  `type: "svg"`, `transformation.offset`, `altText.id`.
- **Rust refusals**: `MediaKindMismatch` (`…/type`), `DanglingReference` (`…/media`), `PlanTooLarge` (`/media`, 64 MiB in total,
  provisional), `ValueOutOfRange` (`cx`, `cy`, `rotation`, a media `len`), `InvalidPlan` (`/media` when the lengths do not add up
  to the buffer), `UnsupportedInUnit` (any other key, e.g. `floating`, `alt/id`), `UnsupportedImage` (bytes ooxml-docx cannot read).
- **Name and title** (dg14's `ImageOptions::{name, title}`): `alt.name` and `alt.title` reach `wp:docPr`; with no `alt.name` the name
  is empty, as upstream's. Rust passes `name: Some("")`.
- **Integration with du10/du12/du6**: an image is an `Item::Image` of du10's item-by-item path, so a paragraph holding one is built like one
  with a hyperlink (the whole plan then takes the one-by-one loop), before du12's TOC insertion and after du6's `numPr`. An image has no text, so a field or a link to a
  later bookmark at the same text offset goes after the images that precede it in the plan (after `text, image`, the item comes
  after the image).
- **Known differences** (PR #941 round 2): `UnsupportedInUnit` for an image right after a field or a link to a later bookmark with
  no text between (`text, field, image`; `text, field, text, image` is written), and for an image at the start or end of a bookmark or
  alone in one (a bookmark is a text range; upstream writes these).
- **Known differences** (PR #941 round 3): `UnsupportedContext` for a field after a link to a later bookmark even with images around it
  (`text, image, link, field, text, image`), as for `text, link, field, text`; upstream writes these.
- **Known differences**: `docPr/@id` is allocated
  by Rust in plan order. Images in table cells work (du7 with du8); headers/footers and footnotes wait for those containers' units.

### M1 unit du9 (sections, headers, footers and page fields)

Plan v1 accepts one or more sections, each with its own page size, margins, type, titlePage, columns
and page numbering. The body of every section is prepared and written as one body, so numbering
(du6), TOCs (du12), hyperlinks, bookmarks and fields (du10), tables (du7) and images (du8) work in
any section. Afterwards `insert_section_break` splits it, `format_section` formats each section, and
the headers and footers go in; the fields of the body go in last, because a structure edit refuses
neighbours that hold fields. This keeps a page-number restart, columns or titlePage from leaking into
the next section. The loaded-base boundary and the inheritance rules of §4 belong to du13; the
existing restrictions on formatting a base with several sections or no trailing body section remain.

- A break needs a paragraph to hold it. A section that is not the last and ends in a table or a TOC,
  or is empty, gets an empty paragraph (upstream does the same: `body.ts:126-143`); so does an empty or
  TOC-only last section of a multi-section document.
- `properties.page.pageNumbers.{start,formatType}` becomes `pageNumbers.{start,fmt}`; `fmt` is the
  plan's `LevelFormat`, the one mapping of number formats (the JS `NumberFormat` is the same value set
  under upstream's key names, and a test keeps the two equal). `properties.column` becomes `columns`
  (count, space, separate, equalWidth, children as width and optional space). JS floors start and count,
  omits children for equalWidth true, and takes an omitted count from the widths, or 1.
- `headers` and `footers` map default, first and even to stories with `blocks`; each specified story gets
  a part, in section order, and an omitted kind inherits the preceding one. Display depends on titlePage
  and the Document option `evenAndOddHeaderAndFooters`, read as a truth value (`null` and `0` off, `1`
  on, as `file.ts:277`), which is `settings.evenAndOddHeaders` (one `Settings` with `updateFields`).
- TextRun children `PageNumber.CURRENT`, `TOTAL_PAGES`, `TOTAL_PAGES_IN_SECTION` are `kind: "field"`
  (the du10 inline) with `field` `page`, `numPages` or `sectionPages` and an optional `rPr` that formats
  all of the field's runs; a field without `rPr` is unformatted, whatever precedes it. The cached result
  is 1. Each is written from an anchor run (a formatted `" "`), emptied when the field goes in after it,
  so an empty `<w:r/>` stays next to each field.
- Known differences (none of them writes different content silently; each is refused, with
  `UNSUPPORTED_OPTION` from JS at construction and `UnsupportedInUnit` from Rust):
  - `SectionType.NEXT_COLUMN`, `NumberFormat.CUSTOM`, `PageNumber.CURRENT_SECTION`, `lineNumbers`.
  - A header or footer holds paragraphs and tables (cells included) of runs, tabs, breaks, images and page
    fields, written as a body is, from the story's first paragraph with its own index tracker; an image's
    relationship is in the header part's rels (M1 of PR #937 round 2). A list, hyperlink, bookmark,
    `pageRef`, `seq` or TOC in one is refused (a story's hyperlink relationship and numbering are not
    written by this unit).
  - A page field in a paragraph that also has a hyperlink, `pageRef` or `seq` is refused: the anchor is
    found by run index, and those items are added later. An image or bookmark shares the paragraph with it
    (m2). A page field directly before or after a TOC is refused by ooxml-docx (`InsideField`), as `seq` is
    (m1; test `a_page_field_next_to_a_toc_is_refused`).
  - Columns that the plan cannot hold are refused when the option is built (m1 of PR #937): `count`
    outside 1 to 65535, an unequal-width `count` with a different number of `Column` children, more than
    45 widths, and `pageNumbers.start` outside 0 to 4294967295. Upstream writes all of these.
  - An empty last section of a multi-section document gets an empty paragraph (upstream writes only the
    body `sectPr`), because a section break needs a paragraph in its second half.
  - A `Paragraph` reused as the last child of one section and the first of the next: upstream adds a
    separate empty paragraph for the `sectPr`; the plan holds copies, so this build does not.
  - The python-docx test reads two sections and all six story slots, including first and even pages
    together, inherited stories and overrides.
- Tests: `every_block_works_in_a_later_section`, `a_header_refuses_what_it_cannot_hold`,
  `a_section_break_after_a_table_or_toc_gets_a_paragraph`, `page_fields_keep_their_instructions_in_order`
  (Rust); the model tests for m1, m4 and the story rules; two e2e read-backs.

### M1 unit du11 (footnotes and endnotes)

`FootnoteReferenceRun(id)` and `EndnoteReferenceRun(id)` (`src/file/footnotes/footnote/run/reference-run.ts:117-125`,
`src/file/endnotes/endnote/run/reference-run.ts:48-56`) and the `Document` options `footnotes` / `endnotes`
(`src/file/file.ts:340-352`: one note per key, `parseFloat(key)` as its id, written in `for...in` order).

- **Plan fields**: `footnotes[]` and `endnotes[]` (`{ key, blocks[] }`, `key` the id as a decimal string, `blocks`
  paragraphs) and the inlines `{ kind: "footnoteRef" | "endnoteRef", key }`. The reference is an `Item::NoteRef` of du10's
  item model: a paragraph holding one is built item by item (the whole plan then takes the one-by-one loop, as with a
  hyperlink). Rust writes the note with `add_footnote_blocks` / `add_endnote_blocks` (G9) at the end of the paragraph so
  far, so the order inside the paragraph is the plan's. A reference has no text, so it is placed like an image: a field
  or a link to a later bookmark at the same offset, and a bookmark that begins or ends on it, are refused
  (`UnsupportedInUnit`). `write_notes` then finishes the note paragraphs last, once all notes exist (no story is added
  after a note story's index is looked up): their hyperlinks, fields, bookmarks and images are applied item by item, and
  their `numPr` with `apply_list` (`add_note` refuses a list in a block), so a note paragraph keeps everything a body
  paragraph keeps. Ids are allocated by ooxml-docx in the order the references are written; in a body with a table the
  cells are written last to first (du7), so ids then need not follow the document order (Word numbers by position).
- **Refusals**: JS `UNKNOWN_FOOTNOTE` (option `sections[n].children[i]`, any section, cell or bookmark) for a missing
  footnote or endnote; `INVALID_VALUE` for an id that is not an integer in `1..=2147483647` (0 and -1 are the separators)
  and for two keys with one id (`"1"`, `"01"`); `UNSUPPORTED_OPTION` for a note object in place of the id
  (`FootnoteReferenceRun({ children })`), an empty note, a missing or non-paragraph child, a note reference inside a note,
  a note reference in a header or footer (upstream does not support it either), an unreferenced note (reported with its
  original input path and value) and a note referenced twice. Rust: `UnknownFootnote` / `UnknownEndnote` (at the reference),
  `UnsupportedInUnit` (the cases above, and a TOC, a table or a page field in a note, at the path of the block or inline), `InvalidPlan`
  (duplicate key), and ooxml-docx's own kinds at the reference that writes the note (for example `UnknownStyle`).
- **Style**: the reference run and the note's mark use the style named `footnote reference` / `endnote reference`
  (`FootnoteReference`), found by name. A du5 style that replaces `FootnoteReference` under another name or type would make
  ooxml-docx add `FootnoteReference1` next to it; that plan is refused (`UnsupportedInUnit`, `/styles/replace/N/name`) when the
  plan has notes of that kind. A replacement that keeps the name (any case) is used as it is.
- **Known differences**: ooxml-docx allocates note ids in reference order (high water + 1), so the `w:id`s are 1, 2, …
  and not the keys; the numbers Word shows are the same. Upstream writes a note nobody references, and a
  reference twice to one note; ooxml-docx has no way to write either (a note exists only with its one reference),
  so both remain refused by owner decision (2026-12-31). No new Rust API is planned for either case.
  A page field, a TOC and a table in a note are refused.
- **Not covered here**: LibreOffice's crash on endnotes (S1 note) concerns the rendering skip set only.

### Vendored demos and golden dumps (du14 part 1, 2027-01-01)

- **Owner approval (2027-01-01).** The upstream demos were run to make the golden dumps, in the S1 sandbox
  (`node:26-slim` digest `sha256:a74d6378…`, `--network none`, `--read-only`, source mounted read-only).
- **Source.** Tag `9.21.0`, commit `1d3f2939a40346a825143378a41bf58406676abb`, tarball sha256
  `ff3b2622…553771c` (both as S1 recorded). `packages/docx/test/docxjs/upstream/` holds all 182 demos,
  produced by `vendor-upstream.sh`, which executes nothing from the tarball. Every demo was read before
  vendoring (network, `child_process`/`eval`/dynamic import, writes outside the working directory,
  obfuscation); none was excluded. Not vendored: `demo/index.ts` (the interactive runner, imports `execa` and
  `inquirer`) and `exporting/browser.html` (loads a CDN script; not a demo).
- **Assets.** Every image is a generated one of the same format and pixel size (`make-images.py`), including
  the 128x128 PNG that three demos inline as base64. The only other edit to demo code replaces the personal
  contact details in `getting-started/cv.ts` (the author's phone, profile URL, name, website and a third
  party's referee line) with placeholders (`upstream/NOTICE`, `replacements.txt`). The OFL font Kaushan Script
  is vendored with a licence file (added from its name table); Crimson Text is not, as no demo uses it. Not vendored, origin or licence not stated: the `.docx`/`.dotx` templates,
  `custom-styles.xml`, `numbered-headings/*.xml`, `vbaProject.bin`, `budget.xlsx`, `tone.wav` and `Pacifico.ttf`
  (its name table says "All rights reserved"). The 20 demos that read them have golden files
  `{"skipped": "asset"}`: `templates/*` except `generate-template`, `replace-image`, `sections` and
  `table-rows` (9), `charts/charts-in-templates`, `html/html-in-templates`, `styles/{xml-styles, xml-numbering,
  theme-from-a-document}`, `tables/{table-look, table-xml-styles}`, `embedded-files`, `macros-from-docm`,
  `text/{custom-fonts, custom-fonts-in-styles}`. None of them is M1 (two are M2).
- **Golden dumps.** One run of the vendored demos (images already replaced) with `spikes/0038-docxjs/in-container.sh`
  (tsx 4.23.16 and the S1 dependency versions, installed offline from the npm cache); 162 exit 0, the 20 above
  fail on the missing asset. `make-golden.py` normalizes each output with `normalize.py` and dumps it with
  `dump.py` (python-docx 1.2.0, `python3 -I`) into `packages/docx/test/docxjs/golden/<topic>__<name>.json`.
  The `.docx` outputs are not committed.
- **Classification.** `classify.py` now reads the generated contract (`docxjs-option-contracts.mjs`) instead of
  S1's draft list, and upstream's `src/` for its option names and enum values: M1 51, M2 4, later 93 (S1 of part 1; see part 2 for the current counts), not
  planned 34 (`classification.json`). Against S1's draft (70 / 9 / 69 / 34): 23 draft-M1 demos are later,
  mostly because the contract does not yet hold `AlignmentType.START` and
  `THAI_DISTRIBUTE` (`enumValuesNotInPlan`), `tooltip`, `defaultTabStop`, `textDirection` or run effects;
  4 are M1 that the draft was not (columns, multiple sections, page number format, from du9). 12 of the
  16 `patchDocument` demos are later or not planned because they also use names or options outside the contract. The option check matches
  key names only, so demo data keys that share a name with an upstream option (`items`, `fields`, `city`)
  push a few demos to later; the list changes with the contract.

### Semantic harness and scoreboard (du14 part 2, 2027-01-01)

- **Harness** (`packages/docx/test/docxjs/`). `scoreboard.mjs` runs each vendored demo against
  `@ooxml-rs/docx/docxjs` in its own process (`run-demo.mjs`: a resolve hook points `"docx"` at our Node entry;
  Node 26 type stripping, no new dependency), with a scratch directory as cwd that holds a `demo` link, and under
  Node's permission model (read: the package and the demos; write: the scratch directory; no network, child
  process or worker). The output is normalized and dumped by `dump-docx.py` (`normalize.py` and `dump.py`, moved
  from `spikes/0038-docxjs/`; python-docx 1.2.0, `python3 -I`) and compared with the golden dump. Upstream is not
  run. Relationship ids of header/footer references are excluded (§ "Semantic comparison"). Of
  `packages/docx/known-differences.json`, the harness applies `TRAILING_EMPTY_PARAGRAPH` (one extra empty
  body paragraph in ours) and marks a refusal as explained when an
  entry with its code names its option; a refusal is not turned into a pass (only `TRAILING_EMPTY_PARAGRAPH` can turn a
  failing comparison into one).
  `docs/compat/docxjs-scoreboard.md` is generated (`--write`, `--check`). CI job `docx-docxjs` builds the Wasm,
  runs the unit tests, `gen-contracts --check`, `classify.py --check` and `scoreboard.mjs --check`.
- **Classifier** (review m1/m2 of #956). Upstream's option names are extracted once into `upstream-names.json`
  (`classify.py --extract`; the upstream source is not vendored) and leave out names declared only under the later and
  not-planned entries, so a demo's data key `items` no longer counts as an option. Counts are now M1 51, M2 7, later 90,
  not planned 34 (three `templates/*` demos moved from later to M2; M1 is unchanged). `--check` regenerates
  `classification.json` from the contract and fails on a difference.
- **Score at this commit.** M1: 18 of 51 demos pass (23 fail, 10 refused). All demos: 20 of 182 pass. M1 is not complete; the
  demos that fail are recorded, not fixed, in the scoreboard.

### Harness review round 1 (#963, 2027-01-01)

- **Owner decision on M3 (recommended option, owner away).** The dump is extended and the goldens regenerated; the
  scoreboard does not merely label style and settings demos. `dump.py` now also holds, per used style and per style
  it is based on, `name`, `type`, `basedOn`, `next`, `link` and `pPr`/`rPr`/`tblPr`/`trPr`/`tcPr`; `doc_defaults`;
  and the whole settings part except `rsids` (evenAndOddHeaders, updateFields, defaultTabStop, compat, ...).
  Not compared: styles nothing uses (the default styles of each type, e.g. Normal, DefaultParagraphFont, TableNormal and NoList, are always dumped: see round 2), latent styles, theme, font table, numbering definitions that no paragraph
  uses. The 162 goldens were made again in the S1 sandbox (`node:26-slim`, `--network none`, `--read-only`, source
  read-only, `tools/heavy.sh`, tsx 4.23.16 from the offline npm cache); they differ from the old ones only in the new fields.
  Mutations: dropping paragraph shading from the style now fails `styles__paragraph-style-with-shading-and-borders`,
  dropping `evenAndOddHeaders` fails `headers-and-footers__odd-and-even-headers-and-footers`.
- **Known-difference scope (M2).** `TRAILING_EMPTY_PARAGRAPH` applies only to one empty paragraph that is the last
  paragraph of the body, right after a table (before the body `sectPr`). An extra empty paragraph in the middle, at the
  start, or at the end without a table before it is a difference.
- **Comparison normalization.** Spellings of one value are normalized in both dumps, not listed in
  `known-differences.json`: `space="0"` on a border is absent (schema default); `sectPr/type` `nextPage` is absent;
  `cols` `equalWidth`/`sep` "1"/"0" are "true"/"false", and an absent `equalWidth` is "true" when `w:cols` has no
  `w:col` child; hex colours (`color`, `fill`) compare case-insensitively. Header/footer reference ids are excluded only
  when both sides have one.
- **Classifier (m2).** Shorthand properties (`{ wrapText }`) count as option keys. Seven M1 demos whose names are
  in the contract but whose usage is not are `later` (reason per demo in `classify.py`, `USAGE_OUTSIDE_CONTRACT`):
  both note-reference demos (`FootnoteReferenceRun({ children })`), `lists-with-their-own-definitions`
  (`numbering.reference` is an object), `character-styles` (`TextRun.style`), `default-and-paragraph-styles` and
  `paragraph-styles` (`underline.color`), `highlighting-text` (`font.name`); `cell-text-that-doesnt-wrap` leaves M1
  through the shorthand `wrapText`. Counts: M1 43, M2 7, later 98, not planned 34. Matching is still by name
  without the owning object, so the M1 denominator can still hold a demo the contract does not cover. The two
  `image-in-*-table-cell` demos stay M1: a contract-conforming table that we refuse is an implementation gap.
- **Round 2 (#963, 2027-01-01).**
  - *M1 (owner away, recommended option taken).* The dump always holds the style with `w:default` of each type
    (Normal, DefaultParagraphFont, TableNormal, NoList) and every style a `w:tblStyle` names. A run's `eff` takes
    the default paragraph (character) style when there is no `pStyle` (`rStyle`); a table gets `eff`, its `tblPr`
    resolved through the table style chain (TableNormal when unstyled). Goldens were made again in the S1 sandbox
    (same image, flags and offline cache as round 1) and differ from the old ones only by added keys.
    Mutations: Normal at 20 pt, red and centred fails `page-layout__landscape` and `paragraphs__paragraph-spacing`;
    TableNormal's left cell margin 108 to 2000 fails `tables__percentage-width-table`. The score is unchanged (M1 23 of 43).
  - *m1.* Each `USAGE_OUTSIDE_CONTRACT` entry names the contract option it lacks; `classify.py` (so `--check`) fails
    once the contract has it. `lists-with-their-own-definitions` is a value shape and has no option to check.
  - *m2 (implementation gap).* The comparison treats hex colours case-insensitively, but our output writes
    `w:color`/`w:fill` upper-cased (`ff0000` becomes `FF0000`), where this ADR says "case kept". Fixed in #965 (post-acceptance note
    "Colour case").
- **Runner limits (m1, m3).** A demo that runs past 120 s is killed with SIGKILL together with its process group
  (its own group via `detached`); the job has `timeout-minutes: 30`. Node's permission model does not restrict
  signals: a demo can still signal any process of the same user. Vendored demos are reviewed data, so this is
  documented rather than closed. A separate user or PID namespace needs root or `unshare`, which CI does not give us
  here; wrap the run in `systemd-run --user --scope` locally if that matters. Other limits: the environment is
  `PATH` and `HOME` only; Python dumps run with a 120 s SIGKILL timeout. CI pins `python-docx==1.2.0` and `lxml==6.1.3`.
- **Score.** M1: 23 of 43 demos pass (18 fail, 2 refused); all demos 26 of 182. The M1 denominator fell from 51 to 43 (classifier), and the pass count rose from 18 because of the normalization (endnotes, new-headers-in-new-section, multiple-columns, page-sizes, different-width-columns, footnotes); `styles__paragraph-style-with-shading-and-borders` was a pass and is now a fail on the style's shading (`fill` "auto" in ours); `text__languages` now fails on `doc_defaults.pPrDefault` only (the colour case is normalized).
- **M1 fixes (2027-01-01).** M1: 41 of 43 demos pass (0 fail, 2 refused); all demos 44 of 182. The two ragged-row refusals remain here; see "Ragged rows" below.
  Fixed in ours, to match upstream: (A) a table without `width` is `auto` with `w:w="100"` (`table.ts:142`), and an
  `auto` width keeps its size (`TableWidth::AutoSized`); (B) the strings and `Tab`s of one `TextRun`'s `children` are one
  run that keeps its `rPr`; (C) a page field is four runs (begin, instruction, separate, end) with no anchor run and no
  cached result (`Document::replace_run_with_page_field`); (D) a `break` and the text of the same `TextRun` are one run
  (leading line breaks); (E) `replace_doc_defaults` writes no empty `w:rPr`/`w:pPr` inside `w:rPrDefault`/`w:pPrDefault`.
  Harness: a bare `w:vMerge` equals `w:vMerge w:val="continue"` and `w:shd` `fill="auto"` equals no fill (spellings, both
  dumps); the known difference `EMPTY_RUN` (upstream's run with an empty `w:t`, du1/du2 above) is applied to upstream's dump.
  `replace_run_with_page_field` refuses an anchor run that holds anything but `w:rPr` and `w:t` (`RunNotTextOnly`),
  and the refusal writes nothing (PR #969 round 1, M1; since #980 a `w:lastRenderedPageBreak` in it is
  dropped instead); ADR-0015 §7 has the note.
  Left: the two ragged-row refusals (done below). `fields__sequential-captions` is a known difference now (owner decision taken
  as recommended, PR #969): see `SEQ_FIELD_SHAPE` below.

- **Known difference `SEQ_FIELD_SHAPE` (PR #969).** docx 9.21.0 writes a `SEQ` field as a single run holding the
  begin, instruction, separate and end markers, with the identifier unquoted (`SEQ Figure`). Ours follows ADR-0015 §7
  (arguments are quoted with straight quotes) and D3e (one run per part), so it writes `SEQ "Figure"` in separate runs.
  Word and LibreOffice read both as the same field; our identifiers are letters, digits and `_` only, so the unquoted
  form is never ambiguous either. The harness joins the runs and unquotes the instruction of a `SEQ` field only, on
  both sides; every other field and every other instruction is compared as written. Not implemented: a single-run
  mode (it would add an exception to both rules and a second shape for the W2 scanner).

### M1 unit du13 (`Document.load`)

`await Document.load(bytes, options)` (§ 4): `bytes` is a `Uint8Array` or an `ArrayBuffer` (copied once, so a later change to the
caller's buffer changes neither the digest nor the base). It is installed by the entry that holds the Wasm module
(`hook.load`); `packages/docx/src/docxjs/index.mjs` alone has no reader and rejects. The compatibility table gains the
contracts `Document.load` (the twelve options of § 4) and `Document.load.styles` (`paragraphStyles`, `characterStyles`) and a
`staticMethods` entry (`Document: ["load"]`).

- **Options**: anything outside § 4 is `UNSUPPORTED_OPTION` with its path, before the base is read (`evenAndOddHeaderAndFooters`,
  `styles.default`, `externalStyles`, `externalNumbering`, `compatibility` and the rest). Document properties are written only
  when assigned (no "Un-named"; `null` and `""` are not assigned); `creator` and the others go to `props`, and Rust writes
  `dcterms:modified` = the plan's `created` only then, keeping `dcterms:created`.
- **Write gates** (`inspect` → `writeGate.errors`, read at `load`): `TrackRevisionsOn` → `TRACK_CHANGES_ON`,
  `DocumentProtected` → `DOCUMENT_PROTECTED`, `StaleFieldRisk` → `STALE_FIELDS` unless `features.updateFields` is true (then
  the plan's `settings.updateFields` makes Rust call `enable_update_fields_on_open` before any edit). The opt-in answers only
  the stale-field gate. The gate is ooxml-docx's `write_gates` (the style operation), so a plan that needs more than that can
  still be refused later with the same codes (Rust maps the kinds, as `buildError` does for the codes first raised here).
- **Plan fields** (version 1 stays): `styles.add[].builtin` (a built-in style the base lacks, added with
  `add_builtin_style`: no `w:customStyle`, latent names allowed); `styles.replace`, `styles.remove` and `styles.docDefaults`
  on a loaded base are refused (`UnsupportedInUnit`, `/styles/replace` and the like: styles of a loaded base are never
  replaced), and `builtin` on a blank base is `InvalidPlan`. `settings.evenAndOddHeaders` on a loaded base is refused
  (`UnsupportedInUnit`; not a load option). A section's `page` is now optional in the plan's own right: in a loaded document JS writes only
  what the caller gave (`loadPages`), and `Section::format` maps the rest to Keep. A given `width` or `height` takes its
  partner from the base's last section (`inspect`), else upstream's A4; `orientation` alone keeps the base's dimensions, the
  longer side first for `landscape`; a partial `margin` is completed from the base's seven values, else upstream's defaults. A base value outside
  the plan's ranges (`w:w="0"`, a `w:cols` without `w:equalWidth`) is therefore never copied: a load with no section settings
  succeeds (PR #857 review n2), and tables and images are measured against the given page, else the previous section's,
  else the base's when it is in range, else A4.
- **Sections** (`section_tail`, `finish_sections`): a loaded base always takes the section path, so the appended content is
  always a new section (a break of type `nextPage` before it; `type` given replaces it). The base's last section moves into
  a break at the end of the base: after its last paragraph when that is a body paragraph that ends no section, else after
  one empty paragraph written in front of the appended content (the base ends, before its `w:sectPr`, in anything but a paragraph: a table, a block content control, `w:altChunk`,
  `mc:AlternateContent`; or in a paragraph that already ends a section, holds a complex field or carries a tracked
  paragraph mark or `w:pPrChange`; or has no paragraph). Which of the two applies is asked of ooxml-docx itself
  (`Document::body_ends_in_paragraph`, then `insert_section_break` on a scratch copy of the base with one paragraph appended; `UnsupportedContext`,
  `AlreadySectionEnd`, `InsideField`, `InsideRevision` and `TrackedPropertyChange` mean "carrier"), so a later change in its rules cannot drift. Range markers (`w:` bookmark, comment, permission, move and `customXml` range starts and ends) and `w:proofErr` after the
  last paragraph are ignored in that decision, matched by the `w:` namespace as well as the local name (a same-named element
  of another namespace is content and forces a carrier); they stay after the break, in front of the appended content (#981).
  `settings.updateFields` does not change where a tracked or protected base is refused: `TrackRevisionsOn` and `DocumentProtected`
  are `/base` with or without it (#981 n3). The carrier check parses the base a second time (`Document` is not `Clone`); left as is (#981 n2). A base with no body-level `w:sectPr` is
  refused, whatever the plan sets (`NO_SECTION_PROPERTIES`, `/base`; this replaces the m1 behaviour of PR #846 for a
  loaded base). Restarts, `w:titlePg`, footnote numbering and the header and footer references follow
  `insert_section_break` (§ 4 rule 3 as written). An appended section that ends in a table, has no children or (the last one)
  holds no paragraph gets one empty paragraph. `even` headers and footers are refused (`EVEN_HEADERS_OFF`,
  `/sections/N/headers/even`) unless the base has `w:evenAndOddHeaders`; a kind given creates a new part and reference in the
  appended section, and the base's section keeps its own.
- **Styles** (`resolveLoadStyles`, at load): upstream's own ids (`Heading1`–`Heading6`, `Title`, `ListParagraph`, `Strong`,
  `Caption`, `Bibliography`, the note and TOC ids) resolve by Word's built-in name; a name matching several styles, or a
  style of the wrong type, is `STYLE_AMBIGUOUS`; any other id resolves by id and is left to Rust when the base lacks it
  (`UnknownStyle` at the paragraph). A built-in the base lacks (absent or latent only) is added with upstream's definition
  (`builtins`), `basedOn`/`next`/`link` resolved by name in the base and omitted when they do not resolve; under a fresh id
  (`Heading11`) when upstream's id is taken by a style of another name, and the references follow. A definition error in such a style is reported at `styles.default.<id>`, a path a load caller cannot set.
  Upstream's own definitions are valid, but a base can still cause one: for example, two base styles whose names differ only
  in case (a paragraph "Normal" and a character "normal") make `basedOn` ambiguous, giving `STYLE_AMBIGUOUS` at
  `Document.load.styles.default.Heading1.basedOn`. It is a refusal, so nothing is written (#981 n4, #1019 m1:
  documented, not re-pathed). The caller's
  `paragraphStyles`/`characterStyles` are added (`w:customStyle`); a style whose id or name (ignoring case) the base has is
  `STYLE_EXISTS` (JS and, as a second line, Rust); `basedOn`/`next`/`link` resolve the same way and an unresolved one is
  `UNKNOWN_STYLE`; a caller style with an upstream built-in id stands for that id. The hyperlink, note-reference and TOC
  styles of the base are found by name by ooxml-docx (du10, du11, du12), unchanged.
- **Ids**: numbering, notes and bookmarks start above the base's (du6, du10, du11); a bookmark name the base has is
  `BOOKMARK_EXISTS`. The default bullet list is requested only when a paragraph uses `bullet`.
- **Known differences**: `titlePage: false` writes `<w:titlePg w:val="0"/>` (ooxml-docx's explicit off) instead of removing the
  element; Word reads both as off. A TOC in a loaded document is written empty (§ 1b); its fields need `updateFields` in a base
  that has fields.
- **Tests**: `crates/ooxml-docx-wasm/tests/load.rs` (gates, each section-append shape, restarts, header kinds, the Japanese
  base, style refusals, ids, properties, span diff, out-of-range base), `packages/docx/test/docxjs-load.test.mjs` (options,
  gates, style resolution, section fields) and `docxjs-load-e2e.test.mjs` (the real Wasm, python-docx read-back, the
  refusals with the base unchanged). The Word-made fixture and "Word opens without repair" (c) are owner work.

- **Ragged table rows accepted (2027-01-01; recommended option taken while the owner was away, then confirmed as an owner decision the same day: match upstream, short rows stay short, no `gridAfter` padding).** Rows of a table
  may have different cell counts (grid spans included). docx 9.21.0 writes each row's cells as given and takes the grid
  from the widest row (`countGridColumns`, `column-widths.ts`); a short row is not padded. `table()` in `normalize.mjs`
  now checks each row against `columnWidths` when given and otherwise only against 16384; `grid()` and the byte estimate
  use the widest row. `TableSpec::validate` (ooxml-docx) refuses only a row wider than the grid (`InconsistentGrid`,
  `Err` writes nothing); the wasm `check_restarts` runs for every row that fits the grid. Still refused: a row wider than
  explicit `columnWidths`, and a vertical-merge carry that lands past the end of its row. The table the demos write reads
  back for viewing; editing it later with the ooxml-docx table API can still report `InconsistentGrid` because that
  reader expects full rows (no `gridAfter`), which is unchanged (ADR-0011 has the note: `insert_rows`, `delete_rows`,
  `insert_column`, `delete_column` and `merge_cells` refuse such a table with `InconsistentGrid`, writing nothing). Known difference `TRAILING_EMPTY_PARAGRAPH` now also covers
  a header or footer that ends in a table (one empty paragraph after it; `withoutExtraStoryParagraphs` in the harness).
  Two refusals stay where upstream writes something else: a vertical-merge carry that would continue past the end of a
  short next row (upstream puts the continuation in the last cell of that row, `columnIndexToRootIndex`, table-row.ts)
  and a row wider than explicit `columnWidths` (upstream writes it as given). Both are `INVALID_VALUE` at
  `rows[i].children`; no demo needs them. du13 (`Document.load`, PR #978) is merged.
  Score (regenerated scoreboard): M1 43 of 43 demos pass; all demos 46 of 182.

- **TOC `cachedEntries[].href` accepts a leading `_` (2027-01-01, #935; owner asleep, recommended option taken: match upstream).**
  Word's TOC links point to `_Toc…` bookmarks and docx 9.21.0's own tests use them, so copying an existing TOC into
  `cachedEntries` must work. `insert_table_of_contents` (ooxml-docx) and `normalize.mjs` now accept
  `^[\p{L}_][\p{L}\p{N}_]{0,39}$` for a hyperlinked entry's href (the Rust check uses `char::is_alphabetic` /
  `is_alphanumeric`, slightly wider than `\p{L}`/`\p{N}`; JS is the stricter side); the target bookmark is still not required to exist.
  `add_bookmark` and every other bookmark name keep the ADR-0011 rule (letter first). Still refused with `INVALID_VALUE`,
  output byte-identical: empty, a digit first, a space or punctuation, longer than 40 characters.
- **Colour case (#965, owner away, recommended option taken).** Upstream docx 9.21.0 `hexColorValue` strips one leading `#`
  and writes the digits as given; it never changes case. Ours upper-cased (`ff0000` became `FF0000`) because
  `docx::Color::Rgb(u8, u8, u8)` lost the text. Now `docx::Color::Hex(HexColor)` keeps the six digits
  as given; `HexColor` has a private field and `Color::hex(&str) -> Option<Color>` is the only constructor, so an invalid value
  cannot exist (review M1/M2), and the wasm plan converter uses it for every colour (run `color`, `bdr`, `shd` `color`/`fill`, `pBdr`,
  table, row and cell borders and shading, docDefaults and style `rPr`). `Color::Rgb` still writes upper case for Rust
  callers. The no-op test for an equal existing run colour stays case-insensitive. The scoreboard comparison stays
  case-insensitive; M1 is unchanged (41 of 43).
  API note (m1): `Color` gains a variant and becomes `#[non_exhaustive]` (nothing in the workspace matches on it). Equality
  compares the representation: `Hex("ff0000")`, `Hex("FF0000")` and `Rgb(255,0,0)` are unequal; no code depends on colour
  equality, and the existing-colour no-op check is case-insensitive.

### Wider dump (#966, 2027-01-01)

- A numbering level is dumped whole (`numbering.lvl` = all children of `w:lvl`: `lvlJc`, `suff`, `isLgl`, `pPr`, `rPr`, ...),
  replacing the separate `pPr`/`rPr` keys. `w:tblStyle` of tables in headers, footers and notes now reaches
  `styles_used` (the dump context collects it from every table it meets). `classify.py` `check_usage_table` fails when a
  contract class or nested key named in `USAGE_OUTSIDE_CONTRACT` is missing.
- 15 goldens were made again in the S1 sandbox (`node:26-slim` digest `sha256:a74d6378…`, `--network none`, `--read-only`,
  source read-only, tsx 4.23.16); they differ only by the added level keys. M1 stays 43 of 43 (all demos 46 of 182): no
  demo hid a difference.
- Limits (review round 1, m1/n1): `styles_used` takes table styles only from tables the dump walks (body, cells,
  headers, footers, notes); tables in text boxes, in `w:customXml` or named only in `w:tblPrChange` are not seen (no
  current golden has one). Attributes of `w:lvl` (`tentative`, `tplc`) are not dumped: docx 9.21.0 writes
  `tentative="1"` only on its default bullet list, we write the same, it is a Word UI hint, and neither side writes `tplc`.

### Links across the body and the notes (#959, 2027-01-01)

- Upstream docx 9.21.0 does not check a bookmark name at all (`InternalHyperlink` and `PageReference` just write the
  name), so a link to a bookmark inside a footnote or endnote is valid there. Here a body link to a bookmark that is not in
  the body (so one in a note) makes the notes' paragraphs and items go in before the deferred items are resolved
  (`resolve_later`: `write_notes` returns its deferred items, `apply_later` gets the body's and the notes' in one list). Then a body link or PAGEREF to a
  bookmark in a note, a note link to a body bookmark, and a link from one note to another all resolve; the unknown-name
  check (`UnknownBookmark`, at the link, no bytes) runs over every story's names.
- n1: a name used in two stories is `BookmarkExists` at the later copy in document order: body, then footnotes, then
  endnotes (the body is now prepared before the notes). A name the base has is still refused at the plan's copy.
  Consequently body refusals are reported before note refusals (for example an invalid TOC `fill` before a duplicate
  name in two notes); which error wins when several exist is unspecified (see docxjs.d.ts).
- A deferred link or field in a note keeps the du11 restrictions (no page field, no note reference in a note). Plans
  without a body link that reaches into a note keep main's order (body items, TOCs, then the notes), so their bytes are
  unchanged, including the `w:id` of a TOC's `_Toc` bookmarks versus a note's bookmarks (tested). In a plan with such a
  link the notes go first, so a `fromHeadings` TOC's bookmark ids follow the note's. The batch (#942/#993) and the
  one-by-one path give the same bytes (tested).
