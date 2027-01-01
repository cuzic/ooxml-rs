# ADR-0037 — A PptxGenJS-compatible JavaScript API over ooxml-pptx

- Status: **Accepted** (owner decision 2026-12-26; draft 6, see [Post-acceptance notes](#post-acceptance-notes))
- Review: [round 1](0037-opus-review-round1.md) found seven Majors; draft 2 addresses them and the Minors. [Round 2](0037-opus-review-round2.md) found one Major; draft 3 addresses it and the Minors. [Round 3](0037-opus-review-round3.md) found one Major; draft 4 addresses it. [Round 4](0037-opus-review-round4.md) found one Major and three Minors; draft 5 addresses them. [Round 5](0037-opus-review-round5.md) converged with three Minors; draft 6 addresses them (§ "Revision history").
- Date: 2026-12-26
- Repository baseline: `6b357f59`
- Owner decisions of 2026-12-26 are recorded in § "Owner decisions"; the owner answered Q1–Q8 on 2026-12-26 (§ "Open questions", § "Post-acceptance notes").
- Tracks [#676](https://github.com/cuzic/ooxml-rs/issues/676) (G9 is decided here; G1–G8 are the Rust work this ADR builds on)
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (locality), [ADR-0012](0012-pptx-phase2-slides-and-shapes.md) (slide and shape creation), [ADR-0016](0016-pptx-phase3-formatting-and-links.md) (formatting), [ADR-0021](0021-xlsx-browser-js-compatibility.md) (the compatibility-API precedent this ADR follows), [ADR-0028](0028-pptx-template-fill-wasm.md) (`ooxml-pptx-wasm`, `@ooxml-rs/pptx`), [ADR-0035](0035-pptx-slide-size.md) (slide size), [ADR-0036](0036-pptx-layout-creation.md) (layout creation)
- Spike: `spikes/0037-pptxgenjs/` (S1a run in #693, S1b in #724; results in § "Spike S1b results (note)", see the note "Criterion 1: S1 ran")

## Revision history

Draft 2 addresses the [round 1 review](0037-opus-review-round1.md):

- **M1** `"%"` resolves against the layout held by the slide since its `addSlide` call (layout
  definitions: since `defineSlideMaster`), not the layout current at the add call. Option table,
  §2 and acceptance criterion 2 corrected.
- **M2** Table coordinates go through the ordinary 100 threshold first; the 20 test applies to
  that result (and to the inch-floored default width). Option table and criterion 2 corrected.
- **M3** §4b: section rules that keep ADR-0012 §5's invariant. On a loaded deck only new sections
  appended at the end are allowed; adding to an existing section other than the last, and name
  collisions (`Default-N` included), are refused. On blank decks, call orders that would break the
  invariant are refused; upstream writes an inconsistent deck there, listed as a known difference.
- **M4** §4: after `load`, only explicitly assigned presentation settings enter the plan; no
  PptxGenJS defaults. A `pres.layout` different from the deck's size and `theme` are refused; no
  size-changing extension. Q7 records this as the recommended answer. Criterion 7 checks docProps
  and theme are unchanged.
- **M5** §1: `inspect` returns the SHA-256 of the base; the plan carries it and `build` refuses a
  different base. Rust re-resolves every reference to the base (layouts, sections, placeholders,
  slide link targets). `hyperlink.slide` added to the plan sketch. Criterion 3 extended.
- **M6** The plan carries the creation time (UTC from JS `Date`); Rust passes it in `NewOptions`.
  Criterion 11: no `SystemTime::now()` on wasm32.
- **M7** § "Conformance": the score's denominator is every demo slide, refusals count as failures;
  slides are matched by a harness id per `addSlide` call; the demo setup is fixed; `DEFAULT`/`Blank`
  and the SVG fallback PNG are known differences; upstream-defect slides use committed,
  human-checked golden dumps.
- **m1** §6: `compression` and output types follow the source; deprecated `write('base64')` is
  accepted. **m2** Placeholders are addressed by type/idx; names work but several matches are
  refused. **m3** With several masters, a duplicated layout name is refused; an extension option
  names the layout part. **m4** §3 and §6 state the departures from ADR-0028 §7 and their reasons;
  no instance sharing with `./bundle`. **m5** M1's evidence adds our own demo-style fixtures, one
  case per contract option. **m6** Existing-layout indices refer to the deck before the plan is
  applied. **nit1** SVG with an external `href` is refused.

Draft 3 addresses the [round 2 review](0037-opus-review-round2.md):

- **M1** The demo setup is fixed per milestone (§ "Running a demo"). The M1 modules
  (`demo_text`, `demo_shape`, `demo_image`) use no `masterName`, so neither library runs
  `createMasterSlides` for them; M2 and later modules run it, and a setup refusal fails every slide
  of the module with the reason "setup refused". Setup APIs are recorded on every slide of the
  module. The slides in M1's score are listed.
- **m1** A refusal passes only when the slide's golden expects it with the same code; every other
  refusal is a failure. § "Running a demo" and acceptance criterion 5 now say the same.
- **m2** §4b: slides added before the first `addSection` join `Default Section` (#680); the
  difference from upstream is a known difference.
- **m3** Choosing the compression method per save is an M1 Rust prerequisite.
- **m4** §1 and §4: a loaded deck with no docProps assignment gets no docProps write, including
  `dcterms:modified`; criterion 7(c) requires a plan that adds nothing to build bytes identical to
  the base. Blank decks write the plan's `created` as created and modified.
- **m5** §2: SVG `url(...)` and `@import` in `<style>` elements and `style` attributes are
  refused as external references, and `data:` URLs are refused too.
- **nit1** The §2 table is separated from the following paragraph.

Draft 4 addresses the [round 3 review](0037-opus-review-round3.md):

- **M1** Every slide of the M1 demo modules starts with a one-row heading table, so no upstream
  demo slide could count for M1. Following the review's option (a), the **heading table** form of
  `addTable` (§ "Milestones", enumerated from the 13 calls in the three modules) moves to M1; every
  other table option stays M2 and is refused at the call in M1. § "Running a demo" now lists the
  slides in M1's score (10 slides) and why the other 3 are outside it, and § "Existing-deck tests"
  states how criterion 7 runs at M1. This changes the owner's milestone split slightly; Q8 asks
  for confirmation.

Draft 5 addresses the [round 4 review](0037-opus-review-round4.md):

- **M1** The heading table's frame follows the source: with a `colW` array and no `w`/`h`, the
  frame is 75 % of the slide's captured width by 914,400 EMU (`src/gen-xml.ts:109, 180`), not the
  default width and not the sum of the grid columns. Criterion 2 tests this case.
- **m1** A border `pt` that is not a number becomes the upstream default 1 pt, as upstream does
  (`src/gen-objects.ts:810`; the demos pass the string `"1"`). This is a stated exception to
  §5's no-fallback rule and is listed in the compatibility table.
- **m2** M1's `addImage` adds `objectName`, `rotate` and `shadow` (`none`, `outer`, `inner`; the
  same `a:effectLst` form as shapes), each checked against the upstream output, so the
  `demo_image` slides stay in M1's score (still 10 slides).
- **m3** The `colW` rule is written out: always inches (no 100 threshold); a one-item array means
  a stored total width `floor(colW[0] × n)` (corrected in the PR #889 round 1 note below); any
  other length mismatch is refused (upstream warns and drops `colW`), listed as a known difference.

Draft 6 addresses the [round 5 review](0037-opus-review-round5.md), which converged:

- **m1** `colW` follows `inch2Emu`: a value `> 100` is already EMU, anything else is inches
  (`src/gen-utils.ts:77`), a different boundary from the `≥ 100` of `getSmartParseNumber`.
  Criterion 2 tests `100` and `150`.
- **m2** The shadow contract states upstream's substitutions: an explicit `0` (and any falsy
  value) for `blur`, `offset`, `angle` or `opacity` becomes the default, as upstream does, and is a
  stated exception to §5; out-of-range `angle`/`opacity` (upstream warns and substitutes) are
  refused; the colour is a 6-digit hex value only and scheme names are refused.
- **m3** The known-differences exclusion covers `cNvPr` ids, and names only of shapes whose name
  the caller did not set; an `objectName` is compared.
- The review's five "check in S1" items are listed in §8.

## Context

[PptxGenJS](https://github.com/gitbrent/PptxGenJS) is the most used JavaScript library for
generating PowerPoint files. It only creates new files: there is no API to read or edit an
existing deck (its source has no reader; § "Upstream comparison"). Applications that need to add
generated slides to a corporate template today either give up the template or post-process the
output with a second tool.

ooxml-pptx can open any deck and edit it losslessly (ADR-0001), and since ADR-0012 it can create
slides. #676 lists what it still lacks for PptxGenJS-style creation (images, shapes, body
properties, tables, backgrounds, slide numbers, slide size, layouts) and tracks that Rust work.
What remains is the JS layer: an API that PptxGenJS callers can adopt by changing an import, and
an evidence trail that it produces the same slides.

The ADR-0021 line did this for xlsx (SheetJS CE and ExcelJS) and the same principles apply: pin
one upstream release, keep the upstream calling conventions in JS, put OOXML decisions in Rust,
fail closed on anything not verified, and generate the compatibility table from the code.

### Owner decisions (2026-12-26)

1. **Target**: PptxGenJS **4.0.1**, pinned. For covered workflows migration is an import change
   only (the ADR-0021 goal).
2. **Differentiator**: open an existing `.pptx` and add slides with the PptxGenJS API, losslessly.
   Creating from blank is also supported.
3. **Pass criterion**: the python-pptx reading of our output means the same as that of
   PptxGenJS's output, and the LibreOffice renderings differ by no more than a threshold. Byte
   equality of the XML is not a goal. PptxGenJS's own defects (§ "Upstream comparison", output
   quirks) are not reproduced.
4. **Milestones**: M1 text, shapes, images, notes, slide settings, presentation settings; M2
   tables and `defineSlideMaster`; M3 charts and M4 media, each in its own ADR.
5. **Demos**: PptxGenJS's `demos/modules/demo_*.mjs` are vendored with MIT attribution and are
   the input of the compatibility tests.
6. **Execution**: implementation units go to herdr-cocla implement jobs (Codex or Muse); review
   and merge follow the usual process.

## Upstream comparison

References are to the PptxGenJS git tag `v4.0.1` (source files under `src/`, declarations in
`types/index.d.ts`). They were read, not run, except where stated.

### API structure

| Concern | PptxGenJS 4.0.1 |
|---|---|
| Entry | `export default PptxGenJS` (`types/index.d.ts:12`); callers write `import pptxgen from "pptxgenjs"; const pres = new pptxgen()` |
| Model | Mutable object model. `addSlide()` returns a `Slide`; `slide.addText/addShape/addImage/addTable/addChart/addMedia/addNotes` push records onto the slide; nothing is serialized until export (`src/pptxgen.ts:659-712`, `src/slide.ts`) |
| Presentation settings | `pres.layout` setter (`src/pptxgen.ts:119`), `defineLayout` (`:720-736`), `author/company/revision/subject/title` (defaults `PptxGenJS`, `:328-332`), `rtlMode`, `theme` |
| Layouts | `defineSlideMaster({ title, background, objects, slideNumber })` (`src/pptxgen.ts:742`) creates a *layout* under PptxGenJS's single fixed master; `addSlide({ masterName })` selects it |
| Sections | `addSection({ title })`, `addSlide({ sectionTitle })` (`src/pptxgen.ts:640-652, 693-710`) |
| Export | `write(props)` → `Promise<string \| ArrayBuffer \| Blob \| Buffer \| Uint8Array>` (`src/pptxgen.ts:585`); `writeFile({ fileName })` writes with `node:fs` on Node and triggers a download in browsers (`:602-631`); `stream()`. Default output without `outputType` is a `Blob` (`:558-560`) |
| Asynchrony | Only export is asynchronous. Image `path`s are fetched at export (Node `fs`/`https`, browser XHR; `src/gen-media.ts:54-102`) |

### Option interpretation (JS-side, no XML structure involved)

| Input | PptxGenJS rule | Source |
|---|---|---|
| `x y w h` | number `< 100` → inches × 914,400; `≥ 100` → already EMU; numeric string → number; `"NN%"` → share of the width/height of the layout **the slide captured at `addSlide`**; anything else → 0 | `src/gen-utils.ts:19-41`; the slide keeps `presLayout` from `addSlide` (`src/pptxgen.ts:679`, `src/slide.ts:63`) and text, shape and image coordinates are resolved at export against `slide._presLayout` (`src/gen-xml.ts:136-139`) |
| layout-definition objects | same rule against the size current at `defineSlideMaster` (`src/pptxgen.ts:750`); the constructor's `DEFAULT` layout and master keep the constructor's 16:9 (`src/pptxgen.ts:334-347, 369`) | |
| table `x y w h` | first the rule above (`< 100` inches, at add time against `slide._presLayout`, `src/slide.ts:231`, `src/gen-objects.ts:826-828, 901`); then a **result** `< 20` is treated as inches again; at write time the stored `x`/`y`/`w` go through `getSmartParseNumber` a third time, so a stored value `< 100` is inches once more (`src/gen-xml.ts:136-139`) and a result outside the coordinate range is refused. The second step matters for very small values and for the default width, `Math.floor(slideWidthInches − margins)` | `src/gen-objects.ts:899-910`, `src/gen-xml.ts:136-139` |
| line widths, shadow sizes, margins (pt) | × 12,700 | `src/gen-utils.ts:87-89` |
| font size, spacing (pt) | × 100 | `src/gen-xml.ts:866, 878, 965, 985` |
| rotation (degrees) | × 60,000, one `− 360` correction | `src/gen-utils.ts:97-99` |
| `transparency` 0–100 | `a:alpha val = (100 − t) × 1000` | `src/gen-utils.ts:197` |
| colour | 6-digit hex (leading `#` dropped, upper-cased) → `srgbClr`; `tx1 tx2 bg1 bg2 accent1–6` → `schemeClr`; anything else → **warning and `000000`** | `src/gen-utils.ts:136-159` |
| text `margin` array | index 0→`lIns`, 1→`rIns`, 2→`bIns`, 3→`tIns`, unlike the TRBL order in the declarations | `src/gen-xml.ts:397-400` |
| defaults | text colour `000000`, table font 12 pt, line colour `333333`, cell margin `[0.05, 0.1, 0.05, 0.1]` in | `src/core-enums.ts:16-32` |

### Lenient inputs

PptxGenJS warns and continues on many invalid inputs (34 `console.warn` calls in `src/`).
Examples: an unknown `masterName` silently selects the default layout (`src/pptxgen.ts:670-673`);
an unknown `sectionTitle` leaves the slide outside any section (`:695`); an invalid colour becomes
black (`src/gen-utils.ts:152`). A few inputs throw (e.g. `src/gen-objects.ts:507, 680, 748`).

### Output quirks

Not reproduced (owner decision 3). Each is excluded from the comparison through a
known-differences file (§ "Conformance").

- `shadow.type: 'inner'` on a shape writes `<a:innerShdw …>` closed by `</a:outerShdw>`, which is
  not well-formed XML (`src/gen-xml.ts:528-531`; the image path is correct).
- `a:rPr` children are written as `ln, solidFill, highlight, uFill, effectLst, latin…`
  (`src/gen-xml.ts:989-999`), against the schema order.
- Placeholder types `pic` and `tbl` lose their `p:ph@type` because enum keys and values are
  swapped (`src/core-enums.ts:744-751`, `src/gen-xml.ts:1361-1365`).
- `p:cNvPr@id` is derived from object order, table number and fixed values (`25` for the slide
  number), so ids repeat within a slide (`src/gen-xml.ts:175, 412, 559, 638, 705`).
- `[Content_Types].xml` gets one slide-master override per slide, naming parts that do not exist
  (`src/gen-xml.ts:1406-1408`); `jpg` is registered as `image/jpg` (`:1385`).
- One `a:pPr` per run inside a paragraph (`src/gen-xml.ts:1269-1299`), `baseline` written as
  `value × 50` (`:979`), image hyperlink targets not XML-escaped (`src/gen-objects.ts:515`).
- Sections are written per section while `p:sldIdLst` is in creation order
  (`src/gen-xml.ts:1816-1823`), so `addSection A; addSection B; addSlide({sectionTitle:'B'});
  addSlide({sectionTitle:'A'})` produces a section list whose concatenation differs from the
  slide order.
- A notes slide is written for every slide whether or not it has notes (`src/pptxgen.ts:533-534`);
  `slide.slideNumber` also writes a slide number into the master and the default layout
  (`src/slide.ts:146-150`, `src/pptxgen.ts:410-416`).

Output is not byte-reproducible upstream either: `core.xml` times and section UUIDs change on
every export (`src/gen-xml.ts:1820`).

## Decision

Provide a browser ESM entry `@ooxml-rs/pptx/pptxgenjs` whose default export is a `PptxGenJS`
class with the 4.0.1 calling conventions, plus one extension (`load`) for existing decks. JS owns
the object model, option interpretation and validation of option shapes. Rust owns validation of
values against OOXML, all package changes, and serialization.

```js
import pptxgen from '@ooxml-rs/pptx/pptxgenjs';   // was: from 'pptxgenjs'

const pres = new pptxgen();
pres.layout = 'LAYOUT_WIDE';
const slide = pres.addSlide();
slide.addText('Hello', { x: 1, y: 1, w: 4, h: 1, fontSize: 24, color: '0088CC' });
const bytes = await pres.write({ outputType: 'uint8array' });
```

```js
// Extension: add slides to an existing deck (Q1: static `load`).
const pres = await pptxgen.load(templateBytes);
pres.addSlide({ masterName: 'Title and Content' })
    .addText('Added', { placeholder: { type: 'body' } });   // extension form, §4 (m2)
const bytes = await pres.write({ outputType: 'uint8array' });
```

### 1. Record in JS, build once in Rust

As in PptxGenJS, `add*` calls only record. `write()` (and `writeFile()`, `stream()`) turns the
records into one normalized **deck plan** and makes one Wasm call:

```ts
build(base: Uint8Array | null, plan: DeckPlan): Uint8Array   // Wasm
```

`base` is `null` for a blank deck and the loaded bytes otherwise. Rust opens a private
`Presentation` (from `base`, or `Presentation::new_with` at the plan's slide size, ADR-0035 §1),
applies the plan through ooxml-pptx's public API, and returns the serialized package. Nothing
outlives the call: on any `Err` no bytes are returned and the caller's `base` is untouched (Wasm
receives a copy), so `Err ⇒ byte-identical` holds by construction, as in ADR-0028 §6.

**Creation time (M6).** The plan carries `created`, the UTC time of the `write()` call taken from
JS `Date` (ISO 8601, second precision). For a blank deck Rust passes it explicitly as
`NewOptions.created`; `NewOptions::default()` calls `SystemTime::now()`
(`crates/ooxml-pptx/src/new_deck.rs:29`), which panics on `wasm32-unknown-unknown`, so the Wasm
crate never uses that default. A blank deck gets the plan's `created` as both `dcterms:created`
and `dcterms:modified`. A loaded deck's docProps are written only when the caller assigned a
docProps field (§4, m4); then `dcterms:modified` becomes `created`. With no assignment, neither
`core.xml` nor `app.xml` is rewritten for properties, and `dcterms:modified` keeps its value.

`load` additionally needs facts about the deck before any `add*` call: the slide size (for `"%"`
coordinates and the table default width), layout names and their placeholders (for `masterName`
and `placeholder`), and existing section names. A second, read-only function provides them:

```ts
inspect(bytes: Uint8Array): DeckInfo
// { sha256, slideSize, slideCount,
//   masters: [{ part, layouts: [{ part, name, placeholders: [{ name, type, idx }] }] }],
//   sections: [{ name, slideCount }] }
```

The Wasm surface for this entry is these two functions. This deviates from "one function only"
because every alternative either moves deck reading into JS or defers deck-dependent errors to
`write()` (§ "Alternatives").

**Base fingerprint and references (M5).** `load` copies the caller's bytes, so later changes to
the caller's buffer do not reach the build. `inspect` returns the SHA-256 of the bytes; the plan
carries it as `base.sha256`, and `build` refuses (`BaseMismatch`) when the `base` it receives has a
different hash, or when a plan with a fingerprint gets `null` and vice versa. Even with a matching
fingerprint Rust does not trust the plan's references: it re-resolves each one against the opened
base and refuses a mismatch (§2). Every index into existing content (masters, layouts, sections,
placeholders) refers to the deck **before** the plan is applied (m6); new layouts and sections are
referenced by their position in the plan's own lists.

#### Plan sketch (version 1)

All lengths are EMU integers, font sizes hundredths of a point, angles 60,000ths of a degree,
alpha 1,000ths of a percent. Colours are normalized. The plan is plain JSON except `media`, an
array of `Uint8Array` referenced by index; how it crosses the boundary (serde-wasm-bindgen or JSON
text plus a byte array) is decided by S1's measurements.

```jsonc
{
  "version": 1,
  "base": { "sha256": "…" },                                // null for a blank deck (M5)
  "created": "2026-12-26T09:30:00Z",                        // UTC from JS Date (M6)
  "presentation": {                                         // loaded deck: only explicit assignments (M4)
    "slideSize": { "cx": 9144000, "cy": 5143500 },          // null = keep (loaded deck) or default
    "rtl": false,
    "props": { "title": "…", "subject": "…", "author": "…", "company": "…", "revision": "1" },
    "themeFonts": { "major": "Arial", "minor": "Arial" }      // null = unchanged; always null after load
  },
  "layouts": [                                                // defineSlideMaster, ADR-0036
    { "name": "MASTER_A", "background": { "solid": { "rgb": "F1F1F1" } },
      "placeholders": [ { "name": "body", "kind": "body", "rect": { "x": 0, "y": 0, "cx": 1, "cy": 1 }, "prompt": "…" } ],
      "objects": [ /* same object shapes as slides */ ], "slideNumber": null }
  ],
  "sections": [ { "title": "Intro" } ],                      // new sections, appended after existing ones (§4b)
  "slides": [
    { "layout": { "defined": 0 } /* or { "existing": { "master": 0, "layout": 3, "name": "Title and Content", "part": "/ppt/slideLayouts/slideLayout2.xml" } } */,
      "section": { "new": 0 } /* or { "existing": 2, "name": "Appendix" } or null */,
      "hidden": false,
      "background": { "image": { "media": 0 } },
      "slideNumber": { "rect": { … }, "run": { … } },
      "notes": "Speaker notes",
      "objects": [
        { "kind": "shape", "name": "Text 1", "rect": { … }, "rot": 0, "flipH": false, "flipV": false,
          "geometry": { "preset": "roundRect", "adj": [ ["adj", 16667] ] },
          "fill": { "solid": { "rgb": "0088CC", "alpha": 50000 } }, "line": { "w": 12700, "solid": { "scheme": "accent1" }, "dash": "dash" },
          "shadow": { "outer": { … } }, "link": { "url": "https://…", "tooltip": "…" },
          // or "link": { "slide": 4 }: 1-based position in the final deck (existing + new slides), checked by Rust
          "placeholder": null /* or { "type": "body", "idx": 1 } of the slide's layout */, "textBox": false,
          "body": { "anchor": "ctr", "insets": [91440, 45720, 91440, 45720], "wrap": "square", "vert": "horz", "autofit": "none" },
          "paragraphs": [ { "align": "l", "level": 0, "bullet": { "char": "•" }, "spaceBefore": null,
                            "runs": [ { "text": "Hello", "sz": 2400, "b": true, "color": { "rgb": "0088CC" }, "font": "Arial" } ] } ] },
        { "kind": "picture", "rect": { … }, "media": 1, "svgFallback": null, "crop": null, "altText": "…" }
      ] }
  ]
}
```

The JSON Schema of the plan lives with the Rust types and is generated from them; a JS unit test
checks the normalizer's output against it.

### 2. PptxGenJS semantics in JS, OOXML validity in Rust

The JS normalizer reproduces the option interpretation in the table above, each rule implemented
next to a comment citing the PptxGenJS `file:line` it follows, and each with unit tests (the
100 inch/EMU boundary; for tables the same boundary followed by the 20 test on its result and the
inch-floored default width; `"%"` against the layout **the slide captured at `addSlide`**, or the
size at `defineSlideMaster` for layout objects; colour normalization, transparency, the margin
index order). Each slide record keeps the slide size it captured, so a later `pres.layout`
assignment does not change how its coordinates resolve. Where code is ported closely rather than
re-derived, the file carries the PptxGenJS MIT notice.

Rust treats the plan as untrusted input. Before applying anything it checks: the version; every
enum value; numeric ranges (`ST_Coordinate`, `ST_PositiveCoordinate`, `ST_SlideSizeCoordinate`,
font size 100–400,000, alpha 0–100,000, angles); XML-legal characters in strings; index
references (media, plan layouts, plan sections) in range; media bytes by magic number (PNG, JPEG,
GIF; SVG as described below); and size limits on the plan and on each media item (limits set
in S1).

An SVG must be well-formed XML with an `svg` root and no DTD, and must not refer to anything
outside itself, so the file never makes a viewer fetch a URL (round 1 nit1, round 2 m5). Refused:
an `href` or `xlink:href` other than a same-document `#fragment`; in a `<style>` element or a
`style` attribute, any `@import` and any `url(...)` whose target is not a `#fragment`. `data:`
URLs are refused as well (they could embed further SVG or HTML that would need the same checks);
an image that needs an embedded raster is refused rather than inspected.

It then checks the plan against the base (M5), refusing with the plan path:

| Reference | Check against the opened base |
|---|---|
| `base.sha256` | equals the SHA-256 of `base` (`BaseMismatch`) |
| `layout.existing` | `master`/`layout` indices exist and the layout there has the given `name` and `part` (`LayoutMismatch`) |
| `section.existing` | the index exists and has the given `name`, and it is the last existing section (§4b, `SectionMismatch`) |
| `placeholder` | the slide's layout has exactly one placeholder with that `type`/`idx` (`PlaceholderNotFound`, `PlaceholderAmbiguous`) |
| `link.slide` | 1 ≤ N ≤ existing slides + plan slides (`LinkSlideNotFound`) |

Then it applies the plan with ooxml-pptx's public creation API. Refusals the
API returns while applying (registry refusals, ADR-0036's `LayoutIdsExhausted`, …) abort the
build with the same error shape.

### 3. Placement (G9): only the public API of `ooxml-pptx`

The compatibility layer lives in `crates/ooxml-pptx-wasm` (plan types, validation, application)
and `packages/pptx` (the new entry). It uses only `ooxml-pptx`'s public API. `from_package` and
other crate internals stay closed. Each operation the plan needs and the API lacks is added to
`ooxml-pptx` as a public API with its own tests and refusals, under the #676 tracking issue, and
works the same in Rust callers. The Rust plan code is ordinary Rust and is tested natively with
`cargo test -p ooxml-pptx-wasm`.

This departs from ADR-0028 §7, where the Wasm crate is a thin shell and the logic lives in
`ooxml_pptx::template` (m4). The template's analysis and schema are format features that Rust and
Python callers use too; the deck plan is shaped by one JS library's API (§ "Alternatives"), so it
stays out of `ooxml-pptx`. The Rust operations it calls are still public `ooxml-pptx` APIs.

Mapping of plan elements to the API (existing or tracked in #676):

| Plan element | ooxml-pptx API |
|---|---|
| blank deck, slide size | `Presentation::new_with(NewOptions { slide_size })` (ADR-0035 §1) |
| `pres.layout` after `load` | nothing: equal size is a no-op, a different size is refused (§4, M4) |
| docProps, `rtl` | #683 (G5a); after `load` only explicitly assigned values |
| theme fonts (blank deck only) | `master_theme_mut(0)` → `set_major_font` / `set_minor_font` |
| slide | `add_slide(&layout, None)` |
| shape, text | `add_shape` (#678), `add_text_box`, body properties (#679), paragraph and run formatting (ADR-0016), links (`set_link`, `set_action`) |
| picture | `add_picture` (#677; SVG and crop under G1b) |
| notes | `notes_mut_or_create(i).body_mut()` |
| background, hidden, sections | #680 (G6) |
| slide number | `add_slide_number` (#681; ADR-0012 Q5 stays the default for `add_slide`) |
| table (heading form in M1, the rest in M2) | `add_table` (#682); M1 needs only the subset below |
| `defineSlideMaster` (M2) | `add_layout(master 0, name)` + `layout_mut` (ADR-0036) |

### 4. Existing decks: the `load` extension

`load` is not a PptxGenJS API. It is excluded from the import-only migration claim and from the
compatibility score and is tested separately (§ "Conformance").

- `load(bytes)` copies the bytes, calls `inspect` and keeps both; `write()` passes the copy as
  `base`. Existing slides are never touched; new slides are appended in call order.
- **Presentation settings (M4).** An instance made by `load` starts with no presentation
  settings: PptxGenJS's constructor defaults (`author`/`company` `PptxGenJS`, `title`/`subject`
  `PptxGenJS Presentation`, `revision` `1`, `src/pptxgen.ts:328-332`) are not applied, and only
  properties the caller assigns after `load` enter the plan. So `load` → `write` leaves docProps
  as they were (apart from the counts ADR-0012 §7 keeps current when slides are added), including
  `dcterms:modified` (m4). A build whose plan adds nothing returns bytes identical to the base.
  - `pres.layout` or `defineLayout` with the deck's current size is accepted and changes nothing.
    A different size is refused at the assignment (`INVALID_VALUE`): ADR-0035 §2 would change
    `p:sldSz` and leave every existing object where it was, which boilerplate such as the demos'
    `pptx.layout = "LAYOUT_WIDE"` (`demos/modules/demos.mjs:45`) would trigger by accident. There
    is no size-changing extension; adding one is a separate owner decision if a caller needs it
    (Q7, decided).
  - `pres.theme` is refused: it would restyle every existing slide through the shared theme.
  - `rtlMode` and the docProps fields are written only when assigned.
- **Layouts.** `addSlide({ masterName })` resolves first to layouts defined in this session, then
  to the deck's layouts by `p:cSld@name`. No match is refused (`NOT_FOUND`). Several matches —
  typical when several masters each have a `Title Slide` — are refused (`AMBIGUOUS`, m3); the
  extension option `addSlide({ layoutPart: '/ppt/slideLayouts/slideLayout7.xml' })` names the
  layout part exactly (part names come from `inspect`). `addSlide()` with no `masterName` on a
  loaded deck uses the first master's layout with `type="blank"`; when that master has none or
  several, the call is refused (`NOT_FOUND` / `AMBIGUOUS`) (Q2, decided).
- **Placeholders (m2).** The extension form `addText(…, { placeholder: { type, idx } })` selects the
  chosen layout's placeholder by `p:ph@type` and/or `@idx` (`type` alone is enough when it is
  unique, e.g. `title`). The upstream string form `placeholder: name` also works and matches the
  placeholder's shape name (`p:cNvPr@name`, as PptxGenJS does for its own layouts), but PowerPoint
  names such as `Content Placeholder 2` vary by locale and need not be unique, so a name matching
  several placeholders is refused (`AMBIGUOUS`). The text fills the slide placeholder `add_slide`
  cloned for it.
- `defineSlideMaster` adds a layout under the deck's first master (ADR-0036). A title equal to an
  existing layout name in any master is refused, so `masterName` stays unambiguous.
- Locality: every part the plan does not need to touch is byte-identical (ADR-0001 T1/T2). The
  parts a build may touch are `presentation.xml` and its relationships, `[Content_Types].xml`,
  `docProps/app.xml` (counts, and assigned fields), `docProps/core.xml` (assigned fields only), the
  first master and its relationships (new layouts), and new parts. The theme is never touched
  after `load`.

On a blank deck `addSlide()` without `masterName` uses the built-in template's Blank layout
(ADR-0012 §8; `layouts()[6]`), the closest equivalent of PptxGenJS's `DEFAULT` layout. Blank decks
apply PptxGenJS's constructor defaults as upstream does.

### 4b. Sections (M3)

ADR-0012 §5's invariant holds for every output: concatenating the sections' `p14:sldId` lists
gives `p:sldIdLst`. New slides are appended to `p:sldIdLst` in call order and are never
reordered, so a new slide can only join the **last** section at the time it is added.

- **Loaded deck.** `addSection` appends a new section after all existing ones; `order` (which
  splices into the list, `src/pptxgen.ts:650`) is refused when it would place the section before
  an existing one; its index counts the existing sections too. `addSlide({ sectionTitle })` is
  accepted for the last section (existing or new) and refused for any other
  (`SECTION_ORDER`). A section title equal to an existing section name is refused, and so is a
  `Default-N` section that upstream would create for a slide without `sectionTitle`
  (`src/pptxgen.ts:697-710`) when that name is taken. A slide without `sectionTitle` on a deck
  with sections joins the last section if it is a `Default-N` created in this session, otherwise
  a new `Default-N` (upstream's rule); on a deck without sections it gets no section.
- **Blank deck.** The same rule: a call that would add a slide to a section other than the last
  is refused at the call. Upstream accepts these call orders and writes a deck that breaks the
  invariant (§ "Upstream comparison"); the compatibility table lists them as a known difference.
- **Slides before the first section (m2).** When the first `addSection` happens while the deck
  (blank, or loaded without sections) already has slides, those slides are put in a section named
  `Default Section` ahead of the new one, as #680's `add_section` does, so the invariant holds.
  Upstream leaves them outside every section (`src/pptxgen.ts:693-710` does nothing while there
  are no sections), so its section list differs from ours; this is a known difference in the
  compatibility table and in `known-differences.json`.

### 5. Fail closed, at the add call

An option that is not supported, or a value PptxGenJS would only warn about, is refused when the
`add*` call (or property assignment) happens, with a contextual error. Nothing is silently
ignored and no fallback (black for an invalid colour, the default layout for an unknown
`masterName`) is applied. Errors that need the deck (an unknown `masterName` on a loaded deck) are
also raised at the call, thanks to `inspect`. What can only fail in Rust or on I/O (an image
`path` that cannot be fetched, media bytes that are not an image, a registry refusal) rejects the
`write()` Promise; the recorded model is unchanged, so the caller can fix and retry.

```ts
class PptxGenJSCompatError extends Error {
  code: 'UNSUPPORTED_API' | 'UNSUPPORTED_OPTION' | 'INVALID_VALUE' | 'NOT_FOUND'
      | 'AMBIGUOUS' | 'SECTION_ORDER'                                           // JS-side
      | 'MEDIA_FETCH' | 'BUILD';                                                  // write()
  api?: string;      // 'slide.addShape'
  option?: string;   // 'shadow.type'
  value?: unknown;   // 'inner' (truncated for display)
  path?: string;     // plan JSON Pointer, for BUILD: '/slides/2/objects/0/rect/cx'
  rustCode?: string; // for BUILD: the Rust error kind, e.g. 'ValueOutOfRange'
}
```

Which options each API accepts is declared in one option-contract module
(`packages/pptx/pptxgenjs-option-contracts.mjs`, following `packages/xlsx/*-option-contracts.mjs`).
The normalizer rejects every key not in the contract. The compatibility table (API and option →
supported, refused, intended difference, milestone) is generated from the contract and
`types/index.d.ts` of 4.0.1 by `packages/pptx/generate-compat-table.mjs`, modelled on
`packages/xlsx/generate-compat-table.mjs`, with a `--check` mode in CI.

### 6. Initialization and asynchrony

The entry initializes Wasm during ESM evaluation with top-level await, one instance per realm,
shared with `./template` when both are imported (ADR-0021 § "Tree shaking"). Constructors,
`addSlide`, `add*` and setters stay synchronous, as upstream. `write`, `writeFile` and `stream`
return Promises, as upstream. `load` returns a Promise (it may need to read a `Blob`). Supported
browsers and bundlers are those S1 shows to work.

This departs from ADR-0028 §7, whose `./template` entry initializes on first use (m4). A
PptxGenJS caller's `addSlide`/`add*` calls are synchronous and `inspect` must run before them, so
initialization cannot wait for the first asynchronous call; ADR-0021 chose top-level await for the
same reason. `./template` keeps its lazy initialization; when both entries are imported they share
the instance, created by whichever runs first. `./bundle` (Wasm inlined as base64) has its own
instance and shares nothing with this entry.

Output types follow the source of `write()` (m1):

- `outputType` in `arraybuffer`, `base64`, `binarystring`, `blob`, `nodebuffer` (Node only),
  `uint8array`, `STREAM`; without `outputType` the result is a `Blob` (`src/pptxgen.ts:558-560`).
- The deprecated string argument `write('base64')` is accepted as `outputType`
  (`src/pptxgen.ts:587`).
- `compression: true` takes effect only for the default `Blob` output and for `STREAM`; with an
  explicit `outputType` upstream passes no compression option (`src/pptxgen.ts:553-557`) and the
  parts are stored. Ours follows that rule for the parts the build writes; parts copied from a
  loaded deck keep their compression (as ADR-0021's ZIP-compression note does for xlsx). Choosing
  the method per save in ooxml-pptx is a Rust prerequisite (guess: the xlsx option can be reused).

### 7. Compatibility harness

Described in § "Conformance". Semantic comparison runs on every PR in CI; rendering comparison
needs LibreOffice and runs in a separate job or by hand; PowerPoint is checked at milestones.

### 8. Numbers come from spike S1

This ADR fixes no threshold, size or support matrix. Spike S1 (`spikes/0037-pptxgenjs/`)
measures them before M1's first implementation unit merges, and its results are added to this
ADR as a note:

- the pixel-difference metric and threshold (from the noise between repeated LibreOffice renders
  of the same file, and between PptxGenJS output and the same file re-saved by LibreOffice);
- Wasm size (raw, gzip) of `build` + `inspect`, with and without the template feature, and the
  JS entry size;
- initialization time and `build` time for each demo module and for a loaded 50-slide deck;
- browsers and bundlers where top-level-await initialization works (at least Chromium, Firefox,
  WebKit; Vite, webpack, esbuild, Rollup);
- plan transfer cost (serde-wasm-bindgen vs JSON text);
- inherited-style differences between the built-in template and PptxGenJS's master (default text
  style, theme colours and fonts) and their effect on rendering of unformatted text (guess: small,
  since both use the Office theme and an 18 pt default, unverified);
- initial scores: the semantic harness run against `main` at S1 time.

Output behaviour that reading the source cannot settle (round 5); S1 checks each and records
whether it needs a known difference or affects the threshold:

1. How LibreOffice and PowerPoint draw the heading table whose frame (9,144,000 wide on
   `LAYOUT_WIDE`) differs from its grid total (11,274,552), and which one they keep after a re-save.
2. How both renderers compute the height of rows written as `<a:tr h="0">`.
3. Whether the `a:srcRect` written for image `sizing` (`contain`, `cover`, `crop`;
   `src/gen-xml.ts:599`) reads back through python-pptx's `crop_*` as the dump expects.
4. Upstream's values when one `shadow` object is passed to two images or shapes, or `write()` is
   called twice: the export rewrites the options to EMU in place (`src/gen-xml.ts:616-619`), so
   the second use may convert again. If so, it becomes a known difference (the M1 demos use a
   separate object per shadow and are unaffected).
5. Whether the 1 pt border from the `pt` substitution (`<a:lnB w="12700">`) renders the same as
   upstream; line widths are near the rendering threshold.

#### Spike S1b results (note) (2026-12-27, acceptance criterion 1)

S1b ran on the M1 subset (units 1–3, PR #708) with the scripts in `spikes/0037-pptxgenjs/s1b/`;
details and reproduction steps are in `spikes/0037-pptxgenjs/NOTES.md`. Load average 6.3 on
32 CPUs, Node 25.9.0.

- **Rendering threshold (fixed).** Mean pixel difference ≤ 0.01 and changed-pixel fraction
  ≤ 0.03 (LibreOffice 25.2.7.2, 1281×720), the provisional S1a values. S1a measured repeated-render
  noise up to 0.0063 / 0.019. The four S1b comparison cases (plain text, text runs, round
  rectangle, two paragraphs; written from scratch because every S1a demo slide starts with the
  heading table) all scored 0 / 0. The threshold changes only by a later note.
- **Wasm size** (raw / gzip): shared module with `pptxgenjs` 3,543,020 / 741,666; template-only
  1,969,350 / 520,529. The browser JS (entry, glue, model, normalizer, presets, contract) is
  34,202 / 11,375.
- **Time.** Import including Wasm initialization: 65.7 ms median (10 fresh processes).
  `write()` medians are 5.0 ms for 1 slide, 15.7 ms for 10, 72.9 ms for 50 and 510 ms for 200
  (three paragraphs and two shapes per slide).
- **Plan transfer.** At 200 slides (200 KB of plan JSON), JS preparation including
  `JSON.stringify` is 0.2 % of `write()`. JSON text stays the transfer format, and
  serde-wasm-bindgen is not pursued.
- **Top-level await.** Works with native ESM in Chromium 161 and Firefox 162, and with the
  Chromium bundles of Vite 5.4.8, webpack 5.113.0, esbuild 0.28.1 and Rollup 4.24.0. WebKit is
  unmeasured because Playwright's WebKit build does not launch on this host (missing
  `libevent-2.1.so.7`). It is re-checked when the rendering job (criterion 6) gets a supported
  host.
- **Inherited styles.** Unformatted text renders identically. Both outputs write black text
  explicitly and use Calibri Light / Calibri. The built-in theme does differ from PptxGenJS's
  Office theme: dk2/lt2, accents 1–6 and hyperlink colours differ, and the master body level 1
  is 28 pt instead of 32 pt. Any output that inherits a scheme colour or the body size can
  therefore differ. This is a candidate known difference, or an M2 template change, to be
  decided with the harness's known-differences list.
- **§8 items 1–5** were settled by S1a (see its notes).
- **Not measured yet.** Per-demo build times and the initial harness scores need the vendored
  demos and the semantic harness (owner-inbox 5). The 50-slide loaded deck needs `load`. Both
  are recorded when those units land.

#### Vendored demos and owner decisions (note) (2026-12-28)

- **Owner decisions (2026-12-28).** Differences from PptxGenJS output are matched only where they
  change rendering: the blank deck's theme colours and master body sizes follow PptxGenJS (queue task
  m1u17). XML-only quirks (owner-inbox 6: `lang`/`dirty`, object ids, `folderCorner`, `buNone`, notes
  written for every slide, and the like) go into `known-differences.json`. The rendering comparison
  (criterion 6) runs as a separate CI job on `workflow_dispatch` and nightly, not on every PR. The
  owner's PowerPoint check (criterion 9) and the two-master fixture (criterion 7) come after M1 is
  complete; m1u13 proceeds without the fixture.
- **Vendoring.** `packages/pptx/test/pptxgenjs/upstream/` holds the demo modules of tag v4.0.1
  (commit `3c9ec1b6`), produced by `packages/pptx/test/pptxgenjs/vendor-upstream.py`, which executes
  nothing from the checkout. Besides `IMAGE_PATHS`, two edits were needed: the remote background in
  `demo_master.mjs` and the 23 images embedded in `media.mjs`. No upstream image is redistributed:
  every image, embedded or not, is a generated file of the same format and pixel size, and media
  files are 1-second generated samples (`upstream/NOTICE`, `upstream/replacements.txt`).
- **Non-determinism.** `demo_chart.mjs:2396` uses `Math.random()`. The harness must seed or stub it
  identically for both libraries before chart modules (M3) are scored.

## Milestones

| Milestone | Scope | Rust prerequisites (#676) |
|---|---|---|
| **M1** | heading table (below); `new pptxgen()`, `layout`, `defineLayout`, `author/company/revision/subject/title`, `rtlMode`, `theme`; `addSlide`, `addSection`; `slide.background`, `hidden`, `slideNumber`; `addText` (runs, paragraphs, bullets, spacing, tab stops, body properties, links, `shape`), `addShape` (preset geometry, `rectRadius`, fill, line, outer/inner shadow, rotation, flips, links), `addImage` (PNG/JPEG/GIF/SVG, `sizing`, `rounding`, `transparency`, `altText`, `objectName`, `rotate`, `shadow`, links; see below), `addNotes`; `write`, `writeFile`, `stream`; `load` | G1, G1b, G3, G4, G5 (ADR-0035, #683), G6, G7; choice of ZIP compression method per save (§6); the part of G2 (#682) the heading table needs |
| **M2** | `addTable` beyond the heading form (several rows, runs, spans, fills, `rowH`, `w`/`h`, `valign`, fonts, links, table-level cell options); `defineSlideMaster` (ADR-0036, under the existing master); `autoPage` table splitting reproduced in JS from `src/gen-tables.ts` as its own unit | G2, G8 |
| M3 | `addChart` — separate ADR (G10) | — |
| M4 | `addMedia` — separate ADR (G11) | — |

**Heading table (M1, Q8).** Each slide of `demo_text`, `demo_shape` and `demo_image` begins with
`slide.addTable([[{ text: "…", options: BASE_TEXT_OPTS_L }, BASE_TEXT_OPTS_R]], BASE_TABLE_OPTS)`
(`demo_text.mjs:31, 115, 223, 333, 432, 470`; `demo_shape.mjs:40, 125`; `demo_image.mjs:37, 193,
246, 283, 304`), with the options of `demos/modules/enums.mjs:19, 29-33`. M1 accepts exactly this
form; anything else in `addTable` is refused at the call with `UNSUPPORTED_OPTION` (or
`UNSUPPORTED_API` for a shape the contract does not describe):

| Part | Accepted in M1 |
|---|---|
| rows | exactly one row |
| cells | `{ text: string, options }` objects (a plain string cell is not used by the demos and stays M2); `text` is a string, not a run array; no `colspan`/`rowspan` |
| cell `options` | `color` (hex or scheme), `margin` (a number; the upstream rule "`≥ 1` means points" applies, `src/gen-xml.ts:320-329`), `align` (`left`/`center`/`right`), `border` as a four-item array whose items are `null`, `0` or `{ pt, color }` (falsy items become `type: 'none'`, `src/gen-objects.ts:793-802`; written as in `src/gen-xml.ts:344-362`). In `{ pt, color }`, a `pt` that is not a number (the demos pass the string `"1"`) becomes the default 1 pt whatever its value, as upstream does (`src/gen-objects.ts:810`); a numeric `pt` is used as given |
| table options | `x`, `y` (the table coordinate rule of § "Upstream comparison"), `colW` as an array of numbers (rule below) |

**`colW` (m3, round 5 m1).** Each grid column is `inch2Emu(colW[i])` (`src/gen-xml.ts:195`).
`inch2Emu` returns a number `> 100` unchanged, as EMU, and converts anything else from inches
(`src/gen-utils.ts:74-80`, the test at `:77`). The boundary differs from the `≥ 100` of
`getSmartParseNumber`: `colW: [100]` is 100 inches (91,440,000 EMU),
`colW: [150]` is 150 EMU, and the table's `x`/`y` rule does not apply to `colW`. A one-item array with several
columns stores `opt.w = Math.floor(colW[0] × n)` and unsets `colW` (`src/gen-objects.ts:891-894`):
the frame and grid then follow the omitted-`colW` path (the 20 test on the stored width, the
write-time smart parse for the frame, `Math.round(w / n)` per column; `src/gen-xml.ts:203-210`).
PptxGenJS 4.0.1 on `LAYOUT_WIDE` with two cells: `[3.33]` is a 5,486,400 EMU frame with 2,743,200 per
column, `[30]` is 54,864,000 EMU with 30 EMU per column. Any other length that
differs from the number of cells in the row is refused with `INVALID_VALUE`; upstream warns and
drops `colW` (`src/gen-objects.ts:895-898`). This is a known difference in the compatibility
table.

**Frame size (M1).** With a `colW` array and no `w`, `addTableDefinition` leaves `opt.w` unset
(`src/gen-objects.ts:877-904`; the default width at `:903` applies only when neither `colW` nor
`w` is given). At export the frame's `cx` starts as 75 % of the width the slide captured at
`addSlide` (`src/gen-xml.ts:109`) and, with no `h`, `cy` is written as 914,400 EMU
(`src/gen-xml.ts:180`). So the heading table's frame is `0.75 × slide width` by 914,400 EMU
(9,144,000 × 914,400 on `LAYOUT_WIDE`) while its grid columns sum to `inch2Emu(9) +
inch2Emu(3.33)` = 11,274,552 EMU; the frame and the grid do not match, and ours reproduces both
values exactly. Other defaults for omitted options (table font 12 pt, row height 0) apply as in
M2. The plan and Rust side are the M2 ones restricted to this form, so M2 widens the contract
without changing the plan format.

**Exception to §5 (m1).** The border `pt` substitution above is the one place where a value is
replaced instead of refused: the M1 demos depend on it, and upstream substitutes silently, without
a warning. The compatibility table lists it as an exception.

**`addImage` additions (m2).** Checked against the upstream output:

| Option | Upstream output | Source |
|---|---|---|
| `objectName` | `p:pic/p:nvPicPr/p:cNvPr@name`, XML-escaped; default `Image N` (N = number of images already on the slide) | `src/gen-objects.ts:404`, `src/gen-xml.ts:559` |
| `rotate` | `a:xfrm@rot` = degrees × 60,000 (one `− 360` correction), with `flipH`/`flipV` as for shapes | `src/gen-objects.ts:456-458`, `src/gen-xml.ts:153-155, 607`, `src/gen-utils.ts:97-99` |
| `shadow` | `type: 'none'` writes nothing; otherwise `p:spPr/a:effectLst` with `a:outerShdw` (adds `sx sy kx ky algn="bl" rotWithShape="0"`) or `a:innerShdw` (correctly closed on pictures), `blurRad`, `dist` (pt × 12,700, defaults 8 and 4), `dir` (degrees × 60,000, default 270), `a:srgbClr` with `a:alpha` (opacity × 100,000, default 0.75) | `src/gen-objects.ts:461`, `src/gen-xml.ts:614-627` |

**Shadow values (round 5 m2)**, for pictures, text and shapes (addShape differs, see M1 unit 8). The export writes `blur || 8`,
`offset || 4`, `angle || 270` and `opacity || 0.75` (`src/gen-xml.ts:616-619`; shapes
`:521-524`), so an explicit `0` becomes the default. `correctShadowOptions` replaces an `angle`
outside 0–359 or an `opacity` outside 0–1 with the default after a warning and rounds `angle` to
an integer (`src/gen-utils.ts:242-263`), and writes the colour with a leading `#` removed but
otherwise as given into `a:srgbClr` (`:266-272`, `src/gen-xml.ts:624`), bypassing
`createColorElement`. Ours:

- an explicit `0` (or other falsy value) for `blur`, `offset`, `angle` or `opacity` is replaced by
  the default, as upstream. This is a stated exception to §5 (the substitution happens without a
  warning, and callers who write `blur: 0` get upstream's output); the compatibility table lists
  it with the border `pt` exception;
- `angle` outside 0–359 and `opacity` outside 0–1, and non-numeric values, are refused with
  `INVALID_VALUE` (upstream warns and substitutes); `angle` is rounded as upstream (pictures and addText; addShape rounds only the product, M1 unit 8);
- `color` must be a 6-digit hex value (a leading `#` is removed, as upstream); scheme names and
  anything else are refused, because upstream would write them into `srgbClr` as invalid XML
  values.

The plan uses the shape `shadow` element for pictures too, and Rust writes it with the same
`a:effectLst` code as #678 (G3). `demo_image` 01 (`objectName`), 04 (`rotate`) and 05 (`shadow`
with `none`, `inner` and `outer`; `demo_image.mjs:57, 292-294, 316-332`) therefore stay in M1's
score.

Refused in M1/M2 and listed in the table: `CUSTOM_GEOMETRY` shapes, text `glow` and `outline`
(ADR-0016 excludes text effects), `tableToSlides` (browser DOM), and every chart and media call.
A follow-up may add any of them with a note here.

## Conformance

### Inputs

- `packages/pptx/test/pptxgenjs/upstream/`: `demos/modules/demo_*.mjs`, `enums*.mjs`,
  `masters.mjs` from tag `v4.0.1`, with PptxGenJS's `LICENSE` and a `NOTICE` naming the tag and
  commit. The only edit is `IMAGE_PATHS` in `enums.mjs` (`demos/modules/enums.mjs:49`), which
  points at remote URLs; it is rewritten to local files so both libraries read the same bytes
  offline. The edit is recorded in `NOTICE`. The images themselves are not covered by the
  repository's MIT licence (several are photographs and logos). Per Q6 (decided), only images
  whose licences allow redistribution are vendored, with their licences in `NOTICE`; the rest are
  replaced by generated images of the same format and pixel size, used by both libraries.
- `pptxgenjs@4.0.1` as an exact-pinned devDependency of `packages/pptx`, never shipped.

- Our own demo-style fixtures (m5) under `packages/pptx/test/pptxgenjs/cases/`: one generated
  case per option in the contract (each on its own slide, with values at and around every
  boundary), plus hand-written cases for combinations the upstream demos do not cover. The M1
  demo modules alone have 13 `addSlide` calls; the generated cases are what makes M1's evidence
  cover the contract. They run through the same harness and comparisons and are scored in their
  own scoreboard row.

### Running a demo

**Setup.** Upstream demos assume `execGenSlidesFuncs` (`demos/modules/demos.mjs:31-69`): docProps
assignments, `pptx.layout = "LAYOUT_WIDE"`, then `createMasterSlides(pptx)` (`masters.mjs`, i.e.
`defineSlideMaster`, an M2 API), then the module function. The harness fixes the setup per
module, identically on both libraries, and calls `write()` with `outputType: 'nodebuffer'` instead
of `writeFile`:

| Module | Setup |
|---|---|
| `demo_text`, `demo_shape`, `demo_image` (M1) | docProps assignments and `pptx.layout = "LAYOUT_WIDE"`; **no** `createMasterSlides`. These modules use no `masterName` (none occurs in the three files), so the layouts it defines would be unused and the slides' meaning is the same |
| `demo_master`, `demo_table` and later modules (M2+) | the full upstream sequence, `createMasterSlides` included |

The setup's APIs and options are recorded on every slide of the module, so a slide's milestone
includes its setup. If any setup call is refused, every slide of the module fails with the reason
"setup refused" (before M2 this is the case for every M2+ module).

M1's score therefore consists of the slides of `demo_text`, `demo_shape` and `demo_image` whose
recorded APIs and options (setup included) are all M1, plus the M1 generated cases. From the
v4.0.1 sources (read, not run; the harness's recorded classification is authoritative and a
discrepancy is a bug to fix in this list or the contract):

| Module | Slide (`genSlideNN`) | In M1's score | Reason if not |
|---|---|---|---|
| `demo_text` | 01, 02, 03, 05, 06 | yes | |
| `demo_text` | 04 | no | text `outline` and `glow` (`demo_text.mjs:404, 416`) |
| `demo_shape` | 01, 02 | no | `CUSTOM_GEOMETRY` (`demo_shape.mjs:47, 149`) |
| `demo_image` | 01, 02, 03, 04, 05 | yes | |

That is 10 of the 13 slides; the other 3 stay in the denominator as failures until the refused
features get their own follow-up.

**Matching.** A test-only build hook (not exported from the package) gives every `addSlide` call
a harness id in call order, on both libraries, and records per id the APIs and options used and
any refusal. Slides are matched by id, not by position, so a refused `addSlide` or extra slides
from `autoPage` do not shift the others; an `addSlide` refused in ours is a failed slide whose id
has no output. `autoPage` slides get ids derived from the table call that created them.
Presentation-level refusals (setup, `pres.layout`, `defineSlideMaster`) fail every slide of the
module, unless the golden expects them (below).

**Score.** The denominator is every slide of every vendored demo module (M3/M4 modules
included). A slide passes when it had no refusal and passes both comparisons below. A refusal is a
failure, with one exception: a slide whose golden (a person-checked expectation, § "Semantic
comparison") expects a refusal passes when it is refused with the same `code`. The scoreboard also shows, per slide, the milestone of every API and
option it used (from the contract), so "all M1 slides pass" is computed, not chosen: an M1 slide is
one whose recorded APIs and options are all M1 in the contract.

### Semantic comparison (CI, every PR)

`packages/pptx/test/pptxgenjs/dump.py`, run with `python3 -I` and python-pptx 1.0.2 (the existing
oracle pin), writes one JSON document per file. Per slide: layout name, hidden flag, background,
section, notes text; per shape in z-order: kind (`sp`, `pic`, table frame), placeholder type and
layout placeholder name (not `idx`), position and size (±1 EMU), rotation and flips, preset and
adjustments, fill and line (type, colour, alpha, width, dash), shadow, body properties
(anchor, insets, wrap, vert, autofit), paragraphs (alignment, level, bullet, spacing) and runs
(text, size, bold, italic, underline and its colour, strike, baseline, spacing and kerning,
highlight, colour, font, link target; breaks), table cells
(text with runs, spans, fills, borders, margins), picture SHA-256, crop and alt text. Where
python-pptx has no accessor (alpha, shadow, bullets) the script reads the shape's XML with lxml.
Per deck: slide size, core properties, section list.

The two dumps must be equal after applying `known-differences.json`, which lists each excluded
field with its reason: the upstream defects above, `cNvPr` ids, the names of shapes whose name the
caller did not set (upstream's `Text N`/`Image N`/`Table N` defaults; a name given with
`objectName` is compared, round 5 m3), notes slides PptxGenJS
writes empty, slide-number copies in its master and layout, the 11 template layouts a blank deck
of ours carries, section UUIDs and times, the default layout's name (`DEFAULT` upstream, `Blank`
in our template; `src/core-enums.ts:26`, `src/pptxgen.ts:346` and ADR-0012 §8), and the SVG fallback image (upstream
rasterizes the SVG with a canvas in browsers and, in Node, stores the SVG bytes themselves under
the PNG relationship, `src/gen-media.ts:56-60, 104-111`; the dump compares the `svgBlip` image's
SHA-256 and only the presence of a fallback). Each entry names the PptxGenJS `file:line` it comes
from. A new entry needs review like code.

**Upstream-defect slides.** Where upstream output is malformed or breaks an invariant (the inner
shadow, the section order of §4b), its dump is not a usable reference, and a reference built from
our own plan would compare us with ourselves. For those slides a **golden dump** is committed
(`packages/pptx/test/pptxgenjs/golden/<module>/<id>.json`): written once from the demo's source
and the PptxGenJS semantics, and checked by a person against a rendering before commit. Where
this ADR requires a refusal (the section order of §4b), the golden records the expected error
`code` instead of a dump, and the slide passes only when ours refuses with that code.

### Rendering comparison (separate job, LibreOffice)

Both files are rendered by a pinned LibreOffice in a pinned container with fixed fonts
(`soffice --headless --convert-to pdf`, then rasterized at a fixed DPI), and each slide image pair
is compared with S1's metric and threshold. A slide whose upstream output is malformed (the inner
shadow defect) is compared against a committed golden PNG approved by a person together with its
golden dump, never against a rendering of our own output. The job runs on
`workflow_dispatch` and on changes to `packages/pptx/src/pptxgenjs*` and
`crates/ooxml-pptx-wasm` (guess: too slow for every PR; S1 measures it).

### Existing-deck tests (the extension)

For each fixture deck (repository fixtures under `reference/fixtures/pptx/` and a deck made in
PowerPoint): `load`, run each demo on top, then check that (a) every part outside § 4's list is
byte-identical to the input; (b) the dumps of the added slides equal those of the same demo on a
blank deck for every explicitly set property (inherited values legitimately differ); (c) the
original slides' dumps are unchanged, and so are the deck's core and app properties (apart from
ADR-0012 §7 counts) and every theme part when the caller assigned none of them (M4), and a plan
that adds nothing (`load` then `write` with no other call) builds bytes identical to the base, with
`dcterms:modified` unchanged (m4); (d) a build
refused in Rust returns no bytes and the input is unchanged. The demo setup's
`pptx.layout = "LAYOUT_WIDE"` is replaced by nothing for these runs, since §4 refuses a size
change; a separate test asserts that refusal on a 4:3 fixture. For (b) the blank reference run
uses `defineLayout` with the fixture's slide size, so `"%"` coordinates resolve the same way.

At M1 these tests run the three M1 modules on each fixture. Every API they use is M1 once the
heading table is (§ "Milestones"): `addSection` (a new section after the fixture's sections,
§4b; fixtures must not already have sections named `Text`, `Shapes` or `Images`), `addSlide` with
`sectionTitle` but no `masterName` (Q2's default layout; fixtures have a blank layout),
`slideNumber`, notes, text, shapes and images. The 10 slides of M1's score are the slides (b)
compares; the 3 refused slides exercise (d)-style refusals on a loaded deck (`Err` at the call,
nothing recorded). So criterion 7 can be met at M1 without M2 APIs.

### Scoreboard

`docs/compat/pptxgenjs-scoreboard.md` is generated and committed: API and option coverage (from
the option contract against `types/index.d.ts`), and per demo module the slides passing the
semantic and the rendering comparison, with the date, LibreOffice version and threshold of the
last rendering run. CI regenerates the coverage and semantic columns with `--check`; the rendering
columns are updated by the rendering job's output and committed by hand.

### PowerPoint

At each milestone the demo outputs (blank and loaded) are opened in PowerPoint for Microsoft 365
on the Windows VM: no repair prompt, PNG export, save and reopen (the ADR-0028 procedure).

## Alternatives and consequences

- **Keep the PptxGenJS object model in Rust** (Wasm classes for `Presentation`, `Slide`, …).
  Rust would mirror an upstream JS API shape, and every option rule (`< 100` inches, `"%"`,
  margin order) would live in Rust where JS callers cannot read it next to the upstream source.
  JS has to keep a model anyway to make `add*` synchronous and cheap. Rejected.
- **Fine-grained Wasm handle API** (`slide_add_text(handle, …)` per call, as the ExcelJS adapter
  does with live handles). Every call crosses the boundary and stages a Rust edit; upstream
  semantics are record-then-export, so live edits buy nothing, and failure isolation would need
  ADR-0021's snapshot staging. One `build` keeps `Err ⇒ byte-identical` trivial. Rejected.
- **`build` only, no `inspect`.** Possible: send `"%"` coordinates and `masterName` unresolved to
  Rust. But `"%"` must use the size the slide captured at `addSlide` (upstream rule), deck-dependent
  errors would surface only at `write()`, and the table default width needs the slide width in JS.
  Reading the deck in JS instead duplicates parsing. Rejected in favour of a read-only `inspect`.
- **Ignore unsupported options silently, or apply PptxGenJS's warning fallbacks.** Closer to
  upstream for sloppy callers, but a deck that "worked" would differ from what the code says, and
  the scoreboard would overstate coverage. Fail closed matches ADR-0021. Consequence: code that
  relies on a fallback (an invalid colour, a misspelt `masterName`) must be fixed to migrate;
  the compatibility table lists these as intended differences.
- **Put the plan types in `ooxml-pptx`** (like `ooxml_pptx::template`, behind a feature), so the
  Python binding could reuse them. The plan's shape follows PptxGenJS, not ooxml-pptx; keeping it
  in the Wasm crate keeps the Rust API free of it. It can move later if another binding needs it.
- **Open `from_package` / raw plan access to the compatibility layer.** Faster to write the
  layer, but the layer would bypass the refusals and locality guarantees the public API carries,
  and Rust callers would not gain the features. Rejected (G9).
- **Reproduce PptxGenJS's XML byte for byte.** Would reproduce its defects and needs its fixed
  master and theme, which contradicts the existing-deck goal. Rejected by the owner.
- Consequences: the package's Wasm grows by the plan code and the creation API (S1 measures it;
  if `./template` users object, the two entries can get separate Wasm builds by cargo feature).
  Our blank decks carry the template's 11 layouts and its theme rather than PptxGenJS's single
  layout; the semantic comparison excludes unused layouts.

## Acceptance criteria for implementation

1. S1 has run and its numbers are recorded here before M1's first unit merges; the rendering
   threshold is fixed from S1 and changed only by an ADR note.
2. Every JS option rule has a unit test citing the upstream `file:line`, including the 100
   boundary, numeric strings, tables at `x: 50` (inches, through the 100 rule), `x: 150` (EMU;
   the 20 test does not apply to the result), an omitted `w` with no `colW` (the inch-floored
   default width, which the 20 test converts), a `colW` array with no `w`/`h` (frame 75 % of the
   captured slide width × 914,400 EMU, grid from `inch2Emu(colW[i])`; e.g. the demos' heading
   table on `LAYOUT_WIDE`: 9,144,000 × 914,400 frame, grid 8,229,600 + 3,044,952), `colW` of
   length one, `colW` values `100` (inches) and `150` (EMU, `inch2Emu`'s `> 100` rule), a
   mismatched `colW` length (refused), shadow `blur: 0`/`angle: 0`/`opacity: 0` (defaults),
   out-of-range `angle`/`opacity` and scheme-name shadow colours (refused), a border `pt` given as a string (1 pt) and as
   a number, and a sub-EMU inch value whose result is below 20, `"%"` with `pres.layout` changed between `addSlide` and the
   `add*` call (the slide's captured size wins) and before `defineSlideMaster`, colours (hex with
   and without `#`, scheme names, invalid → refused), transparency and the margin order.
3. The Rust side refuses, with a plan path, each class of invalid plan: unknown version, unknown
   field, bad enum, every range bound (both sides), invalid XML character, dangling index, media
   that is not the declared kind, SVG with a DTD or an external `href`, oversize plan or media;
   and each base check of §2: a different base or a missing/extra fingerprint, a layout index
   whose name or part differs, a section that is not the last or has another name, a missing or
   ambiguous placeholder, a slide link beyond the final slide count. Each refusal test
   asserts that no bytes are produced and that a loaded `base` is unchanged. Each new check has a
   hand-made mutation shown to fail a test.
4. Every option outside the contract is refused at the call with `UNSUPPORTED_OPTION` and the
   option path; the generated compatibility table is current (`--check`).
5. The semantic harness runs in CI on every PR that touches `packages/pptx` or
   `crates/ooxml-pptx-wasm`. M1 is complete when every slide classified M1 by § "Conformance"
   (demo slides and our own generated cases) passes it, known differences applied and golden
   dumps used where § "Conformance" requires them; likewise M2. A refusal counts as a failure
   unless the slide's golden expects that refusal with the same code.
6. The rendering job has run for the milestone with all compared slides under the threshold.
7. The existing-deck tests (a)–(d) pass on at least three fixtures, one made in PowerPoint with
   two masters and sections.
8. The installed-tarball checks of ADR-0021 criterion 2 and 6 pass for the new entry (native ESM
   and one bundler, Chromium and Firefox, a missing Wasm asset rejects the import, the entry does
   not pull in `./template`'s JS).
9. PowerPoint opens the milestone outputs without repair (§ "Conformance").
10. New public Rust APIs added for this line are recorded in their ADRs' notes, as #676 requires.
11. A blank-deck build runs in the `pptx-node` job and in the browser tests, and no code path of
    `ooxml-pptx-wasm` reaches `SystemTime::now()` (a test with a wasm32 build of the crate, or a
    lint, proves it); the output's `dcterms:created` equals the plan's `created`.
12. Section tests: each §4b refusal on blank and loaded decks with `Err ⇒ nothing recorded`, and
    every accepted call order produces a deck whose sections concatenate to `p:sldIdLst`.

## Open questions

All answered by the owner on 2026-12-26, each with the recommended option (§ "Post-acceptance
notes"):

- **Q1** Extension for existing decks: a static `await PptxGenJS.load(bytes)` that returns a new
  instance (no half-initialized object). **Decided.**
- **Q2** `addSlide()` without `masterName` on a loaded deck: the first master's layout with
  `type="blank"`; refused when there is none or several. **Decided.**
- **Q3** Entry `@ooxml-rs/pptx/pptxgenjs`, and also a single-file build with the Wasm inlined
  for artifact pages, like `./bundle`. **Decided.**
- **Q4** npm publication is decided separately, as for `@ooxml-rs/xlsx`. **Decided.**
- **Q5** Node is a supported target: a `node` export condition, `writeFile` writing with
  `node:fs` like `src/pptxgen.ts:620-625`, `nodebuffer` output, image `path`s read from the file
  system and over `https`. **Decided.**
- **Q6** Demo images: vendor only redistributable images; replace the rest with generated images
  of the same format and pixel size. **Decided.**
- **Q7** After `load`: only explicitly assigned settings are written; a different `pres.layout`
  and `theme` are refused; a size-changing extension is a separate decision if needed.
  **Decided.**
- **Q8** The one-row heading table of § "Milestones" is in M1; the rest of `addTable` stays M2.
  **Decided.**

The numbers of § 8 (spike S1) are not decided yet; they remain acceptance criterion 1.

## Sources

- PptxGenJS `v4.0.1`: `src/pptxgen.ts`, `src/slide.ts`, `src/gen-objects.ts`, `src/gen-xml.ts`,
  `src/gen-utils.ts`, `src/gen-media.ts`, `src/gen-tables.ts`, `src/core-enums.ts`,
  `types/index.d.ts`, `demos/modules/`. MIT licence, Copyright (c) 2015-2022 Brent Ely.
- [#676](https://github.com/cuzic/ooxml-rs/issues/676) and its child issues #677–#683.
- ADR-0021 (option contracts, generated compatibility table, initialization), ADR-0028 (Wasm
  package, PowerPoint check procedure).

## Post-acceptance notes

### Acceptance (owner, 2026-12-26)

The ADR is accepted at draft 6 after five review rounds (round 5 converged). The owner answered
the open questions with the recommended options:

1. **Q1 Extension name.** Static `await PptxGenJS.load(bytes)` returning a new instance.
2. **Q2 Default layout on a loaded deck.** `addSlide()` without `masterName` uses the first
   master's `type="blank"` layout; none or several is refused.
3. **Q3 Entry.** `@ooxml-rs/pptx/pptxgenjs`, plus a single-file build with the Wasm inlined
   (like `./bundle`; it has its own Wasm instance, §6). Its export name is fixed in the
   implementation PR and recorded here: `./pptxgenjs/bundle` (M1 unit 16).
4. **Q4 Publication.** Publishing to npm is decided separately, as for `@ooxml-rs/xlsx`.
5. **Q5 Node.** Supported: `node` export condition, `writeFile` with `node:fs`, `nodebuffer`
   output, image paths from the file system and `https`.
6. **Q6 Demo images.** Only redistributable images are vendored; the others are replaced by
   generated images of the same format and pixel size.
7. **Q7 Settings after `load`.** Only explicitly assigned values are written; a different slide
   size and `theme` are refused; a size-changing extension needs its own decision.
8. **Q8 Milestones.** The one-row heading table moves into M1; the rest of `addTable` stays M2.

Spike S1 has not run. Its numbers (§8) are still open and remain a condition for M1's first
implementation unit (acceptance criterion 1).

### M1 unit 1 (plan core)

- Native and Wasm `inspect(bytes)` report the fingerprint, dimensions, slide count, ordered
  masters, layouts, placeholders and sections. Part names start with `/`.
- `build(base, plan)` accepts JSON text for version 1. It supports explicit document properties,
  new slides, notes, hidden slides, preset shapes, text boxes and cloned text placeholders.
  Presentation `rtl` remains an unknown field pending G13. UTC timestamps start at the Unix epoch.
- Validation reports `{ code, path, message }` with a JSON Pointer. Codes are `InvalidPlan`,
  `UnsupportedVersion`, `ValueOutOfRange`, `InvalidXmlChar`, `PlanTooLarge`, `BaseMismatch`,
  `LayoutMismatch`, `PlaceholderNotFound`, `PlaceholderAmbiguous`, `PlaceholderReused`, `PresentationSizeOnLoad`
  and `UnsupportedInUnit`. Application errors retain the public PowerPoint error kind.
- A second object targeting the same layout placeholder on one slide fails validation with
  `PlaceholderReused` at its `placeholder` field. CR or LF in run text fails validation with
  `InvalidPlan` at the `text` field.

### M1 unit 3 (Wasm entry points)

The default Cargo feature `pptxgenjs` of `ooxml-pptx-wasm` enables the plan and deck modules
and the `inspect` and `build` exports. The npm package ships the option contract at its §5 path.
`./template` and `./pptxgenjs` share the full Wasm. The standalone `./bundle` inlines a second
build with `--no-default-features`, which retains only the template API.

Measured release sizes after wasm-bindgen (bytes, raw / `gzip -nc`) were 3,543,020 / 741,666
for the shared module and 1,969,350 / 520,529 for the template module. The standalone JS bundle
was 2,633,466 bytes within the existing 3,000,000-byte budget.

### M1 unit 7 (addText paragraphs: bullets, spacing, tab stops, indent level)

- Plan `paragraph` gains `bullet` (`{"none": true}`, `{"char": {"char",
  "sizePct"}}`, `{"autoNum": {"scheme", "startAt"}}`), `spaceBefore`,
  `spaceAfter` and `lineSpacing` (`{"points"}` in 1/100 pt or `{"percent"}` in
  1/1000 %), `tabStops` (`[{pos, algn}]` in EMU), and the bullet-derived
  `marL`/`indent` (EMU); `level` (unit 1) now carries `indentLevel`. Rust
  applies them through the ADR-0016 setters `bullet`, `line_spacing`,
  `space_before`, `space_after`, `tab_stops`, `margin_left` and `indent`. No
  new Rust codes: violations reuse `InvalidPlan`, `ValueOutOfRange` and
  `InvalidXmlChar` with the paragraph path.
- JS accepts `bullet` (`true`, `{ type: 'number', style, startAt }`, `{ code }`,
  `{ characterCode }`, `{ indent }`, explicit `false` for `buNone`),
  `paraSpaceBefore`/`paraSpaceAfter`, `lineSpacing`/`lineSpacingMultiple`,
  `tabStops` and `indentLevel`, at shape and run level, with the
  `src/gen-xml.ts` conversions (points × 100, multiples × 100000, `valToPts`,
  `inch2Emu`) and defaults (•, 27 pt, 1 in, `l`, `arabicPeriod`, start 1).
  `indentLevel: 0` is omitted like upstream. Out-of-contract keys
  (`numberType`, `marginPt`) are `UNSUPPORTED_OPTION`; `numberStartAt` was
  refused here too until the owner decision of 2027-01-01, which moved it into M1
  (see "M1 additional unit A");
  warned-about or corrupt values are `INVALID_VALUE`; runs that specify
  different values for one paragraph are `INVALID_VALUE`, because upstream
  would emit one `a:pPr` per run there. A run with a bullet starts a
  paragraph, as upstream.
- Known differences: numbered bullets omit upstream's `buSzPct 100000` and
  `buFont +mj-lt` (ADR-0016 `AutoNumber` carries no appearance); paragraphs
  without a `bullet` option inherit instead of writing upstream's `buNone`
  with zero indents (explicit `false` writes it) — superseded for text boxes,
  shapes, tables and `defineSlideMaster` placeholders by the note "ハーネスの差の仕分け";
  placeholders of loaded layouts still inherit; `lineSpacing` silently wins
  over `lineSpacingMultiple` on the merged options, as upstream does.
- Review round 1 (M1, m1): with array text, the shape `bullet` reaches item 0 only
  (replacing its falsy own `bullet`), later items under a shape bullet write `buNone`, and
  shape `tabStops` never reach array items (strings take both on every line), as PptxGenJS
  4.0.1 does. Two runs of one paragraph where upstream would write a second `a:pPr` stay
  `INVALID_VALUE`. Zero `paraSpaceBefore`/`paraSpaceAfter`/`lineSpacing`/`lineSpacingMultiple`
  is omitted, `bullet.indent: 0` is 27 pt, `tabStops[].position: 0` is 1 in and numeric
  `startAt: 0` is 1, as upstream.


### M1 unit 4 (presentation rtl, theme fonts, compression)

- Plan `presentation.rtl` (boolean, only when `pres.rtlMode` is assigned) maps to
  `Presentation::set_rtl`. `presentation.themeFonts { major, minor }` (each optional;
  from `pres.theme` `headFontFace`/`bodyFontFace`, truthy faces only) maps to
  `master_theme_mut(0)` `set_major_font`/`set_minor_font` (latin only) on blank decks.
- New refusal code `ThemeOnLoad` at `/presentation/themeFonts`: any `themeFonts` with a
  `base` is refused. Empty typefaces are `InvalidPlan`; `+mj-`/`+mn-` prefixes surface
  the public `ValueOutOfRange` at the face path.
- `build(base, plan, compressed)` takes the ZIP method outside the plan: `None`
  (compression unspecified) keeps `to_bytes()`; `Some(c)` uses
  `to_bytes_with_compression(c)`. JS passes `undefined` when `compression` is absent;
  when present, the default Blob output and `STREAM` pass it through while an explicit
  `outputType` passes `false` (stored, `src/pptxgen.ts:553-557`). `stream()` and
  `writeFile()` accept `compression` (`src/core-interfaces.ts:1686-1708`).
- Known differences: an unspecified `compression` keeps `to_bytes()` (DEFLATE for fresh
  parts) where upstream stores; `pres.theme = undefined` and non-object values are
  `INVALID_VALUE` (upstream stores them and falls back to defaults); empty faces are
  omitted from the plan (upstream falls back to the same defaults the template carries).
- `pres.theme` returns a validating view of the stored faces: later per-property
  assignments validate synchronously (`UNSUPPORTED_OPTION` for unknown faces,
  `INVALID_VALUE` for non-strings) and a rejection leaves the stored faces unchanged;
  a view taken before a whole-object reassignment stays detached from the new faces.
  The compression × outputType matrix (every output type with `compression`
  unspecified/`true`/`false`, plus `stream()`) is verified through real Wasm by
  reading each ZIP entry's method.

### M1 unit 17 (blank-deck theme and body sizes)

- Blank builds (`base: null`) restyle master 0 to PptxGenJS 4.0.1 before the
  plan is applied: the theme colour scheme takes the `src/gen-xml.ts:1770`
  values (dk2 `44546A`, lt2 `E7E6E6`, accent1 `4472C4`, accent2 `ED7D31`,
  accent3 `A5A5A5`, accent4 `FFC000`, accent5 `5B9BD5`, accent6 `70AD47`,
  hlink `0563C1`, folHlink `954F72`) through the existing
  `master_theme_mut(0)` → `set_color`, and the master body style takes the
  `src/gen-xml.ts:1639-1649` sizes (lvl1 3200, lvl2 2800, lvl3 2400, lvl4–9
  2000) through the new `Presentation::set_master_text_size` (ADR-0012
  note). There is no plan field and no JS change: the restyle is part of
  blank-deck creation.
- Left unwritten because they already equal PptxGenJS's: dk1 (sysClr
  `windowText`/`000000`), lt1 (sysClr `window`/`FFFFFF`), title lvl1 (4400)
  and other lvl1 (1800).
- Loaded decks are never restyled: `load` → `write` with a plan that adds
  nothing still returns bytes identical to the base, and added slides leave
  the base's theme and master parts byte-identical (§4 locality).
- This resolves the §8 S1b note's "Inherited styles" candidate for blank
  decks: output that inherits a scheme colour or the body size now renders
  the same as PptxGenJS's. Known differences remaining for the harness's
  known-differences list: non-size body-style properties (bullet glyphs,
  indents, spacing) still follow the template, as do the title/other
  styles' non-size properties; per the owner decision of 2026-12-28 only
  rendering-visible differences are matched.

### M1 unit 16 (single-file entry and installed-tarball checks)

- **Export name (Q3 note 3, fixed).** `./pptxgenjs/bundle` serves
  `dist/pptxgenjs.bundle.js` (types `dist/pptxgenjs.bundle.d.ts`), built by
  `packages/pptx/test/build-pptxgenjs-bundle.mjs` via `build.sh`: the `./pptxgenjs` entry with the
  full shared Wasm inlined as base64, esbuild ESM, minified, the same shape as
  `./bundle`. It initializes its own Wasm instance from the inlined bytes and
  shares nothing with `./template` or `./pptxgenjs` (§6). No pptxgenjs-only
  Wasm build was added: it would drop only the template-side code (small next
  to the shared ooxml-pptx base) while adding a third Wasm build; revisit if
  the budget tightens.
- **Size budget.** Before the merge of main the bundle measured 4,736,846 bytes raw / 1,101,112
  gzip (`gzip -nc`). After merging main (units 4, 7 and 17 add Rust code) CI measured
  5,664,901 bytes raw;
  budget 6,450,000 bytes raw (+13.9 %), the same thinking as `./bundle`
  (3,000,000 over the measured 2,633,466). This build's `./bundle` is
  2,635,686 bytes and the shared Wasm 3,540,883 raw. `test/dist.test.mjs`
  enforces the budget.
- **Installed-tarball checks (criterion 8).** Node: `test/dist.test.mjs` (run
  by `test/ci-node.sh` against the packed tarball) covers native ESM import of
  both entries with export-shape parity and an interleaved write, a missing
  Wasm asset rejecting the node import with ENOENT while the single-file copy
  in the same tree still works, and the standalone bundle working with `fetch`
  deleted while carrying none of the template-JS markers the template bundle
  has; `test/pptxgenjs-model.test.mjs` adds the esbuild 0.28.1 bundling of
  `./pptxgenjs` (self-reference, node condition) whose metafile must exclude
  `./template` JS (`src/api.js`, `src/prompt.js`, `src/template*.js`) before
  the bundle runs a round trip in Node. Browsers (`test/ci-browser.sh`,
  Chromium 161.0.8219.4 and Firefox 162.0.1, Playwright 1.58.2 client):
  native ESM, the esbuild bundle and the single-file bundle each write the
  same ~22 KB deck (22,093 bytes in the final run, 22,095 in an earlier run;
  the exact size varies slightly with the wall-clock `created`); a 404'd Wasm
  asset rejects the entry
  import; the single-file page
  makes zero `.wasm` requests; the browser bundling step re-checks the
  metafile exclusion. On hosts where Playwright cannot install browsers
  (Ubuntu 26.04), `test/ci-browser.sh` falls back to cached executables
  (`CHROMIUM_PATH`/`FIREFOX_PATH` when set, else the newest cache entries),
  as in S1b.
- **Criterion 11.** No new check: `no_clock` (unit 1) still guards
  `SystemTime::now()`/`NewOptions::default`, the plan tests assert the
  output's `dcterms:created`/`modified` equal the plan's `created`, the e2e
  window check runs the blank-deck build in the pptx-node job, and the new
  browser pages run blank-deck builds in Chromium and Firefox.
- No plan change, no new refusal code, no new known difference. Mutations for
  each new check are listed in the PR body. CI wiring (a `pptx-browser` job on
  ubuntu-24.04 running `test/ci-browser.sh`) is proposed in the PR body;
  `.github` is untouched.
- **CI job (follow-up).** The `pptx-browser` job in `.github/workflows/ci.yml` (ubuntu-24.04,
  Node 24) now runs `test/ci-browser.sh` on pushes to main and on PRs touching the PPTX package,
  and the native ESM page additionally asserts that no `./template` JS (`src/api.js`,
  `src/prompt.js`, `src/template*.js`) is requested.

### M1 unit 5 (sections)

- Plan: `sections: [{ title }]` in final section order, and per-slide
  `section: { new: i } | null`. `{ existing, name }` parses but is refused:
  `SectionMismatch` on a blank deck, and any section content with a base is
  refused with `SectionsOnLoad` until the load unit (m1u13) lands (name
  collisions, the last-existing-section rule, Default-N joins).
- JS (`addSection({ title, order })`, `addSlide({ sectionTitle })`,
  `src/pptxgen.ts:640-652,693-710`): `order` follows splice (absent or 0
  appends, past the end clamps to the end, a middle position inserts an
  empty section and shifts existing slide references with their sections);
  untitled slides join a trailing Default-N section or
  start `Default-N` numbered from the default sections so far; titles take
  the first match, duplicates allowed. Refusals happen at the call and
  record nothing: `SECTION_ORDER` for a known title that is not the last
  section (§4b), `NOT_FOUND` for an unknown title (upstream only warns,
  `:695`), `INVALID_VALUE` for a missing/empty/non-string title, a
  non-integer or negative order (upstream coerces through splice), and a
  non-string sectionTitle. An empty-string sectionTitle counts as absent,
  as upstream's falsy check does (`:693,:697`).
- Rust validates before applying (`{ code, path, message }` with a JSON
  Pointer): dangling `new` indices, `new` together with `existing` or
  neither, `name` without `existing`, a null section after sectioned
  slides, and decreasing indices (which would reorder slides) are
  `InvalidPlan`; section titles allow any XML-legal text, including empty
  and duplicate titles. Application calls `add_section` once per plan
  section in order, each splitting the last section at its first slide
  (equal boundaries stay empty); leading unsectioned slides gather into
  the implicit `Default Section`. `move_slide_to_section` stays unused
  until the load unit.
- Known differences (no `known-differences.json` yet): slides before the
  first `addSection` sit in `Default Section` while upstream leaves them
  outside every section (`:693-710` do nothing without sections); joining
  a non-last section is refused while upstream writes a deck whose
  sections do not concatenate to `p:sldIdLst`; an unknown `sectionTitle`
  is refused while upstream warns and leaves the slide outside sections;
  negative/non-integer orders and falsy non-string titles are refused
  while upstream coerces them through splice and the falsy check.
- Mutations, each shown to fail a test: middle insertion left slide indices unchanged; Default-N `+1` dropped; the
  last-section comparison replaced; the unknown-title threshold lowered;
  the title non-empty and order positivity checks dropped; the
  default-type join flipped to user type; the dangling-index `>=`
  weakened to `>`; the reorder guard weakened; the leading-null guard and
  the SectionsOnLoad condition disabled; the application boundary zeroed.

### M1 unit 6 (slide background and slide number)

- Plan slides gain `background` (`{ solid: { rgb | scheme, alpha? } }`; image
  backgrounds are m1u10) and `slideNumber` (`{ rect, align, body, run }`).
  Rust applies them with `SlideMut::set_background` and `add_slide_number`
  (always with an explicit rect), then paragraph `align`, body
  `anchor`/`insets`, and `format_range` over the field's cached text for the
  run. New refusal paths sit under `/slides/N/background` and
  `/slides/N/slideNumber` with the existing codes (`InvalidPlan`,
  `ValueOutOfRange`, `InvalidXmlChar`); each refusal test asserts the loaded
  base is unchanged.
- JS contracts `slide.background` (`color`, `transparency`) and
  `slide.slideNumber` (`x y w h`, `align`, `bold`, `color`, `fontFace`,
  `fontSize`, `margin`, `valign`) mirror the upstream sldNum output
  (`src/gen-xml.ts:698-749`): `x`/`y` default to 0, `w`/`h` to 800000/300000
  EMU (a numeric 0 too, `:710-711`), the margin array is top/right/bottom/left
  (unlike text margins at `:397-400`), `fontSize: 0` behaves as missing, and
  the size block defaults to 12 pt when a colour or face is set (`:734-739`).
  `fontFace` sets the Latin, East Asian and complex-script typefaces (`:737`).
  Anything else is `UNSUPPORTED_OPTION`; `align: 'justify'` (silently `l`
  upstream, `:742-745`), a non-boolean `bold`, and a missing background
  `color` (warn-and-black upstream) are `INVALID_VALUE`.
- Known differences from upstream: run formatting is written on the field's
  `a:rPr` instead of the list style's `a:defRPr` (same rendering; §3 allows
  no `lstStyle` API); the slide number is not copied into the master
  and default layout (already listed under output quirks). This unit refused
  `slide.bkgd` and `slide.color`; by the owner decision of 2027-01-01 both are
  implemented in M1 unit B (below), which also says which `bkgd` cases stay refused.
- The `slide.background` and `slide.slideNumber` getters return the assigned
  options deeply frozen (mutation throws `TypeError`): upstream serializes
  the getter object itself at export (`src/slide.ts:80-154`), while this API
  normalizes at assignment, so a mutable getter would let reads diverge from
  the written deck. The `.d.ts` marks the option fields `readonly` (a known
  difference from upstream's mutable types).

### M1 unit 8 (shape formatting: rectRadius, line, shadow, rotate, flip)

Plan v1 gains shape `rot` (`ST_Angle`, i32 range), `flipH`/`flipV`,
`geometry.adj` as `[[name, value]]` pairs applied with `set_adjustment`,
`line.dash`/`head`/`tail` (preset dash, head/tail arrowhead types only), and
`shadow` as `{ "outer" | "inner": { blur, distance, direction, color: { rgb },
alpha } }` (EMU, EMU, 60000ths of a degree, 6-digit hex, 1000ths of a percent)
applied with `set_shadow`. `shadow: { "type": "none" }` and an absent shadow
both record nothing. With `type: 'none'`, both add methods still validate
all supplied shadow values before omitting the shadow (§5).
Placeholder overrides of the new fields are refused with
`UnsupportedInUnit`; an unknown adjustment name fails at apply time with
`UnknownAdjustment` at `geometry/adj/N`. Ranges reuse `InvalidPlan` (bad enum,
bad hex, `{"none": true}`) and `ValueOutOfRange` (both bounds of `rot`, `blur`,
`distance`, `direction`, `alpha`).

JS follows the upstream rules with `src/<file>:<line>` comments: `rectRadius`
(`gen-xml.ts:489-490`, inches × EMU × 100000 / smaller side, rounded), rotation
(`gen-utils.ts:97-99`, one −360 correction), flips (`gen-xml.ts:153-154`), line
dash/arrowheads (`gen-xml.ts:511-513`), and the § Milestones "Shadow values"
rules (falsy numerics become the defaults 8/4/270/0.75; `angle` range-checked
before rounding; `opacity` 0–1; colour 6-digit hex with one leading `#`
stripped; missing/invalid `type` refused).

New JS refusals: `INVALID_VALUE` for a truthy `rectRadius` on a preset lacking
the exact `adj` guide (`roundRect` and `round1Rect` both support it),
non-finite/negative/unrepresentable (including an adj outside i64) `rectRadius`, non-boolean flips,
`dashType` outside the upstream eight, arrowheads outside the six, shadow
`angle`/`opacity` outside 0–359/0–1, non-numeric shadow values including `NaN`,
and invalid shadow colours including scheme names and falsy non-hex values
(only an omitted or undefined colour defaults to black); `UNSUPPORTED_OPTION` for `line.type`,
`line.transparency`, text lines with dash/arrowheads but without both width and
colour, and `shadow.rotateWithShape`. Empty and partial shape lines keep the
unit 2 defaults (1 pt / `333333`); `folderCorner` stays refused.

Known differences from upstream: a truthy `rectRadius` on presets without an
`adj` guide is refused (upstream writes a bogus guide); `rectRadius` accepts
any finite non-negative number (upstream documents 0.0–1.0 but applies the
formula to any value); falsy-but-invalid `rotate`/`rectRadius` (`false`, `''`,
`null`, `NaN`) and numeric strings for shadow numerics are refused (upstream
ignores or coerces them); `dashType` values outside the upstream eight are
refused in JS although valid OOXML (`dot`, `sysDashDot`, `sysDashDotDot`);
an omitted `dashType` on a shape writes no `prstDash` (upstream writes `solid`,
same rendering); shadow colours are upper-cased (upstream writes them as
given); `rot="0"` is never written (upstream writes it when rounding reaches
0, same rendering). Negative `rotate` is accepted and written, as upstream.

Review round 1 (M1, m1): upstream's addShape does not call `correctShadowOptions`
(`gen-objects.ts:669-`), so a shape shadow `angle` is `Math.round(angle * 60000)`
(`0.4` gives `dir="24000"`, `45.5` gives `2730000`) with no early rounding; ours
matches. addText and images round the angle first (`0.4` becomes 0, then the 270
default). Known differences: upstream's addShape does not strip a leading `#` from
the shadow colour (ours does, and refuses out-of-range angles and opacities on all
three paths); upstream's shape/text `a:innerShdw` is opened and closed with
`</a:outerShdw>` (`gen-xml.ts:528,531`, broken XML), ours writes a correct
`a:innerShdw`.

### M1 unit 9 (hyperlinks)

- Plan: `shape.link` and `run.link`, each `{ url, tooltip }` or `{ slide, tooltip }`.
  `slide` is the 1-based position in the final deck (existing slides plus plan
  slides). Run links keep the run's own colour (`ahyp:hlinkClr val="tx"`, as
  upstream writes when the run has a colour, `src/gen-xml.ts:1014-1020`); shape
  links write no colour extension (upstream `src/gen-xml.ts:414-419`).
- JS accepts `hyperlink` in `slide.addShape` options, top-level `slide.addText`
  options (as the shape's click action) and run options. A linked run without
  an underline gets `u="sng"`, even for explicit `underline: false`
  (upstream `src/gen-xml.ts:975-977`). Empty text and numeric zero are dropped
  as upstream does, except a linked empty run is kept so Rust validates the
  target (fail closed: otherwise an out-of-range slide would escape
  `LinkSlideNotFound`).
- Rust checks the slide range and the url/slide exclusivity before applying
  anything: exactly one of `url` and `slide` (`InvalidPlan`), and
  `1 ≤ slide ≤ final slide count` (`LinkSlideNotFound` at `…/link/slide`,
  ADR §2). URL and tooltip validity is checked when the link is written
  (`UnsafeLinkScheme`, `InvalidLinkUrl`, `InvalidXmlChar`, reusing the link
  writer's refusals); `build` is all-or-nothing, so either failure returns no
  output. All slides are created before any object is applied, so forward
  references resolve.
  Links are allowed on cloned placeholders.
- Pictures: resolved in M1 unit 10 (below); `slide.addImage` takes `hyperlink` like `addShape`.
- Known differences from PptxGenJS 4.0.1: a top-level `addText` hyperlink is a
  shape link only and runs do not inherit it (upstream's scalar form links the
  run too, its array form writes a corrupt `rIdundefined`); a non-object
  hyperlink, an empty `url`, and `url` together with `slide` are refused at the
  call (upstream ignores the first and writes a slide-typed relationship for
  the URL in the last case, `src/gen-objects.ts:1221-1226`); an absent tooltip
  writes no `tooltip` attribute (upstream writes `tooltip=""`).

### M1 unit 14 (plan JSON Schema and compat table)

- `crates/ooxml-pptx-wasm/plan.schema.json` is generated from the plan types by `schemars`
  (a dev-dependency, `#[cfg_attr(test, derive(JsonSchema))]`, same as `ooxml-docx-wasm`; the
  Wasm build is unchanged). `Number` ranges and `Token` enum values flow from the types;
  `deny_unknown_fields` becomes `additionalProperties: false`; `base` is required but nullable.
  The Rust test `schema_file_matches_the_types` is the `--check` (it compares JSON values, not
  text, because `preserve_order` can reorder keys); `OOXML_UPDATE_SCHEMA=1` rewrites the file.
- `packages/pptx/test/pptxgenjs-model.test.mjs` validates every plan the normalizer emits
  against that schema (`plan-schema-validate.mjs`, a small validator for the keywords the schema uses).
- `node packages/pptx/test/generate-compat-table.mjs [--check]` renders the option-contract
  table into `packages/pptx/test/pptxgenjs-compat-table.md` (xlsx table shape).
- The schema checks shape and ranges only; cross-field rules (plan version 1, hex digest,
  timestamp, link exclusivity) stay in `parse`.

### M1 unit 13 (load extension and existing-deck tests)

- **Entry.** `PptxGenJS.load(bytes)` (static, async; `Uint8Array`, `ArrayBuffer`, views, `Blob`)
  copies the bytes, calls the new backend function `inspect` (the entries now pass
  `{ build, inspect, blankDeckInfo }`) and returns an instance carrying the copy as `base`; other
  input is `INVALID_VALUE`, an `inspect` failure is `BUILD`. The type is in `pptxgenjs.d.ts`.
- **Plan.** `inspect`'s layout objects gain `type` (`p:sldLayout@type`). A loaded plan has
  `base: { sha256 }`, `presentation` with only assigned fields (no `slideSize`, no
  default props), `sections` holding only the new sections and `section: { existing: i, name }`
  for a slide that joins the deck's last section (`{ new: i }` counts new sections only).
- **JS.** A loaded instance starts with no props (getters read `undefined` until assigned: a known
  difference, upstream returns its constructor defaults). `pres.layout` takes a layout of the deck's
  size (no-op) and refuses another size (`INVALID_VALUE`, §4); `pres.theme = …` is
  `INVALID_VALUE`. `addSlide` accepts `masterName` and `layoutPart` on a loaded deck only (a blank
  deck keeps `UNSUPPORTED_OPTION`; contract `pres.addSlide.loaded`): `masterName` is looked up among
  the deck's `p:cSld@name`s (`NOT_FOUND`, `AMBIGUOUS`; both options together are `INVALID_VALUE`);
  without either, the first master's `type="blank"` layout (`NOT_FOUND`/`AMBIGUOUS`). Session-defined
  layouts come first once `defineSlideMaster` (ADR-0036) exists in this entry; it does not yet, so
  that step is empty. `addText({ placeholder })` takes a shape name or `{ type, idx }`; zero matches
  `NOT_FOUND`, several `AMBIGUOUS`, `dt`/`ftr`/`sldNum` `UNSUPPORTED_OPTION`, a placeholder used twice on a
  slide `INVALID_VALUE`. With a placeholder, `x`/`y`/`w`/`h`/`fill`/`line`/`shape` are
  `UNSUPPORTED_OPTION`; only assigned body options and run colours are written, so the layout's
  values are inherited (no black default; `transparency` without a colour is `INVALID_VALUE`).
  Sections (§4b): existing sections count in `order` (`SECTION_ORDER` before an existing one);
  a title equal to an existing section's, or a `Default-N` that the deck already has, is
  `INVALID_VALUE`; `sectionTitle` of an existing non-last section is `SECTION_ORDER`.
- **Rust.** `SectionsOnLoad` is gone. New refusals, all `InvalidPlan` unless noted:
  `{ existing, name }` that is not the deck's last section or has another name (`SectionMismatch`
  at `/existing` or `/name`; also on a deck without sections); a null section on a deck that has
  sections; `existing` after a `new` slide; a new section title equal to an existing one
  (`/sections/k/title`). Application: slides joining the last section are moved into it with
  `move_slide_to_section` (add_slide would follow the previous slide's section, wrong when the last
  section is empty); the first new section's boundary counts the deck's slides. A plan that adds
  nothing returns the base bytes, now including one with no new sections.
- **Tests.** `crates/ooxml-pptx-wasm/tests/load.rs` runs (a)–(d) on `poi/sample.pptx`,
  `project/powerpoint-mixed-deck-resaved.pptx`, `open-xml-sdk/animation.pptx` and the section
  rules on `libreoffice/slide-sections.pptx` (3 masters) and `poi/bug65551.pptx` (empty last
  section); `pptxgenjs-e2e.test.mjs` runs the same through the Wasm on two fixtures. The fixture
  made in PowerPoint with two masters and sections is owner-inbox 4:
  `powerpoint_two_masters` in `load.rs` names `project/powerpoint-two-masters-sections.pptx` and
  is `#[ignore]` until it exists. (b), the dump comparison with the demos, needs the demo
  harness and is not part of this unit.
- Mutations, each shown to fail a test: the empty-plan shortcut condition (sections), the
  `move_slide_to_section` call, the existing-name collision, the last-section and name comparisons,
  the `existing`-after-`new` guard, the null-on-sectioned guard, the boundary offset; in JS the
  `order < existing` guard, the `AMBIGUOUS` threshold, the loaded size check, the theme refusal,
  the no-defaults props, the blank-type filter, the `Default-N` collision, the inherited colour,
  the used-placeholder check, the `dt`/`ftr`/`sldNum` check and the existing-section index offset.
- **`section: null` on a sectioned base (review m2 of #803).** Settled by §4b: the JS layer never
  sends `null` for a slide on a deck with sections (an untitled slide starts a new `Default-N`, as
  upstream's CASE 2 does), and the backend refuses `null` there with `InvalidPlan` at
  `/slides/N/section` rather than letting `add_slide` put the slide in the last section. Tests:
  the loaded-deck `Default-N` case in `pptxgenjs-model.test.mjs` and `existing_section_refusals`
  in `load.rs`.
- **Review round 1 of #861.** M1: on a sectioned base every new slide (joining or in a new section)
  is moved to the last existing section before `add_section` splits it, so new sections always follow
  all existing ones, also when the last existing section is empty (`new_sections_follow_an_empty_last_section`).
  m1 (known over-refusal): duplicate existing names resolve to the first match as upstream (`:694`);
  when that is not the last section the call is refused (`SECTION_ORDER`), e.g. `A, B, A` with `sectionTitle: 'A'`.
  m2: `placeholder: name` is converted to `{ type, idx }`; when that selector matches several layout
  placeholders the call is refused (`AMBIGUOUS`) instead of failing at write time (§5).

### M1 unit 10 (addImage and image backgrounds)

- **Plan v1** gains a top-level `media: [{ kind: "png" | "jpeg" | "gif", len }]`, a picture object
  `{ kind: "picture", name, rect, rot, flipH, flipV, shadow, media, altText }` and slide
  `background: { image: { media } }` (`media` indexes the list). Per the S1b result the plan stays JSON
  text; the media bytes cross the boundary as one buffer, the items concatenated in plan order
  (`build(base, plan, compressed, media)`; native `build_with_media`). The `media` plan key is omitted
  when there is none.
- **Rust checks** (before anything is applied): the lengths sum to the buffer length (`InvalidPlan`
  at `/media`), each `len` is at most 16 MiB (`ValueOutOfRange`, provisional until §8 fixes the limit),
  each item's magic number matches its declared kind (`MediaKindMismatch` at `/media/N/kind`), an
  object's `media` and a background's `image/media` are in range (`InvalidPlan`), and a picture carries
  no shape-only field: `placeholder`, `geometry`, `textBox`, `fill`, `line`, `paragraphs` and a non-empty
  `body` are `InvalidPlan` (`link` is allowed, below). The media length sum uses `checked_add`; an overflow
  (wasm32) is the same `InvalidPlan` at `/media` as a length mismatch. Undecodable images fail at apply time with `UnsupportedImage` at
  `/slides/N/objects/M/media`. Pictures use `add_picture`, `set_name`, `set_rotation`/flips,
  `set_alt_text` and `set_shadow`; backgrounds use `SlideBackground::Picture`.
- **JS** (`slide.addImage`, `slide.background`): rules cite `src/gen-objects.ts:385-470`,
  `src/gen-xml.ts:556-628`, `src/gen-media.ts:54-102`. `data` needs a base64 header and a valid base64
  payload (MIME subtype in any case; no MIME means png, as upstream); the kind is the MIME type or, for `path`, the extension (`jpg` is `jpeg`). Defaults: `x`/`y`
  0, `w`/`h` 1 inch when falsy (`undefined`, `null`, `false`, `0`, `""`, `NaN`), `objectName` `Image N` with N the images already on the slide, `descr`
  `altText || path || 'preencoded.png'`. Rotation, flips and shadow follow the addText/addShape rules
  (angle rounded first, as upstream does for pictures). Sources are read at `write()`: Node `fs`, Node
  `https` (200 only, size-capped), browser `fetch`; a failed read rejects the write with `MEDIA_LOAD`.
  A source used twice is one media item.
- **Picture links (round 1 M2):** `addImage({ hyperlink: { url | slide, tooltip } })` becomes the picture's
  `link` with the same JS rules as `addShape` (src/gen-objects.ts:1211-1228; src/gen-xml.ts:575-580 writes
  `a:hlinkClick` in `p:cNvPr`). Rust validates and writes it through the shape path (slide range check
  `LinkSlideNotFound`, `set_action`, so `UnsafeLinkScheme` and `InvalidLinkUrl` are the same refusals).
- **Kind from the bytes (round 1 m2):** upstream writes the bytes whatever the extension or MIME says, so
  at `write()` the kind is taken from the magic number of the loaded bytes (PNG, JPEG, GIF); a `.jpg` that
  holds a PNG is written as PNG. Bytes of no known type keep the declared kind and Rust refuses them
  (`MediaKindMismatch`); the error carries `source` (the `path`, or the head of the data) for the image.
- **Refused:** `sizing`, `rounding`, `placeholder` and SVG
  (`UNSUPPORTED_OPTION`; SVG, `sizing` and `rounding` are m1u12); a nonzero `transparency`
  (`UNSUPPORTED_OPTION`: `ooxml-pptx` has no picture `alphaModFix` API); `data` and `path` together,
  neither, a missing base64 header, a bad payload, an unknown type, `http:` paths, and data over 16 MiB
  (`INVALID_VALUE`). A background image together with `color` or `transparency` is `INVALID_VALUE`
  (upstream drops the colour silently, `src/gen-xml.ts:90-93`).
- **Known differences:** upstream drops an image with a missing source or header after a console
  error (ours refuses); it checks no HTTP status on https and substitutes a placeholder image on a
  failed read (ours rejects the write); `http://` paths go through `https.get` upstream and fail
  there (ours refuses them in the call).

### M2 unit 2 — defineSlideMaster (continuation of M1 unit 3)

- Plan v1 accepts optional `layouts[]` as in §1 and `layout: { defined: i }`.
  Existing references still use the pre-build snapshot. A defined layout may
  use a slide object selector `placeholder: { name }`. Rust resolves it to
  the actual type and idx before cloning because ADR-0036 allocates indices
  against master 0 and ADR-0012 regenerates slide shape names.
- Empty or duplicate layout and placeholder names, bad kinds, mixed name
  selectors and invalid references fail with `InvalidPlan` at the offending
  field. Missing named slots return `PlaceholderNotFound`. JS rejects
  collisions with `INVALID_VALUE` and unsupported keys with `UNSUPPORTED_OPTION`.
  For compatibility with the earlier entry an empty options object still
  raises `UNSUPPORTED_API` and blank decks enable masterName after the first
  definition.
- Fixed text, rect, line and image objects reuse slide normalization at
  definition time. Layout links and placeholder styling are outside this
  subset. Placeholders take name, type (default body), x/y/w/h and prompt
  text. Known difference: upstream writes no `p:ph@type` when `type` is
  omitted (an `obj` placeholder); `PlaceholderKind` has no such kind, so
  we write `body`. The layout's slide-number placeholder holds an
  `a:fld type="slidenum"` with the requested size, bold, colour and font
  (`LayoutMut::add_slide_number`, PR #877 M1, resolved). Fixed objects precede placeholders in the layout. The layout has
  a slide-number placeholder and slides get the formatted number field
  unless overridden. The master receives no number copy. Only the first
  master and its relationships register new layouts.
- For a defined layout, omitted slide `slideNumber` inherits the definition,
  explicit `null` suppresses the slide field and an object overrides it.
  The getter starts with the frozen definition options. Inspection exposes
  `masters[].placeholderIndices` so synchronous selectors can mirror ADR-0036
  before writing (title has no idx, other slots take free indices from 10).
  Rust still checks selectors against the created layout.
- `addText` rejects `pic`, `chart`, `tbl` and `media` placeholders with
  `UNSUPPORTED_OPTION` before recording, whether selected by name, type
  or index. A layout prompt does not enable text editing.

### M1 unit 11 (heading table)

- An omitted cell `border` leaves all four edges empty. An explicit
  `border: null` raises `UNSUPPORTED_OPTION`. Only individual entries
  in the four-edge array may be `null`.

- `slide.addTable` accepts the one-row heading-table form only: exactly one
  row of `{ text: string, options }` cells with `color`/`margin`/`align`/
  `border` cell options and `x`/`y`/`colW` table options. Anything else is
  refused at the call with nothing recorded: unknown option keys with
  `UNSUPPORTED_OPTION`; non-heading shapes (several rows, plain-string cells,
  run-array or numeric text, scalar `colW`, `justify`, margin arrays,
  non-4-item or object-form borders, border items with `type`) with
  `UNSUPPORTED_OPTION` or `UNSUPPORTED_API`; malformed values (empty rows,
  `colW` length mismatch, bad colors, negative `pt`, out-of-range numbers,
  differing shared vertical borders) with `INVALID_VALUE`. Omitted `x` and
  `y` default to 457,200 EMU. With a `colW` array the frame is 75 % of the captured width by 914,400 EMU (9,144,000 ×
  914,400 on `LAYOUT_WIDE`); the grid is `inch2Emu(colW[i])` per column
  (8,229,600 + 3,044,952 for the demos' `[9, 3.33]`). A one-item `colW`
  follows `floor(colW[0] × n)` through the omitted-`colW` path (corrected
  by the PR #889 round 1 note: `[30]` is a 54,864,000 EMU frame with 30 EMU
  per column). Cell text line breaks (`\n`,
  `\r\n`, lone `\r`) split paragraphs, so no recorded run contains a line
  break.
- To satisfy Rust `add_table`, the facade rejects more than 1,000 columns
  or a resolved frame width below one EMU per column with `INVALID_VALUE`
  before recording. A one-inch layout with omitted `colW` yields zero width.
- M1 unit 11 follow-up for criterion 2. Omitting `colW` selects the
  inch-floored slide width after two half-inch margins. The stored width
  goes through the 20 test before division across columns, with each
  column rounded separately (`src/gen-objects.ts:859,903,909`,
  `src/gen-xml.ts:138,203-210`). On LAYOUT_WIDE two cells get 5,486,400
  EMU each in a 10,972,800 EMU frame. Explicit `colW: undefined` remains
  `INVALID_VALUE`. This uses the existing plan fields.
- Plan: slide objects are buffered as raw JSON (top-level duplicate keys
  refused while buffering, nested ones by derived decoding with the
  enclosing path and the key named in the message) and dispatched on `kind`
  (`shape`, `table`) with the object's path,
  so table errors keep absolute JSON Pointers. A `table` object carries `rect`, `grid`
  (EMU per column), `rowHeights`, and `rows` of cells with `paragraphs` (the
  shape run shape), `margins` (left, top, right, bottom) and `borders` (per
  side, null or `{ w, solid }`). M2 widens validation (several rows, spans,
  fills) without changing this format. Rust refuses `rows` of length ≠ 1
  with `UnsupportedInUnit`, structural mismatches (grid/cell counts, empty
  rows, differing shared edges) with `InvalidPlan`, and out-of-range
  widths/heights with `ValueOutOfRange`; table border colors take no alpha.
  Application goes
  through `add_table`, `table_mut` (`set_column_width`, `set_row_height`,
  `set_margin`, `set_border`), `table_cell_mut` and `set_rect` (the frame is
  restored after the size edits move it to the grid total). New refusal
  tests assert no bytes are produced and the loaded base is unchanged.

| Option | Known differences and exceptions for PptxGenJS 4.0.1 |
| --- | --- |
| Cell border `pt` | Under the §5 exception, any non-number (including a numeric string) becomes 1 pt (`src/gen-objects.ts:810`). Numeric values retain their point size. |
| Other `colW` length mismatch | M1 raises `INVALID_VALUE`. Upstream warns and discards the array. |
| Explicit `colW: undefined` | M1 raises `INVALID_VALUE`. Omit the key for automatic sizing. |
| Different borders on a shared edge | M1 raises `INVALID_VALUE` because the Rust writer sets both sides together. Rust returns `InvalidPlan` at the later cell’s `borders/left`. Upstream writes them independently (`src/gen-xml.ts:344-362`). |

- Owner decision (2026-12-30, M1 unit 11): keep the shared-edge refusal
  above as a known difference. Compare the two lines after normalizing
  border widths and colors. A later unit will add independent edge writes
  to the public Rust API (see ADR-0013 §3 for `set_border`).

### PR #889 round 1 (M1 unit 11 corrections)

- M1: a one-item `colW` with several cells matches PptxGenJS 4.0.1.
  Upstream stores `opt.w = Math.floor(colW[0] * n)` and unsets `colW`
  (`src/gen-objects.ts:891-894`), so the frame and grid come from the
  stored width exactly as with an omitted `colW` (`src/gen-xml.ts:203-210`).
  This replaces the m3 text "that width for every column" and the known
  difference row for it. A width that floors to zero is refused with
  `INVALID_VALUE` (`w`), as for a zero default frame.
- M2: table `x`/`y` get the write-time `getSmartParseNumber`
  (`src/gen-xml.ts:136-137`) after the add-time 100 rule and the 20 test:
  a stored value below 100 is inches again (`x: 0.00003` writes 24,688,800
  EMU) and a result outside the valid coordinate range is refused with
  `INVALID_VALUE` before anything is recorded (`x: -1`).
- m1: the plan schema (`plan.schema.json`) now covers the table types, and
  `Object` has a hand-written `JsonSchema` (`anyOf` shape or table).
- Table cells accept the paragraph fields of shapes, but run links in cells
  are refused with `UnsupportedInUnit` until M2 (targets are resolved for
  shapes only).

### M1 unit 12 (addImage: SVG, sizing, rounding)

Unit 10 refused these; this unit supports them (owner decision 2026-12-30: SVG fallback follows PptxGenJS 4.0.1).

- **Plan v1** picture object gains `svg` (media index of an `svg` item; `media` is then its PNG fallback), `crop`
  `{ l, t, r, b }` (each `i32` since M1 unit 18, thousandths of a percent, written as `a:srcRect`) and `rounding: true`
  (clip to `ellipse`, `src/gen-xml.ts:611`). The media `kind` list gains `"svg"` (no magic number: the bytes must be UTF-8;
  ooxml-pptx's `add_picture_with_options` then refuses a DTD, `foreignObject`, `script`, every `href`/`src` that is not `data:` and CSS URLs; Rust adds the `data:` refusal).
  All three fields are picture-only (`InvalidPlan` on a shape).
- **Rust checks** (before anything is applied): `svg` must index an `svg` item (`InvalidPlan` at `…/svg`), the fallback `media`
  must be `png` (`InvalidPlan` at `…/media`), an edge outside the i32 range is `ValueOutOfRange` at `…/crop/<edge>`, opposite edges totalling
  100000 or more are `ValueOutOfRange` at `…/crop`. A refused SVG is `UnsupportedImage` at `…/svg`. Every refusal builds nothing (`Err ⇒ no output`).
- **SVG fallback** (`src/gen-media.ts:136-190`): one SVG is two media items, the SVG and a PNG. Node keeps upstream's fixed
  `IMG_BROKEN` (`src/core-enums.ts:767`, 100×119, copied to `img-broken.mjs`). With a DOM (`document` and `Image`) the SVG is drawn on a canvas at its own size
  (`createSvgPngPreview`). **Order**: the build runs first with `IMG_BROKEN`, so Rust's SVG checks decide before anything is rasterized;
  only an accepted build is followed by the rasterization and a second build. Either zero dimension, a tainted canvas or an empty PNG
  rejects the write with `MEDIA_LOAD` before the second build. A Rust refusal of the fallback retains its `BUILD` error
  and media pointer, with `source` identifying the original SVG.
  No option takes a caller-supplied PNG.
- **sizing** (`src/gen-xml.ts:46-78,593-601`): upstream takes the object's own `w`/`h` as the image size (it never reads the file), the box defaults to that size,
  the extent becomes the box and `x`/`y` stay. `cover`, `contain` and `crop` use upstream's formulas verbatim (rounded per edge). A falsy `type` records nothing.
  `sizing.w/h/x/y` accept the same inch/EMU/percent forms as `w`/`h` (negative `x`/`y` refused).
- **rounding**: boolean only (`INVALID_VALUE` otherwise; upstream treats other types as `false`). `true` is an ellipse, as upstream, not `roundRect`.
- **Known differences**: (1) Resolved in **M1 unit 18** (owner decision 2026-12-30).
  Negative rounded `a:srcRect` edges now support padding for `contain` and oversized `crop`.
  An oversized `cover` scales before trimming and keeps nonnegative edges (`src/gen-xml.ts:47-55`).
  An edge outside the signed 32-bit range causes `INVALID_VALUE` at `sizing` before recording.
  (2) A DOM shim in Node rasterizes like a browser.
  (3) Upstream's `rounding` and `sizing` on a placeholder image are out of scope (`placeholder` stays refused).
  Owner decision (2027-01-01): `addImage({ placeholder })` stays refused and stays out of M2 (`demo_master` 4).
- **Layouts** (PR #903 review M1): `LayoutMut::add_picture_with_options(rect, bytes, PictureOptions)` is new public API in ooxml-pptx
  (same options and refusals as `SlideMut::add_picture_with_options`; `PictureOptions`, `PictureCrop`, `PictureGeometry` are the ADR-0012 §4 types).
  The wasm builder uses it for pictures in `layouts[i].objects` (svg, crop, rounding as on slides; a refused SVG is `UnsupportedImage` at
  `/layouts/i/objects/j/svg`). A layout background SVG is refused: `UnsupportedImage` at `/layouts/i/background/image/media`
  (as slide backgrounds). Both have `Err => no output, base unchanged` tests.
- **More known differences** (PR #903 review): (4) m1: for a path-sourced SVG upstream leaves the SVG bytes in the `.png` part
  (`src/gen-media.ts:139` only applies to `data`); ours always writes a PNG fallback (IMG_BROKEN or rasterized). (5) n1: the rasterization
  refuses a zero width or a zero height; upstream refuses only when `width + height === 0` (`src/gen-media.ts:166`).
  (6) m2: when rounded opposite crop edges total 100000 or more, `addImage` throws `INVALID_VALUE` at `sizing` at call time (upstream writes the invalid `srcRect`).
  Crop percentages use upstream's order of operations, `Math.round(1e5 * (l / w))` (M2).
- **SVG reference policy** (review round fix): Rust refuses an `href`/`src` that starts with `data:` (`UnsupportedImage` at `…/svg`)
  before calling ooxml-pptx, which alone accepts it (§2). ooxml-pptx still refuses a same-document `#fragment` href and `url(#id)`,
  which §2 permits: a known difference that is stricter than §2 (fail closed). Unit 12 retains the public ooxml-pptx validator’s stricter behavior.
- Every SVG media index must occur in a picture’s `svg` field so the writer checks its XML and references.
  Unused SVG entries give `InvalidPlan` at `/media/{i}`. An SVG in a plain picture or background gives
  `UnsupportedImage` at the offending `media` field, even if the bytes also pass raster detection.
- Background images still refuse SVG (`UNSUPPORTED_OPTION`).

### M2 unit 1 — addTable (continuation of M1 unit 11)

The v1 plan retains the heading form. Each row lists the cells starting in
it, skipping positions covered by earlier spans. Optional cell fields are
`colspan` and `rowspan` (1–1000, default 1), `anchor` (DrawingML vertical
alignment), and `fill` (RGB or scheme color with optional alpha).
Cell fills map transparency to alpha via src/gen-utils.ts:197-200.
`TableMut::set_solid_fill` validates a `ColorSpec` and writes its color
transforms using the same guarded cell edit as `set_fill`.
Borders still reject alpha. Runs can set paragraph alignment and bullets
including numbering. Empty linked runs survive normalization even for an
empty array or newline-only cell, so slide targets are checked. (Replaced for the empty array by the note "M2 の生成ケースと golden の
仕組み", PR #1009 m3: an empty run array writes no run and no link, as upstream,
so its cell or table hyperlink is not checked; an empty string or newline-only
cell still keeps its linked run.) Paragraphs use
the existing run font and link fields. JS resolves table, cell and run
defaults in that order. The default font size remains 12 pt. Without
`rowH`, an explicit height is divided across rows, otherwise row heights
are zero. Frame dimensions remain independent of grid and row totals.

JS rejects unknown keys (including autoPage) and unsupported border types with `UNSUPPORTED_OPTION`. It requires one height per
row for array rowH, a complete rectangular grid, and at most 1000 rows
and columns. Both sides limit each expanded table to 10,000 physical
cells before creating the grid, including positions covered by spans.
Invalid sizes, overlaps and gaps raise `INVALID_VALUE`.
Rust checks the compact grid independently and reports `InvalidPlan`,
`ValueOutOfRange` or `LinkSlideNotFound` with the original cell index.
Slide links use the completed deck, including forward targets.

Known differences include strict array lengths and span bounds, the M1
shared-edge check between adjacent entries in the same row (including dash pattern),
and solid or absent borders for cell-specific overrides. Top and bottom borders are independent across
rows via `set_cell_edge`. Merged cells use the public writer's canonical
merge markup. Table-level italic and hyperlink also served as defaults in
this facade, extending the inheritance list in src/gen-xml.ts:302-304. (Reversed by the owner on
2027-01-01: they are now refused at the call, with table-level `underline: true`; see the last
paragraph of this note.)
A cell whose text has internal newlines and also ends with one (`"A\nB\n"`)
is split into paragraphs at the internal newlines and the trailing newline is
dropped. Upstream skips the split when the text ends with a newline
(src/gen-xml.ts:1216) and writes the CRLF raw inside one `a:t`; Rust refuses
line breaks inside a run, so this is a known difference.

Table run lists split into paragraphs by the raw run `align` as addText does
(an item without options takes the cell's align), and `{text: 0}` as an object
cell or run is empty as upstream (a plain `0` cell stays "0"). `valign` also
accepts `C`, `M`, `t`, `b` and `ctr` as upstream maps. Known differences
(PR #905 review m1, m3): a linked run inherits the cell or table `color`
(upstream does not; shared follow-up with addText, src/gen-xml.ts:1292);
`h: 0` is refused (upstream writes a 914400 frame); a one-row table with
`rowH: [0]` and `h` divides `h` (upstream gives the row height 0).

The presentation exposes frozen `colors` and `SchemeColor` maps for the ten
theme tokens. Table-level `type: "dash"` passes through each inherited edge
as optional `dash: "sysDash"` (src/gen-xml.ts:357). Other plan dash strings
raise `InvalidPlan`. Omission preserves the solid heading border format.

**Owner decision (2027-01-01), which changes this note's earlier decision.** The table-level
extension above is dropped because upstream ignores these values (`src/gen-xml.ts:302` passes only
`align`, `bold`, `border`, `color`, `fill`, `fontFace`, `fontSize`, `margin`, `textDirection`,
`underline` and `valign` to the cells, and `underline: true` becomes `{ style: 'sng' }` only in addText,
`src/gen-objects.ts:1083`, `src/gen-xml.ts:969-977`). `slide.addTable` now refuses at the call, with
`UNSUPPORTED_OPTION` at `slide.addTable.<key>` (§5: the call throws, nothing is recorded, the deck is
unchanged): `italic: true`, `underline: true` and any valid `hyperlink`. An invalid value still raises
`INVALID_VALUE` first; `italic: false`, `underline: false` and an underline object stay accepted (they
write what upstream writes), and the keys stay in the `slide.addTable` contract. The same decision covers
a table cell's and a table run's `underline: true` (`UNSUPPORTED_OPTION` at
`slide.addTable.rows[r][c].options.underline` and `….text[i].options.underline`): upstream ignores it in
tables for the same reason (it becomes `{ style: 'sng' }` only in addText, `src/gen-objects.ts:1083`,
dist `pptxgen.es.js:2591-2592`; `u` is written only for an object or string, `src/gen-xml.ts:969-977`, dist
`:5925-5934`). addText's `underline: true` is unchanged, as are the other cell and run values. This is a
public behaviour change: calls accepted before now throw. Refusal goldens:
`golden/refusals/case_m2_slide.addTable/` 93, 97, 118–122, `case_m2_tableCellOptions/26` and
`case_m2_tableRun/26`. (This replaces the earlier
paragraph here on the reopening by owner decision 2, which said ours still accepted these keys.)

### Criterion 5 harness and scoreboard (M1 part)

- **Harness.** `packages/pptx/test/pptxgenjs/run-demo.mjs` runs one vendored demo module on one
  library (PptxGenJS 4.0.1, now an exact-pinned devDependency, or ours) in its own process, with the
  setup of § "Running a demo", and writes `write({ outputType: 'nodebuffer' })`. A recording proxy in
  the harness (not exported from the package) gives each `addSlide` a harness id in call order and
  records the APIs and option keys used, as `contract.key` names, and any refusal; a refused call is
  replaced by an inert value so the module runs on. Output slides are matched by id on both sides:
  each library's slide count is read at every `addSlide` (upstream's `slides` getter; for ours a
  test-only `probe` argument of the internal `createPptxGenJS`, which the package entries never
  pass), so slides a library adds itself (autoPage) get ids `N.k` derived from their table's slide.
  Module-level refusals carry their phase (setup, later presentation calls, or an exception of the
  demo function) and the scoreboard names them separately. Both processes get the same fixed clock and a
  seeded `Math.random`. The slide's features are taken from ours' recording, because upstream
  rewrites shared option objects in place (the demos' `BASE_TABLE_OPTS` gains `autoPage*`,
  `objectName`, `fontSize`, … after the first table), which would add keys the demo never passed.
- **Classification.** `pptxgenjs-option-contracts.mjs` gains a `pres.theme` contract (the keys
  `index.mjs` already accepts) and `milestones`: APIs, whole contracts or
  single keys marked M1 or M2 (the heading-table restriction, `defineSlideMaster`, `masterName`);
  a contract key not listed is M1 and anything outside the contracts is unsupported.
- **Comparison.** `dump.py` follows § "Semantic comparison" (relationship and slide ids are not
  dumped; a package with a DTD in any XML part is refused). Beyond the list there it also reads
  list styles (`a:lstStyle` levels, where upstream writes slide-number formatting), field run
  properties, the fill kind and `headEnd`/`tailEnd` of lines and table borders, colour modifiers,
  picture fills, `tableStyleId`, paragraph and presentation `rtl`, and the theme's major/minor
  fonts (PR #950 round 1). `known-differences.json` holds only the entries this ADR
  names. `scoreboard.mjs` compares per harness id (autoPage slides `N.k`), fails every slide of a
  module on a setup or write refusal, and writes `docs/compat/pptxgenjs-scoreboard.md`; CI job
  `pptx-pptxgenjs` runs it with `--check`. No rendering job exists; the rendering column says so.
- **First result** (2027-01-01): 4 of the 81 slides are M1 by the recorded classification
  (`demo_text` 05, 06; `demo_image` 01, 04), against 10 in the table of § "Running a demo", and none
  passes. The remaining differences are listed in the PR and wait for an owner decision; no
  known difference was added beyond this ADR's list.

### M2 unit 3 — autoPage (continuation of M1 unit 11 and M2 unit 1)

The JS facade now accepts `autoPage`, `autoPageRepeatHeader`,
`autoPageHeaderRows`, `autoPageLineWeight`, `autoPageCharWeight` and
`autoPageSlideStartY`. No plan fields or Rust errors change: a call
expands into ordinary v1 tables and slides before anything is recorded.
Following slides are reused in order. Additional slides use the source
layout and the default section rules. References to the slides are
returned by `slide.newAutoPagedSlides` (note "M2 unit 3 follow-up" below).

Rebuilt outside the loop after m2u3 failed (PR #946). The split uses
the upstream line estimate only (src/gen-tables.ts:16-171,194-214,
319-364,408-503) to decide where each cell is cut. Runs, links, line
breaks (CRLF included) and formats come from one normalization of the
whole table, the same as without `autoPage`.
Each page takes slices of the normalized cells. A run cut by a page break
becomes two runs with the same properties. A table that fits on one
page therefore plans exactly like the same call without `autoPage`, and
the model tests pin that. Each page's frame, grid and row heights go
through the ordinary table normalization with the page's spans.
As upstream builds each page as its own table, the default black is
decided per page (src/gen-objects.ts:833-835,982): a page without links
gets it even when another page has links. As upstream finds `hyperlink`
in the page rows' JSON, a page counts as linked when one of its runs has
a link or one of its source cells has `options.hyperlink`, including a
cell that is only padding on that page.
Added slides join the section a plain `addSlide()` would. If that needs
a `Default-N` section whose name the loaded deck already uses, the call
is refused as `slide.addTable` `INVALID_VALUE` (`sectionTitle`) before
anything is recorded.

Repeated headers consume no estimated height. A final partial column
cycle consumes no line height. An empty run array counts as one blank
line (src/gen-tables.ts:56-62,80-94,159-161). Array `rowH` keeps the
input length check. Each page indexes it from zero; a row without a value
(a repeated split header) falls back to `Number(rowH)`, and otherwise to
the share of `h` (src/gen-objects.ts:981-982, src/gen-xml.ts:259-268).

Known differences from upstream:

- Numeric rich-text runs have no estimated lines (src/gen-tables.ts:80),
  but unlike upstream they keep their text and link, with the text
  before them (or on the cell's first page). Their links are
  validated, so an unknown slide gives `LinkSlideNotFound` and no output.
  Their links also count for the page's default black: a page whose only
  link is on a numeric run gets no black here, while upstream (which
  drops the run) gives it `000000` (PR #948 round 3 nit1).
- Text keeps its normalized spaces: upstream rebuilds runs word by word
  from trimmed text.
- A cell with no line on a page (upstream pads it with an empty run) is
  an empty paragraph without runs, so it inherits no cell link.

Refused here (`INVALID_VALUE` unless noted; nothing is recorded):

- nonboolean switches (`UNSUPPORTED_OPTION`), nonfinite numeric options,
  fractional or negative header counts, negative or oversized start
  coordinates, pages whose spans do not close, and expansion beyond the
  16 MiB plan budget. The existing table limits apply to the input and
  each page.
- two inputs on which upstream v4.0.1 throws: a row that rowspans cover
  entirely, `[]` (path `rows[N]`; upstream hits an undefined `srcCell`,
  src/gen-tables.ts:412,470), and a split that leaves any page without
  rows (option `autoPage`; upstream then calls `addTable([])`, which
  throws `Array expected!`, src/gen-objects.ts:746-749,982). That
  happens on the first page when its first line does not fit, and on a
  later page when the only line that fits is one without words (an
  oversized first word, src/gen-tables.ts:146-151). Without `autoPage`
  these stay ordinary tables.

### M2 unit 3 follow-up — `newAutoPagedSlides` (#955, 2027-01-01)

`slide.newAutoPagedSlides` is a read-only getter with the v4.0.1 meaning.
Upstream's `addTable` assigns it the return value of `addTableDefinition`
on every call (src/slide.ts:156-158,231). That value lists the slides that
received pages 2..n, in page order (src/gen-objects.ts:947,965-989): new
slides and reused following slides alike (`:967,974,985`). So:

- before the slide's first `addTable` it is `undefined` (the field has no
  initializer, src/slide.ts:48);
- each `addTable` replaces it (not cumulative); a call that fits one page,
  or has no `autoPage`, sets `[]`;
- every slide that received a page gets `[]` from the page's own
  `addTable` (`:982`), replacing whatever it held;
- a refused `addTable` leaves it unchanged (upstream throws before the
  assignment; ours refuses before recording).

The entries are the slide objects themselves: a reused slide is the
object `addSlide` returned, and a new slide is a full slide object on the
source layout (its own placeholders, no `slide.color`), so `addText` and
the other calls on it are recorded on that slide. It is also an ordinary
slide for its own `addTable`, including `autoPage`. The table is still
normalized once and the pages are distributed from that result; only the
slide objects are new. The section of added slides is unchanged: the
default rule of `addSlide()`, and a later `addSlide({ sectionTitle })` for
an earlier section stays `SECTION_ORDER` (§4b, a known difference).

Decided without the owner (recommended options): the getter returns the
same array each time, as upstream, and the array is not frozen (changing
it has no effect on the output, as upstream); assignment is
`UNSUPPORTED_API` (upstream has only a getter). The TypeScript property is
`readonly newAutoPagedSlides: Slide[]`, like upstream's `PresSlide[]`
(without `undefined`).

### ハーネスの差の仕分け

Owner decision (2027-01-01) on the ten differences the harness found on the M1 slides (PR #950):
differences that change neither rendering nor meaning become known differences, differences that
change what is drawn are fixed in ours. Sources are PptxGenJS v4.0.1 (`src/…`, tag v4.0.1).

| # | Difference | Decision | Upstream source |
|---|---|---|---|
| 1 | `cp:lastModifiedBy` (upstream copies the author) | known (`last-modified-by`) | `src/gen-xml.ts:1520` |
| 2, 10 | table cell borders: `w="0"` with `cap`/`cmpd` on empty edges; `cap`/`cmpd`, `prstDash solid`, `headEnd`/`tailEnd type="none"` on drawn edges | fixed | `src/gen-objects.ts:793`, `src/gen-xml.ts:346-362` |
| 3 | `marL="0" indent="0"` and `a:buNone` on paragraphs without a bullet | fixed | `src/gen-xml.ts:930-935` |
| 4 | `a:endParaRPr` | fixed (PR #962 review M1: it sets the last line's height) | `src/gen-objects.ts:829`, `src/gen-xml.ts:1308-1326, 747` |
| 5 | bare `a:ln` on text boxes and on shapes without a line | fixed | `src/gen-objects.ts:671, 1062`, `src/gen-xml.ts:507-515` |
| 6 | `a:ea`/`a:cs` equal to `a:latin` | fixed | `src/gen-xml.ts:996-999` |
| 7 | slide-number shape name and its layout placeholder name | known (`slide-number-name`, `slide-number-layout-name`) | `src/gen-xml.ts:705`, `src/pptxgen.ts:413-414` |
| 8 | `prstGeom rect` on the slide number | fixed | `src/gen-xml.ts:713` |
| 9 | slide-number size/colour/face in `lstStyle/lvl1pPr/defRPr` (ours: the field's `rPr`) | known when the values are equal (`slide-number-format`) | `src/gen-xml.ts:733-740` |

- **Known differences.** Each excludes only its field. One new rule, `run-format-in-list-style`
  (9: upstream's single level-1 `defRPr` of a slide-number placeholder is moved onto its field runs
  before comparing, so a different value still fails).
- **Fixes.** The plan's shape `line` now also takes `{}` (both `w` and `solid` absent, no dash or
  ends), which Rust writes as a bare `a:ln`; a line with only one of `w` and `solid`, or an empty
  line with a dash or an end, is refused with `InvalidPlan` at `…/line`. JS records `{}` for every
  addText line without width and colour and for addShape without `line`. A plan paragraph without
  a bullet (autoPage's padding paragraph included) is recorded as
  `bullet: { none: true }, marL: 0, indent: 0`, except in a placeholder of a
  loaded deck's existing layout (`addText(…, { placeholder })`), which keeps
  inheriting the layout's bullets and indents as in M1 unit 7 (PR #962 review M2).
  A `defineSlideMaster` placeholder gets the defaults, as upstream writes that
  layout itself (round 2 M1). Plan paragraphs gain
  `endPara: { lang, sz?, font? }`, written as `a:endParaRPr` (`font` to latin, ea
  and cs; an empty `lang` is refused): every addText paragraph gets `lang: 'en-US'`
  and, once the shape or an earlier run has a size, that size (`src/gen-xml.ts:1296-1299,
  1320-1326`); every table cell paragraph gets the cell's size and face
  (`src/gen-objects.ts:829`, `src/gen-xml.ts:1311-1319`). Rust closes the slide
  number's paragraph with `endParaRPr lang="en-US"` (`src/gen-xml.ts:747`). Rust writes a run's `font`
  to `latin`, `ea` and `cs` (as the slide number already did), gives every slide number (slide or
  defined layout) `prstGeom rect`, and writes table edges with `TableMut::set_cell_edge_full`
  (ADR-0012 note): upstream's `a:round` join is not written.
- **Result.** 3 of the 4 M1 slides pass (`demo_text` 05, 06, `demo_image` 04; all slides 3 of 81).
  `demo_image` 01 is still refused at `addImage.transparency`, a separate unit.

### M1 additional unit A (runs and paragraphs) (2027-01-01)

Owner decision (2027-01-01): the M1 table of § Milestones is not narrowed; options that the
M1 demos use but the contract lacked are implemented as M1 (review of PR #950, classification
table: `demo_text` 01–03).

- **JS contract.** `slide.addText` and run options gain `strike`, `highlight`, `charSpacing`,
  `subscript`, `superscript`; run options gain `softBreakBefore`; `underline` gains `color`;
  `bullet` gains `numberStartAt`. Table cells take `underline.color` through the shared
  `underline` contract (the same `genXmlTextRunProperties` writes it upstream). Rules, all from
  `src/gen-xml.ts` of v4.0.1:
  - `strike` (:969): `true` is `sngStrike`, `'sngStrike'`/`'dblStrike'` are written as given.
  - `subscript`/`superscript` (:978-984): `baseline` −40000 / 30000; on the merged shape and
    run options subscript wins.
  - `charSpacing` (:985): `spc` = round(value × 100) with `kern="0"`; only zero is omitted
    (the test is on the value before rounding, so 0.004 writes `spc="0" kern="0"`, review n1).
  - `highlight` (:988,993): `a:highlight` with a hex or scheme colour, written only when the
    run has a colour, a font or an underline colour (placeholder runs may have none).
  - `underline.color` (:970-971,994): `a:uFill` solid colour. The underline object is inherited
    whole, so a run's own `underline: true` drops the shape's colour.
  - `softBreakBefore` (:1274-1276): an `a:br` before every fragment of a paragraph but the
    first, even an empty fragment. Only runs take it: upstream reads it before the shape options
    are inherited, so the shape-level key stays `UNSUPPORTED_OPTION`.
  - `numberStartAt` (:894): `numberStartAt || startAt || 1`, validated like `startAt`.
  - Falsy run values inherit the shape's, as for the existing run options (:1285-1289).
- **Plan.** `run` gains `strike` (`ST_TextStrikeType`), `baseline` (−400000..400000),
  `spc` (−400000..400000), `kern` (0..400000), `highlight` and `uFill` (colour), and
  `breakBefore` (`true` only). Rust applies them through
  the existing ADR-0016 API (`RunFormat` `strike`/`baseline`/`spacing`/`kerning`/`highlight`/
  `underline_fill`, `ParagraphMut::add_break`); no `ooxml-pptx` change.
  An empty unlinked run with `breakBefore` writes only the break. Range violations are
  `ValueOutOfRange`, bad tokens, colours and `breakBefore: false` are `InvalidPlan`, with the
  field path; the plan schema has `breakBefore` as `const: true` to match (review m2).
  `dump.py` reads `u` and `strike` as `a:rPr` attributes (review m1; they were read as child
  elements and never compared).
- **Value forms the demos need.** To let `demo_text` 02 and 03 reach the comparison, two value
  forms of existing M1 keys are accepted: a string `fill` is the solid colour (`fill: "F2F2F2"`,
  `src/gen-utils.ts:195`, `src/gen-xml.ts:505`), on `addText` and `addShape` alike; a numeric
  string `line.width` is its number (`width: "2"`, `valToPts`, `src/gen-utils.ts:87-89`). Upstream
  tests the option before converting it (`width || 1`, `line.width ?`), so the string `"0"` writes
  `w="0"` on shapes and text, while numeric 0 stays the 1 pt shape default (and a refused text line,
  unit 8) (review M1). Other strings stay `INVALID_VALUE`.
- **Refused** (`INVALID_VALUE`, nothing recorded): `strike` other than a boolean or the two
  strings (upstream's type has no `noStrike`), non-boolean `subscript`/`superscript`/
  `softBreakBefore`, non-number or non-finite `charSpacing` (upstream coerces strings),
  `charSpacing` beyond ±4000 pt, `highlight` and `underline.color` that are not hex or scheme
  colours, and `numberStartAt` outside 1–32767 (except zero, which falls through).

### M1 追加 unit B（スライドと text box）

Owner decision (2027-01-01): the M1 table of § Milestones is not narrowed; the options the M1
demos use outside the contract are implemented as M1. This unit covers the slide and text-box ones
(`docs/reviews/pr950-round1.md`, demo_text 01, demo_image 02, 03, 05). Sources are PptxGenJS v4.0.1.
No plan field, schema or Rust change: each option maps onto the existing plan v1.

- **`slide.bkgd`** (deprecated upstream since v3.3.0). The string form sets the background colour
  when the slide has no background (`src/slide.ts:86-92`), written as the solid `p:bg` of
  `slide.background` (`src/gen-xml.ts:92-93`; hex or scheme name, `src/gen-utils.ts:136-159`). The
  getter returns the assigned string, and `slide.background` then reads `{ color }`, as upstream.
  Refused with `INVALID_VALUE`, nothing recorded, where upstream drops a value silently (§5):
  `bkgd` while a background is set (upstream keeps the old colour, or the image wins,
  `src/gen-xml.ts:90-93`); a `background` colour after `bkgd` (upstream replaces it with the
  `bkgd` string, `src/gen-objects.ts:1144-1147`); the object form (no output of its own,
  `src/slide.ts:90`, `src/gen-objects.ts:1148-1152`), and any value that is not a colour. Accepted
  because upstream loses nothing (PR #970 review m1): `bkgd = null` (clears the string and stops the
  replacement above; the background stays), the string already in effect again, and an image
  background or `background = null` after `bkgd` (the image wins upstream too); a cleared slide
  takes a new `bkgd`. This replaces the refusal of M1 unit 6.
- **`slide.color`**. The default text colour of later `addText` calls, after the run's and the
  shape's own colour and before black (`src/gen-objects.ts:1013`, read at the call). In a
  placeholder it colours only the runs of an array text (they carry no `placeholder`); a string or
  number text gets the top-level options, `placeholder` included, as its run options
  (`src/slide.ts:242`), so upstream sets no colour and the layout's applies (`:1012-1014`, PR #970
  review M1). Tables ignore it as upstream does (`src/gen-objects.ts:834`). A colour string or `null` (clears); anything else is
  `INVALID_VALUE`.
- **`addText` `isTextBox`** (boolean, `src/core-interfaces.ts:1035`) sets the plan's existing
  `textBox`, written as `cNvSpPr@txBox="1"` (`src/gen-xml.ts:422`) through
  `SlideMut::add_text_box`. A non-boolean is `INVALID_VALUE`; with `placeholder` it is
  `UNSUPPORTED_OPTION` (the layout's shape is reused). `addShape` does not accept it
  (not in `ShapeProps`).
- **`addText` `border`**. Not a `TextPropsOptions` key upstream (`src/core-interfaces.ts:979-1100`)
  and never written for a text shape (`src/gen-xml.ts` reads `border` only for table cells,
  `:345-362`), but the demos pass it through `BASE_CODE_OPTS` (`enums.mjs:38`). Accepted with the
  `BorderProps` keys (`src/core-interfaces.ts:94-115`, contract `textBorder`: `type` none/dash/solid,
  a colour, `pt` a non-negative number or numeric string — the demo passes `"1"`) and, as upstream,
  not written. Other values are `INVALID_VALUE`, other keys `UNSUPPORTED_OPTION`.
- **`pres.shapes`** (`src/pptxgen.ts:309-312`): the frozen `SHAPE_TYPE` enum
  (`src/core-enums.ts:329-515`, 184 upper-case names) with upstream's values verbatim. `addShape`
  refuses the values that are not presets as before: `LINE_CALLOUT_4*` (`INVALID_VALUE`; upstream
  writes an invalid `prst`) and `CUSTOM_GEOMETRY`/`FOLDED_CORNER` (`UNSUPPORTED_OPTION`).
- **Harness.** `milestones` lists `pres.shapes`, `slide.bkgd` and `slide.color` as M1; the
  recording walks `border` sub-keys under `textBorder`; `dump.py` also reads `cNvSpPr@txBox` per
  `sp`, so `isTextBox` is compared.
- **Result** (harness, 2027-01-01): none of these options is refused on `demo_text` 01 or
  `demo_image` 02, 03, 05. With unit A (PR #964) merged, `demo_text` 01 and `demo_image` 02 pass
  (M1: 7 of 10; all slides: 7 of 81). `demo_image` 03 differs only in the text body ours writes
  on an `addShape` rectangle (upstream writes none, `src/gen-objects.ts:676`, `src/gen-xml.ts:1160`)
  and `demo_image` 05 only in the image shadow's `sx`/`sy`/`kx`/`ky`; neither comes from this unit.

### M1 追加 unit C（画像の transparency と known の追加）

Owner decision (2027-01-01): options the M1 demos use are implemented as M1; differences from
upstream that change neither rendering nor meaning are known differences with the upstream
file:line, differences that change what is drawn are fixed in ours. Sources are PptxGenJS
v4.0.1 (`src/…`, tag v4.0.1).

- **`addImage` `transparency`** (`demo_image` 01 passes 50). Upstream keeps `opt.transparency || 0`
  (`src/gen-objects.ts:459`) and, when it is truthy, writes
  `a:alphaModFix amt=round((100 - t) * 1000)` in the blip (`src/gen-xml.ts:581` for SVG, `:590`).
  `ImageProps.transparency` is a number documented as 0–100 (`src/core-interfaces.ts:562-569`).
  Ours takes a finite number 0–100 (0 writes nothing, 100 writes `amt="0"`); anything else is
  `INVALID_VALUE` at call time, nothing recorded (§5), replacing the earlier refusal of nonzero
  values (M1 unit 10). The plan picture gains `alpha` (0–100000, picture only: `InvalidPlan` on a
  shape, `ValueOutOfRange` outside the range), applied through `PictureOptions::alpha`
  (ADR-0012 note).
- **Numbered bullets** (PR #964 round 2 m1). `dump.py` now reads a bullet's size
  (`buSzPct`/`buSzPts`/`buSzTx`) and face (`buFont`/`buFontTx`). Upstream writes
  `buSzPct 100000` and `buFont +mj-lt` before every `buAutoNum` (`src/gen-xml.ts:894`); the face
  changes the numbers' glyphs, so ours now writes both. This supersedes the known difference of
  M1 unit 7. Plan `autoNum` gains `sizePct` (25000–400000) and `font` (non-empty), applied through
  `BulletSpec::AutoNumber { font, size }` (ADR-0012 note).
- **Known differences** (`known-differences.json`; each holds only for the value listed, so
  another value still fails):

  | Id | Fields | Upstream | Ours | Why the drawing is the same | Source |
  |---|---|---|---|---|---|
  | `shadow-scale` | outer shadow `sx`, `sy` | 100000 | absent | 100000 is the schema default: an unscaled shadow. | `src/gen-xml.ts:528, 623` |
  | `shadow-skew` | outer shadow `kx`, `ky` | 0 | absent | 0 is the schema default: no skew. | `src/gen-xml.ts:528, 623` |
  | `table-border-join` | `borders.{l,r,t,b}.join` of table cells | `round` | absent | A join shapes corners only; a cell edge is one straight segment (decided in "ハーネスの差の仕分け"). Shape outlines keep their join compared. | `src/gen-xml.ts:358` |
  | `empty-text-body` | `bodyPr`, `paragraphs` of a shape | no `p:txBody` | `<a:bodyPr/><a:lstStyle/><a:p/>` | An empty paragraph draws nothing and the empty `bodyPr` sets no autofit. Text, a paragraph field, a list style or another `bodyPr` still fails. | `src/gen-objects.ts:676`, `src/gen-xml.ts:1160` |

  Known-difference paths may now be a list (one decision over several fields). The new rule
  `empty-text-body` drops ours' body before comparing only when upstream has none and ours' is
  exactly the empty body above.
- **Result** (harness, with M1 unit B merged): `demo_image` 01, 03 and 05 pass; M1 10 of 10,
  all slides 10 of 81. 03 differed only in the empty text bodies, 05 only in the shadow scale
  and skew, both now known.

### M1 の生成ケース

§ Conformance "Inputs" (m5) is implemented for M1. Sources are PptxGenJS v4.0.1 (`src/…`, tag v4.0.1).

- **Cases.** `packages/pptx/test/pptxgenjs/cases/index.mjs` holds a table of the contract's M1 options
  (`pptxgenjs-option-contracts.mjs`, the § Milestones M1 row and the options of M1 units A, B and C) with
  values at and around each boundary, and generates one case per option: the accepted values side by side on
  one slide (one slide per value for slide-wide options such as `slide.background`, `slide.slideNumber`, the
  heading table's options, and one deck per value for presentation settings), plus one case per value that
  ours refuses at the call. Hand-written cases (`case_combinations`) cover combinations the demos do not:
  every preset, subscript with superscript, falsy run values inheriting the shape's, numbered bullets with
  levels, linked runs, `slide.color` order, `bkgd` cleared then an image, `lineSpacing` over
  `lineSpacingMultiple`, paragraph breaks, shape and picture formatting together, a hidden slide with notes
  and a slide number, `"%"` coordinates and the demos' heading table. Every M1 contract key has a case except
  the loaded deck's `addSlide` options (upstream has no `load`) and `write`'s `outputType`/`compression`
  (nothing reaches the dump); a harness test keeps that list exact.
- **Running.** `run-demo.mjs` runs a case deck like a demo module, with the M1 setup, and checks that each
  case adds exactly one slide. A case that expects a refusal runs on a deck of its own with the same setup,
  which is then written, so a value upstream writes badly spoils no other case and a refusal at build
  (`LinkSlideNotFound`, `UnsafeLinkScheme`) belongs to its case. Upstream's `console.warn`/`console.error`
  are recorded per slide. An accepted value for which upstream writes defective output runs on a deck of its
  own too and fails, named as an upstream defect, while it has no golden dump.
- **Scoring.** `scoreboard.mjs` scores the case decks in their own row (`Cases: …` under the M1 row, and the
  section "Our own cases"). An expected refusal passes when ours refused exactly that one call with the
  expected code and with the option under test or a field inside it (`shadow` covers `shadow.type`), or, for
  a refusal at build, with the expected Rust code; the Upstream column records what upstream did with the
  same call (accepts, warns, throws, or fails to write), so values upstream accepts and ours refuses are
  recorded with both behaviours. Other cases are compared like demo slides.
- **Differences found and how they were sorted** (owner rule of "ハーネスの差の仕分け"):

  | Difference | Decision | Upstream source |
  |---|---|---|
  | `tooltip=""` on every link; ours writes no attribute | known `link-empty-tooltip` (only `""` against absent) | `src/gen-xml.ts:415, 418, 563, 567, 1008, 1011` |
  | `action=""` on a run's URL link; ours writes none | known `run-link-empty-action` (only `""` against absent) | `src/gen-xml.ts:1008` |
  | a top-level `hyperlink` on `addText` with string or number text also links and underlines the run | fixed: the run takes the shape's link and `u="sng"` unless it has its own underline; array items still do not (upstream writes `rIdundefined`). Supersedes the known difference of M1 unit 9 | `src/slide.ts:242`, `src/gen-xml.ts:975-977, 1003-1012` |
  | text ending in a newline: upstream writes its line breaks inside one `a:t`; ours' build refused it (`line break in run`), failing the whole deck | refused at the call (`INVALID_VALUE` at `text[N].text`, nothing recorded) | `src/gen-xml.ts:1214-1222` |
  | empty-string or `0` text (and blank lines) with a top-level `hyperlink`: upstream writes no run; ours wrote an empty linked run | fixed: only a run's own link keeps an empty run (review m2) | `src/gen-xml.ts:1065, 1211-1222` |
  | a nonzero spacing that rounds to 0 (`paraSpaceBefore: 0.004`, `lineSpacingMultiple: 0.000001`): upstream writes `val="0"`; ours refused it | fixed: written as `val="0"`; exactly 0 is still omitted (review m3) | `src/gen-xml.ts:860-868` |
  | `prstDash solid` on a shape line without `dashType` | fixed by #973 (PR #976); the five cases pass | `src/gen-xml.ts:511` |

  Upstream defects, left failing without a golden dump: `a:innerShdw` closed with `</a:outerShdw>` on
  addText/addShape (`src/gen-xml.ts:528, 531`); addText escaping `objectName` twice
  (`src/gen-objects.ts:1030-1032`); addShape keeping `#` in the shadow colour (`src/gen-xml.ts:529`);
  addImage leaving `&` unescaped in a link target (`src/gen-objects.ts:515`); unescaped `Company`
  (`src/gen-xml.ts:1498`); a slide added before the first section left outside every section
  (`src/pptxgen.ts:693-710`); addText with `shape: 'line'` and no `line` throwing a TypeError
  (`src/gen-objects.ts:1035-1045`).
- **Result** (2027-01-01, after review round 1): M1 demo slides 10 of 10. The scoreboard reports the
  cases compared with upstream apart from the expected refusals (review m1): compared M1 cases 341 of 352;
  expected refusals 475 of 475 (833 cases in all). Upstream accepts 382 of the refusals silently, warns on
  57, throws on 11 and fails to write 25. An expected refusal passes only when ours' slide for that case
  holds no shape, background, hidden flag or notes (review m5). The 11 failing cases are the
  upstream defects above.

### `fill.type`（#979、2027-01-01）

PR #975 round 1 m4. Sources are PptxGenJS v4.0.1 (`src/…`, tag v4.0.1).

- **Upstream.** `ShapeFillProps.type` is `'none' | 'solid'`, default `'solid'` (`src/core-interfaces.ts:190-194`).
  `genXmlColorSelection` reads it only when truthy (`src/gen-utils.ts:198`) and writes `a:solidFill` for
  `'solid'`, nothing for any other value (`:206-213`); with `'none'` the colour and transparency are unused.
  So on `addShape`/`addText` `{ type: 'none' }` leaves `spPr` without a fill element, where an absent
  `fill` writes `<a:noFill/>` (`src/gen-xml.ts:505`); upstream writes no `p:style`, so both draw no fill.
  `{ type: 'solid' }` without a colour warns and writes black (`src/gen-utils.ts:137-152`). Table cells
  take the same path (`src/gen-xml.ts:317-318`, written at `:367`); a cell's own `fill` object is truthy, so
  `{ type: 'none' }` on a cell also keeps the table-level fill out (`src/gen-xml.ts:303-305`).
- **Ours.** `fill.type` (contract `fill`) and `tableFill.type` accept `'solid'` and `'none'`; any other value,
  including `''` and `null`, is `INVALID_VALUE` at `fill.type` (§5). `'solid'` is the same as no `type`
  (a colour is still required). `'none'` records no fill in the plan, so ours writes no fill element either,
  as upstream; a colour or transparency beside it is still checked and then unused (as `shadow.type: 'none'`).
  On a table, `'none'` drops the cell's fill, including one inherited from the table. No plan change.
- **Not added.** `slide.background.type` stays outside the contract: upstream writes
  `<p:bgPr></p:bgPr>` with no fill for `'none'` (`src/gen-xml.ts:92-93`), which the schema does not allow.
  `line.type` (`ShapeLineProps extends ShapeFillProps`) is not part of #979 and stays refused.
- **Cases.** The refusal of `{ color: 'FF0000', type: 'solid' }` is replaced by compared values
  (`{ color, type: 'solid' }`, `{ type: 'none' }`, `{ type: 'none', color, transparency }`) on addText and
  addShape, the generated option `fill.type` (`'solid'`, `'none'` over `color: 'FF0000'`), and the
  hand-written case "table fill.type none on the table and on a cell" (M2). Refused: `{ type: 'solid' }`,
  `{ type: 'gradient', color }`, `{ type: 'none', color: 'bogus' }`, and `'gradient'`, `''`, `'None'`, `null`.
  Every compared value matches upstream; no known difference was added.
- **Result** (harness): M1 demo slides 10 of 10; compared M1 cases 343 of 354 (the 11 upstream defects of
  "M1 の生成ケース"); expected refusals 489 of 489. `demo_shape` 1 and 2 are now refused on other options
  (`line.type`, `points`).

### M2 setup unit（`createMasterSlides` を通す）(2027-01-01)

§ Conformance "Running a demo" runs the full upstream setup for `demo_master`, `demo_table` and later
modules. Before this unit `defineSlideMaster` in `demos/modules/masters.mjs` was refused, so every slide of
those modules failed as "setup refused". Sources are PptxGenJS v4.0.1 (`src/…`, tag v4.0.1).

- **Scope.** The § Milestones M2 row lists `defineSlideMaster` without restricting its options, and none
  of the causes below is in the "Refused in M1/M2" list (§ Milestones). M2 unit 2's "Layout links and
  placeholder styling are outside this subset" limited that unit, not M2. So all three causes are
  implemented here; layout links stay refused.
- **`margin`** (`MASTER_PLAIN`, `MASTER_AUTO_PAGE_TABLE_PLACEHOLDER`, `MASTER_SLIDE`, `MARGIN_SLIDE`,
  `MARGIN_SLIDE_STARTY15`). Upstream keeps `props.margin || DEF_SLIDE_MARGIN_IN` (`[0.5, 0.5, 0.5, 0.5]`,
  top/right/bottom/left inches; `src/pptxgen.ts:748`, `src/core-enums.ts:30`) on the layout. A slide on the
  layout uses it for `addTable`'s default width `floor(slideW - m[1] - m[3])` (`src/gen-objects.ts:859-864,
  903`) and for `autoPage`: the first page's capacity ends at the bottom margin, later pages start at the
  top margin (`src/gen-tables.ts:189-214, 243-246`, `src/gen-objects.ts:966-970`). Ours does the same in JS.
  A number is all four sides. Refused (`INVALID_VALUE` at `margin`, nothing recorded): anything but a
  finite number or an array of four, a side outside 0–56, and the number `0` (upstream silently replaces a
  falsy margin with the default; an explicit `[0, 0, 0, 0]` is accepted).
- **`background.fill`** (`MASTER_PLAIN`, `MASTER_AUTO_PAGE_TABLE_PLACEHOLDER`). Upstream turns the
  deprecated `fill` into `color` (`src/gen-objects.ts:1154`). Ours does the same; `fill` and `color`
  together are `INVALID_VALUE` at `background.color` (upstream lets `fill` win silently).
- **Placeholder style** `align`, `valign`, `margin`, `color`, `fontSize`, `fontFace` (the footer of
  `MASTER_AUTO_PAGE_TABLE_PLACEHOLDER`, the header and body of `MASTER_SLIDE`, `THANKS_PLACEHOLDER`). They
  are validated as `addText` options. Upstream writes the layout placeholder as a text shape whose
  `bodyPr` ignores `valign` and `margin` (`src/gen-xml.ts:1076, 1122-1125`), with the prompt's paragraph
  and run format and the same format as the level-1 list style (`:1174`). Ours writes the prompt with its
  format (plan layout placeholder `paragraphs`, below) and no list style: layout placeholders are not
  dumped, and the slide text carries its own format. Text added to such a slot takes the slot's options
  (`src/gen-objects.ts:1021-1026`, "A.3"). Those options also hold what `cleanOpts` set at definition:
  `bullet: false`, `objectName: 'Text N'`, `line: {}`, `lineSpacing` and `lineSpacingMultiple` `null`
  (`:1017-1019, 1032, 1061-1063`). Upstream therefore drops the call's own value of each of them and of
  every style key the slot sets; ours refuses such a call (`UNSUPPORTED_OPTION` at the key, nothing
  recorded, §5; `line` and the position were already refused). Run options are not merged, so a run's
  own `bullet` and spacing still apply (PR #988 round 1 M1). The text is written as a full
  shape: the slot's rectangle, `rect` geometry, no fill, a bare line and `wrap="square"` (upstream writes
  the placeholder like an `addText` shape, `src/gen-xml.ts:390-500`). Slots the slide leaves empty get an
  empty text shape at write time (`src/pptxgen.ts:495-498`, `src/gen-objects.ts:1121-1133`), without
  changing the slide object.
- **Plan and Rust** (`ooxml-pptx-wasm` only; `ooxml-pptx`'s public API is unchanged). A layout placeholder
  may carry `paragraphs` (plan v1, optional): the prompt is then added empty (keeping `hasCustomPrompt`) and
  replaced by the paragraphs. Their runs take no `link` (`InvalidPlan` at `…/runs/N/link`; nothing resolves
  a layout link) and are validated as slide paragraphs (`ValueOutOfRange` etc.). A slide object with
  `placeholder` may now carry `rect`, `geometry` (without `adj`: `UnsupportedInUnit` at `…/geometry/adj`),
  `fill` and `line`, applied to the cloned placeholder; `textBox`, `rot`, flips and `shadow` stay
  `UnsupportedInUnit`. Every refusal returns no bytes.
- **autoPage, found on the `demo_table` slides** (owner rule of "ハーネスの差の仕分け"; both change
  what is shown, so ours is fixed):
  - New pages' section. Upstream's `addNewSlide` puts a new slide in the last section when the deck's
    last slide is in it (`src/pptxgen.ts:387-396`). Ours now does so, and otherwise keeps addSlide's
    Default-N rule. This replaces the section sentence of "M2 unit 3 follow-up" for autoPage pages only;
    `addSlide({ sectionTitle })` for an earlier section stays `SECTION_ORDER`.
  - Cell text. Upstream rebuilds a cell's text word by word (`src/gen-tables.ts:117-128`) after trimming
    a string cell's whole text (`:60`, then split at line breaks, `:81-82`) and each run without a line
    break (`:92`); a blank string stays (`:56-58`). With `autoPage`, ours trims the same way before the one
    normalization (PR #988 round 1 M2): `'  x\ny  '` is `x` / `y`, runs `'Acc '` and `' Col'` are `Acc`
    and `Col`. This replaces "Text keeps its normalized spaces" of M2 unit 3; a run with a line break
    keeps its spaces, as upstream.
- **Known differences** (`known-differences.json`; another value still fails; harness tests show it):

  | Id | Fields | Upstream | Ours | Why the drawing is the same | Source |
  |---|---|---|---|---|---|
  | `placeholder-layout-name` | slide placeholder's `layoutName` | `Text N` | the slot's name | The layout shape's name is not drawn; the slot is matched by idx. Another upstream name still fails. | `src/gen-objects.ts:76-83, 1029-1032` |
  | `placeholder-obj-type` | slide placeholder `type` | 7 (no `type`, OBJECT) | 2 (BODY) | M2 unit 2's known difference, now in the harness: `PlaceholderKind` has no object kind. Slide show, print and thumbnails are the same (the filled slot restates its geometry, body and run format). Only PowerPoint's editing view differs: an empty `obj` slot shows the content-insert icons and also takes a table, chart or picture; `body` takes text only. | `src/gen-xml.ts:1359-1366` |
  | `table-cell-word-runs` | table cell runs | one run per word | the normalized runs | Rule `merge-equal-runs`: adjacent runs whose other fields are equal are joined on both sides before comparing, so the text and every format field are still compared. | `src/gen-tables.ts:117-128, 466-477` |

  `link-empty-tooltip` and `run-link-empty-action` now also cover runs in table cells (same values).
- **Left failing.** `demo_master` 3 (run `valign`), 4 (`addImage` placeholder) and 5 (`addChart`, M3) are
  refused at the slide, not in setup. `demo_table` 8.x, 11.x, 12.x, 16.x, 17.x (`addTable` `verbose`) and
  13.x (cell `colW`) likewise. `demo_table` 4: the demo changes a shared option object's `y` after
  `addText`, and upstream keeps options by reference, so all its labels end at the last `y`; ours records
  the value at the call. `demo_table` 9, 9.1, 9.2: the filled footer placeholder comes first in ours (the
  slide's placeholders are cloned from the layout at `addSlide`) and in call order upstream; `ooxml-pptx`
  has no API to reorder shapes. Their slide-number text also differs (13 against 10): ours has fewer
  slides before them because 8.x is refused.
- **Result** (2027-01-01): `demo_master` 3 of 6, `demo_table` 16 of 39; M1 10 of 10, all slides 29 of
  81; M1 cases compared 343 of 354, expected refusals 489 of 489 (with `fill.type` above merged).

### #990: default table width on named layouts (post-acceptance note, 2027-01-01)

- **Correction of "M1 unit 11 follow-up for criterion 2".** Its sentence "On LAYOUT_WIDE two cells get
  5,486,400 EMU each in a 10,972,800 EMU frame" does not match PptxGenJS 4.0.1. Without `w` and `colW`
  upstream stores `Math.floor(presLayout._sizeW / EMU - margins)` (`src/gen-objects.ts:903`), and only
  the constructor's default layout (`src/pptxgen.ts:334-340`) and `defineLayout` (`:731`) carry `_sizeW`.
  Assigning a built-in name (`pres.layout = …`, `:119-128`) selects a `LAYOUTS` entry without it
  (`:315-325`), so the stored width is `NaN`. The writer turns it into a 0 EMU frame
  (`getSmartParseNumber` falls through to `return 0`, `src/gen-utils.ts:41`; `src/gen-xml.ts:138,180`)
  and, the width being falsy, 914,400 EMU per column (`src/gen-xml.ts:203-207`). Checked by running
  `pptxgenjs@4.0.1`: `LAYOUT_16x9`, `LAYOUT_16x10`, `LAYOUT_4x3` and `LAYOUT_WIDE` assigned by name all
  write `cx="0"` with two `gridCol w="914400"`; no assignment writes 8,229,600 (2 × 4,114,800); a
  `defineLayout` of 13.333 × 7.5 in, also one that reuses the name `LAYOUT_WIDE`, writes 10,972,800
  (2 × 5,486,400). Cell content is unaffected. The margin rule of the follow-up holds for the default
  layout and `defineLayout` only.
- **How the output is drawn** (inferred, not checked in PowerPoint): ECMA-376 gives a table's column
  widths in `a:gridCol/@w` (`CT_TableCol`) and the frame size in `p:xfrm`; PowerPoint lays the table
  out from the grid and row heights and resizes the frame to them, which is why python-pptx rewrites the
  frame width to the column total when a column width changes (`pptx/table.py`, `_Column.width` and
  `notify_width_changed`). python-pptx 1.0.2 reads the upstream file as a frame of width 0 over two
  914,400 EMU columns with the cell text intact. So upstream's table is expected to show two one-inch
  columns, not a slide-wide table: the two outputs draw differently, and a known difference is not
  possible.
- **Decision** (recommended option, owner absent): match upstream. On a layout assigned by built-in
  name, `addTable` without `w` and `colW` records a 0 EMU frame over 914,400 EMU columns
  (`normalize.mjs` `tableGrid`; `index.mjs` marks the slide's size as named, and the default layout is
  now a copy so it stays unnamed). The Rust plan application creates the table with at least 1 EMU per
  column and then restores the planned frame, so a 0 EMU frame is written (`deck.rs` `Table::apply`).
  With `autoPage` on such a layout upstream sizes the columns from `x` and the margins instead
  (`src/gen-tables.ts:275,293`; 457,200 EMU each for `x: 0.5`); ours refuses that call with
  `UNSUPPORTED_OPTION` (`autoPage`) before recording. An explicit `w`, `colW`, the default layout and
  `defineLayout` layouts are unchanged.
- **Exception to the one-EMU-per-column refusal** (M1 unit 11, "the facade rejects … a resolved frame
  width below one EMU per column"): the named-layout case above now records a 0 EMU frame, since the
  plan application no longer passes the frame to `add_table`. Two inputs for which upstream writes the
  same shape (a 0 EMU frame over 914,400 EMU columns, `src/gen-xml.ts:180,203-207`) are still refused
  with `INVALID_VALUE` (`w`): `w: 0` on a layout assigned by name (`src/gen-objects.ts:900-904` treats a
  falsy `w` as omitted), and omitted `w` and `colW` on a `defineLayout` layout at most 1 inch wide
  (`Math.floor` of the width less the margins is 0). Follow-up: accept both as upstream does.
- **Cases**: `case_table_width_named` (LAYOUT_WIDE, the setup's) and `case_table_width_defined`
  (`defineLayout`) compare both behaviours with upstream; both pass. Result: M1 10 of 10, all slides
  29 of 81; M1 cases compared 345 of 356, expected refusals 489 of 489.

### M2 remaining failures: triage and `verbose` unit (2027-01-01)

Triage of every failing slide of `demo_master` and `demo_table` after "M2 setup unit". Sources are
PptxGenJS v4.0.1 (`src/…`, tag v4.0.1).

| Slides | Cause | M2 scope | Handling |
|---|---|---|---|
| `demo_table` 8.x, 11.x, 12.x, 16.x, 17.x | `addTable` `verbose: false` refused | § Milestones M2 row: `autoPage` "reproduced in JS from `src/gen-tables.ts`"; `verbose` is a table option read only there | fixed here |
| `demo_table` 9, 9.1, 9.2 | filled footer placeholder first in ours, in call order upstream | M2 row `defineSlideMaster`; the slide's z-order is drawn | next unit (z-order) |
| `demo_master` 5 | `addChart` | M3 ("`addChart` — separate ADR") | refused, out of scope |
| `demo_master` 4 | `addImage({ placeholder })` | not in the M2 row; `addImage` is M1 and its `placeholder` "stays refused" (note "M1 unit 12", known difference (3)) | refused, out of scope |
| `demo_master` 3 | run `valign` (`demo_master.mjs:53`) | upstream never reads a run's `valign` (only the object's, `src/gen-objects.ts:1086-1095`; `src/gen-xml.ts:1154-1300`), so accepting it would ignore it silently (§5) | left failing |
| `demo_table` 13, 13.1 | cell `colW` (`demo_table.mjs:545`) | not a `TableCellProps` key in `types/index.d.ts`; upstream never reads it (`src/gen-xml.ts:302`, `src/gen-tables.ts`) | left failing (§5) |
| `demo_table` 4 | the demo sets `optsSub.y` after `addText` (`demo_table.mjs:371, 406`) | upstream keeps the option object by reference, so all three labels take the last `y` | left failing: ours validates and records at the call (§5) |
| `demo_table` 12 (new, after `verbose`) | header cells' `fontFace` Arial upstream | EX-5 (`demo_table.mjs:632-650`, slide 11) passes table `fontFace`; `src/gen-xml.ts:302` writes it into the header cells' own option objects, which `arrRows` shares with EX-6 (slide 12) | left failing, same reason as 4 |

**`verbose`.** `verbose` only prints the autoPage layout to the console (`src/gen-tables.ts:64-163,
216-505, 549-724`; `types/index.d.ts:1760`). `slide.addTable` now accepts `verbose: false`, which is what
ours does; the plan is the same as without it. Any other value is `UNSUPPORTED_OPTION` at `verbose` (`true`
asks for output ours does not write), nothing recorded. The TypeScript type is `verbose?: false`.

**Result** (2027-01-01): `demo_table` 32 of 39 (was 16), `demo_master` 3 of 6; M1 10 of 10, all slides
45 of 81; M1 cases compared 345 of 356 (with #995 merged), expected refusals 489 of 489.

### M2 z-order unit (2027-01-01)

`demo_table` 9, 9.1 and 9.2 (triage above): upstream writes a slide's objects in call order
(`src/gen-xml.ts:106`), the slots a `defineSlideMaster` slide leaves empty after them (`src/pptxgen.ts:495-498`)
and the slide number last. Ours cloned the layout's placeholders at `add_slide`, so a filled placeholder
stayed behind every object added before it. Now, on a slide whose layout the plan defines (`layout.defined`),
the wasm builder brings each object that fills a placeholder to the front when it applies it, with the new
`ShapeMut::bring_to_front` (ADR-0012 note "ADR-0037 M2 z-order unit"); later objects are appended after it,
so the slide keeps call order. Empty `title` and `body` slots are plan objects at the end (note "M2 setup
unit", `withPlaceholders` in `index.mjs`), so they also follow upstream. Empty `pic`, `chart`, `tbl` and
`media` placeholders get no plan object: ours leaves them where `add_slide` cloned them, at the start of
`p:spTree`, while upstream writes them at the end with the other empty slots (PR #998 round 1 m1). Empty
placeholders are not drawn in a slide show, so only the stacking order in PowerPoint's editing view differs.
Follow-up: move unfilled placeholders to the end as well. Plan format and JS are unchanged. Slides on a loaded deck's layout keep the clone order:
upstream has no counterpart for them, and `addText(…, { placeholder })` there keeps its earlier output.

**Result** (2027-01-01): `demo_table` 35 of 39 (was 32), `demo_master` 3 of 6; M1 10 of 10, all slides
48 of 81; M1 cases compared 345 of 356 (with #995 merged), expected refusals 489 of 489.

### M2 の生成ケースと golden の仕組み (2027-01-01)

§ Conformance "Inputs" (m5) for M2, the M2 row of the scoreboard, and the golden refusals of acceptance
criterion 5. Sources are PptxGenJS v4.0.1 (`src/…`, tag v4.0.1).

- **Cases.** `cases/index.mjs` takes the M2 options from the contract: `optionsOf('M2')`
  (`test/pptxgenjs/milestones.mjs`, the classification the scoreboard uses, moved out of `scoreboard.mjs`)
  lists every `contract.key` that `milestones` marks M2 (the addTable options beyond the heading form, the
  cell options, `tableRun`, `tableFill`, `tableBorder.type`, the `defineSlideMaster` keys, its objects, text
  and placeholder options, and `addSlide({ masterName, sectionTitle })`). Each key takes the value set of the
  rule it goes through: the table, cell and run style keys use addText's `style`, so they take the M1 sets;
  the others (`w`, `h`, `rowH`, spans, `valign` tokens, the autoPage options, `verbose`, fills, border
  types, master keys) state their rule and source next to the set. A key without a set throws when the
  cases load, and a harness test checks that every M2 option and the three M2 call shapes
  (`slide.addTable:rows`, `tableCell:string`, `tableCell.text:runs`) have a case. Every value is a slide of
  its own, in decks named `case_m2_…`, so no M1 deck gains an M2 call. Boundaries beyond the value sets
  (PR #1009 m5): a `colspan` past the grid in a later row, `autoPageHeaderRows` up to and past the row
  count, and addText into a `defineSlideMaster` slot with a key the slot already sets (`UNSUPPORTED_OPTION`;
  the expected-refusal check ignores the layout's empty slots the slide writes). Three hand-written cases
  (`case_m2_combinations`) combine spans, fills, borders and `valign`, the cell `fontSize: 0` rules, and an
  empty run array in a linked cell.
- **Setup per case.** A `defineSlideMaster` case defines its own master and then adds its slide on it
  (`masterName`). `run-demo.mjs` records a case's presentation calls made before its `addSlide` on that
  case's slide (they went to the module before), so a refused definition fails only its case and the
  slide is classified by its own definition. The M1 results are unchanged (345 of 356, 489 of 489).
- **Scoreboard.** New lines "M2: x of y M2 slides pass" (demo slides classified M2) and "M2 cases compared
  with upstream … / M2 cases where ours refuses the call …", M2 columns in the per-module and per-deck
  tables, and the differences of failing M2 slides and cases. All counts are computed from the recorded
  classification.
- **Golden refusals** (criterion 5: "A refusal counts as a failure unless the slide's golden expects that
  refusal with the same code"). `packages/pptx/test/pptxgenjs/golden/refusals/<module>/<slide>.json` is
  `{ "refusals": [{ "code", "path" }, …], "reason" }`, where `path` is the refusal's `api.option` as the
  scoreboard prints it (e.g. `slide.addTable.rows[0][0].options.colW`) and `reason` records why the
  refusal is the expected result (the owner decision). A slide ours refuses passes only when its refusals
  are exactly the golden's, in order, with the same code and path, and the refused calls left nothing on
  the slide (the `leftover` check of expected refusals, PR #1009 m1); a different code, path, count, an
  exception of the demo, or no refusal at all fails. A module-level refusal (setup, presentation call) and
  a write refusal, of the deck or of the slide's own deck, still fail every slide, golden or not (PR #1009
  M1). This replaces "unless the golden expects them" of § Conformance "Matching" for presentation-level
  refusals: a golden is per slide and never excuses a refusal outside its slide (PR #1009 m2). A golden
  whose slide does not exist, or whose slide is a case that expects a refusal itself, fails the scoreboard
  run (nit1), and a malformed file stops it. Nothing else of the slide is compared. The golden dumps of
  § "Upstream-defect slides" get a directory of their own under `golden/` when the first one is added;
  `golden/refusals/` holds only refusals, so a dump never stops the scoreboard (m2). The mechanism applies to demo modules and
  case decks alike. **No golden is committed**: `demo_table` 4, 12, 13, 13.1 and `demo_master` 3, 4, 5
  (run `valign`, cell `colW`, the shared option objects, `addImage({ placeholder })`, `addChart`) stay
  failing until the owner decides; the tests use goldens in a temporary directory.
- **Differences the M2 cases found** (owner rule of "ハーネスの差の仕分け"):

  | Difference | Decision | Upstream source |
  |---|---|---|
  | a cell's own `fontSize: 0`: upstream keeps the table's size out (`!cellOpts[name] && cellOpts[name] !== 0`), writes no `sz` on the runs or `endParaRPr`, and a run's own size then sticks to the cell for later runs and the end size; ours wrote 12 pt | fixed (the text is drawn at another size) | `src/gen-xml.ts:302-303, 965, 1288-1305` |
  | a cell whose text is an empty run array: upstream writes `<a:p><a:endParaRPr/></a:p>`; ours wrote the paragraph defaults and a 12 pt end size. Also with a cell or table `hyperlink`: upstream writes no run and no link relationship, while the cell's own `hyperlink` still keeps the table's default black off (PR #1009 m3; ours kept an empty linked run before, so a slide target there is no longer checked). Under autoPage upstream pads the cell instead, as ours does | fixed (the empty line's height sets the row height) | `src/gen-xml.ts:1340-1342`, `src/gen-objects.ts:832-835`, `src/gen-tables.ts:56-62, 473-476` |
  | a master title (and so a `masterName`) with `<`, `&` or `"`: upstream writes it unescaped into the layout's `p:cSld@name` | upstream defect, left failing without a golden dump (`case_defect_10`, `_11`) | `src/gen-xml.ts:86` |

  No known difference was added. Left failing:
  - table-level `italic` and `hyperlink`: upstream does not pass them to the cells (only the keys of
    `src/gen-xml.ts:302` are inherited); ours' extension is M2 unit 1's known difference. `underline: true`
    (a boolean) on the table, a cell or a table run: upstream converts it to `{ style: 'sng' }` only in
    addText (`src/gen-objects.ts:1083`), so in tables it writes no underline (`src/gen-xml.ts:970-977`). Both
    are values upstream ignores; they wait for the owner decision on ignored keys (owner decision 2), and
    ours' behaviour is unchanged. That decision reopens M2 unit 1's decision that table-level `italic` and
    `hyperlink` serve as defaults (and ours' table-level `underline: true`): as long as this extension
    stays, the 9 cases above cannot pass, and criterion 5 ("every M2 case passes") cannot be met for M2;
    the owner chooses between dropping the extension to match upstream and an exception to the criterion
    (PR #1009 m4). (Applied in PR #1018: the owner chose to refuse them at the call, and the 9 cases pass
    with refusal goldens; see note "Table-level ignored keys refused".)
  - an empty `pic`, `chart`, `tbl` or `media` slot of a `defineSlideMaster` layout: upstream writes it at the
    end of the slide as a full text shape (`src/pptxgen.ts:495-498`, `src/gen-objects.ts:1121-1133`); ours
    leaves the cloned placeholder first (the follow-up of "M2 z-order unit").
  - autoPage pages where upstream never visits a cell after a page break (`autoPageSlideStartY: 100`,
    2 pages): that cell keeps `text: []` (`src/gen-tables.ts:441`) and is written bare, while ours pads it
    like a visited cell (`:473-476`).
- **Decided without the owner** (recommended options): a `masterName` that names no master is `NOT_FOUND`
  whatever its type (ours' existing behaviour; the case expects it); the master `background` is checked as
  `slide.background`, so its errors name that API's keys (`color`, `path`); the golden lists every refusal
  of the slide rather than one; the scoreboard counts a case deck's M2 cases in the new M2 line only.
- **Result** (2027-01-01, after PR #1009 round 1): M1 10 of 10, all slides 48 of 81, M1 cases compared 345
  of 356, expected refusals 489 of 489 (unchanged); M2 38 of 40 M2 demo slides; M2 cases compared 397 of
  414, expected refusals 197 of 197 (611 M2 cases). The scoreboard run takes about 16 s instead of 10 s on the
  development machine.

### Criterion 1: S1 ran (correction, 2027-01-01)

Three sentences of this ADR still say S1 has not run: the header's "Spike" line (updated above, as
ADR-0039 did), § "Open questions"' "The numbers of § 8 (spike S1) are not decided yet; they remain
acceptance criterion 1", and § "Acceptance (owner, 2026-12-26)"'s "Spike S1 has not run. Its
numbers (§8) are still open". The other two are left as written and are superseded here: S1a
(#693) and S1b (#724) ran on 2026-12-26/27, and § "Spike S1b results (note)" fixed the § 8 numbers
there, the rendering threshold above all ("Rendering threshold (fixed)": mean pixel difference
≤ 0.01 and changed-pixel fraction ≤ 0.03, LibreOffice 25.2.7.2, 1281×720), with § 8 items 1–5
settled by S1a. What S1b left unmeasured (per-demo build times, the 50-slide loaded deck, WebKit)
stays as that note says. No behaviour, test or threshold changes.

### Owner decisions of 2027-01-01 applied (golden dumps, golden refusals, remaining fails)

Sources are PptxGenJS v4.0.1 (`src/…`, tag v4.0.1, commit 3c9ec1b6).

- **Golden dumps.** `packages/pptx/test/pptxgenjs/golden/dumps/<module>/<slide>.json` is
  `{ "slide": <ours' dump.py slide>, "reason" }`, beside `golden/refusals/` and under the same rules: a
  malformed file stops the scoreboard, a golden naming no scored slide (or a case that expects a refusal)
  fails it, and a slide may not have both kinds. A slide with a golden dump is compared with that dump
  exactly (no known difference and no ±1 EMU tolerance) instead of with upstream; the deck-level fields
  are still compared with upstream, and a refusal or a write refusal still fails it. The golden also states
  how it stands to upstream (PR #1016 m1): `allowedDiffs` lists the generic paths (known differences applied)
  where upstream's slide may differ from it; a difference outside them, or no difference at all (a stale
  golden), is an error that fails the scoreboard run. Only when upstream throws or its XML cannot be read does
  `"upstream": "unavailable"` replace `allowedDiffs`, and the golden is then the only comparison; stating it
  while upstream has a readable slide is an error too. `demo_table` 4 allows `slides.*.shapes.*.rect.y`, 12
  the `font` of the cell runs and end paragraphs. `demo_table` 4 and 12
  have one (owner decision 1): upstream keeps the caller's option objects by reference and reads them at
  write time (`src/gen-objects.ts:1005, 1114`, `src/gen-xml.ts:137`; for 12 the table options copied into
  the shared cell objects, `src/gen-xml.ts:297-303`), ours writes the values at call time (§5). The dumps
  are ours' output; the owner's check of their rendering is item F2 and F4 of the manual-check checklist.
- **Golden refusals** (owner decision 2: keys upstream ignores stay refused): `demo_master` 3 (a run's
  `valign`), `demo_table` 13 and 13.1 (a cell's `colW`). No §5 behaviour changed.
- **`addImage({ placeholder })`** stays refused and out of M2 (owner decision 3; note "M1 unit 12", known
  difference (3)). `demo_master` 4 keeps failing: it uses nothing of M2 and has no golden.
- **`placeholder-obj-type`** stays a known difference; `PlaceholderKind` is unchanged (owner decision 5).
- **Manual check** (criteria 7 and 9): `cargo xtask manual-check` now also writes `demo_master` and
  `demo_table`, and `xtask/src/pptxgenjs_checklist.md` gains their items (E, F) and the owner's steps for
  the two-master fixture (G).
- **Remaining fails, triaged by the owner rule of "ハーネスの差の仕分け"** (a difference that changes neither
  rendering nor meaning is known, with its source and a value condition; a visible one is fixed):

  | Fails | Proposal | Evidence |
  |---|---|---|
  | `case_defect_1` (addText `objectName` `<&>"`) | known, applied: `text-object-name-escaped-twice`, only the pair `&lt;&amp;&gt;&quot;` / `<&>"` | a string text shares its option object with its run (`src/slide.ts:242`), `cleanOpts` escapes `objectName` on both passes (`src/gen-objects.ts:1030-1032, 1105, 1108`), written at `src/gen-xml.ts:412`; a name is not drawn |
  | `case_m2_pres.defineSlideMaster.placeholder` 7–10 (empty `pic`/`chart`/`tbl`/`media` slot) | fix: put ours' unfilled slots after the slide's objects (the follow-up of "M2 z-order unit"); then decide the rest | upstream adds the empty slots at write time, after every object (`src/pptxgen.ts:495-498`, `src/gen-objects.ts:1121-1133`), as a text shape `<p:ph idx="100" hasCustomPrompt="1"/>` without a type, with its own xfrm, `rect`, `noFill`, bare `a:ln` and an empty paragraph; ours keeps the cloned placeholder first. The slot is not drawn in a slide show, but in the editing view it is (prompt, stacking, click target), and the order cannot be a field rule because shapes are compared by position. After the move, the explicit properties and the missing type (upstream's `pic`/`tbl` slot reads as `obj`) are the kind of `placeholder-obj-type` |
  | `case_m2_slide.addTable` 65.1, 65.2 (autoPage, `autoPageSlideStartY: 100`) | fix | a cell upstream never visits after a page break keeps `text: []` (`src/gen-tables.ts:441`; padding only for visited cells, `:473-476`) and is written `<a:p><a:endParaRPr/></a:p>` (`src/gen-xml.ts:1340-1342`), so its empty line takes the 18 pt default (`src/gen-xml.ts:1650-1661, 1810`); ours pads it with a 12 pt end size. With `rowH` 0 the row's height follows that line: visible |
  | `case_m2_slide.addTable` 93, 97, 118–122; `case_m2_tableCellOptions` 26; `case_m2_tableRun` 26 (table `italic`, `hyperlink`, `underline: true`) | fix: refuse these keys at the call (owner decision 2027-01-01); applied in PR #1018 (refusal goldens; note "Table-level ignored keys refused") | upstream passes only the keys of `src/gen-xml.ts:302` to cells and writes `u` only for an underline object or string, or a run's own link (`src/gen-xml.ts:969-977`); ours draws italic, underline and links upstream does not: visible |
  | `case_defect_2`, `_3`, `_5`, `_6` (inner shadow), `_8`, `_9` (`&` in an image link), `_10`, `_11` (master title), `case_pres.company_2` (Company) | neither: upstream's XML is malformed, so there is no upstream dump to apply a known difference to. Ours' XML is well-formed; whether it renders right awaits the golden dump (PR #1016 n2). They need golden dumps checked against a rendering (§ Conformance "Upstream-defect slides") | `src/gen-xml.ts:528, 531`; `src/gen-objects.ts:515`, `src/gen-xml.ts:778`; `src/gen-xml.ts:86`; `src/gen-xml.ts:1498` |
  | `case_defect_7` (`#` kept in the shadow colour) | neither: upstream's `srgbClr` is schema-invalid, so what it draws is not a reference; golden dump | `src/gen-xml.ts:529` |
  | `case_defect_4` (addText `shape: 'line'`) | neither: upstream throws; golden dump | the case's upstream record (`Cannot read properties of undefined (reading 'type')`) |
  | `case_defect_sections` (a slide before the first section) | neither: §4b's section order; the ADR asks for a golden | `src/pptxgen.ts:693-710` |
  | `demo_text` 4, `demo_shape` 1–2, `demo_master` 4–5, `demo_chart` 1–21, `demo_media` 1–2 | out of scope: options or APIs outside the contract (milestone `—`) | scoreboard "Not M1" column |

  #1008 (a table run's `align` with different bullets) does not show: no demo or generated case combines the
  two in one cell.
- **Criterion 5 is not met**, for M1 or M2. M1: every M1 demo slide passes, but 10 of the 356 M1 cases still
  fail (the upstream-defect cases above, which need golden dumps). M2: the 40 M2 demo slides pass, but 17 of
  the 414 M2 cases fail (the rows above: 2 to fix in autoPage, 4 slot cases, 9 keys to refuse (refused since PR #1018), 2 upstream
  defects).
- **Result** (2027-01-01): M1 10 of 10, all slides 53 of 81 (was 48), M1 cases compared 346 of 356 (was 345),
  expected refusals 489 of 489; M2 40 of 40 M2 demo slides (was 38), M2 cases compared 397 of 414, expected
  refusals 197 of 197.

### Table-level ignored keys refused (owner decision 2027-01-01)

Applies the owner decision recorded at the end of note "M2 unit 1": `slide.addTable` refuses `italic: true`,
`underline: true` and any valid `hyperlink` at the table level with `UNSUPPORTED_OPTION` (also under autoPage,
which normalizes through the same table code), and a table cell's or table run's `underline: true`, which
upstream also ignores in tables (owner decision 2: keys upstream ignores for the same reason; dist
`pptxgen.es.js:2591-2592, 5925-5934`). addText's `underline: true` is unchanged. This is a public behaviour
change: these calls were accepted and written before, and now throw. Refusal goldens
`golden/refusals/case_m2_slide.addTable/` 93, 97 and 118–122, `case_m2_tableCellOptions/26` and
`case_m2_tableRun/26` expect it. Each level refuses after its other checks, so an invalid value of the
same level still raises `INVALID_VALUE` first (PR #1018 m1).

- **Result** (2027-01-01): M1 10 of 10, all slides 53 of 81, M1 cases compared 346 of 356, expected refusals
  489 of 489 (unchanged); M2 40 of 40 M2 demo slides, M2 cases compared 406 of 414 (was 397), expected refusals
  197 of 197.
