# ADR-0037 — A PptxGenJS-compatible JavaScript API over ooxml-pptx

- Status: **Proposed** (draft 1, 2026-12-26)
- Date: 2026-12-26
- Repository baseline: `6b357f59`
- Owner decisions of 2026-12-26 are recorded in § "Owner decisions"; the remaining questions are in § "Open questions".
- Tracks [#676](https://github.com/cuzic/ooxml-rs/issues/676) (G9 is decided here; G1–G8 are the Rust work this ADR builds on)
- Depends on [ADR-0001](0001-lossless-round-trip-architecture.md) (locality), [ADR-0012](0012-pptx-phase2-slides-and-shapes.md) (slide and shape creation), [ADR-0016](0016-pptx-phase3-formatting-and-links.md) (formatting), [ADR-0021](0021-xlsx-browser-js-compatibility.md) (the compatibility-API precedent this ADR follows), [ADR-0028](0028-pptx-template-fill-wasm.md) (`ooxml-pptx-wasm`, `@ooxml-rs/pptx`), [ADR-0035](0035-pptx-slide-size.md) (slide size), [ADR-0036](0036-pptx-layout-creation.md) (layout creation)
- Spike: `spikes/0037-pptxgenjs/` (S1, not yet run; every number this ADR leaves open is measured there)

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
| `x y w h` | number `< 100` → inches × 914,400; `≥ 100` → already EMU; numeric string → number; `"NN%"` → share of the **current** slide width/height; anything else → 0 | `src/gen-utils.ts:19-41` |
| table `x y w h` | `< 20` → inches, otherwise EMU (a different threshold) | `src/gen-objects.ts:907-910` |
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
// Extension: add slides to an existing deck (name is Q1).
const pres = await pptxgen.load(templateBytes);
pres.addSlide({ masterName: 'Title and Content' }).addText('Added', { placeholder: 'body' });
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

`load` additionally needs facts about the deck before any `add*` call: the slide size (for `"%"`
coordinates and the table default width), layout names and their placeholders (for `masterName`
and `placeholder`), and existing section names. A second, read-only function provides them:

```ts
inspect(bytes: Uint8Array): DeckInfo   // Wasm: { slideSize, masters: [{ layouts: [{ name, placeholders: [{ name, type, idx }] }] }], slideCount, sections }
```

The Wasm surface for this entry is these two functions. This deviates from "one function only"
because every alternative either moves deck reading into JS or defers deck-dependent errors to
`write()` (§ "Alternatives").

#### Plan sketch (version 1)

All lengths are EMU integers, font sizes hundredths of a point, angles 60,000ths of a degree,
alpha 1,000ths of a percent. Colours are normalized. The plan is plain JSON except `media`, an
array of `Uint8Array` referenced by index; how it crosses the boundary (serde-wasm-bindgen or JSON
text plus a byte array) is decided by S1's measurements.

```jsonc
{
  "version": 1,
  "presentation": {
    "slideSize": { "cx": 9144000, "cy": 5143500 },          // null = keep (loaded deck) or default
    "rtl": false,
    "props": { "title": "…", "subject": "…", "author": "…", "company": "…", "revision": "1" },
    "themeFonts": { "major": "Arial", "minor": "Arial" }      // null = unchanged
  },
  "layouts": [                                                // defineSlideMaster, ADR-0036
    { "name": "MASTER_A", "background": { "solid": { "rgb": "F1F1F1" } },
      "placeholders": [ { "name": "body", "kind": "body", "rect": { "x": 0, "y": 0, "cx": 1, "cy": 1 }, "prompt": "…" } ],
      "objects": [ /* same object shapes as slides */ ], "slideNumber": null }
  ],
  "sections": [ { "title": "Intro", "existing": false } ],
  "slides": [
    { "layout": { "defined": 0 } /* or { "existing": [master, layout] } */,
      "section": 0, "hidden": false,
      "background": { "image": { "media": 0 } },
      "slideNumber": { "rect": { … }, "run": { … } },
      "notes": "Speaker notes",
      "objects": [
        { "kind": "shape", "name": "Text 1", "rect": { … }, "rot": 0, "flipH": false, "flipV": false,
          "geometry": { "preset": "roundRect", "adj": [ ["adj", 16667] ] },
          "fill": { "solid": { "rgb": "0088CC", "alpha": 50000 } }, "line": { "w": 12700, "solid": { "scheme": "accent1" }, "dash": "dash" },
          "shadow": { "outer": { … } }, "link": { "url": "https://…", "tooltip": "…" },
          "placeholder": null, "textBox": false,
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
next to a comment citing the PptxGenJS `file:line` it follows, and each with unit tests (inch/EMU
boundary at 100 and at 20 for tables, `"%"` against the layout current **at the time of the add
call**, as `getSmartParseNumber` receives it, colour normalization, transparency, the margin index
order). Where code is ported closely rather than re-derived, the file carries the PptxGenJS MIT
notice.

Rust treats the plan as untrusted input. Before applying anything it checks: the version; every
enum value; numeric ranges (`ST_Coordinate`, `ST_PositiveCoordinate`, `ST_SlideSizeCoordinate`,
font size 100–400,000, alpha 0–100,000, angles); XML-legal characters in strings; index
references (media, layout, section) in range; media bytes by magic number (PNG, JPEG, GIF; SVG as
well-formed XML with an `svg` root and no DTD); and size limits on the plan and on each media item
(limits set in S1). Then it applies the plan with ooxml-pptx's public creation API. Refusals the
API returns while applying (registry refusals, ADR-0036's `LayoutIdsExhausted`, …) abort the
build with the same error shape.

### 3. Placement (G9): only the public API of `ooxml-pptx`

The compatibility layer lives in `crates/ooxml-pptx-wasm` (plan types, validation, application)
and `packages/pptx` (the new entry). It uses only `ooxml-pptx`'s public API. `from_package` and
other crate internals stay closed. Each operation the plan needs and the API lacks is added to
`ooxml-pptx` as a public API with its own tests and refusals, under the #676 tracking issue, and
works the same in Rust callers. The Rust plan code is ordinary Rust and is tested natively with
`cargo test -p ooxml-pptx-wasm`.

Mapping of plan elements to the API (existing or tracked in #676):

| Plan element | ooxml-pptx API |
|---|---|
| blank deck, slide size | `Presentation::new_with(NewOptions { slide_size })` (ADR-0035 §1) |
| `pres.layout` after `load` | `set_slide_size` only, no scaling (ADR-0035 §2) |
| docProps, `rtl` | #683 (G5a) |
| theme fonts | `master_theme_mut(0)` → `set_major_font` / `set_minor_font` (shared theme refused, ADR-0016) |
| slide | `add_slide(&layout, None)` |
| shape, text | `add_shape` (#678), `add_text_box`, body properties (#679), paragraph and run formatting (ADR-0016), links (`set_link`, `set_action`) |
| picture | `add_picture` (#677; SVG and crop under G1b) |
| notes | `notes_mut_or_create(i).body_mut()` |
| background, hidden, sections | #680 (G6) |
| slide number | `add_slide_number` (#681; ADR-0012 Q5 stays the default for `add_slide`) |
| table (M2) | `add_table` (#682) |
| `defineSlideMaster` (M2) | `add_layout(master 0, name)` + `layout_mut` (ADR-0036) |

### 4. Existing decks: the `load` extension

`load` is not a PptxGenJS API. It is excluded from the import-only migration claim and from the
compatibility score and is tested separately (§ "Conformance").

- `load(bytes)` calls `inspect` and keeps the bytes; `write()` passes them as `base`. Existing
  slides are never touched; new slides are appended in call order.
- `pres.layout` / `defineLayout` after `load` maps to `set_slide_size` (ADR-0035 §2: size only,
  objects keep their positions). Setting the size the deck already has is a no-op.
- `addSlide({ masterName })` resolves first to layouts defined in this session, then to the
  deck's layouts by `p:cSld@name`. A name matching several layouts, or none, is refused.
  `addSlide()` with no `masterName` on a loaded deck: Q2.
- `addText(…, { placeholder: name })` resolves `name` among the chosen layout's placeholders (by
  shape name, as PptxGenJS does) and fills the slide placeholder `add_slide` cloned for it.
- `defineSlideMaster` adds a layout under the deck's first master (ADR-0036). A title equal to an
  existing layout name is refused, so `masterName` stays unambiguous.
- `addSection` appends after the deck's sections; slides without `sectionTitle` follow
  `src/pptxgen.ts:697-710` against the full section list, existing sections included.
- Locality: every part the plan does not need to touch is byte-identical (ADR-0001 T1/T2). The
  parts a build may touch are `presentation.xml` and its relationships, `[Content_Types].xml`,
  `docProps/app.xml` and `core.xml`, the first master and its relationships (new layouts), the
  first theme (theme fonts), and new parts.

On a blank deck `addSlide()` without `masterName` uses the built-in template's Blank layout
(ADR-0012 §8; `layouts()[6]`), the closest equivalent of PptxGenJS's `DEFAULT` layout.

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
  code: 'UNSUPPORTED_API' | 'UNSUPPORTED_OPTION' | 'INVALID_VALUE' | 'NOT_FOUND'   // JS-side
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

Output types follow `write()`'s contract: `outputType` in `arraybuffer`, `base64`,
`binarystring`, `blob`, `nodebuffer` (Node only), `uint8array`, `STREAM`; the default is a `Blob`
(`src/pptxgen.ts:558-560`). `compression: true` maps to DEFLATE for the parts the build
writes; parts copied from a loaded deck keep their compression (ADR-0021 note on ZIP
compression).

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

## Milestones

| Milestone | Scope | Rust prerequisites (#676) |
|---|---|---|
| **M1** | `new pptxgen()`, `layout`, `defineLayout`, `author/company/revision/subject/title`, `rtlMode`, `theme`; `addSlide`, `addSection`; `slide.background`, `hidden`, `slideNumber`; `addText` (runs, paragraphs, bullets, spacing, tab stops, body properties, links, `shape`), `addShape` (preset geometry, `rectRadius`, fill, line, outer/inner shadow, rotation, flips, links), `addImage` (PNG/JPEG/GIF/SVG, `sizing`, `rounding`, `transparency`, `altText`, links), `addNotes`; `write`, `writeFile`, `stream`; `load` | G1, G1b, G3, G4, G5 (ADR-0035, #683), G6, G7 |
| **M2** | `addTable` (cells, runs, spans, borders, fills, margins, `colW`/`rowH`, links); `defineSlideMaster` (ADR-0036, under the existing master); `autoPage` table splitting reproduced in JS from `src/gen-tables.ts` as its own unit | G2, G8 |
| M3 | `addChart` — separate ADR (G10) | — |
| M4 | `addMedia` — separate ADR (G11) | — |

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
  repository's MIT licence (several are photographs and logos); see Q6.
- `pptxgenjs@4.0.1` as an exact-pinned devDependency of `packages/pptx`, never shipped.

### Running a demo

Each exported demo function (`genSlides_Text`, `genSlides_Shape`, `genSlides_Image`,
`genSlides_Table`, `genSlides_Master`, `createMasterSlides`, …) runs twice in Node: on a fresh
upstream `pptxgen` and on a fresh instance of ours. The scoring unit is the **slide**: a test-only
build hook (not exported from the package) records an add-time refusal against the current slide
and lets the demo continue, so one unsupported option costs one slide, not the module. A slide
passes when it had no refusal and passes both comparisons below.

### Semantic comparison (CI, every PR)

`packages/pptx/test/pptxgenjs/dump.py`, run with `python3 -I` and python-pptx 1.0.2 (the existing
oracle pin), writes one JSON document per file. Per slide: layout name, hidden flag, background,
section, notes text; per shape in z-order: kind (`sp`, `pic`, table frame), placeholder type and
layout placeholder name (not `idx`), position and size (±1 EMU), rotation and flips, preset and
adjustments, fill and line (type, colour, alpha, width, dash), shadow, body properties
(anchor, insets, wrap, vert, autofit), paragraphs (alignment, level, bullet, spacing) and runs
(text, size, bold, italic, underline, strike, baseline, colour, font, link target), table cells
(text with runs, spans, fills, borders, margins), picture SHA-256, crop and alt text. Where
python-pptx has no accessor (alpha, shadow, bullets) the script reads the shape's XML with lxml.
Per deck: slide size, core properties, section list.

The two dumps must be equal after applying `known-differences.json`, which lists each excluded
field with its reason: the upstream defects above, cNvPr ids and names, notes slides PptxGenJS
writes empty, slide-number copies in its master and layout, the 11 template layouts a blank deck
of ours carries, section UUIDs and times. Each entry names the PptxGenJS `file:line` it comes
from. A new entry needs review like code.

### Rendering comparison (separate job, LibreOffice)

Both files are rendered by a pinned LibreOffice in a pinned container with fixed fonts
(`soffice --headless --convert-to pdf`, then rasterized at a fixed DPI), and each slide image pair
is compared with S1's metric and threshold. A slide whose upstream output is malformed (the inner
shadow defect) is compared against a corrected reference built from the same plan, or marked
"upstream defect" and excluded; the scoreboard shows which. The job runs on
`workflow_dispatch` and on changes to `packages/pptx/src/pptxgenjs*` and
`crates/ooxml-pptx-wasm` (guess: too slow for every PR; S1 measures it).

### Existing-deck tests (the extension)

For each fixture deck (repository fixtures under `reference/fixtures/pptx/` and a deck made in
PowerPoint): `load`, run each demo on top, then check that (a) every part outside § 4's list is
byte-identical to the input; (b) the dumps of the added slides equal those of the same demo on a
blank deck for every explicitly set property (inherited values legitimately differ); (c) the
original slides' dumps are unchanged; (d) a build refused in Rust returns no bytes and the input
is unchanged.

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
  Rust. But `"%"` must use the layout current at the add call (upstream rule), deck-dependent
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
2. Every JS option rule has a unit test citing the upstream `file:line`, including the 100/20
   boundaries, numeric strings, `"%"` before and after a `layout` change, colours (hex with and
   without `#`, scheme names, invalid → refused), transparency and the margin order.
3. The Rust side refuses, with a plan path, each class of invalid plan: unknown version, unknown
   field, bad enum, every range bound (both sides), invalid XML character, dangling index, media
   that is not the declared kind, SVG with a DTD, oversize plan or media. Each refusal test
   asserts that no bytes are produced and that a loaded `base` is unchanged. Each new check has a
   hand-made mutation shown to fail a test.
4. Every option outside the contract is refused at the call with `UNSUPPORTED_OPTION` and the
   option path; the generated compatibility table is current (`--check`).
5. The semantic harness runs in CI on every PR that touches `packages/pptx` or
   `crates/ooxml-pptx-wasm`; M1 is complete when every demo slide whose APIs are all M1 passes it
   (or is excluded by a reviewed known-difference entry), and likewise M2.
6. The rendering job has run for the milestone with all compared slides under the threshold.
7. The existing-deck tests (a)–(d) pass on at least three fixtures, one made in PowerPoint with
   two masters and sections.
8. The installed-tarball checks of ADR-0021 criterion 2 and 6 pass for the new entry (native ESM
   and one bundler, Chromium and Firefox, a missing Wasm asset rejects the import, the entry does
   not pull in `./template`'s JS).
9. PowerPoint opens the milestone outputs without repair (§ "Conformance").
10. New public Rust APIs added for this line are recorded in their ADRs' notes, as #676 requires.

## Open questions

For the owner:

- **Q1** Name of the extension for existing decks: a static `await PptxGenJS.load(bytes)` that
  returns a new instance (default proposal: no half-initialized object), or an instance method
  `await pres.load(bytes)` on a fresh instance (closer to ExcelJS's `wb.xlsx.load`)?
- **Q2** `addSlide()` without `masterName` on a loaded deck: use the first master's layout with
  `type="blank"` and refuse when there is none or several (default proposal), always refuse, or
  use the first layout?
- **Q3** Entry name: `@ooxml-rs/pptx/pptxgenjs` (default proposal, matching `@ooxml-rs/xlsx/exceljs`),
  and whether a single-file bundle with inlined Wasm (like `./bundle`) is also wanted for artifact
  pages.
- **Q4** npm publication: decided separately, as for `@ooxml-rs/xlsx` (default proposal).
- **Q5** Node: support Node as a first-class target (a `node` export condition, `writeFile`
  writing with `node:fs` like `src/pptxgen.ts:620-625`, `nodebuffer` output, image `path`s read
  from the file system and over `https`), or browser only for M1 with Node limited to the test
  harness? Default proposal: Node supported, since the harness and server-side generation need it
  and `@ooxml-rs/pptx/template` already has a `node` condition.
- **Q6** Demo images: the upstream images (photos, logos, Creative Commons badges) are not
  covered by PptxGenJS's MIT licence. Vendor only those whose licences allow redistribution and
  replace the rest with generated images of the same format and pixel size (default proposal), or
  fetch them by pinned URL and SHA-256 at test time?

## Sources

- PptxGenJS `v4.0.1`: `src/pptxgen.ts`, `src/slide.ts`, `src/gen-objects.ts`, `src/gen-xml.ts`,
  `src/gen-utils.ts`, `src/gen-media.ts`, `src/gen-tables.ts`, `src/core-enums.ts`,
  `types/index.d.ts`, `demos/modules/`. MIT licence, Copyright (c) 2015-2022 Brent Ely.
- [#676](https://github.com/cuzic/ooxml-rs/issues/676) and its child issues #677–#683.
- ADR-0021 (option contracts, generated compatibility table, initialization), ADR-0028 (Wasm
  package, PowerPoint check procedure).
